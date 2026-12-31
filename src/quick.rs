//! The menu of a right-click on the picture.

use std::{
    fs,
    io::Cursor,
    path::Path,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::Duration,
};

use eframe::egui::Response;
use image::{DynamicImage, ImageFormat};
use windows_sys::{
    Win32::{
        Foundation::GlobalFree,
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    },
    w,
};

use crate::{Eyesight, Mail, Shown, files, look, photo, player::State, save};

const CF_DIB: u32 = 8;

impl Eyesight {
    pub fn picture_menu(&mut self, response: &Response, playing: Option<&State>) {
        // While editing, the right button moves the photo. An open panel has the mouse.
        if self.editing.is_some()
            || (self.panel.is_some() && !self.is_sending())
            || !self.has_picture(playing)
        {
            return;
        }
        look::context_menu(response, |ui| {
            let copy = if playing.is_some_and(|state| !state.still) {
                "Copy frame"
            } else {
                "Copy image"
            };
            if look::item(ui, copy, "Ctrl+C") {
                self.copy_picture(playing);
            }
            if look::item(ui, "Save as…", "Ctrl+S") {
                self.save_as(playing);
            }
            look::separator(ui);
            if self.settings.swipe.is_empty() {
                if look::item(ui, "Send to Swipe…", "") {
                    self.open_address();
                }
            } else if look::item(ui, "Send to Swipe", "S") {
                self.open_send();
            }
            if self.can_edit(playing) && look::item(ui, "Edit", "E") {
                self.start_editing(playing);
            }
            if look::item(ui, "Turn", "R") {
                self.view.turn();
            }
            if look::item(ui, "Show in folder", "")
                && let Some(path) = &self.current
            {
                files::show_in_folder(path);
            }
            look::separator(ui);
            if look::item(ui, "Delete", "Del") {
                self.delete(ui.ctx());
            }
        });
    }

    /// While the next file loads, the picture on screen is not the current one.
    fn has_picture(&self, playing: Option<&State>) -> bool {
        self.loading.is_none() && (matches!(self.shown, Shown::Photo(_)) || playing.is_some())
    }

    /// Runs `work` on a thread of its own. For a picture that only mpv can read, it gets a file with
    /// the pixels, which may be missing and is deleted afterwards.
    fn with_pixels(
        &self,
        work: impl FnOnce(&Path, Option<&Path>) -> Option<Mail> + Send + 'static,
    ) {
        let Some(path) = self.current.clone() else {
            return;
        };
        let post = self.post.clone();
        if !matches!(self.shown, Shown::Video) {
            return post.work(move || work(&path, None));
        }
        let Some(player) = &self.player else { return };
        // Copying twice quickly must not share a file.
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("eyesight-{}-quick-{count}.png", std::process::id());
        let pixels = std::env::temp_dir().join(name);
        player.save_picture(pixels.clone(), move |wide, turns| {
            // This is mpv's thread, which has to go on.
            post.work(move || {
                let _ = save::complete(&pixels, &path, wide, turns);
                let mail = work(&path, Some(&pixels));
                let _ = fs::remove_file(&pixels);
                mail
            });
        });
    }

    pub fn copy_picture(&self, playing: Option<&State>) {
        if !self.has_picture(playing) {
            return;
        }
        let (window, turns) = (self.window, self.view.turns);
        self.with_pixels(move |path, pixels| {
            let copied = photo::pixels(pixels.unwrap_or(path))
                .is_ok_and(|image| copy(window, save::turn(image, turns)));
            let text = if copied {
                "Copied"
            } else {
                "This picture could not be copied"
            };
            Some(Mail::Notice(text.into()))
        });
    }

    pub fn save_as(&self, playing: Option<&State>) {
        if !self.has_picture(playing) {
            return;
        }
        let (window, turns) = (self.window, self.view.turns);
        let still = self.can_edit(playing);
        let sender = self.post.sender.clone();
        let work = move |path: &Path, pixels: Option<&Path>| {
            let own = path.extension()?.to_str()?.to_lowercase();
            let mut types = vec![own.as_str()];
            if still {
                let format = ImageFormat::from_extension(&own);
                let others = ["jpg", "png"].into_iter();
                types.extend(others.filter(|kind| ImageFormat::from_extension(kind) != format));
            }
            let to = files::pick_copy(window, path, &types)?;
            let name = to.file_name()?.to_string_lossy();
            if let Err(error) = save::save_as(path, pixels, turns, &to) {
                return Some(Mail::Notice(format!("Not saved: {error}")));
            }
            let _ = sender.send(Mail::Notice(format!("Saved {name}")));
            if to == path {
                // What is on screen is the photo before it was turned.
                return Some(Mail::Open(to));
            }
            let folder = to.parent().filter(|folder| Some(*folder) == path.parent());
            Some(
                folder.map_or(Mail::Notice(format!("Saved {name}")), |folder| {
                    Mail::Files(files::list(folder))
                }),
            )
        };
        if still {
            self.with_pixels(work);
        } else if let Some(path) = self.current.clone() {
            // A video or GIF is only copied.
            self.post.work(move || work(&path, None));
        }
    }
}

/// Puts a picture on the clipboard.
fn copy(window: isize, image: DynamicImage) -> bool {
    let mut formats = Vec::new();
    let mut add = |kind, image: &DynamicImage, format, skip| {
        let mut bytes = Cursor::new(Vec::new());
        let written = image.write_to(&mut bytes, format).is_ok();
        if written {
            formats.push((kind, bytes.into_inner().split_off(skip)));
        }
        written
    };
    // Programs that know see-through pictures look for this one.
    let png = !image.color().has_alpha()
        || add(
            unsafe { RegisterClipboardFormatW(w!("PNG")) },
            &image,
            ImageFormat::Png,
            0,
        );
    // What the clipboard wants is a BMP file without its first 14 bytes.
    let flat = save::on_white(image).into_rgb8().into();
    if !png || !add(CF_DIB, &flat, ImageFormat::Bmp, 14) {
        return false;
    }

    // Another program can have it open for a moment.
    let open = (0..20).any(|_| {
        let open = unsafe { OpenClipboard(window as _) } != 0;
        if !open {
            thread::sleep(Duration::from_millis(50));
        }
        open
    });
    if !open {
        return false;
    }
    unsafe { EmptyClipboard() };
    let copied = formats.iter().all(|(kind, bytes)| put(*kind, bytes));
    unsafe { CloseClipboard() };
    copied
}

/// The clipboard has to be open. Windows owns the memory once this worked.
fn put(kind: u32, bytes: &[u8]) -> bool {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        let place = GlobalLock(memory);
        if place.is_null() {
            return false;
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), place.cast(), bytes.len());
        GlobalUnlock(memory);
        let given = !SetClipboardData(kind, memory).is_null();
        if !given {
            GlobalFree(memory);
        }
        given
    }
}
