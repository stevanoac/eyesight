//! Editing a photo: the crop frame, turning, undo, saving, and the bar. The other tools are in tools.rs.

use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, Context, CursorIcon, Event, Id, Key, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2, ViewportCommand, pos2, vec2,
};

use crate::{
    Eyesight, Mail, Shown,
    look::{self, CONTROL, S4, S8, S12, S16, S24, icon},
    marks::Mark,
    panel::{Panel, Question},
    photo,
    player::State,
    save::{self, Job},
    tools::{Marking, Tool},
    turned,
};

/// How close to an edge of the frame it can be grabbed.
const REACH: f32 = S16;
/// The frame never gets smaller on screen, or its handles would lie on top of each other.
const LEAST: f32 = 48.0;
/// Below this, the bar has no room for words.
const ROOMY: f32 = 640.0;

/// What is done to the photo so far. The photo itself stays as it is until it is saved.
#[derive(Clone, PartialEq, Debug)]
pub struct Edits {
    pub turns: u8,
    /// In pixels of the photo as it is turned.
    crop: Rect,
    /// The sides the frame has to keep, such as 16 and 9.
    shape: Option<Vec2>,
    pub marks: Vec<Mark>,
}

/// What the user wants to do next, once nothing would be lost.
#[derive(Clone)]
pub enum Leave {
    Stop,
    Open(PathBuf),
    Close,
}

pub struct Editing {
    /// Of the photo, not turned.
    pub size: Vec2,
    pub now: Edits,
    history: Vec<Edits>,
    pub at: usize,
    pub marking: Marking,
    /// The pixels of a photo that only mpv could read. Deleted at the end.
    pub stand_in: Option<PathBuf>,
    /// The side or corner that is being dragged, and the frame before that.
    grip: Option<(Vec2, Rect)>,
    pub saving: bool,
    /// What to do once it is saved.
    then: Option<Leave>,
}

impl Drop for Editing {
    fn drop(&mut self) {
        if let Some(path) = &self.stand_in {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Editing {
    pub fn new(size: Vec2, turns: u8, stand_in: Option<PathBuf>) -> Self {
        let now = Edits {
            turns,
            crop: Rect::from_min_size(Pos2::ZERO, turned(size, turns)),
            shape: None,
            marks: Vec::new(),
        };
        Self {
            size,
            history: vec![now.clone()],
            now,
            at: 0,
            marking: Marking::default(),
            stand_in,
            grip: None,
            saving: false,
            then: None,
        }
    }

    /// The photo as it is turned now.
    fn whole(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, turned(self.size, self.now.turns))
    }

    /// Makes what changed since the last time one step for undo.
    pub fn commit(&mut self) {
        if self.now != self.history[self.at] {
            self.at += 1;
            self.history.truncate(self.at);
            self.history.push(self.now.clone());
        }
    }

    pub fn can_undo(&self) -> bool {
        self.at > 0
    }

    fn can_redo(&self) -> bool {
        self.at + 1 < self.history.len()
    }

    pub fn undo(&mut self) {
        self.finish();
        self.at = self.at.saturating_sub(1);
        self.now = self.history[self.at].clone();
        self.grip = None;
        self.after_undo();
    }

    fn redo(&mut self) {
        self.finish();
        self.at = (self.at + 1).min(self.history.len() - 1);
        self.now = self.history[self.at].clone();
        self.grip = None;
        self.after_undo();
    }

    fn turn(&mut self) {
        let height = self.whole().height();
        let crop = self.now.crop;
        self.finish();
        self.now.turns = (self.now.turns + 1) % 4;
        self.now.crop = Rect::from_min_max(
            pos2(height - crop.bottom(), crop.left()),
            pos2(height - crop.top(), crop.right()),
        );
        self.now.shape = self.now.shape.map(Vec2::yx);
        self.grip = None;
        self.commit();
    }

    /// Takes the largest frame of this shape, as close to the last one as it can be.
    fn set_shape(&mut self, shape: Option<Vec2>) {
        self.now.shape = shape;
        if let Some(shape) = shape {
            let whole = self.whole();
            let size = shape * (whole.size() / shape).min_elem();
            let size = size.round().max(Vec2::splat(1.0));
            let corner = self.now.crop.center() - size / 2.0;
            let corner = corner.clamp(whole.min, whole.max - size).round();
            self.now.crop = Rect::from_min_size(corner, size);
        }
        self.commit();
    }

    /// Whether there is work that would be lost.
    fn changed(&self) -> bool {
        self.now != self.history[0] && self.differs()
    }

    /// Whether the photo looks different from the file.
    fn differs(&self) -> bool {
        self.now.turns != 0 || self.now.crop != self.whole() || !self.now.marks.is_empty()
    }
}

/// The frame after dragging `grip` by `by`. A grip of (-1, 0) is the left side, (1, 1) the lower
/// right corner, and (0, 0) all of it.
pub fn drag(
    crop: Rect,
    grip: Vec2,
    by: Vec2,
    shape: Option<Vec2>,
    whole: Rect,
    least: f32,
) -> Rect {
    if grip == Vec2::ZERO {
        let corner = (crop.min + by).clamp(whole.min, whole.max - crop.size());
        return Rect::from_min_size(corner.round(), crop.size());
    }
    let least = least.min(whole.size().min_elem()).max(1.0);
    let Some(shape) = shape else {
        // The new start and end of one side. A frame that is already smaller than `least` may stay.
        let side = |grip: f32, from: f32, to: f32, by: f32, end: f32| {
            if grip < 0.0 {
                ((from + by).clamp(0.0, (to - least).max(from)), to)
            } else if grip > 0.0 {
                (from, (to + by).clamp((from + least).min(to), end))
            } else {
                (from, to)
            }
        };
        let (left, right) = side(grip.x, crop.left(), crop.right(), by.x, whole.right());
        let (top, bottom) = side(grip.y, crop.top(), crop.bottom(), by.y, whole.bottom());
        return Rect::from_min_max(pos2(left, top).round(), pos2(right, bottom).round());
    };
    // The opposite side or corner stays. Pulling one side grows the other two evenly.
    let stays = crop.center() - grip * crop.size() / 2.0;
    let room = |grip: f32, at: f32, end: f32| {
        if grip < 0.0 {
            at
        } else if grip > 0.0 {
            end - at
        } else {
            2.0 * at.min(end - at)
        }
    };
    let most = vec2(
        room(grip.x, stays.x, whole.right()),
        room(grip.y, stays.y, whole.bottom()),
    );
    let wanted = (crop.size() + by * grip) / shape;
    let wanted = match (grip.x != 0.0, grip.y != 0.0) {
        (true, true) => wanted.max_elem(),
        (true, false) => wanted.x,
        _ => wanted.y,
    };
    let times = wanted
        .max(least / shape.min_elem())
        .min((most / shape).min_elem());
    let size = (shape * times).round().max(Vec2::splat(1.0));
    let corner = (stays + grip * size / 2.0 - size / 2.0).round();
    Rect::from_min_size(corner.clamp(whole.min, whole.max - size), size)
}

/// Which side or corner of the frame a point is at, or (0, 0) inside it.
pub fn grip_at(at: Pos2, frame: Rect, reach: f32) -> Vec2 {
    let side = |at: f32, from: f32, to: f32| {
        if at < from + reach {
            -1.0
        } else if at > to - reach {
            1.0
        } else {
            0.0
        }
    };
    vec2(
        side(at.x, frame.left(), frame.right()),
        side(at.y, frame.top(), frame.bottom()),
    )
}

pub fn cursor(grip: Vec2) -> CursorIcon {
    match (grip.x as i8, grip.y as i8) {
        (0, 0) => CursorIcon::Move,
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (x, y) if x == y => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

/// The handles are only there while they work.
fn paint_frame(ui: &Ui, picture: Rect, frame: Rect, handles: bool, thirds: bool) {
    let painter = ui.painter();
    for part in [
        picture.with_max_y(frame.top()),
        picture.with_min_y(frame.bottom()),
        Rect::from_x_y_ranges(picture.left()..=frame.left(), frame.y_range()),
        Rect::from_x_y_ranges(frame.right()..=picture.right(), frame.y_range()),
    ] {
        if part.is_positive() {
            painter.rect_filled(part, 0.0, Color32::from_black_alpha(160));
        }
    }
    if thirds {
        let line = Stroke::new(1.0, Color32::from_white_alpha(90));
        for part in [1.0 / 3.0, 2.0 / 3.0] {
            painter.vline(frame.left() + frame.width() * part, frame.y_range(), line);
            painter.hline(frame.x_range(), frame.top() + frame.height() * part, line);
        }
    }
    // The dark lines keep the frame visible on a white photo.
    let dark = Color32::from_black_alpha(160);
    let thin = |rect: Rect, color| {
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, color), StrokeKind::Outside);
    };
    thin(frame.expand(1.0), dark);
    thin(frame, look::TEXT);
    if !handles {
        return;
    }
    let length = S16.min(frame.size().min_elem() / 2.0);
    for (corner, inward) in [
        (frame.left_top(), vec2(1.0, 1.0)),
        (frame.right_top(), vec2(-1.0, 1.0)),
        (frame.left_bottom(), vec2(1.0, -1.0)),
        (frame.right_bottom(), vec2(-1.0, -1.0)),
    ] {
        let outside = corner - inward * 3.0;
        for end in [
            corner + vec2(inward.x * length, 0.0),
            corner + vec2(0.0, inward.y * length),
        ] {
            let mark = Rect::from_two_pos(outside, end);
            painter.rect_filled(mark.expand(1.0), 0.0, dark);
            painter.rect_filled(mark, 0.0, look::TEXT);
        }
    }
}

fn shapes(photo: Vec2) -> [(&'static str, Option<Vec2>); 7] {
    [
        ("Free", None),
        ("Original", Some(photo)),
        ("Square", Some(vec2(1.0, 1.0))),
        ("4:3", Some(vec2(4.0, 3.0))),
        ("3:4", Some(vec2(3.0, 4.0))),
        ("16:9", Some(vec2(16.0, 9.0))),
        ("9:16", Some(vec2(9.0, 16.0))),
    ]
}

/// The part that stays free of the bars and the edges, so every handle can be reached.
pub fn stage(window: Rect) -> Rect {
    let bar = S16 + 2.0 * CONTROL + S4 + 2.0 * S8;
    Rect::from_min_max(
        window.min + vec2(S24, CONTROL + S16),
        window.max - vec2(S24, bar + S16),
    )
}

impl Eyesight {
    /// Whether the file on screen is a photo, and not a video or a GIF.
    pub fn can_edit(&self, playing: Option<&State>) -> bool {
        let still = playing.is_some_and(|state| state.still && state.size.is_some());
        matches!(self.shown, Shown::Photo(_)) || still
    }

    pub fn start_editing(&mut self, playing: Option<&State>) {
        // While the next file loads, the picture on screen is not the one that would be edited.
        if self.loading.is_some()
            || self.panel.is_some()
            || matches!(self.shown, Shown::Start | Shown::Broken)
        {
            return;
        }
        let Some(path) = self.current.clone() else {
            return;
        };
        if !self.can_edit(playing) {
            self.notify("Only photos can be edited");
        } else if let Shown::Photo(photo) = &self.shown {
            if photo::moves(&path) {
                // Saving would keep the first picture and lose the rest.
                self.notify("Animated pictures can't be edited");
            } else {
                self.editing = Some(Editing::new(photo.size, self.view.turns, None));
                self.view.show_whole();
            }
        } else if let Some(player) = &self.player {
            let number = self.number;
            let name = format!("eyesight-{}-{number}.png", std::process::id());
            let stand_in = std::env::temp_dir().join(name);
            let post = self.post.clone();
            player.save_picture(stand_in.clone(), move |wide, turns| {
                let photo = save::complete(&stand_in, &path, wide, turns)
                    .and_then(|()| photo::decode(&stand_in))
                    .ok();
                post.send(Mail::StandIn(number, photo, stand_in));
            });
        }
    }

    /// mpv wrote down the pixels of a photo that only it can read.
    pub fn edit_stand_in(
        &mut self,
        ctx: &Context,
        number: u64,
        photo: Option<photo::Decoded>,
        path: PathBuf,
    ) {
        let free = self.editing.is_none() && self.panel.is_none() && self.loading.is_none();
        match photo {
            Some(photo) if free && number == self.number => {
                let turns = self.view.turns;
                self.editing = Some(Editing::new(photo.size(), turns, Some(path)));
                self.show(Shown::Photo(photo.upload(ctx)));
                self.view.turns = turns;
            }
            photo => {
                let _ = std::fs::remove_file(path);
                if photo.is_none() {
                    self.notify("Eyesight can't edit this photo");
                }
            }
        }
    }

    /// Asks first when there are edits that would be lost.
    pub fn leave_or_ask(&mut self, ctx: &Context, leave: Leave) {
        match &mut self.editing {
            Some(editing) if editing.saving => editing.then = Some(leave),
            Some(editing) if editing.changed() => {
                self.panel = Some(Panel::Ask(Question::Leave(leave)));
            }
            _ => self.leave(ctx, leave),
        }
    }

    pub fn leave(&mut self, ctx: &Context, leave: Leave) {
        let editing = self.editing.take();
        match leave {
            Leave::Open(path) => self.visit(ctx, path),
            Leave::Close => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Leave::Stop => {
                let Some(editing) = editing else { return };
                self.view.turns = editing.history[0].turns;
                self.view.show_whole();
                // Back from the stand-in to the real file.
                if editing.stand_in.is_some()
                    && let Some(path) = self.current.clone()
                {
                    self.open(ctx, path);
                }
            }
        }
    }

    /// Keeps the window open while closing it would lose something.
    pub fn check_close(&mut self, ctx: &Context) {
        if self.closing || !ctx.input(|input| input.viewport().close_requested()) {
            return;
        }
        let edited = self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.saving || editing.changed());
        if edited {
            self.leave_or_ask(ctx, Leave::Close);
        } else if !self.warn_sending() {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        // The question has to be seen.
        if ctx.input(|input| input.viewport().minimized == Some(true)) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
    }

    pub fn save_edits(&mut self, overwrite: bool, then: Option<Leave>) {
        let (Some(editing), Some(original)) = (&mut self.editing, self.current.clone()) else {
            return;
        };
        editing.finish();
        if let Some(ctx) = self.post.ctx.get() {
            editing.update_looks(ctx);
        }
        if editing.saving || !editing.differs() {
            return;
        }
        editing.saving = true;
        editing.then = then;
        editing.grip = None;
        let job = Job {
            original,
            stand_in: editing.stand_in.clone(),
            turns: editing.now.turns,
            crop: editing.now.crop,
            size: editing.whole().size(),
            overwrite,
            marks: editing.stamped(),
        };
        self.post.work(move || Some(Mail::Edited(save::save(&job))));
    }

    pub fn edited(&mut self, ctx: &Context, saved: Result<PathBuf, String>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        editing.saving = false;
        let then = editing.then.take();
        let path = match saved {
            Ok(path) => path,
            Err(error) => return self.notify(format!("Not saved: {error}")),
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.notify(format!("Saved {name}"));
        match then {
            Some(leave @ (Leave::Open(_) | Leave::Close)) => self.leave(ctx, leave),
            _ => {
                self.editing = None;
                self.post.list(&path);
                self.open(ctx, path);
            }
        }
    }

    /// Shows the photo turned the way the edits have it.
    fn follow_edits(&mut self) {
        if let Some(editing) = &self.editing
            && self.view.turns != editing.now.turns
        {
            self.view.turns = editing.now.turns;
            self.view.show_whole();
        }
    }

    pub fn edit_keys(&mut self, ctx: &Context, whole: f32) {
        let popup = egui::Popup::is_any_open(ctx);
        // Then the arrows belong to the control that Tab went to.
        let focused = ctx.memory(|memory| memory.focused().is_some());
        let full = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        for event in ctx.input(|input| input.events.clone()) {
            let Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            // One of the keys before may have opened a question.
            let asking = self.panel.is_some();
            let Some(editing) = self
                .editing
                .as_mut()
                .filter(|editing| !editing.saving && !asking)
            else {
                break;
            };
            if editing.marking.is_typing() && !(modifiers.command && key == Key::S) {
                // It is for the text. Escape takes the keyboard away from it, which ends the typing.
                continue;
            }
            if modifiers.command {
                match key {
                    Key::Z if modifiers.shift => editing.redo(),
                    Key::Z => editing.undo(),
                    Key::Y => editing.redo(),
                    Key::S if !repeat => self.save_edits(false, None),
                    Key::O if !repeat => self.pick(),
                    _ => {}
                }
                continue;
            }
            let way = match key {
                Key::ArrowLeft => vec2(-1.0, 0.0),
                Key::ArrowRight => vec2(1.0, 0.0),
                Key::ArrowUp => vec2(0.0, -1.0),
                Key::ArrowDown => vec2(0.0, 1.0),
                _ => Vec2::ZERO,
            };
            match key {
                _ if way != Vec2::ZERO => {
                    let by = way * (editing.whole().size().max_elem() / 100.0).round().max(1.0);
                    if !focused && !editing.nudge(by) && editing.marking.tool == Tool::Crop {
                        // Moves the frame, or with Shift its right or lower side.
                        let grip = if modifiers.shift {
                            way.abs()
                        } else {
                            Vec2::ZERO
                        };
                        let photo = editing.whole();
                        let Edits { crop, shape, .. } = editing.now;
                        editing.now.crop = drag(crop, grip, by, shape, photo, 1.0);
                        editing.commit();
                    }
                }
                Key::Plus | Key::Equals => {
                    let zoom = self.view.zoom(whole) * 1.25;
                    self.view.zoom_to(zoom, Vec2::ZERO, whole);
                }
                Key::Minus => {
                    let zoom = self.view.zoom(whole) / 1.25;
                    self.view.zoom_to(zoom, Vec2::ZERO, whole);
                }
                _ if repeat => {}
                Key::Delete | Key::Backspace => {
                    editing.delete_chosen();
                }
                Key::C => editing.use_tool(Tool::Crop),
                Key::B => editing.use_tool(Tool::Blur),
                Key::P => editing.use_tool(Tool::Pen),
                Key::T => editing.use_tool(Tool::Text),
                Key::Num0 => self.view.show_whole(),
                Key::Num1 => self.view.zoom_to(1.0, Vec2::ZERO, whole),
                Key::R => editing.turn(),
                Key::F => ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full)),
                Key::E => self.leave_or_ask(ctx, Leave::Stop),
                Key::Escape if !focused && !popup && editing.marking.chosen.is_some() => {
                    editing.marking.chosen = None;
                }
                Key::Escape if !focused && !popup => self.leave_or_ask(ctx, Leave::Stop),
                _ => {}
            }
        }
        self.follow_edits();
    }

    /// The frame around what stays of the photo.
    pub fn crop_frame(&mut self, ui: &Ui, whole: f32) {
        let ctx = ui.ctx();
        let points = ctx.pixels_per_point();
        let scale = self.view.zoom(whole) / points;
        let middle = self.stage(ctx).center() + self.view.offset / points;
        let blocked = self.panel.is_some();
        let Some(editing) = &mut self.editing else {
            return;
        };
        let photo = editing.whole();
        let to_screen = |rect: Rect| {
            let place = |point: Pos2| middle + (point - photo.center()) * scale;
            Rect::from_min_max(place(rect.min), place(rect.max))
        };
        let cropping = editing.marking.tool == Tool::Crop;
        if cropping && !blocked && !editing.saving {
            let frame = to_screen(editing.now.crop);
            let response = ui.interact(
                frame.expand(REACH),
                Id::unique("crop"),
                // Leaves out the keyboard, which moves the frame with the arrow keys.
                Sense::DRAG,
            );
            let at = ui.input(|input| input.pointer.press_origin().or(input.pointer.hover_pos()));
            let grip = match editing.grip {
                Some((grip, _)) => Some(grip),
                None => at.map(|at| grip_at(at, frame, REACH)),
            };
            // A frame around the whole photo can't be moved, so that drags the photo.
            if grip == Some(Vec2::ZERO) && editing.now.crop == photo {
                self.view.offset += response.drag_delta() * points;
            } else if let Some(grip) = grip {
                let response = response.clone().on_hover_and_drag_cursor(cursor(grip));
                if response.drag_started_by(egui::PointerButton::Primary) {
                    editing.grip = Some((grip, editing.now.crop));
                }
            }
            if let Some((grip, before)) = editing.grip {
                if response.dragged() {
                    // Nothing for a moment when the pointer leaves the window.
                    if let Some(by) = response.total_drag_delta() {
                        let shape = editing.now.shape;
                        editing.now.crop =
                            drag(before, grip, by / scale, shape, photo, LEAST / scale);
                    }
                } else {
                    editing.grip = None;
                    editing.commit();
                }
            }
        }
        let frame = to_screen(editing.now.crop);
        // A frame around everything says nothing while another tool is in use.
        if cropping || editing.now.crop != photo {
            paint_frame(
                ui,
                to_screen(photo),
                frame,
                cropping,
                editing.grip.is_some(),
            );
        }
    }

    pub fn edit_bar(&mut self, ctx: &Context, room: Rect) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let saving = editing.saving;
        let differs = editing.differs();
        let overwrite = differs
            && editing.stand_in.is_none()
            && self.current.as_deref().is_some_and(save::can_overwrite);
        let roomy = room.width() >= ROOMY;
        let (mut save_copy, mut ask_overwrite, mut cancel) = (false, false, false);
        egui::Area::new(Id::unique("edit bar"))
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(room.center().x, room.bottom() - S16))
            .show(ctx, |ui| {
                look::surface(look::BAR_CORNER, Margin::same(8)).show(ui, |ui| {
                    if saving {
                        ui.add_sized(vec2(96.0, CONTROL), egui::Label::new("Saving…"));
                        return;
                    }
                    ui.horizontal(|ui| match editing.marking.tool {
                        Tool::Crop => crop_options(ui, editing, roomy),
                        _ => editing.mark_options(ui, roomy),
                    });
                    ui.horizontal(|ui| {
                        edit_buttons(ui, editing, roomy);
                        ui.add_space(S12 - S4);
                        if roomy {
                            cancel = look::other_button(ui, "Cancel", true);
                            save_copy = look::main_button(ui, "Save a copy", differs);
                        } else {
                            ui.add_enabled_ui(differs, |ui| {
                                save_copy =
                                    look::icon_button(ui, icon::SAVE, "Save a copy", "Ctrl+S");
                            });
                        }
                        look::more_button(ui, |ui| {
                            ui.add_enabled_ui(overwrite, |ui| {
                                ask_overwrite = look::item(ui, "Overwrite the original…", "");
                            });
                            if !roomy {
                                ui.add_enabled_ui(editing.can_redo(), |ui| {
                                    if look::item(ui, "Redo", "Ctrl+Y") {
                                        editing.redo();
                                    }
                                });
                                cancel = look::item(ui, "Cancel", "Esc");
                            }
                        });
                    });
                });
            });
        if save_copy {
            self.save_edits(false, None);
        } else if ask_overwrite {
            self.panel = Some(Panel::Ask(Question::Overwrite));
        } else if cancel {
            self.leave_or_ask(ctx, Leave::Stop);
        }
        self.follow_edits();
    }
}

fn edit_buttons(ui: &mut Ui, editing: &mut Editing, roomy: bool) {
    ui.add_enabled_ui(editing.can_undo(), |ui| {
        if look::icon_button(ui, icon::UNDO, "Undo", "Ctrl+Z") {
            editing.undo();
        }
    });
    if roomy {
        ui.add_enabled_ui(editing.can_redo(), |ui| {
            if look::icon_button(ui, icon::REDO, "Redo", "Ctrl+Y") {
                editing.redo();
            }
        });
    }
    ui.add_space(S12 - S4);
    for (tool, icon, label, keys) in Tool::ALL {
        if look::switch_button(ui, icon, label, keys, editing.marking.tool == tool) {
            editing.use_tool(tool);
        }
    }
}

fn crop_options(ui: &mut Ui, editing: &mut Editing, roomy: bool) {
    let photo = editing.whole().size();
    let shapes = shapes(photo);
    let chosen = shapes
        .iter()
        .find(|(_, shape)| *shape == editing.now.shape)
        .map_or("Free", |(name, _)| name);
    look::menu_button(ui, chosen, "Shape", "", |ui| {
        for (name, shape) in shapes {
            if look::choice(ui, name == chosen, name) {
                editing.set_shape(shape);
            }
        }
    });
    if look::icon_button(ui, icon::TURN, "Turn", "R") {
        editing.turn();
    }
    if roomy {
        ui.add_space(S12 - S4);
        // As wide as the largest size, so the buttons stay where they are.
        let text = |size: Vec2| format!("{} × {}", size.x, size.y);
        let widest = ui
            .painter()
            .layout_no_wrap(text(photo), look::body(), look::QUIET);
        let size = RichText::new(text(editing.now.crop.size())).weak();
        let place = vec2(widest.size().x + S8, CONTROL);
        ui.add_sized(place, egui::Label::new(size));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(width, height))
    }

    #[test]
    fn a_free_frame_stays_in_the_photo() {
        let crop = rect(100.0, 100.0, 100.0, 100.0);
        let go = |grip, by| drag(crop, grip, by, None, WHOLE, 20.0);
        assert_eq!(
            go(vec2(1.0, 1.0), vec2(50.0, 10.0)),
            rect(100.0, 100.0, 150.0, 110.0)
        );
        assert_eq!(
            go(vec2(-1.0, 0.0), vec2(-500.0, 70.0)),
            rect(0.0, 100.0, 200.0, 100.0)
        );
        // It can't be pulled through its other side.
        assert_eq!(
            go(vec2(0.0, -1.0), vec2(0.0, 500.0)),
            rect(100.0, 180.0, 100.0, 20.0)
        );
        assert_eq!(
            go(Vec2::ZERO, vec2(900.0, -900.0)),
            rect(300.0, 0.0, 100.0, 100.0)
        );
    }

    #[test]
    fn a_frame_keeps_its_shape() {
        let crop = rect(100.0, 100.0, 160.0, 90.0);
        let shape = Some(vec2(16.0, 9.0));
        for x in [-1.0, 0.0, 1.0] {
            for y in [-1.0, 0.0, 1.0] {
                for by in [-900.0, -33.0, 7.0, 61.0, 900.0] {
                    let grip = vec2(x, y);
                    let new = drag(crop, grip, vec2(by, by), shape, WHOLE, 20.0);
                    assert!(WHOLE.contains_rect(new), "{grip:?} {by} {new:?}");
                    let off = new.width() - new.height() * 16.0 / 9.0;
                    assert!(off.abs() <= 1.5, "{grip:?} {by} {new:?}");
                }
            }
        }
        let new = drag(crop, vec2(1.0, 1.0), vec2(16.0, 0.0), shape, WHOLE, 20.0);
        assert_eq!(new, rect(100.0, 100.0, 176.0, 99.0));
    }

    #[test]
    fn turning_keeps_the_same_part() {
        let mut editing = Editing::new(vec2(400.0, 300.0), 0, None);
        editing.now.crop = rect(0.0, 0.0, 160.0, 90.0);
        editing.now.shape = Some(vec2(16.0, 9.0));
        editing.commit();
        let before = editing.now.clone();
        editing.turn();
        // The upper left corner is now the upper right one.
        assert_eq!(editing.now.crop, rect(210.0, 0.0, 90.0, 160.0));
        assert_eq!(editing.now.shape, Some(vec2(9.0, 16.0)));
        for _ in 0..3 {
            editing.turn();
        }
        assert_eq!(editing.now, before);
    }

    #[test]
    fn undo_and_redo() {
        let mut editing = Editing::new(vec2(400.0, 300.0), 0, None);
        editing.commit();
        assert!(!editing.can_undo() && !editing.changed());
        editing.turn();
        editing.set_shape(Some(vec2(1.0, 1.0)));
        assert_eq!(editing.now.crop.size(), vec2(300.0, 300.0));
        editing.undo();
        assert_eq!(editing.now.crop.size(), vec2(300.0, 400.0));
        editing.redo();
        editing.redo();
        assert_eq!(editing.now.crop.size(), vec2(300.0, 300.0));
        for _ in 0..3 {
            editing.undo();
        }
        assert!(!editing.changed() && !editing.differs());
        // Something new replaces what was undone.
        editing.turn();
        assert!(!editing.can_redo());
    }
}
