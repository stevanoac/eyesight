//! The bar at the bottom, the start screen, and how they look.

use std::{fs, ptr, time::Duration};

use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions,
    FontFamily, FontId, Id, Key, Layout, Response, RichText, Slider, Stroke, TextStyle,
    TextureHandle, Ui, Vec2, ViewportCommand, WidgetInfo, pos2, vec2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

use crate::{Eyesight, SPEEDS, Shown, player::State};

pub const SPRUCE: Color32 = Color32::from_rgb(0x0F, 0x4A, 0x3C);
pub const LIGHT_SUN: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x50);
const REST: f32 = 2.0;

/// Glyphs in Segoe MDL2 Assets, the icon font that comes with Windows.
mod icon {
    pub const PREVIOUS: &str = "\u{E76B}";
    pub const NEXT: &str = "\u{E76C}";
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const VOLUME: &str = "\u{E767}";
    pub const MUTED: &str = "\u{E74F}";
    pub const LOOP: &str = "\u{E8ED}";
    pub const OPEN: &str = "\u{E8E5}";
    pub const TURN: &str = "\u{E7AD}";
    pub const DELETE: &str = "\u{E74D}";
    pub const FULL: &str = "\u{E740}";
    pub const WINDOW: &str = "\u{E73F}";
    pub const SEND: &str = "\u{E724}";
    pub const SETTINGS: &str = "\u{E713}";
}

#[derive(Default)]
pub struct Controls {
    logo: Option<TextureHandle>,
    /// Where the seek bar is being dragged to.
    seeking: Option<f64>,
    height: f32,
    last_tab: f64,
}

fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

pub fn set_look(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.families.insert(icons(), Vec::new());
    for (file, family) in [
        ("segoeui.ttf", FontFamily::Proportional),
        ("segmdl2.ttf", icons()),
    ] {
        if let Ok(bytes) = fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
            fonts
                .font_data
                .insert(file.into(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, file.into());
        }
    }
    // A family without any font would crash.
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.entry(icons()).or_default().extend(fallback);
    ctx.set_fonts(fonts);

    let mut animate = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            ptr::from_mut(&mut animate).cast(),
            0,
        );
    }
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    ctx.all_styles_mut(|style| {
        if animate == 0 {
            style.animation_time = 0.0;
        }
        for text in [TextStyle::Body, TextStyle::Button] {
            style.text_styles.insert(text, FontId::proportional(14.0));
        }
        style.spacing.item_spacing = vec2(4.0, 4.0);
        style.spacing.slider_rail_height = 4.0;
        style.visuals.slider_trailing_fill = true;
        style.visuals.selection.bg_fill = LIGHT_SUN;
        style.visuals.selection.stroke = Stroke::new(1.0, Color32::BLACK);
        style.visuals.window_shadow = egui::Shadow::NONE;
        style.visuals.popup_shadow = egui::Shadow::NONE;
        let widgets = &mut style.visuals.widgets;
        for widget in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            widget.corner_radius = CornerRadius::same(3);
            widget.expansion = 0.0;
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke.color = Color32::WHITE;
            widget.weak_bg_fill = Color32::from_white_alpha(30);
        }
        widgets.noninteractive.fg_stroke.color = Color32::WHITE;
        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.inactive.bg_fill = Color32::from_white_alpha(70);
        // Also marks the control that Tab went to.
        widgets.active.bg_stroke = Stroke::new(2.0, LIGHT_SUN);
    });
}

fn name(response: Response, enabled: bool, label: &str) -> Response {
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

/// The part before " (" is the name for screen readers, the rest is the key.
fn icon_button(ui: &mut Ui, glyph: &str, tip: &str, on: bool) -> bool {
    let color = if on { LIGHT_SUN } else { Color32::WHITE };
    let text = RichText::new(glyph).font(FontId::new(16.0, icons()));
    let response = ui.add(Button::new(text.color(color)).min_size(Vec2::splat(36.0)));
    let label = tip.split(" (").next().unwrap_or(tip);
    name(response, true, label).on_hover_text(tip).clicked()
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
    pub fn show_controls(&mut self, ui: &mut Ui, playing: Option<&State>, whole: Option<f32>) {
        let ctx = ui.ctx().clone();
        if matches!(self.shown, Shown::Start) && self.loading.is_none() {
            self.start_screen(ui);
        }
        self.show_notice(&ctx);
        if self.current.is_none() {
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
        let over =
            pointer.is_some_and(|pointer| pointer.y > window.bottom() - self.controls.height);
        let wanted = (pointer.is_some() && (rested < REST || over))
            || (self.controls.last_tab > 0.0 && now - self.controls.last_tab < f64::from(REST))
            || self.controls.seeking.is_some()
            || matches!(self.shown, Shown::Broken)
            || ctx.any_popup_open()
            || ctx.memory(|memory| memory.focused().is_some());
        if wanted {
            ctx.request_repaint_after(Duration::from_secs_f32(REST));
        } else if full {
            ctx.set_cursor_icon(CursorIcon::None);
        }

        let video = playing.filter(|state| !state.still && !self.is_gif());
        if video.is_some() {
            self.lift_subtitles(if wanted {
                self.controls.height / window.height()
            } else {
                0.0
            });
        }
        let opacity = ctx.animate_bool(Id::unique("controls shown"), wanted);
        if opacity == 0.0 {
            return;
        }

        let area = egui::Area::new(Id::unique("controls"))
            .fixed_pos(pos2(window.left(), window.bottom() - self.controls.height))
            .show(&ctx, |ui| {
                ui.set_opacity(opacity);
                egui::Frame::new()
                    .fill(Color32::from_black_alpha(200))
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.set_width(window.width() - 24.0);
                        if let Some(state) = video.filter(|state| state.duration > 0.0) {
                            self.seek_bar(ui, state);
                        }
                        ui.horizontal(|ui| {
                            self.left_buttons(ui, playing, video);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                self.right_buttons(ui, whole, full);
                            });
                        });
                    });
            });
        let height = area.response.rect.height();
        if (height - self.controls.height).abs() > 0.5 {
            self.controls.height = height;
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
            let mut time = self.controls.seeking.unwrap_or(state.time);
            ui.label(clock(time));
            let end = clock(state.duration);
            let end_width = 8.0 + 8.0 * end.len() as f32;
            ui.spacing_mut().slider_width = ui.available_width() - end_width;
            let slider = Slider::new(&mut time, 0.0..=state.duration)
                .show_value(false)
                .smart_aim(false);
            let response = ui.add(slider);
            response.widget_info(|| WidgetInfo::slider(true, time, "Position"));
            ui.label(end);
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

    fn left_buttons(&mut self, ui: &mut Ui, playing: Option<&State>, video: Option<&State>) {
        let ctx = ui.ctx().clone();
        let browse = if video.is_some() {
            ["Previous file (Page Up)", "Next file (Page Down)"]
        } else {
            ["Previous file (Left)", "Next file (Right)"]
        };
        if icon_button(ui, icon::PREVIOUS, browse[0], false) {
            self.step(&ctx, false);
        }
        if icon_button(ui, icon::NEXT, browse[1], false) {
            self.step(&ctx, true);
        }
        if let Some(state) = playing.filter(|state| !state.still) {
            let (glyph, tip) = if state.paused || state.ended {
                (icon::PLAY, "Play (Space)")
            } else {
                (icon::PAUSE, "Pause (Space)")
            };
            if icon_button(ui, glyph, tip, false)
                && let Some(player) = &self.player
            {
                player.toggle_pause();
            }
        }
        let Some(state) = video else { return };

        let (glyph, tip) = if state.muted {
            (icon::MUTED, "Sound on (M)")
        } else {
            (icon::VOLUME, "Mute (M)")
        };
        if icon_button(ui, glyph, tip, false)
            && let Some(player) = &self.player
        {
            player.command(&["cycle", "mute"]);
        }
        let mut volume = self.settings.volume;
        ui.spacing_mut().slider_width = 90.0;
        let slider = Slider::new(&mut volume, 0.0..=100.0).show_value(false);
        let response = ui
            .add(slider)
            .on_hover_text("Volume (scroll, or Up and Down)");
        response.widget_info(|| WidgetInfo::slider(true, volume, "Volume"));
        if response.changed() {
            self.set_volume(volume.round());
        }

        if icon_button(ui, icon::LOOP, "Loop (L)", self.looping) {
            self.toggle_loop();
        }
        ui.spacing_mut().button_padding = vec2(8.0, 9.0);
        let menu = ui.menu_button(format!("{}×", state.speed), |ui| {
            for speed in SPEEDS {
                if ui
                    .selectable_label(speed == state.speed, format!("{speed}×"))
                    .clicked()
                {
                    self.set_speed(speed);
                    ui.close();
                }
            }
        });
        name(menu.response, true, "Speed").on_hover_text("Speed ([ and ])");

        for (sound, label, property) in [(true, "Audio", "aid"), (false, "Subtitles", "sid")] {
            let tracks = || {
                state
                    .tracks
                    .iter()
                    .filter(move |track| track.sound == sound)
            };
            if tracks().count() <= usize::from(sound) {
                continue;
            }
            ui.menu_button(label, |ui| {
                let off = !tracks().any(|track| track.selected);
                let mut chosen = None;
                if !sound && ui.selectable_label(off, "Off").clicked() {
                    chosen = Some("no");
                }
                for track in tracks() {
                    if ui.selectable_label(track.selected, &track.name).clicked() {
                        chosen = Some(&track.id);
                    }
                }
                if let (Some(id), Some(player)) = (chosen, &self.player) {
                    player.set(property, id);
                    ui.close();
                }
            });
        }
    }

    fn right_buttons(&mut self, ui: &mut Ui, whole: Option<f32>, full: bool) {
        let ctx = ui.ctx().clone();
        let (glyph, tip) = if full {
            (icon::WINDOW, "Leave full screen (F)")
        } else {
            (icon::FULL, "Full screen (F)")
        };
        if icon_button(ui, glyph, tip, false) {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
        if icon_button(ui, icon::SETTINGS, "Swipe address", false) {
            self.open_address();
        }
        if icon_button(ui, icon::DELETE, "Delete (Del)", false) {
            self.delete(&ctx);
        }
        if icon_button(ui, icon::OPEN, "Open a file (Ctrl+O)", false) {
            self.pick();
        }
        let Some(whole) = whole else { return };
        if !self.settings.swipe.is_empty()
            && icon_button(ui, icon::SEND, "Send to Swipe (S)", false)
        {
            self.open_send();
        }
        if icon_button(ui, icon::TURN, "Turn (R)", false) {
            self.view.turn();
        }
        let zoom = format!("{:.0}%", self.view.zoom(whole) * 100.0);
        let tip = if self.view.is_whole() {
            "Actual size (1)"
        } else {
            "Fit to window (0)"
        };
        let button = Button::new(zoom).min_size(vec2(52.0, 36.0));
        let label = tip.split(" (").next().unwrap_or(tip);
        if name(ui.add(button), true, label)
            .on_hover_text(tip)
            .clicked()
        {
            if self.view.is_whole() {
                self.view.zoom_to(1.0, Vec2::ZERO, whole);
            } else {
                self.view.show_whole();
            }
        }
    }

    fn show_notice(&mut self, ctx: &egui::Context) {
        let Some((text, since)) = &self.notice else {
            return;
        };
        let left = Duration::from_millis(2500).saturating_sub(since.elapsed());
        if left.is_zero() {
            self.notice = None;
            return;
        }
        ctx.request_repaint_after(left);
        egui::Area::new(Id::unique("notice"))
            .anchor(Align2::LEFT_TOP, [16.0, 16.0])
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_black_alpha(200))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| ui.label(RichText::new(text).color(Color32::WHITE)));
            });
    }

    fn start_screen(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let window = ctx.content_rect();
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
        let size = vec2(
            320.0,
            320.0 * logo.resolution_vec2().y / logo.resolution_vec2().x,
        );
        let place = egui::Rect::from_center_size(window.center() - vec2(0.0, 60.0), size);
        ui.painter().image(
            logo.id(),
            place,
            egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let middle = window.center() + vec2(0.0, 40.0);
        let button =
            Button::new(RichText::new("Open a file").size(16.0).color(SPRUCE)).fill(Color32::WHITE);
        if ui
            .place(
                egui::Rect::from_center_size(middle, vec2(140.0, 40.0)),
                button,
            )
            .clicked()
        {
            self.pick();
        }
        ui.painter().text(
            middle + vec2(0.0, 44.0),
            Align2::CENTER_CENTER,
            "or drop one here",
            FontId::proportional(14.0),
            Color32::WHITE,
        );
    }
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
