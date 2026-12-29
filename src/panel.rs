//! The panel on the right: sending a file to Swipe, and Swipe's address.

use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use eframe::egui::{
    self, ComboBox, Frame, Id, Label, Margin, ProgressBar, Rect, Response, RichText, ScrollArea,
    TextEdit, Ui, pos2, vec2,
};

use crate::{
    Eyesight, Mail, Shown,
    edit::{self, Leave},
    files,
    look::{self, CONTROL, S4, S8, S12, S16, S24, main_button, other_button},
    swipe::{self, Check, Folder, Found, How, Item, Job, Progress, Sent, Swipe},
};

const WIDTH: f32 = 360.0;
/// With less room than this beside it, the panel covers the picture.
const BESIDE: f32 = 640.0;

pub enum Panel {
    Address {
        typed: String,
        error: Option<&'static str>,
        fresh: bool,
    },
    Send(Box<Sending>),
    Ask(Question),
}

#[derive(Clone)]
pub enum Question {
    /// There are edits that are not saved.
    Leave(Leave),
    Overwrite,
}

#[derive(PartialEq)]
enum Stage {
    Checking,
    /// Could not look in Swipe.
    Failed,
    Form,
    Busy,
}

pub struct Sending {
    path: PathBuf,
    /// Also tells answers for this panel from answers for one that was closed.
    progress: Arc<Progress>,
    stage: Stage,
    error: Option<String>,
    folders: Vec<Folder>,
    found: Option<Found>,
    how: How,
    saved: Option<Item>,
    fresh: bool,
    /// The window was closed during the upload.
    closing: bool,

    name: String,
    folder: Option<i64>,
    new_folder: Option<String>,
    tags: String,
}

impl Sending {
    fn folder_name(&self, id: Option<i64>) -> String {
        let find = |id| self.folders.iter().find(|folder| Some(folder.id) == id);
        match find(id) {
            None => "No folder".into(),
            Some(folder) => match find(folder.parent_id) {
                Some(parent) => format!("{} / {}", parent.name, folder.name),
                None => folder.name.clone(),
            },
        }
    }

    fn fill_from_found(&mut self) {
        if let Some(Found { item, .. }) = &self.found {
            self.name = item.title.clone();
            self.folder = item.folder_id;
            self.tags = item.tags.join(", ");
        }
    }
}

fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str) -> Response {
    let label = ui.weak(label).id;
    let response = ui
        .add(
            TextEdit::singleline(text)
                .hint_text(hint.to_owned())
                .frame(Frame::new().inner_margin(Margin::symmetric(12, 0)))
                .min_size(vec2(0.0, CONTROL))
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label);
    look::field_edge(ui, &response);
    response
}

fn buttons<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(S24);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(S8, S8);
        add(ui)
    })
    .inner
}

fn lone_cancel(ui: &mut Ui) -> bool {
    buttons(ui, |ui| other_button(ui, "Cancel", true))
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

impl Eyesight {
    pub fn open_address(&mut self) {
        if !self.is_sending() {
            self.close_panel();
            self.panel = Some(Panel::Address {
                typed: self.settings.swipe.clone(),
                error: None,
                fresh: true,
            });
        }
    }

    pub fn open_send(&mut self) {
        // While the next file loads, the picture on screen is not the one that would go.
        if self.settings.swipe.is_empty()
            || self.loading.is_some()
            || self.panel.is_some()
            || matches!(self.shown, Shown::Start | Shown::Broken)
        {
            return;
        }
        let Some(path) = self.current.clone() else {
            return;
        };
        if !files::has_type(&path, swipe::TYPES) {
            let kind = path.extension().unwrap_or_default().to_string_lossy();
            self.notify(format!("Swipe doesn't take {} files", kind.to_uppercase()));
            return;
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        self.panel = Some(Panel::Send(Box::new(Sending {
            name: name.into_owned(),
            path,
            progress: Arc::default(),
            stage: Stage::Checking,
            error: None,
            folders: Vec::new(),
            found: None,
            how: How::New,
            saved: None,
            fresh: true,
            closing: false,
            folder: self.settings.swipe_folder,
            new_folder: None,
            tags: String::new(),
        })));
        self.check_swipe();
    }

    pub fn is_sending(&self) -> bool {
        matches!(&self.panel, Some(Panel::Send(sending)) if sending.stage == Stage::Busy)
    }

    /// Asks before closing the window stops an upload. Returns whether there is one.
    pub fn warn_sending(&mut self) -> bool {
        match &mut self.panel {
            Some(Panel::Send(sending)) if sending.stage == Stage::Busy => {
                sending.closing = true;
                true
            }
            _ => false,
        }
    }

    /// Does nothing while a file is on its way. That has a Cancel button of its own.
    pub fn close_panel(&mut self) {
        if self.is_sending() {
            return;
        }
        if let Some(Panel::Send(sending)) = self.panel.take() {
            sending.progress.stop.store(true, Ordering::Relaxed);
        }
    }

    fn check_swipe(&mut self) {
        let Some(Panel::Send(sending)) = &mut self.panel else {
            return;
        };
        sending.stage = Stage::Checking;
        sending.error = None;
        let (path, progress) = (sending.path.clone(), sending.progress.clone());
        let swipe = Swipe::new(self.settings.swipe.clone());
        self.post.work(move || {
            let check = swipe.check(&path, &progress);
            Some(Mail::Checked(progress, check))
        });
    }

    pub fn checked(&mut self, progress: &Arc<Progress>, check: Result<Check, String>) {
        let Some(Panel::Send(sending)) = &mut self.panel else {
            return;
        };
        if !Arc::ptr_eq(&sending.progress, progress) {
            return;
        }
        match check {
            Ok(check) => {
                sending.stage = Stage::Form;
                sending.folders = check.folders;
                sending.found = check.found;
                if !sending
                    .folders
                    .iter()
                    .any(|folder| Some(folder.id) == sending.folder)
                {
                    sending.folder = None;
                }
                sending.fill_from_found();
            }
            Err(error) => {
                sending.stage = Stage::Failed;
                sending.error = Some(error);
            }
        }
    }

    fn send(&mut self, how: How) {
        let Some(Panel::Send(sending)) = &mut self.panel else {
            return;
        };
        sending.stage = Stage::Busy;
        sending.closing = false;
        sending.error = None;
        sending.how = how;
        let same = sending.found.as_ref().filter(|found| found.same);
        let job = Job {
            how,
            saved: match (&sending.saved, how) {
                (Some(item), _) => Some(item.clone()),
                // Swipe has this very file, so only its details change.
                (None, How::Replace(_)) => same.map(|found| found.item.clone()),
                _ => None,
            },
            title: sending.name.trim().to_owned(),
            folder: sending.folder,
            new_folder: sending.new_folder.as_ref().map(|name| name.trim().into()),
            tags: sending
                .tags
                .split(',')
                .map(|tag| tag.trim().to_owned())
                .filter(|tag| !tag.is_empty())
                .collect(),
        };
        let (path, progress) = (sending.path.clone(), sending.progress.clone());
        let swipe = Swipe::new(self.settings.swipe.clone());
        self.post.work(move || {
            let sent = swipe.send(&path, job, &progress);
            Some(Mail::Sent(progress, how, sent))
        });
    }

    pub fn sent(&mut self, progress: &Arc<Progress>, how: How, sent: Sent) {
        let worked = sent.error.is_none() && sent.found.is_none();
        if worked {
            // Also when it was cancelled just too late.
            self.notify(match how {
                How::Replace(_) => "Replaced in Swipe",
                _ => "Saved to Swipe",
            });
        }
        let Some(Panel::Send(sending)) = &mut self.panel else {
            return;
        };
        if !Arc::ptr_eq(&sending.progress, progress) {
            return;
        }
        if let Some(folder) = sent.folder {
            sending.folder = Some(folder.id);
            sending.new_folder = None;
            sending.folders.push(folder);
        }
        if worked {
            self.settings.swipe_folder = sending.folder;
            self.settings.save();
            self.panel = None;
            return;
        }
        sending.stage = Stage::Form;
        sending.error = sent.error;
        // Only what this attempt uploaded. A file that was there before can still be saved as a copy.
        if progress.total.load(Ordering::Relaxed) > 0 {
            sending.saved = sent.saved;
        }
        if let Some(item) = sent.found {
            sending.found = Some(Found { item, same: true });
        }
    }

    /// The window without the panel.
    pub fn room(&self, ctx: &egui::Context) -> Rect {
        let mut room = ctx.content_rect();
        if self.panel.is_some() {
            room.max.x -= WIDTH;
        }
        room
    }

    /// Where the picture goes. A panel only covers it when there is no room beside it.
    pub fn stage(&self, ctx: &egui::Context) -> Rect {
        let room = self.room(ctx);
        let stage = if room.width() >= BESIDE {
            room
        } else {
            ctx.content_rect()
        };
        if self.editing.is_some() {
            edit::stage(stage)
        } else {
            stage
        }
    }

    pub fn show_panel(&mut self, ctx: &egui::Context) {
        let shown = look::ease(
            ctx,
            Id::unique("panel shown"),
            self.panel.is_some(),
            look::PANEL_TIME,
        );
        let Some(mut panel) = self.panel.take() else {
            if let Some(Some(id)) = self.before_panel.take() {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
            return;
        };
        if self.before_panel.is_none() {
            let before = ctx.memory(|memory| memory.focused());
            if let Some(id) = before {
                // Or Enter would still press that button behind the panel, such as Delete.
                ctx.memory_mut(|memory| memory.surrender_focus(id));
            }
            self.before_panel = Some(before);
        }
        let name = self.current.as_deref().and_then(|path| path.file_name());
        let name = name.unwrap_or_default().to_string_lossy().into_owned();
        let window = ctx.content_rect();
        let mut wish = Wish::Nothing;
        let area = egui::Area::new(Id::unique("panel"))
            .order(egui::Order::Foreground)
            .constrain(false)
            .fixed_pos(pos2(
                window.right() - WIDTH + (1.0 - shown) * S16,
                window.top(),
            ))
            .show(ctx, |ui| {
                ui.set_opacity(shown);
                look::surface(0, Margin::same(24)).show(ui, |ui| {
                    ui.set_width(WIDTH - 2.0 * S24);
                    ui.set_height(window.height() - 2.0 * S24);
                    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        wish = match &mut panel {
                            Panel::Address {
                                typed,
                                error,
                                fresh,
                            } => address(ui, typed, error, fresh),
                            Panel::Send(sending) => sending_panel(ui, sending),
                            Panel::Ask(question) => ask(ui, question, &name),
                        };
                    });
                });
            });
        self.panel = Some(panel);
        if !self.is_sending() {
            // Keeps Tab and Enter away from the buttons behind it, such as Delete.
            ctx.memory_mut(|memory| memory.set_modal_layer(area.response.layer_id));
        }
        match wish {
            Wish::Nothing => {}
            Wish::Close => self.close_panel(),
            Wish::Check => self.check_swipe(),
            Wish::Send(how) => self.send(how),
            Wish::Cancel => {
                if let Some(Panel::Send(sending)) = self.panel.take() {
                    sending.progress.stop.store(true, Ordering::Relaxed);
                    self.notify("Sending cancelled");
                }
            }
            Wish::Save(overwrite, then) => {
                self.panel = None;
                self.save_edits(overwrite, then);
            }
            Wish::Leave(leave) => {
                if let Some(Panel::Send(sending)) = self.panel.take() {
                    sending.progress.stop.store(true, Ordering::Relaxed);
                }
                self.leave(ctx, leave);
            }
            Wish::Address(address) => {
                self.settings.swipe = address;
                self.settings.save();
                self.panel = None;
            }
        }
        if self.is_sending() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

/// What a button in the panel asks for.
enum Wish {
    Nothing,
    Close,
    Check,
    Send(How),
    Cancel,
    Address(String),
    /// Whether to overwrite the original, and what to do then.
    Save(bool, Option<Leave>),
    Leave(Leave),
}

fn ask(ui: &mut Ui, question: &Question, name: &str) -> Wish {
    let (title, text) = match question {
        Question::Leave(_) => (
            "Save your changes?",
            format!("Your changes to {name} are not saved yet."),
        ),
        Question::Overwrite => (
            "Overwrite the original?",
            format!("The old version of {name} will be gone for good. A copy leaves it as it is."),
        ),
    };
    ui.label(RichText::new(title).font(look::title()));
    ui.add_space(S16);
    ui.label(text);
    buttons(ui, |ui| {
        let copy = main_button(ui, "Save a copy", true);
        match question {
            Question::Leave(leave) if copy => return Wish::Save(false, Some(leave.clone())),
            Question::Leave(leave) => {
                if other_button(ui, "Discard", true) {
                    return Wish::Leave(leave.clone());
                }
            }
            Question::Overwrite if copy => return Wish::Save(false, None),
            Question::Overwrite => {
                if other_button(ui, "Overwrite", true) {
                    return Wish::Save(true, None);
                }
            }
        }
        if other_button(ui, "Keep editing", true) {
            return Wish::Close;
        }
        Wish::Nothing
    })
}

fn address(
    ui: &mut Ui,
    typed: &mut String,
    error: &mut Option<&'static str>,
    fresh: &mut bool,
) -> Wish {
    ui.label(RichText::new("Swipe address").font(look::title()));
    ui.add_space(S16);
    let field = field(ui, "Address", typed, "http://server:8000");
    ui.add_space(S4);
    if std::mem::take(fresh) {
        field.request_focus();
    }
    let enter = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    ui.weak("Adds a Send to Swipe button. Leave it empty to hide the button.");
    if let Some(error) = error {
        ui.add_space(S16);
        look::error(ui, error);
    }
    buttons(ui, |ui| {
        if main_button(ui, "Save", true) || enter {
            match swipe::clean_address(typed) {
                Ok(address) => return Wish::Address(address),
                Err(problem) => {
                    *error = Some(problem);
                    // Back to the field, to correct it.
                    *fresh = true;
                }
            }
        }
        if other_button(ui, "Cancel", true) {
            return Wish::Close;
        }
        Wish::Nothing
    })
}

fn sending_panel(ui: &mut Ui, sending: &mut Sending) -> Wish {
    ui.label(RichText::new("Send to Swipe").font(look::title()));
    let file = sending.path.file_name().unwrap_or_default();
    ui.add(Label::new(RichText::new(file.to_string_lossy()).weak()).truncate());
    ui.add_space(S16);

    match sending.stage {
        Stage::Checking => {
            ui.label("Looking in Swipe…");
            if lone_cancel(ui) {
                return Wish::Close;
            }
            return Wish::Nothing;
        }
        Stage::Failed => {
            if let Some(error) = &sending.error {
                look::error(ui, error);
            }
            return buttons(ui, |ui| {
                if main_button(ui, "Try again", true) {
                    return Wish::Check;
                }
                if other_button(ui, "Cancel", true) {
                    return Wish::Close;
                }
                Wish::Nothing
            });
        }
        Stage::Form | Stage::Busy => {}
    }

    let busy = sending.stage == Stage::Busy;
    if let (Some(found), None) = (&sending.found, &sending.saved) {
        let place = match found.item.folder_id {
            Some(_) => format!("in {}", sending.folder_name(found.item.folder_id)),
            None => "without a folder".into(),
        };
        let title = &found.item.title;
        ui.label(if found.same {
            format!("Swipe already has this file, as “{title}”, {place}.")
        } else {
            format!("You sent this file before, as “{title}”, {place}. It has changed since.")
        });
        ui.add_space(S16);
    }
    let enter = ui.add_enabled_ui(!busy, |ui| form(ui, sending)).inner;

    if let Some(error) = &sending.error {
        ui.add_space(S16);
        if sending.saved.is_some() {
            ui.label("The file is in Swipe, but its name, folder and tags are not saved yet.");
            ui.add_space(S4);
        }
        look::error(ui, error);
    }
    if busy {
        if sending.closing {
            ui.add_space(S16);
            ui.label("Closing Eyesight now stops sending this file.");
            let (mut stay, mut close) = (false, false);
            buttons(ui, |ui| {
                stay = main_button(ui, "Keep sending", true);
                close = other_button(ui, "Close anyway", true);
            });
            sending.closing = !stay;
            return if close {
                Wish::Leave(Leave::Close)
            } else {
                Wish::Nothing
            };
        }
        return show_progress(ui, &sending.progress);
    }

    let named = |name: &str| !name.trim().is_empty();
    let ready = named(&sending.name) && sending.new_folder.as_deref().is_none_or(named);
    buttons(ui, |ui| {
        match &sending.found {
            _ if sending.saved.is_some() => {
                if main_button(ui, "Try again", ready) || enter && ready {
                    return Wish::Send(sending.how);
                }
            }
            Some(found) => {
                if main_button(ui, "Replace", ready) {
                    return Wish::Send(How::Replace(found.item.id));
                }
                if other_button(ui, "Save a copy", ready) {
                    return Wish::Send(How::Copy);
                }
            }
            None => {
                if main_button(ui, "Save", ready) || enter && ready {
                    return Wish::Send(How::New);
                }
            }
        }
        if other_button(ui, "Cancel", true) {
            return Wish::Close;
        }
        Wish::Nothing
    })
}

/// Returns whether Enter was pressed in a field.
fn form(ui: &mut Ui, sending: &mut Sending) -> bool {
    let name = field(ui, "Name", &mut sending.name, "");
    let mut left = name.lost_focus();
    if std::mem::take(&mut sending.fresh) {
        name.request_focus();
    }
    ui.add_space(S12);

    let label = ui.weak("Folder").id;
    let shown = match sending.new_folder {
        Some(_) => "New folder".into(),
        None => sending.folder_name(sending.folder),
    };
    let mut choices: Vec<_> = sending
        .folders
        .iter()
        .map(|folder| (sending.folder_name(Some(folder.id)), Some(folder.id)))
        .collect();
    choices.sort_by_key(|(name, _)| name.to_lowercase());
    choices.insert(0, ("No folder".into(), None));
    let mut picked_new = false;
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(S12, 10.0);
        let folder = ComboBox::from_id_salt("folder")
            .width(ui.available_width())
            .truncate()
            .selected_text(shown)
            .icon(|ui, rect, _, _| look::paint_down(ui, rect))
            .show_ui(ui, |ui| {
                look::menu(ui, ui.available_width());
                for (name, id) in choices {
                    let chosen = sending.new_folder.is_none() && sending.folder == id;
                    if look::choice(ui, chosen, &name) {
                        sending.folder = id;
                        sending.new_folder = None;
                    }
                }
                look::separator(ui);
                if look::choice(ui, sending.new_folder.is_some(), "New folder…") {
                    sending.new_folder.get_or_insert_default();
                    picked_new = true;
                }
            });
        look::return_focus(&folder.response, folder.inner.is_some());
        look::field_edge(ui, &folder.response.labelled_by(label));
    });
    ui.add_space(S12);
    if let Some(name) = &mut sending.new_folder {
        let field = field(ui, "Name of the new folder", name, "");
        if picked_new {
            field.request_focus();
        }
        left |= field.lost_focus();
        ui.add_space(S12);
    }
    left |= field(ui, "Tags", &mut sending.tags, "Separated by commas").lost_focus();
    left && ui.input(|input| input.key_pressed(egui::Key::Enter))
}

fn show_progress(ui: &mut Ui, progress: &Progress) -> Wish {
    let sent = progress.sent.load(Ordering::Relaxed);
    let total = progress.total.load(Ordering::Relaxed);
    ui.add_space(S16);
    if total == 0 || sent >= total {
        ui.label("Saving…");
        return Wish::Nothing;
    }
    ui.add(
        ProgressBar::new(sent as f32 / total as f32)
            .fill(look::LIGHT_SUN)
            .desired_height(4.0)
            .corner_radius(2),
    );
    ui.weak(format!("{} of {}", megabytes(sent), megabytes(total)));
    if lone_cancel(ui) {
        return Wish::Cancel;
    }
    Wish::Nothing
}
