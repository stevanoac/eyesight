//! Folders, the "Open" window and the Recycle Bin.

use std::{
    cmp::Ordering,
    fs,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    ptr, thread,
    time::Duration,
};

use windows_sys::Win32::UI::{
    Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
        OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    },
    Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW,
        SHFileOperationW, StrCmpLogicalW,
    },
};

/// Opened with the `image` crate first. Everything else goes straight to mpv.
const PHOTOS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "png", "webp", "bmp", "tif", "tiff", "ico",
];
const OTHERS: &[&str] = &[
    "gif", "heic", "heif", "avif", "jxl", "tga", "qoi", "mp4", "m4v", "mov", "mkv", "webm", "avi",
    "wmv", "flv", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp", "ogv", "vob",
];

pub fn has_type(path: &Path, types: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            types
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

pub fn is_photo(path: &Path) -> bool {
    has_type(path, PHOTOS)
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// The order Explorer uses for names: "2.jpg" comes before "10.jpg".
fn explorer_order(a: &Path, b: &Path) -> Ordering {
    let name = |path: &Path| wide(Path::new(path.file_name().unwrap_or_default()));
    let (wide_a, wide_b) = (name(a), name(b));
    unsafe { StrCmpLogicalW(wide_a.as_ptr(), wide_b.as_ptr()) }
        .cmp(&0)
        .then_with(|| a.cmp(b))
}

/// Everything in the folder that Eyesight opens, in Explorer's order.
pub fn list(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_photo(path) || has_type(path, OTHERS))
        .collect();
    files.sort_by(|a, b| explorer_order(a, b));
    files
}

/// The file before or after `current`, going round at the ends. `current` itself may be gone.
pub fn neighbor<'a>(files: &'a [PathBuf], current: &Path, forward: bool) -> Option<&'a PathBuf> {
    if forward {
        files
            .iter()
            .find(|file| explorer_order(file, current).is_gt())
            .or(files.first())
    } else {
        files
            .iter()
            .rfind(|file| explorer_order(file, current).is_lt())
            .or(files.last())
    }
}

/// Shows the Windows "Open" window and waits for it, so call this on its own thread.
pub fn pick(owner: isize) -> Option<PathBuf> {
    let types: String = PHOTOS
        .iter()
        .chain(OTHERS)
        .map(|extension| format!("*.{extension};"))
        .collect();
    let filter: Vec<u16> = format!("Photos and videos\0{types}\0All files\0*.*\0\0")
        .encode_utf16()
        .collect();
    let mut path = vec![0u16; 32_768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let end = path.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16(&path[..end]).ok()?.into())
}

/// Shows the Windows "Save as" window, which asks before replacing a file, and waits for it.
/// The first type is the one the file has.
pub fn pick_copy(owner: isize, original: &Path, types: &[&str]) -> Option<PathBuf> {
    let filter: String = types
        .iter()
        .map(|kind| format!("{}\0*.{kind}\0", kind.to_uppercase()))
        .collect();
    let filter: Vec<u16> = format!("{filter}\0").encode_utf16().collect();
    let folder = wide(original.parent()?);
    let extension = wide(Path::new(types.first()?));
    let mut path = wide(Path::new(original.file_name()?));
    path.resize(32_768, 0);
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrInitialDir: folder.as_ptr(),
        lpstrDefExt: extension.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let end = path.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16(&path[..end]).ok()?.into())
}

/// Opens the folder of a file in Explorer, with the file selected.
pub fn show_in_folder(path: &Path) {
    let select = format!("/select,\"{}\"", path.display());
    let _ = Command::new("explorer").raw_arg(select).spawn();
}

/// Moves a file to the Recycle Bin. Windows asks first if it can only delete the file for good.
pub fn recycle(owner: isize, path: &Path) -> bool {
    // mpv lets go of a file a moment after it is told to stop.
    for _ in 0..20 {
        if fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .is_ok()
        {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    // The list of files ends with an empty name.
    let mut from = wide(path);
    from.push(0);
    let mut job = SHFILEOPSTRUCTW {
        hwnd: owner as _,
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: ptr::null_mut(),
        lpszProgressTitle: ptr::null(),
    };
    unsafe { SHFileOperationW(&mut job) == 0 && job.fAnyOperationsAborted == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_explorer_and_goes_round() {
        let mut files: Vec<PathBuf> = ["10.jpg", "b.png", "2.jpg", "1.mp4"]
            .map(PathBuf::from)
            .to_vec();
        files.sort_by(|a, b| explorer_order(a, b));
        assert_eq!(
            files,
            ["1.mp4", "2.jpg", "10.jpg", "b.png"].map(PathBuf::from)
        );

        let next = |name: &str, forward| neighbor(&files, Path::new(name), forward).unwrap();
        assert_eq!(next("2.jpg", true), Path::new("10.jpg"));
        assert_eq!(next("2.jpg", false), Path::new("1.mp4"));
        assert_eq!(next("b.png", true), Path::new("1.mp4"));
        assert_eq!(next("1.mp4", false), Path::new("b.png"));
        // A file that was deleted in the meantime still has a place.
        assert_eq!(next("5.jpg", true), Path::new("10.jpg"));
        assert!(neighbor(&[], Path::new("a.jpg"), true).is_none());
    }

    #[test]
    fn installer_registers_every_type() {
        let installer = include_str!("../installer/eyesight.iss");
        for extension in PHOTOS.iter().chain(OTHERS) {
            assert!(
                installer.contains(&format!("\"{extension}\"")),
                "{extension}"
            );
        }
    }

    #[test]
    fn knows_types_in_any_case() {
        assert!(is_photo(Path::new("A.JPG")));
        assert!(!is_photo(Path::new("a.mp4")));
        assert!(!is_photo(Path::new("jpg")));
    }
}
