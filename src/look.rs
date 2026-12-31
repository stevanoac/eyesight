//! The values of design/spec.md, and the buttons and menus made from them.

use std::{fs, ptr};

use eframe::egui::{
    self, Atom, Button, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Margin, RectAlign, Response, RichText, Sense, Slider, Stroke, StrokeKind,
    TextStyle, Ui, Vec2, WidgetInfo,
    containers::menu::{MenuButton, SubMenuButton},
    epaint::text::{FontTweak, VariationCoords},
    pos2,
    style::HandleShape,
    vec2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

pub const SPRUCE: Color32 = Color32::from_rgb(0x0F, 0x4A, 0x3C);
pub const LIGHT_SUN: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x50);
const SURFACE: Color32 = Color32::from_gray(0x1A);
const RAISED: Color32 = Color32::from_gray(0x26);
pub const TEXT: Color32 = Color32::from_gray(0xF2);
pub const QUIET: Color32 = Color32::from_gray(0xAB);
const EDGE: Color32 = Color32::from_gray(0x7A);
const ERROR: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);

pub const S4: f32 = 4.0;
pub const S8: f32 = 8.0;
pub const S12: f32 = 12.0;
pub const S16: f32 = 16.0;
pub const S24: f32 = 24.0;
pub const S32: f32 = 32.0;
pub const S48: f32 = 48.0;

/// Buttons and fields.
pub const CONTROL: f32 = 40.0;
const ITEM: f32 = 32.0;
const MENU: f32 = 240.0;
const ICON: f32 = 16.0;
const HANDLE: f32 = 16.0;
pub const CORNER: u8 = 8;
const MENU_CORNER: u8 = 12;
pub const BAR_CORNER: u8 = 16;

pub const QUICK: f32 = 0.15;
pub const PANEL_TIME: f32 = 0.2;
pub const SUNRISE: f32 = 0.4;

/// Glyphs that are the same in Segoe Fluent Icons and Segoe MDL2 Assets.
pub mod icon {
    pub const PREVIOUS: &str = "\u{E76B}";
    pub const NEXT: &str = "\u{E76C}";
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const VOLUME: &str = "\u{E767}";
    pub const MUTED: &str = "\u{E74F}";
    pub const LOOP: &str = "\u{E8ED}";
    pub const TURN: &str = "\u{E7AD}";
    pub const DELETE: &str = "\u{E74D}";
    pub const FULL: &str = "\u{E740}";
    pub const WINDOW: &str = "\u{E73F}";
    pub const SEND: &str = "\u{E724}";
    pub const MORE: &str = "\u{E712}";
    pub const MINIMIZE: &str = "\u{E921}";
    pub const MAXIMIZE: &str = "\u{E922}";
    pub const RESTORE: &str = "\u{E923}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const EDIT: &str = "\u{E70F}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const REDO: &str = "\u{E7A6}";
    pub const SAVE: &str = "\u{E74E}";
    pub const CROP: &str = "\u{E7A8}";
    pub const BLUR: &str = "\u{EB42}";
    pub const PEN: &str = "\u{EE56}";
    pub const TEXT: &str = "\u{E8D2}";
    pub const DOWN: &str = "\u{E70D}";
    pub const ERROR: &str = "\u{E783}";
}

fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

pub fn title() -> FontId {
    FontId::new(20.0, FontFamily::Name("title".into()))
}

pub fn body() -> FontId {
    FontId::proportional(14.0)
}

fn hairline() -> Stroke {
    Stroke::new(1.0, Color32::from_white_alpha(31))
}

pub fn set_look(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let title = title().family;
    let weight = |weight, size| VariationCoords::new([(b"wght", weight), (b"opsz", size)]);
    // Windows 10 only has the second of each.
    for (family, coords, files) in [
        (
            FontFamily::Proportional,
            weight(400.0, 14.0),
            ["SegUIVar.ttf", "segoeui.ttf"],
        ),
        (
            title.clone(),
            weight(600.0, 20.0),
            ["SegUIVar.ttf", "seguisb.ttf"],
        ),
        (
            icons(),
            VariationCoords::default(),
            ["SegoeIcons.ttf", "segmdl2.ttf"],
        ),
    ] {
        let list = fonts.families.entry(family.clone()).or_default();
        let found = files.into_iter().find_map(|file| {
            let bytes = fs::read(format!("C:\\Windows\\Fonts\\{file}")).ok()?;
            Some((format!("{family} {file}"), bytes))
        });
        if let Some((name, bytes)) = found {
            let tweak = FontTweak {
                coords,
                ..Default::default()
            };
            list.insert(0, name.clone());
            let data = FontData::from_owned(bytes).tweak(tweak);
            fonts.font_data.insert(name, data.into());
        }
    }
    // A family without any font would crash.
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for family in [title, icons()] {
        let list = fonts.families.entry(family).or_default();
        list.extend(fallback.clone());
    }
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
        style.animation_time = if animate == 0 { 0.0 } else { QUICK };
        for text in [TextStyle::Body, TextStyle::Button] {
            style.text_styles.insert(text, body());
        }
        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(S4, S4);
        spacing.button_padding = vec2(S8, S8);
        spacing.slider_rail_height = 4.0;
        spacing.menu_margin = Margin::same(4);
        // The handle of a slider is 0.8 times this.
        spacing.interact_size.y = HANDLE / 0.8;

        let visuals = &mut style.visuals;
        visuals.slider_trailing_fill = true;
        visuals.handle_shape = HandleShape::Circle;
        visuals.selection.bg_fill = LIGHT_SUN;
        visuals.selection.stroke = Stroke::new(1.0, Color32::BLACK);
        visuals.window_shadow = egui::Shadow::NONE;
        visuals.popup_shadow = egui::Shadow::NONE;
        visuals.window_fill = RAISED;
        visuals.window_stroke = hairline();
        visuals.menu_corner_radius = CornerRadius::same(MENU_CORNER);
        visuals.weak_text_color = Some(QUIET);
        visuals.disabled_alpha = 0.38;
        let widgets = &mut visuals.widgets;
        // 8% on hover, 10% when pressed.
        for (widget, layer) in [
            (&mut widgets.inactive, 0),
            (&mut widgets.hovered, 20),
            (&mut widgets.active, 26),
            (&mut widgets.open, 20),
        ] {
            widget.corner_radius = CornerRadius::same(CORNER);
            widget.expansion = 0.0;
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke = Stroke::new(1.0, TEXT);
            widget.weak_bg_fill = Color32::from_white_alpha(layer);
            // The rail of a slider.
            widget.bg_fill = Color32::from_white_alpha(70);
        }
        widgets.noninteractive.fg_stroke.color = TEXT;
        widgets.noninteractive.bg_stroke = hairline();
    });
}

/// How far something is in, from 0 to 1. Instant when Windows has animations turned off.
pub fn ease(ctx: &Context, id: egui::Id, shown: bool, time: f32) -> f32 {
    let still = ctx.global_style().animation_time == 0.0;
    let time = if still { 0.0 } else { time };
    ctx.animate_bool_with_time_and_easing(id, shown, time, egui::emath::easing::cubic_out)
}

/// The bar, the notices and the panel.
pub fn surface(corner: u8, margin: Margin) -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(hairline())
        .corner_radius(corner)
        .inner_margin(margin)
}

/// Marks the control that Tab went to.
fn ring(ui: &Ui, response: &Response, outside: f32) {
    if response.gained_focus() {
        // The panel scrolls in a small window.
        response.scroll_to_me(None);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(outside),
            f32::from(CORNER) + outside,
            Stroke::new(2.0, LIGHT_SUN),
            StrokeKind::Inside,
        );
    }
}

/// Shows on hover, and for the keyboard on focus.
pub fn tip(response: &Response, label: &str, keys: &str) {
    let show = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = S8;
            ui.label(label);
            if !keys.is_empty() {
                ui.weak(keys);
            }
        });
    };
    // Above the whole bar, or it would cover the seek bar.
    let bar = response
        .ctx
        .memory(|memory| memory.area_rect(response.layer_id.id));
    let gap = bar.map_or(S8, |bar| response.rect.top() - bar.top() + S8);
    // The bar at the bottom can have a second row under this one.
    let align = if response.rect.top() > response.ctx.content_rect().center().y {
        RectAlign::TOP
    } else {
        RectAlign::BOTTOM
    };
    if response.has_focus() && !response.hovered() {
        egui::Popup::from_response(response)
            .align(align)
            .id(response.id.with("focus tip"))
            .kind(egui::PopupKind::Tooltip)
            .gap(gap)
            .show(show);
    } else {
        let mut tip = egui::Tooltip::for_enabled(response).gap(gap);
        tip.popup = tip.popup.align(align);
        tip.show(show);
    }
}

fn finish(ui: &Ui, response: &Response, label: &str, keys: &str) -> bool {
    let enabled = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, label));
    ring(ui, response, 0.0);
    tip(response, label, keys);
    response.clicked()
}

fn glyph(glyph: &str) -> RichText {
    RichText::new(glyph).font(FontId::new(ICON, icons()))
}

/// A button that only shows an icon, so it always has a tip with its name and shortcut.
pub fn icon_button(ui: &mut Ui, icon: &str, label: &str, keys: &str) -> bool {
    let response = ui.add(Button::new(glyph(icon)).min_size(Vec2::splat(CONTROL)));
    finish(ui, &response, label, keys)
}

/// Tab skips these, because Windows has its own shortcuts for them.
pub fn window_button(ui: &mut Ui, icon: &str, label: &str, keys: &str) -> bool {
    // These glyphs fill their whole square, so they are drawn smaller.
    let glyph = RichText::new(icon).font(FontId::new(10.0, icons()));
    let button = Button::new(glyph)
        .sense(Sense::CLICK)
        .min_size(Vec2::splat(CONTROL));
    let response = ui.add(button);
    finish(ui, &response, label, keys)
}

/// An icon button that stays on. The dot says so without relying on color alone.
pub fn switch_button(ui: &mut Ui, icon: &str, label: &str, keys: &str, on: bool) -> bool {
    let response = ui.add(Button::new(glyph(icon)).min_size(Vec2::splat(CONTROL)));
    if on {
        let place = response.rect.center_bottom() - vec2(0.0, S4);
        ui.painter().circle_filled(place, 2.0, LIGHT_SUN);
    }
    let clicked = finish(ui, &response, label, keys);
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, label));
    clicked
}

/// One of a few choices that are all in the bar.
pub fn option_button(ui: &mut Ui, text: &str, on: bool) -> bool {
    let response = ui.add(Button::new(text).min_size(Vec2::splat(CONTROL)));
    if on {
        let place = response.rect.center_bottom() - vec2(0.0, S4);
        ui.painter().circle_filled(place, 2.0, LIGHT_SUN);
    }
    ring(ui, &response, 0.0);
    response.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, on, text));
    response.clicked()
}

pub fn color_button(ui: &mut Ui, color: Color32, label: &str, on: bool) -> bool {
    let response = ui.add(Button::new("").min_size(Vec2::splat(CONTROL)));
    let place = response.rect.center();
    // The line shows black on the dark bar.
    ui.painter()
        .circle(place, S8, color, Stroke::new(1.0, EDGE));
    if on {
        ui.painter()
            .circle_stroke(place, S12, Stroke::new(2.0, TEXT));
    }
    let clicked = finish(ui, &response, label, "");
    response.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
    clicked
}

/// A button in the bar with a number on it.
pub fn text_button(ui: &mut Ui, text: String, width: f32, label: &str, keys: &str) -> bool {
    let response = ui.add(Button::new(text).min_size(vec2(width, CONTROL)));
    finish(ui, &response, label, keys)
}

/// A button in the bar that opens a menu.
pub fn menu_button(
    ui: &mut Ui,
    text: impl Into<RichText>,
    label: &str,
    keys: &str,
    add: impl FnOnce(&mut Ui),
) {
    let button = Button::new(text.into()).min_size(Vec2::splat(CONTROL));
    let (response, inner) = MenuButton::from_button(button).ui(ui, |ui| {
        menu(ui, MENU);
        add(ui);
    });
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label));
    return_focus(&response, inner.is_some());
    ring(ui, &response, 0.0);
    if inner.is_none() {
        tip(&response, label, keys);
    }
}

pub fn more_button(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    menu_button(ui, glyph(icon::MORE), "More", "", add);
}

/// Opens where the picture was clicked with the right button.
pub fn context_menu(response: &Response, add: impl FnOnce(&mut Ui)) {
    egui::Popup::context_menu(response).show(|ui| {
        menu(ui, MENU);
        add(ui);
    });
    // The keyboard doesn't go back to the picture, because Tab only stops at real controls.
    let ctx = &response.ctx;
    ctx.data_mut(|data| data.remove_temp::<bool>(picked_by_key()));
}

/// The look inside a menu.
pub fn menu(ui: &mut Ui, width: f32) {
    ui.spacing_mut().button_padding = vec2(S12, 0.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.set_width(width);
}

pub fn separator(ui: &mut Ui) {
    ui.add(egui::Separator::default().horizontal().spacing(S8));
}

fn picked_by_key() -> egui::Id {
    egui::Id::unique("picked by key")
}

/// Gives the keyboard back to what opened the menu, or Tab would start over.
pub fn return_focus(response: &Response, open: bool) {
    let picked = response
        .ctx
        .data_mut(|data| data.remove_temp::<bool>(picked_by_key()));
    let escape = open
        && response
            .ctx
            .input(|input| input.key_pressed(egui::Key::Escape));
    if picked.is_some() || escape {
        response.request_focus();
    }
}

/// Closes the menu too. A click does that by itself, Enter does not.
fn picked(ui: &Ui, response: &Response) -> bool {
    ring(ui, response, 0.0);
    if response.clicked() {
        ui.close();
        if response.has_focus() {
            ui.data_mut(|data| data.insert_temp(picked_by_key(), true));
        }
    }
    response.clicked()
}

pub fn item(ui: &mut Ui, label: &str, keys: &str) -> bool {
    let button = Button::new(label)
        .right_text(RichText::new(keys).color(QUIET))
        .min_size(vec2(ui.available_width(), ITEM));
    let response = ui.add(button);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label));
    picked(ui, &response)
}

/// One of several choices. The chosen one has a sun beside it.
pub fn choice(ui: &mut Ui, chosen: bool, label: &str) -> bool {
    let dot = Atom::paint(Vec2::splat(S8), move |ui, args| {
        if chosen {
            let place = args.rect.center();
            ui.painter().circle_filled(place, S4, LIGHT_SUN);
        }
    });
    let button = Button::new((dot, label))
        .gap(S8)
        .right_text("")
        .truncate()
        .min_size(vec2(ui.available_width(), ITEM));
    let response = ui.add(button);
    response.widget_info(|| WidgetInfo::selected(egui::Role::MenuItemRadio, true, chosen, label));
    picked(ui, &response)
}

pub fn submenu(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let button = Button::new(label)
        .right_text(SubMenuButton::arrow_atom(Some(QUIET)))
        .min_size(vec2(ui.available_width(), ITEM));
    let (response, _) = SubMenuButton::from_button(button).ui(ui, |ui| {
        menu(ui, MENU);
        add(ui);
    });
    ring(ui, &response, 0.0);
}

/// `sun` is for the one slider that shows where you are in the video.
pub fn slider(
    ui: &mut Ui,
    value: &mut f64,
    end: f64,
    width: f32,
    label: &str,
    sun: bool,
) -> Response {
    let color = if sun { LIGHT_SUN } else { TEXT };
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = width;
            ui.visuals_mut().selection.bg_fill = color;
            let slider = Slider::new(&mut *value, 0.0..=end);
            ui.add(slider.show_value(false).smart_aim(false))
        })
        .inner;
    let now = *value;
    response.widget_info(|| WidgetInfo::slider(true, now, label));
    // egui draws the handle in the color of the rail.
    let rail = response.rect.x_range().shrink(HANDLE / 2.0);
    let part = (now / end).clamp(0.0, 1.0) as f32;
    let place = pos2(
        egui::lerp(rail.min..=rail.max, part),
        response.rect.center().y,
    );
    ui.painter().circle_filled(place, HANDLE / 2.0, color);
    if response.has_focus() {
        // With a gap, because the handle can have the same color.
        let ring = Stroke::new(2.0, LIGHT_SUN);
        ui.painter().circle_stroke(place, HANDLE / 2.0 + 3.0, ring);
    }
    response
}

/// Width of the buttons in a panel and on the start screen.
const WIDE: f32 = 88.0;

pub fn main_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let button = Button::new(RichText::new(text).color(SPRUCE)).min_size(vec2(WIDE, CONTROL));
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.weak_bg_fill = Color32::WHITE;
            // White under 8% and 10% of the text color.
            widgets.hovered.weak_bg_fill = Color32::from_rgb(0xEC, 0xF1, 0xEF);
            widgets.active.weak_bg_fill = Color32::from_rgb(0xE7, 0xED, 0xEC);
            ui.add_enabled(enabled, button)
        })
        .inner;
    // Sun is hard to see on white, so the ring goes around the button.
    ring(ui, &response, S4);
    response.clicked()
}

pub fn other_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let button = Button::new(text).min_size(vec2(WIDE, CONTROL));
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.weak_bg_fill = Color32::from_white_alpha(20);
            widgets.hovered.weak_bg_fill = Color32::from_white_alpha(40);
            widgets.active.weak_bg_fill = Color32::from_white_alpha(46);
            ui.add_enabled(enabled, button)
        })
        .inner;
    ring(ui, &response, 0.0);
    response.clicked()
}

/// The edge of a field, or the ring when it has focus.
pub fn field_edge(ui: &Ui, response: &Response) {
    if response.has_focus() {
        return ring(ui, response, 0.0);
    }
    let color = if response.hovered() { QUIET } else { EDGE };
    let edge = Stroke::new(1.0, color);
    ui.painter()
        .rect_stroke(response.rect, CORNER, edge, StrokeKind::Inside);
}

/// The icon tells it apart from other text, so the color doesn't have to.
pub fn error(ui: &mut Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = S8;
        // As high as a line of text, so the two line up.
        ui.add_sized(
            vec2(ICON, 20.0),
            egui::Label::new(glyph(icon::ERROR).color(ERROR)),
        );
        ui.add(egui::Label::new(text).wrap());
    });
}

/// The arrow of the folder field.
pub fn paint_down(ui: &Ui, rect: egui::Rect) {
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon::DOWN,
        FontId::new(12.0, icons()),
        QUIET,
    );
}
