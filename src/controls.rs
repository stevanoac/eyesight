//! The bar at the bottom, the notices and the start screen.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, Key, Margin, Rect, Shape, TextureHandle, Ui, Vec2,
    ViewportCommand, pos2, vec2,
};

use crate::{
    Eyesight, SPEEDS, Shown,
    look::{self, CONTROL, S4, S8, S12, S16, S24, S32, S48, icon},
    player::State,
};

const REST: f32 = 2.0;
const BAR: f32 = 880.0;
/// With less room than this, the bar would not fit.
const LEAST: f32 = 368.0;
/// Below this, a video has no room for the volume slider and the zoom.
const ROOMY: f32 = 540.0;
/// A photo has room for all of its buttons from here.
const PHOTO: f32 = 484.0;
const ZOOM: f32 = 56.0;
/// How much wider the space between groups is than the space between buttons.
const GROUP: f32 = S12 - S4;

#[derive(Default)]
pub struct Controls {
    logo: Option<TextureHandle>,
    /// Where the seek bar is being dragged to.
    seeking: Option<f64>,
    bar: Option<Rect>,
    last_tab: f64,
}

pub struct Notice {
    text: String,
    since: Instant,
    until: Instant,
}

fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl Eyesight {
    /// A message to read.
    pub fn notify(&mut self, text: impl Into<String>) {
        self.show_text(text.into(), Duration::from_secs(5));
    }

    /// Confirms something that just changed.
    pub fn confirm(&mut self, text: impl Into<String>) {
        self.show_text(text.into(), Duration::from_millis(1500));
    }

    fn show_text(&mut self, text: String, time: Duration) {
        let now = Instant::now();
        // One that replaces another doesn't fade in again.
        let last = self.notice.take().filter(|last| last.until > now);
        self.notice = Some(Notice {
            text,
            since: last.map_or(now, |last| last.since),
            until: now + time,
        });
    }

    /// `title_bar` says how far the title bar is in.
    pub fn show_controls(
        &mut self,
        ui: &mut Ui,
        playing: Option<&State>,
        whole: Option<f32>,
        title_bar: f32,
    ) {
        let ctx = ui.ctx().clone();
        if matches!(self.shown, Shown::Start) && self.loading.is_none() {
            self.start_screen(ui);
        }
        let room = self.room(&ctx);
        self.show_notice(&ctx, room.with_min_y(room.top() + title_bar * CONTROL));
        // Its buttons don't work while the panel has the keyboard and the mouse.
        let blocked = self.panel.is_some() && !self.is_sending();
        if self.current.is_none() || blocked || room.width() < LEAST {
            self.lift_subtitles(0.0);
            return;
        }
        if self.editing.is_some() {
            self.edit_bar(&ctx, room);
            return;
        }

        let window = ctx.content_rect();
        let (now, rested, tab, full, pointer) = ctx.input(|input| {
            (
                input.time,
                input.pointer.time_since_last_movement(),
                input.key_pressed(Key::Tab),
                input.viewport().fullscreen.unwrap_or(false),
                input.pointer.hover_pos(),
            )
        });
        if tab {
            self.controls.last_tab = now;
        }
        let near = self.controls.bar.map(|bar| bar.expand(S16));
        let over = pointer
            .zip(near)
            .is_some_and(|(pointer, near)| near.contains(pointer));
        let wanted = (pointer.is_some() && (rested < REST || over))
            || (self.controls.last_tab > 0.0 && now - self.controls.last_tab < f64::from(REST))
            || self.controls.seeking.is_some()
            || matches!(self.shown, Shown::Broken)
            || egui::Popup::is_any_open(&ctx)
            || ctx.memory(|memory| memory.focused().is_some());
        if wanted {
            ctx.request_repaint_after(Duration::from_secs_f32(REST));
        } else if full {
            ctx.set_cursor_icon(CursorIcon::None);
        }

        let video = playing.filter(|state| !state.still && !self.is_gif());
        if video.is_some() {
            let covered = near
                .filter(|_| wanted)
                .map_or(0.0, |near| window.bottom() - near.top());
            self.lift_subtitles(covered / window.height());
        }
        let shown = look::ease(&ctx, Id::unique("controls shown"), wanted, look::QUICK);
        if shown == 0.0 {
            return;
        }

        let bottom = room.bottom() - S16 + (1.0 - shown) * S8;
        let moves = playing.is_some_and(|state| !state.still);
        let roomy = !moves || room.width() >= ROOMY;
        let wide = room.width()
            >= if video.is_some() {
                BAR + 2.0 * S16
            } else if moves {
                ROOMY
            } else {
                PHOTO
            };
        let area = egui::Area::new(Id::unique("controls"))
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(room.center().x, bottom))
            .show(&ctx, |ui| {
                ui.set_opacity(shown);
                look::surface(look::BAR_CORNER, Margin::same(8)).show(ui, |ui| {
                    if let Some(state) = video {
                        ui.set_width(BAR.min(room.width() - 2.0 * S16) - 2.0 * S8);
                        if state.duration > 0.0 {
                            self.seek_bar(ui, state);
                        }
                    }
                    ui.horizontal(|ui| {
                        self.left_buttons(ui, playing, video, (wide, roomy));
                        let send = whole.is_some() && !self.settings.swipe.is_empty();
                        if video.is_some() {
                            // The buttons of the right side, and the spaces between them.
                            let turn = wide && whole.is_some();
                            let buttons =
                                2 + [turn, send, wide].map(usize::from).iter().sum::<usize>();
                            let mut width = buttons as f32 * (CONTROL + S4) - S4 + GROUP;
                            if whole.is_some() && roomy {
                                width += ZOOM + S4 + GROUP;
                            }
                            ui.add_space(ui.available_width() - width);
                        } else {
                            ui.add_space(GROUP);
                        }
                        self.right_buttons(ui, (whole, playing, video), (send, wide, roomy, full));
                    });
                });
            });
        let bar = area.response.rect;
        if self.controls.bar != Some(bar) {
            self.controls.bar = Some(bar);
            ctx.request_repaint();
        }
    }

    fn lift_subtitles(&mut self, by: f32) {
        let position = 100 - (by * 100.0).ceil() as i32;
        if position != self.sent_subtitles
            && let Some(player) = &self.player
        {
            player.set("sub-pos", position);
            self.sent_subtitles = position;
        }
    }

    fn seek_bar(&mut self, ui: &mut Ui, state: &State) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = S8;
            let mut time = self.controls.seeking.unwrap_or(state.time);
            // Both sides are as wide as the longest time, so the slider stays where it is.
            let end = clock(state.duration);
            let digits = "0".repeat(end.len());
            let galley = ui
                .painter()
                .layout_no_wrap(digits, look::body(), look::QUIET);
            let side = vec2(galley.size().x + S8, 20.0);
            let label = |ui: &mut Ui, text: String| {
                ui.add_sized(side, egui::Label::new(egui::RichText::new(text).weak()));
            };
            label(ui, clock(time));
            let width = ui.available_width() - side.x - S8;
            let response = look::slider(ui, &mut time, state.duration, width, "Position", true);
            label(ui, end);
            if response.changed()
                && let Some(player) = &self.player
            {
                // Quick jumps while dragging, the exact frame at the end.
                let how = if response.dragged() {
                    "absolute+keyframes"
                } else {
                    "absolute+exact"
                };
                player.command(&["seek", &time.to_string(), how]);
            }
            if response.dragged() {
                self.controls.seeking = Some(time);
            } else if let Some(time) = self.controls.seeking.take()
                && let Some(player) = &self.player
            {
                player.command(&["seek", &time.to_string(), "absolute+exact"]);
            }
        });
    }

    fn left_buttons(
        &mut self,
        ui: &mut Ui,
        playing: Option<&State>,
        video: Option<&State>,
        (wide, roomy): (bool, bool),
    ) {
        let ctx = ui.ctx().clone();
        let keys = if video.is_some() {
            ["Page Up", "Page Down"]
        } else {
            ["Left", "Right"]
        };
        if look::icon_button(ui, icon::PREVIOUS, "Previous file", keys[0]) {
            self.step(&ctx, false);
        }
        if look::icon_button(ui, icon::NEXT, "Next file", keys[1]) {
            self.step(&ctx, true);
        }
        let Some(state) = playing.filter(|state| !state.still) else {
            return;
        };
        ui.add_space(GROUP);
        let (glyph, label) = if state.paused || state.ended {
            (icon::PLAY, "Play")
        } else {
            (icon::PAUSE, "Pause")
        };
        if look::icon_button(ui, glyph, label, "Space")
            && let Some(player) = &self.player
        {
            player.toggle_pause();
        }
        if video.is_none() {
            return;
        }

        let (glyph, label) = if state.muted {
            (icon::MUTED, "Sound on")
        } else {
            (icon::VOLUME, "Mute")
        };
        if look::icon_button(ui, glyph, label, "M")
            && let Some(player) = &self.player
        {
            player.command(&["cycle", "mute"]);
        }
        if roomy {
            let mut volume = self.settings.volume;
            let response = look::slider(ui, &mut volume, 100.0, 96.0, "Volume", false);
            look::tip(&response, "Volume", "Scroll, Up, Down");
            if response.changed() {
                self.set_volume(volume.round());
            }
        }

        if !wide {
            return;
        }
        ui.add_space(GROUP);
        if look::switch_button(ui, icon::LOOP, "Loop", "L", self.looping) {
            self.toggle_loop();
        }
        look::menu_button(ui, format!("{}×", state.speed), "Speed", "[ and ]", |ui| {
            self.speeds(ui, state);
        });
        for (sound, label) in [(true, "Audio"), (false, "Subtitles")] {
            if has_choice(state, sound) {
                look::menu_button(ui, label, label, "", |ui| self.tracks(ui, state, sound));
            }
        }
    }

    fn speeds(&mut self, ui: &mut Ui, state: &State) {
        for speed in SPEEDS {
            if look::choice(ui, speed == state.speed, &format!("{speed}×")) {
                self.set_speed(speed);
            }
        }
    }

    fn tracks(&mut self, ui: &mut Ui, state: &State, sound: bool) {
        let tracks = || state.tracks.iter().filter(|track| track.sound == sound);
        let mut chosen = None;
        if !sound && look::choice(ui, !tracks().any(|track| track.selected), "Off") {
            chosen = Some("no");
        }
        for track in tracks() {
            if look::choice(ui, track.selected, &track.name) {
                chosen = Some(&track.id);
            }
        }
        if let (Some(id), Some(player)) = (chosen, &self.player) {
            player.set(if sound { "aid" } else { "sid" }, id);
        }
    }

    /// In the order they are on screen, because Tab follows that.
    fn right_buttons(
        &mut self,
        ui: &mut Ui,
        (whole, playing, video): (Option<f32>, Option<&State>, Option<&State>),
        (send, wide, roomy, full): (bool, bool, bool, bool),
    ) {
        let ctx = ui.ctx().clone();
        if let Some(whole) = whole.filter(|_| roomy) {
            let zoom = format!("{:.0}%", self.view.zoom(whole) * 100.0);
            let (label, keys) = zoom_label(self.view.is_whole());
            if look::text_button(ui, zoom, ZOOM, label, keys) {
                self.toggle_zoom(whole);
            }
            if wide && look::icon_button(ui, icon::TURN, "Turn", "R") {
                self.view.turn();
            }
            if wide && self.can_edit(playing) && look::icon_button(ui, icon::EDIT, "Edit", "E") {
                self.start_editing(playing);
            }
            ui.add_space(GROUP);
        }
        if send && look::icon_button(ui, icon::SEND, "Send to Swipe", "S") {
            self.open_send();
        }
        if wide && look::icon_button(ui, icon::DELETE, "Delete", "Del") {
            self.delete(&ctx);
        }
        ui.add_space(GROUP);
        look::more_button(ui, |ui| {
            if !wide {
                self.folded(ui, (whole, roomy), playing, video);
            }
            if look::item(ui, "Open a file…", "Ctrl+O") {
                self.pick();
            }
            if look::item(ui, "Swipe address…", "") {
                self.open_address();
            }
            if !wide {
                look::separator(ui);
                if look::item(ui, "Delete", "Del") {
                    self.delete(&ctx);
                }
            }
        });
        let (glyph, label) = if full {
            (icon::WINDOW, "Leave full screen")
        } else {
            (icon::FULL, "Full screen")
        };
        if look::icon_button(ui, glyph, label, "F") {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
    }

    fn toggle_zoom(&mut self, whole: f32) {
        if self.view.is_whole() {
            self.view.zoom_to(1.0, Vec2::ZERO, whole);
        } else {
            self.view.show_whole();
        }
    }

    /// What doesn't fit in the bar of a narrow window.
    fn folded(
        &mut self,
        ui: &mut Ui,
        (whole, roomy): (Option<f32>, bool),
        playing: Option<&State>,
        video: Option<&State>,
    ) {
        if let Some(state) = video {
            look::submenu(ui, "Speed", |ui| self.speeds(ui, state));
            for (sound, label) in [(true, "Audio"), (false, "Subtitles")] {
                if has_choice(state, sound) {
                    look::submenu(ui, label, |ui| self.tracks(ui, state, sound));
                }
            }
            let label = if self.looping { "Stop looping" } else { "Loop" };
            if look::item(ui, label, "L") {
                self.toggle_loop();
            }
        }
        if let Some(whole) = whole.filter(|_| !roomy) {
            let (label, keys) = zoom_label(self.view.is_whole());
            if look::item(ui, label, keys) {
                self.toggle_zoom(whole);
            }
        }
        if whole.is_some() && look::item(ui, "Turn", "R") {
            self.view.turn();
        }
        if self.can_edit(playing) && look::item(ui, "Edit", "E") {
            self.start_editing(playing);
        }
        look::separator(ui);
    }

    fn show_notice(&mut self, ctx: &egui::Context, room: Rect) {
        let Some(notice) = &self.notice else { return };
        let left = notice.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.notice = None;
            return;
        }
        let near = left.min(notice.since.elapsed()).as_secs_f32();
        let shown = if ctx.global_style().animation_time == 0.0 {
            1.0
        } else {
            (near / look::QUICK).min(1.0)
        };
        let fade = Duration::from_secs_f32(look::QUICK);
        ctx.request_repaint_after(if shown < 1.0 {
            Duration::ZERO
        } else {
            left.saturating_sub(fade)
        });
        egui::Area::new(Id::unique("notice"))
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(room.center().x, room.top() + S16))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(shown);
                ui.set_max_width(room.width() - 2.0 * S16);
                look::surface(look::CORNER, Margin::symmetric(12, 8))
                    .show(ui, |ui| ui.label(&notice.text));
            });
    }

    fn start_screen(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let window = ctx.content_rect();
        let dropping = ctx.input(|input| !input.raw.hovered_files.is_empty());
        let sun = look::ease(&ctx, Id::unique("sunrise"), dropping, look::SUNRISE);
        landscape(ui, window, sun);

        let logo = self.controls.logo.get_or_insert_with(|| {
            let png = include_bytes!("../design/kit/png/horizontal-on-dark.png");
            let image = image::load_from_memory(png)
                .expect("the logo is a PNG")
                .into_rgba8();
            let size = [image.width() as usize, image.height() as usize];
            let options = egui::TextureOptions {
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..egui::TextureOptions::LINEAR
            };
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image);
            ctx.load_texture("logo", pixels, options)
        });
        let (margin, width) = if window.width() < 840.0 {
            (S32, 240.0)
        } else {
            (S48, 320.0)
        };
        let logo_size = vec2(
            width,
            width * logo.resolution_vec2().y / logo.resolution_vec2().x,
        );
        let height = logo_size.y + S32 + CONTROL + S12 + 20.0;
        let corner = pos2(
            window.left() + margin,
            (window.center().y - height / 2.0).round(),
        );
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(
            logo.id(),
            Rect::from_min_size(corner, logo_size),
            whole,
            Color32::WHITE,
        );
        let place = Rect::from_min_size(
            corner + vec2(0.0, logo_size.y + S32),
            vec2(width, CONTROL + S12 + 20.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
            ui.spacing_mut().button_padding.x = S24;
            ui.spacing_mut().item_spacing.y = S12;
            if look::main_button(ui, "Open a file", true) {
                self.pick();
            }
            ui.label(if dropping {
                "Drop it to open"
            } else {
                "or drop one here"
            });
        });
    }
}

/// The mountain and the sun of the logo. `sun` goes from 0, just coming up, to 1, where the logo has it.
fn landscape(ui: &Ui, window: Rect, sun: f32) {
    let ridge = |x: f32, y: f32, color| {
        let top = window.min + window.size() * vec2(x, y);
        let deep = window.bottom() - top.y;
        // As steep as in the logo.
        let points = vec![
            top,
            pos2(top.x + deep, window.bottom()),
            pos2(top.x - deep, window.bottom()),
        ];
        ui.painter()
            .add(Shape::convex_polygon(points, color, egui::Stroke::NONE));
        top
    };
    let size = window.height() / 14.0;
    let top = window.min + window.size() * vec2(0.74, 0.36);
    let low = egui::lerp(2.9..=0.3, sun);
    ui.painter()
        .circle_filled(top + vec2(-2.9, low) * size, size, look::LIGHT_SUN);
    ridge(0.74, 0.36, Color32::from_rgb(0x1C, 0x66, 0x54));
    ridge(0.95, 0.62, Color32::from_rgb(0x0B, 0x38, 0x2D));
}

fn zoom_label(whole: bool) -> (&'static str, &'static str) {
    if whole {
        ("Actual size", "1")
    } else {
        ("Fit to window", "0")
    }
}

/// Whether there is anything to choose. Subtitles can always be turned off.
fn has_choice(state: &State, sound: bool) -> bool {
    let tracks = state.tracks.iter().filter(|track| track.sound == sound);
    tracks.count() > usize::from(sound)
}

#[cfg(test)]
mod tests {
    #[test]
    fn clock() {
        assert_eq!(super::clock(7.9), "0:07");
        assert_eq!(super::clock(754.0), "12:34");
        assert_eq!(super::clock(3723.0), "1:02:03");
    }
}
