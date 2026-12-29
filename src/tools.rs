//! Blur, pen and text: putting them on the photo with the mouse, choosing them again, and their
//! part of the bar.

use std::{collections::HashMap, sync::Arc};

use eframe::{
    egui::{
        self, Color32, Context, CursorIcon, Event, FontId, Id, Mesh, Painter, PointerButton, Pos2,
        Rect, RichText, Sense, Shape, Stroke, TextBuffer, TextureHandle, TextureOptions, Ui, Vec2,
        epaint::{TextShape, Vertex},
        pos2, vec2,
    },
    epaint::text::LayoutJob,
};
use image::RgbaImage;

use crate::{
    Eyesight, Mail,
    edit::{self, Editing},
    look::{self, CONTROL, S4, S8, S12, icon},
    marks::{self, COLORS, Kind, Mark, Stamp, turn},
    photo::{self, Photo},
    turned,
};

/// How far beside something it can still be clicked.
const SLACK: f32 = S8;
/// A blur box that is smaller on screen was only a click.
const LEAST: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Crop,
    Blur,
    Pen,
    Text,
}

impl Tool {
    pub const ALL: [(Self, &'static str, &'static str, &'static str); 4] = [
        (Self::Crop, icon::CROP, "Crop", "C"),
        (Self::Blur, icon::BLUR, "Blur", "B"),
        (Self::Pen, icon::PEN, "Pen", "P"),
        (Self::Text, icon::TEXT, "Text", "T"),
    ];

    fn of(mark: &Mark) -> Self {
        match mark.kind {
            Kind::Blur { .. } => Self::Blur,
            Kind::Line(_) => Self::Pen,
            Kind::Text { .. } => Self::Text,
        }
    }
}

/// What the mouse button that is down does.
enum Action {
    /// Pulls a blur box open from here, in photo pixels.
    Box(Pos2),
    Line,
    /// The mark as it was before.
    Move(Mark),
    /// The side or corner, and the box before that as it is turned on screen.
    Resize(Vec2, Rect),
}

/// The pixels of a mark on the graphics card, and the mark they were made for.
struct Look {
    of: Mark,
    pixels: Pixels,
}

enum Pixels {
    Blur(TextureHandle),
    Text(Arc<Stamp>, Photo),
}

pub struct Marking {
    pub tool: Tool,
    pub chosen: Option<u64>,
    action: Option<Action>,
    /// The text with the cursor in it, and whether that is about to start.
    typing: Option<(u64, bool)>,
    /// For the next blur, line and text.
    amounts: [f32; 3],
    color: usize,
    pixelate: bool,
    last: u64,
    looks: HashMap<u64, Look>,
    /// The photo that blur is made from, and whether it is on its way.
    photo: Option<RgbaImage>,
    asked: bool,
}

impl Default for Marking {
    fn default() -> Self {
        Self {
            tool: Tool::Crop,
            chosen: None,
            action: None,
            typing: None,
            amounts: [50.0, 40.0, 50.0],
            color: 0,
            pixelate: false,
            last: 0,
            looks: HashMap::new(),
            photo: None,
            asked: false,
        }
    }
}

impl Marking {
    pub fn is_typing(&self) -> bool {
        self.typing.is_some()
    }

    fn stamp(&self, id: u64) -> Option<&Arc<Stamp>> {
        match &self.looks.get(&id)?.pixels {
            Pixels::Text(stamp, _) => Some(stamp),
            Pixels::Blur(_) => None,
        }
    }
}

/// Where the photo is on the screen.
#[derive(Clone, Copy)]
struct Place {
    middle: Pos2,
    /// In points per photo pixel.
    scale: f32,
    photo: Vec2,
    turns: u8,
}

impl Place {
    fn to_screen(self, point: Pos2) -> Pos2 {
        self.middle + turn(point - self.photo.to_pos2() / 2.0, self.turns) * self.scale
    }

    fn to_photo(self, point: Pos2) -> Pos2 {
        self.photo.to_pos2() / 2.0 + self.by_to_photo(point - self.middle)
    }

    fn by_to_photo(self, by: Vec2) -> Vec2 {
        turn(by, 4 - self.turns) / self.scale
    }

    fn rect(self, rect: Rect) -> Rect {
        Rect::from_two_pos(self.to_screen(rect.min), self.to_screen(rect.max))
    }
}

/// The same part of a photo of this size after turning it.
fn turn_rect(rect: Rect, photo: Vec2, turns: u8) -> Rect {
    let after = turned(photo, turns).to_pos2() / 2.0;
    let place = |point: Pos2| after + turn(point - photo.to_pos2() / 2.0, turns);
    Rect::from_two_pos(place(rect.min), place(rect.max))
}

impl Editing {
    fn mark(&self, id: u64) -> Option<&Mark> {
        self.now.marks.iter().find(|mark| mark.id == id)
    }

    fn chosen(&self) -> Option<&Mark> {
        self.mark(self.marking.chosen?)
    }

    fn chosen_mut(&mut self) -> Option<&mut Mark> {
        let id = self.marking.chosen?;
        self.now.marks.iter_mut().find(|mark| mark.id == id)
    }

    fn bounds(&self, mark: &Mark) -> Rect {
        let stamp = self.marking.stamp(mark.id);
        mark.bounds(self.size, stamp.map(Arc::as_ref))
    }

    /// What is on top at this point. Blur is always below the rest.
    fn mark_at(&self, point: Pos2, slack: f32) -> Option<&Mark> {
        let hit = |mark: &&Mark| {
            let stamp = self.marking.stamp(mark.id);
            mark.is_at(point, slack, self.size, stamp.map(Arc::as_ref))
        };
        let marks = || self.now.marks.iter().rev();
        let blur = |mark: &&Mark| Tool::of(mark) == Tool::Blur;
        let over = marks().filter(|mark| !blur(mark)).find(hit);
        over.or_else(|| marks().filter(blur).find(hit))
    }

    fn choose(&mut self, id: u64) {
        self.marking.chosen = Some(id);
        if let Some(mark) = self.mark(id) {
            self.marking.tool = Tool::of(mark);
        }
    }

    pub fn use_tool(&mut self, tool: Tool) {
        self.finish_typing();
        self.marking.tool = tool;
        self.marking.chosen = None;
    }

    fn add(&mut self, kind: Kind) -> u64 {
        self.marking.last += 1;
        let slot = match kind {
            Kind::Blur { .. } => 0,
            Kind::Line(_) => 1,
            Kind::Text { .. } => 2,
        };
        self.now.marks.push(Mark {
            id: self.marking.last,
            amount: self.marking.amounts[slot],
            color: self.marking.color,
            kind,
        });
        self.marking.last
    }

    /// Whether there was anything to delete.
    pub fn delete_chosen(&mut self) -> bool {
        let Some(id) = self.marking.chosen.take() else {
            return false;
        };
        self.marking.typing = None;
        self.now.marks.retain(|mark| mark.id != id);
        self.commit();
        true
    }

    pub fn nudge(&mut self, by: Vec2) -> bool {
        let (photo, by) = (self.size, turn(by, 4 - self.now.turns));
        let Some(mark) = self.chosen_mut() else {
            return false;
        };
        *mark = mark.moved(by, photo);
        self.commit();
        true
    }

    pub fn finish_typing(&mut self) {
        let Some((id, _)) = self.marking.typing.take() else {
            return;
        };
        self.now.marks.retain(|mark| match &mark.kind {
            Kind::Text { text, .. } => mark.id != id || !text.trim().is_empty(),
            _ => true,
        });
        self.after_undo();
        self.commit();
    }

    /// What was chosen may be gone now.
    pub fn after_undo(&mut self) {
        self.marking.action = None;
        if self.chosen().is_none() {
            self.marking.chosen = None;
        }
    }

    /// Ends whatever the mouse or the keyboard is in the middle of.
    pub fn finish(&mut self) {
        self.finish_typing();
        if self.marking.action.take().is_some() {
            self.commit();
        }
    }

    /// Makes the pixels of what is new or changed.
    pub fn update_looks(&mut self, ctx: &Context) {
        let size = self.size;
        let marking = &mut self.marking;
        let marks = &self.now.marks;
        marking
            .looks
            .retain(|id, _| marks.iter().any(|mark| mark.id == *id));
        for mark in marks {
            let last = marking.looks.get(&mark.id);
            let pixels = match &mark.kind {
                Kind::Line(_) => continue,
                Kind::Blur { area, pixelate } => {
                    let Some(photo) = marking.photo.as_ref().filter(|_| area.is_positive()) else {
                        continue;
                    };
                    if last.is_some_and(|last| last.of == *mark) {
                        continue;
                    }
                    let small = marks::hide(photo, *area, *pixelate, mark.amount);
                    let options = if *pixelate {
                        TextureOptions::NEAREST
                    } else {
                        TextureOptions::LINEAR
                    };
                    let side = [small.width() as usize, small.height() as usize];
                    let image = egui::ColorImage::from_rgba_unmultiplied(side, &small);
                    Pixels::Blur(ctx.load_texture("blur", image, options))
                }
                Kind::Text { text, turns, .. } => {
                    let same = |last: &Look| {
                        let was = &last.of;
                        (was.amount, was.color) == (mark.amount, mark.color)
                            && matches!(&was.kind, Kind::Text { text: was, .. } if was == text)
                    };
                    if last.is_some_and(same) {
                        continue;
                    }
                    let fonts = ctx.fonts(|fonts| fonts.definitions().clone());
                    let height = marks::text_size(size, mark.amount);
                    let stamp = Stamp::new(fonts, text, height, turned(size, *turns).x);
                    let picture = photo::overlay(stamp.picture(mark.color)).upload(ctx);
                    Pixels::Text(Arc::new(stamp), picture)
                }
            };
            let of = mark.clone();
            marking.looks.insert(mark.id, Look { of, pixels });
        }
    }

    /// For the saved file.
    pub fn stamped(&self) -> Vec<(Mark, Option<Arc<Stamp>>)> {
        let marks = self.now.marks.iter();
        marks
            .map(|mark| (mark.clone(), self.marking.stamp(mark.id).cloned()))
            .collect()
    }

    fn paint_marks(&self, painter: &Painter, place: Place) {
        let typing = self.marking.typing.map(|(id, _)| id);
        let is_blur = |mark: &&Mark| Tool::of(mark) == Tool::Blur;
        let marks = || self.now.marks.iter();
        for mark in marks()
            .filter(is_blur)
            .chain(marks().filter(|mark| !is_blur(mark)))
        {
            let look = self.marking.looks.get(&mark.id).map(|look| &look.pixels);
            match (&mark.kind, look) {
                (Kind::Blur { area, .. }, Some(Pixels::Blur(texture))) => {
                    paint_blur(painter, texture, *area, place);
                }
                // Until the photo is here, nothing of it shows.
                (Kind::Blur { area, .. }, _) => {
                    painter.rect_filled(place.rect(*area), 0.0, Color32::from_gray(60));
                }
                (Kind::Line(points), _) => {
                    let width = marks::line_width(self.size, mark.amount) * place.scale;
                    let color = COLORS[mark.color].1;
                    let points: Vec<_> =
                        points.iter().map(|point| place.to_screen(*point)).collect();
                    // Round ends and corners, like in the file.
                    for point in &points {
                        painter.circle_filled(*point, width / 2.0, color);
                    }
                    painter.add(Shape::line(points, Stroke::new(width, color)));
                }
                (Kind::Text { at, turns, .. }, Some(Pixels::Text(stamp, picture)))
                    if typing != Some(mark.id) =>
                {
                    let middle = place.to_screen(*at + turn(stamp.middle(), *turns));
                    picture.paint(painter, middle, place.scale, (turns + place.turns) % 4);
                }
                (Kind::Text { .. }, _) => {}
            }
        }
    }

    fn start(&mut self, from: Pos2, place: Place) -> Option<Action> {
        let point = place.to_photo(from);
        let slack = SLACK / place.scale;
        if let Some(mark) = self.chosen()
            && let Kind::Blur { area, .. } = mark.kind
        {
            let shown = place.rect(area);
            // A third of a small box is left to move it by.
            let reach = S12.min(shown.size().min_elem() / 3.0);
            let grip = edit::grip_at(from, shown, reach);
            if grip != Vec2::ZERO && shown.expand(SLACK).contains(from) {
                let area = turn_rect(area, self.size, place.turns);
                return Some(Action::Resize(grip, area));
            }
        }
        let tool = self.marking.tool;
        let can_move = |mark: &&Mark| {
            // Drawing over an older line is more likely than moving it.
            self.marking.chosen == Some(mark.id) || (tool != Tool::Pen && Tool::of(mark) == tool)
        };
        if let Some(mark) = self.mark_at(point, slack).filter(can_move).cloned() {
            self.choose(mark.id);
            return Some(Action::Move(mark));
        }
        let whole = Rect::from_min_size(Pos2::ZERO, self.size);
        match tool {
            Tool::Blur => {
                let from = whole.clamp(point).round();
                let area = Rect::from_min_max(from, from);
                let pixelate = self.marking.pixelate;
                let id = self.add(Kind::Blur { area, pixelate });
                self.choose(id);
                Some(Action::Box(from))
            }
            Tool::Pen => {
                self.marking.chosen = None;
                self.add(Kind::Line(Arc::new(vec![point])));
                Some(Action::Line)
            }
            _ => None,
        }
    }

    /// `moves` is everywhere the pointer was since the last frame, `by` how far it is from the start.
    fn go_on(&mut self, moves: &[Pos2], by: Vec2, place: Place) {
        let photo = self.size;
        let whole = Rect::from_min_size(Pos2::ZERO, photo);
        let action = self.marking.action.take();
        let to = moves.last().map(|to| whole.clamp(place.to_photo(*to)));
        match &action {
            Some(Action::Box(from)) => {
                if let (Some(to), Some(mark)) = (to, self.chosen_mut())
                    && let Kind::Blur { area, .. } = &mut mark.kind
                {
                    *area = Rect::from_two_pos(*from, to.round());
                }
            }
            Some(Action::Line) => {
                if let Some(mark) = self.now.marks.last_mut()
                    && let Kind::Line(points) = &mut mark.kind
                {
                    let points = Arc::make_mut(points);
                    for to in moves.iter().map(|to| place.to_photo(*to)) {
                        let far = points
                            .last()
                            .is_none_or(|last| last.distance(to) * place.scale > 1.5);
                        if far {
                            points.push(to);
                        }
                    }
                }
            }
            Some(Action::Move(before)) => {
                let moved = before.moved(place.by_to_photo(by), photo);
                if let Some(mark) = self.chosen_mut() {
                    *mark = moved;
                }
            }
            Some(Action::Resize(grip, before)) => {
                let shown = turned(photo, place.turns);
                let whole = Rect::from_min_size(Pos2::ZERO, shown);
                let by = by / place.scale;
                let new = edit::drag(*before, *grip, by, None, whole, LEAST / place.scale);
                let new = turn_rect(new, shown, 4 - place.turns);
                if let Some(mark) = self.chosen_mut()
                    && let Kind::Blur { area, .. } = &mut mark.kind
                {
                    *area = new;
                }
            }
            None => {}
        }
        self.marking.action = action;
    }

    fn stop(&mut self, place: Place) {
        if let Some(Action::Box(_)) = self.marking.action.take()
            && let Some(mark) = self.chosen()
            && (self.bounds(mark).size() * place.scale).min_elem() < LEAST
        {
            let id = mark.id;
            self.now.marks.retain(|mark| mark.id != id);
            self.marking.chosen = None;
        }
        self.commit();
    }

    fn click(&mut self, at: Pos2, twice: bool, place: Place) {
        if self.is_typing() {
            return self.finish_typing();
        }
        let point = place.to_photo(at);
        let hit = self.mark_at(point, SLACK / place.scale);
        if let Some(mark) = hit {
            let (id, text) = (mark.id, Tool::of(mark) == Tool::Text);
            self.choose(id);
            if twice && text {
                self.marking.typing = Some((id, true));
            }
            return;
        }
        let had = self.marking.chosen.take().is_some();
        if !Rect::from_min_size(Pos2::ZERO, self.size).contains(point) {
            return;
        }
        match self.marking.tool {
            Tool::Pen if !had => {
                self.add(Kind::Line(Arc::new(vec![point])));
                self.commit();
            }
            Tool::Text => {
                let height = marks::text_size(self.size, self.marking.amounts[2]);
                let turns = (4 - place.turns) % 4;
                // The pointer is at the left of the line, in the middle of its height.
                let at = point + turn(vec2(0.0, -height * 0.65), turns);
                let text = String::new();
                let id = self.add(Kind::Text {
                    at: at.round(),
                    text,
                    turns,
                });
                self.choose(id);
                self.marking.typing = Some((id, true));
            }
            _ => {}
        }
    }

    /// The text field over the photo.
    fn type_text(&mut self, ui: &mut Ui, place: Place) {
        let Some((id, fresh)) = self.marking.typing else {
            return;
        };
        let photo = self.size;
        let Some(mark) = self.chosen_mut().filter(|mark| mark.id == id) else {
            self.marking.typing = None;
            return;
        };
        let (color, amount) = (mark.color, mark.amount);
        let Kind::Text { at, text, turns } = &mut mark.kind else {
            return;
        };
        let size = marks::text_size(photo, amount) * place.scale;
        let font = FontId::new(size, look::title().family);
        let wrap = turned(photo, *turns).x * place.scale;
        let mut layout = |ui: &Ui, text: &dyn TextBuffer, _: f32| {
            let text = text.as_str().to_owned();
            let job = LayoutJob::simple(text, font.clone(), COLORS[color].1, wrap);
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let room = layout(ui, text, 0.0).size() + vec2(size, 0.0);
        // A text that is on its side is typed upright, around the same middle.
        let corner = if (*turns + place.turns).is_multiple_of(4) {
            place.to_screen(*at)
        } else {
            let far = *at + turn((room - vec2(size, 0.0)) / place.scale, *turns);
            let middle = place.to_screen(*at + (far - *at) / 2.0);
            middle - (room - vec2(size, 0.0)) / 2.0
        };
        let field = Id::unique("text on the photo");
        let edge = ui.painter().add(Shape::Noop);
        let shown = ui
            .scope_builder(
                egui::UiBuilder::new().max_rect(Rect::from_min_size(corner, room)),
                |ui| {
                    ui.visuals_mut().text_cursor.stroke = Stroke::new(2.0, look::LIGHT_SUN);
                    egui::TextEdit::multiline(text)
                        .id(field)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .desired_width(room.x)
                        .desired_rows(1)
                        .layouter(&mut layout)
                        .show(ui)
                },
            )
            .inner;
        let by = marks::edge_width(size);
        let around = (0..16).map(|step| {
            let way = Vec2::angled(step as f32 * std::f32::consts::TAU / 16.0) * by;
            let color = marks::edge_color(color);
            TextShape::new(shown.galley_pos + way, shown.galley.clone(), color)
                .with_override_text_color(color)
                .into()
        });
        ui.painter().set(edge, Shape::Vec(around.collect()));
        if fresh {
            ui.memory_mut(|memory| memory.request_focus(field));
            self.marking.typing = Some((id, false));
        } else if !ui.memory(|memory| memory.has_focus(field)) {
            self.finish_typing();
        }
    }
}

fn paint_blur(painter: &Painter, texture: &TextureHandle, area: Rect, place: Place) {
    let mut mesh = Mesh::with_texture(texture.id());
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
        mesh.vertices.push(Vertex {
            pos: place.to_screen(area.min + area.size() * vec2(x, y)),
            uv: pos2(x, y),
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Around what is chosen. Dark on both sides, so it shows on any photo.
fn paint_chosen(painter: &Painter, rect: Rect) {
    let rect = rect.expand(S4);
    for (by, color) in [
        (1.0, Color32::from_black_alpha(160)),
        (-1.0, Color32::from_black_alpha(160)),
        (0.0, look::TEXT),
    ] {
        let line = Stroke::new(1.0, color);
        painter.rect_stroke(rect.expand(by), 0.0, line, egui::StrokeKind::Middle);
    }
}

impl Eyesight {
    pub fn edit_pixels(&mut self, number: u64, pixels: RgbaImage) {
        if number == self.number
            && let Some(editing) = &mut self.editing
            && vec2(pixels.width() as f32, pixels.height() as f32) == editing.size
        {
            editing.marking.photo = Some(pixels);
        }
    }

    /// Everything on the photo while it is being edited.
    pub fn edit_picture(&mut self, ui: &mut Ui, whole: f32) {
        let ctx = ui.ctx().clone();
        let points = ctx.pixels_per_point();
        let blocked = self.panel.is_some();
        let middle = self.stage(&ctx).center() + self.view.offset / points;
        let scale = self.view.zoom(whole) / points;
        let Some(editing) = &mut self.editing else {
            return;
        };
        let place = Place {
            middle,
            scale,
            photo: editing.size,
            turns: editing.now.turns,
        };
        if editing.marking.tool == Tool::Blur && !editing.marking.asked {
            editing.marking.asked = true;
            let number = self.number;
            let source = editing.stand_in.clone().or_else(|| self.current.clone());
            self.post.work(move || {
                let pixels = photo::pixels(&source?).ok()?;
                Some(Mail::Pixels(number, pixels.into_rgba8()))
            });
        }
        let photo = place.rect(Rect::from_min_size(Pos2::ZERO, editing.size));
        let painter = ui.painter_at(photo.intersect(ui.clip_rect()));

        if blocked || editing.saving {
            editing.finish();
        } else if editing.marking.tool != Tool::Crop {
            let response = ui.interact(
                ctx.content_rect(),
                Id::unique("marks"),
                Sense::CLICK | Sense::DRAG,
            );
            let (from, hover, moves) = ui.input(|input| {
                let moves = input.events.iter().filter_map(|event| match event {
                    Event::PointerMoved(to) => Some(*to),
                    _ => None,
                });
                (
                    input.pointer.press_origin(),
                    input.pointer.hover_pos(),
                    moves.collect::<Vec<_>>(),
                )
            });
            if response.dragged_by(PointerButton::Middle)
                || response.dragged_by(PointerButton::Secondary)
            {
                self.view.offset += response.drag_delta() * points;
            }
            if response.drag_started_by(PointerButton::Primary)
                && let Some(from) = from
            {
                editing.finish();
                editing.marking.action = editing.start(from, place);
            }
            if editing.marking.action.is_some() {
                let by = response.total_drag_delta();
                if let Some(by) = by.filter(|_| response.dragged()) {
                    editing.go_on(&moves, by, place);
                }
                if !response.dragged() {
                    // The last bit comes together with letting go.
                    if matches!(editing.marking.action, Some(Action::Line)) {
                        editing.go_on(&moves, Vec2::ZERO, place);
                    }
                    editing.stop(place);
                }
            } else if response.clicked()
                && let Some(at) = response.interact_pointer_pos()
            {
                editing.click(at, response.double_clicked(), place);
            }
            if let Some(at) = hover.filter(|_| response.hovered()) {
                ctx.set_cursor_icon(editing.cursor(at, place));
            }
        }
        editing.update_looks(&ctx);
        editing.paint_marks(&painter, place);
        self.crop_frame(ui, whole);

        let Some(editing) = &mut self.editing else {
            return;
        };
        // The crop frame only takes drags, so a click can choose something here too.
        let clicked = ctx.input(|input| input.pointer.primary_clicked());
        if let Some(at) = ctx.pointer_interact_pos()
            && clicked
            && !blocked
            && editing.marking.tool == Tool::Crop
            && ctx.layer_id_at(at) == Some(ui.layer_id())
            && let Some(mark) = editing.mark_at(place.to_photo(at), SLACK / place.scale)
        {
            let id = mark.id;
            editing.choose(id);
        }
        editing.type_text(ui, place);
        if let Some(mark) = editing.chosen() {
            let bounds = editing.bounds(mark);
            // While typing, the pixels are as old as the last frame.
            if !editing.is_typing() {
                paint_chosen(ui.painter(), place.rect(bounds));
            }
        }
        editing.update_looks(&ctx);
    }
}

impl Editing {
    fn is_typing(&self) -> bool {
        self.marking.is_typing()
    }

    fn cursor(&self, at: Pos2, place: Place) -> CursorIcon {
        match &self.marking.action {
            Some(Action::Resize(grip, _)) => return edit::cursor(*grip),
            Some(Action::Move(_)) => return CursorIcon::Move,
            Some(_) => return CursorIcon::Crosshair,
            None => {}
        }
        if let Some(mark) = self.chosen()
            && let Kind::Blur { area, .. } = mark.kind
        {
            let shown = place.rect(area);
            if shown.expand(SLACK).contains(at) {
                let reach = S12.min(shown.size().min_elem() / 3.0);
                return edit::cursor(edit::grip_at(at, shown, reach));
            }
        }
        let tool = self.marking.tool;
        let over = self.mark_at(place.to_photo(at), SLACK / place.scale);
        match over {
            Some(mark) if self.marking.chosen == Some(mark.id) => CursorIcon::Move,
            Some(mark) if tool != Tool::Pen && Tool::of(mark) == tool => CursorIcon::Move,
            _ if tool == Tool::Text => CursorIcon::Text,
            _ => CursorIcon::Crosshair,
        }
    }

    /// Changes what is chosen, and what comes next.
    fn set(&mut self, change: impl Fn(&mut Mark)) {
        if let Some(mark) = self.chosen_mut() {
            change(mark);
        }
    }

    /// The choices for the tool in use. Crop has its own.
    pub fn mark_options(&mut self, ui: &mut Ui, roomy: bool) {
        let slot = match self.marking.tool {
            Tool::Crop => return,
            Tool::Blur => 0,
            Tool::Pen => 1,
            Tool::Text => 2,
        };
        if slot == 0 {
            let now = match self.chosen().map(|mark| &mark.kind) {
                Some(Kind::Blur { pixelate, .. }) => *pixelate,
                _ => self.marking.pixelate,
            };
            for (label, wanted) in [("Blur", false), ("Pixelate", true)] {
                if look::option_button(ui, label, now == wanted) {
                    self.marking.pixelate = wanted;
                    self.set(|mark| {
                        if let Kind::Blur { pixelate, .. } = &mut mark.kind {
                            *pixelate = wanted;
                        }
                    });
                    self.commit();
                }
            }
        } else {
            let now = self.chosen().map_or(self.marking.color, |mark| mark.color);
            let mut wanted = None;
            if roomy {
                for (index, (name, color)) in COLORS.into_iter().enumerate() {
                    if look::color_button(ui, color, name, index == now) {
                        wanted = Some(index);
                    }
                }
            } else {
                look::menu_button(ui, COLORS[now].0, "Color", "", |ui| {
                    for (index, (name, _)) in COLORS.into_iter().enumerate() {
                        if look::choice(ui, index == now, name) {
                            wanted = Some(index);
                        }
                    }
                });
            }
            if let Some(wanted) = wanted {
                self.marking.color = wanted;
                self.set(|mark| mark.color = wanted);
                self.commit();
            }
        }
        ui.add_space(S12 - S4);
        let label = if slot == 0 { "Amount" } else { "Size" };
        if roomy {
            ui.label(RichText::new(label).weak());
            ui.add_space(S4);
        }
        let now = self
            .chosen()
            .map_or(self.marking.amounts[slot], |mark| mark.amount);
        let mut amount = f64::from(now);
        let response = look::slider(ui, &mut amount, 100.0, 120.0, label, false);
        look::tip(&response, &format!("{label} {amount:.0}%"), "");
        if response.changed() {
            self.marking.amounts[slot] = amount as f32;
            self.set(|mark| mark.amount = amount as f32);
        }
        // One step for undo, not one for every place the slider was.
        if response.drag_stopped() || (response.changed() && !response.dragged()) {
            self.commit();
        }
        ui.add_space(S12 - S4);
        let mut delete = false;
        ui.add_enabled_ui(self.marking.chosen.is_some(), |ui| {
            ui.set_min_height(CONTROL);
            delete = look::icon_button(ui, icon::DELETE, "Delete", "Del");
        });
        if delete {
            self.delete_chosen();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(turns: u8) -> Place {
        Place {
            middle: pos2(500.0, 400.0),
            scale: 0.5,
            photo: vec2(400.0, 300.0),
            turns,
        }
    }

    fn editing(tool: Tool, turns: u8) -> Editing {
        let mut editing = Editing::new(vec2(400.0, 300.0), turns, None);
        editing.use_tool(tool);
        editing
    }

    /// Drags from one place on screen to another.
    fn pull(editing: &mut Editing, from: Pos2, to: Pos2, place: Place) {
        editing.marking.action = editing.start(from, place);
        editing.go_on(&[to], to - from, place);
        editing.stop(place);
    }

    fn area(editing: &Editing) -> Rect {
        editing.bounds(&editing.now.marks[0])
    }

    #[test]
    fn places_go_both_ways() {
        for turns in 0..4 {
            let place = place(turns);
            let point = pos2(30.0, 70.0);
            assert_eq!(place.to_photo(place.to_screen(point)), point);
            let rect = Rect::from_min_max(point, pos2(90.0, 200.0));
            let there = turn_rect(rect, place.photo, turns);
            let back = turn_rect(there, turned(place.photo, turns), 4 - turns);
            assert_eq!(back, rect);
        }
    }

    #[test]
    fn a_blur_box_is_drawn_moved_resized_and_deleted() {
        for turns in 0..4 {
            let place = place(turns);
            let mut editing = editing(Tool::Blur, turns);
            let shown = Rect::from_min_max(pos2(480.0, 380.0), pos2(540.0, 420.0));
            pull(&mut editing, shown.min, shown.max, place);
            assert_eq!(place.rect(area(&editing)), shown);
            // Held in the middle, then by the lower right corner.
            pull(
                &mut editing,
                shown.center(),
                shown.center() + vec2(-10.0, 4.0),
                place,
            );
            let shown = shown.translate(vec2(-10.0, 4.0));
            assert_eq!(place.rect(area(&editing)), shown);
            pull(&mut editing, shown.max, shown.max + vec2(6.0, 8.0), place);
            assert_eq!(place.rect(area(&editing)).max, shown.max + vec2(6.0, 8.0));
            assert_eq!(place.rect(area(&editing)).min, shown.min);
            assert!(editing.delete_chosen() && editing.now.marks.is_empty());
            for _ in 0..4 {
                assert_eq!(
                    editing.now.marks.len(),
                    usize::from(editing.at != 4 && editing.at != 0)
                );
                editing.undo();
            }
            assert!(!editing.can_undo());
        }
    }

    #[test]
    fn clicks_choose_draw_and_type() {
        let place = place(0);
        let mut editing = editing(Tool::Blur, 0);
        // Too small to be meant.
        pull(&mut editing, pos2(500.0, 400.0), pos2(503.0, 402.0), place);
        assert!(editing.now.marks.is_empty() && !editing.can_undo());

        editing.use_tool(Tool::Pen);
        pull(&mut editing, pos2(450.0, 400.0), pos2(550.0, 400.0), place);
        assert_eq!(editing.marking.chosen, None);
        editing.use_tool(Tool::Text);
        editing.click(pos2(500.0, 402.0), false, place);
        assert_eq!(editing.marking.tool, Tool::Pen);
        assert!(editing.chosen().is_some());
        // The first click beside it only lets go.
        editing.click(pos2(500.0, 440.0), false, place);
        assert!(editing.chosen().is_none() && editing.now.marks.len() == 1);
        editing.click(pos2(500.0, 440.0), false, place);
        assert_eq!(editing.now.marks.len(), 2);

        editing.use_tool(Tool::Text);
        editing.click(pos2(450.0, 350.0), false, place);
        assert!(editing.is_typing() && editing.now.marks.len() == 3);
        // Nothing was typed, so nothing stays.
        editing.finish_typing();
        assert_eq!(editing.now.marks.len(), 2);
        assert_eq!(editing.at, 2);
    }
}
