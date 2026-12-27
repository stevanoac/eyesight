//! The window around the picture: the hidden title bar, the edges to resize it by, and its size.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Area, Context, CursorIcon, Id, Layout, Margin, Order, Pos2, Rect,
    ResizeDirection, Sense, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::WindowsAndMessaging::{GetWindowRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos},
};

use crate::{
    Eyesight, Mail, Shown,
    look::{self, CONTROL, S8, S16, S24, icon},
};

/// In points. As narrow as the bar can get, and high enough for its menu.
pub const LEAST: Vec2 = vec2(384.0, 360.0);
/// How much of the screen a large picture gets.
const MOST: f32 = 0.9;
/// The title bar shows when the pointer is this close to the top.
const NEAR: f32 = CONTROL + S24;

/// How long a new window waits for its first picture before it shows without it.
const CURTAIN: Duration = Duration::from_millis(700);

/// What the window was last fitted to.
#[derive(Clone, Copy)]
pub struct Fitted {
    picture: Vec2,
    window: Vec2,
}

/// The window size that shows a picture without black bars. All in screen pixels.
/// Pictures that are too large shrink. Videos also grow, because they always fill the window.
fn window_for(picture: Vec2, screen: Vec2, least: Vec2, enlarge: bool) -> Vec2 {
    let room = screen * MOST;
    let mut zoom = (room / picture).min_elem().min(1.0);
    if enlarge {
        let grown = (least / picture).max_elem();
        zoom = zoom.max(grown.min((room / picture).min_elem()));
    }
    (picture * zoom).round().max(least)
}

/// Keeps the middle where it is, unless part of the window would leave the screen.
fn place_for(middle: Pos2, window: Vec2, screen: Rect) -> Pos2 {
    let last = (screen.max - window).max(screen.min);
    (middle - window / 2.0).clamp(screen.min, last).round()
}

/// Which edge or corner of the window a point is at.
fn edge(at: Pos2, window: Rect) -> Option<ResizeDirection> {
    let (left, right) = (at.x < window.left() + S16, at.x > window.right() - S16);
    let (top, bottom) = (at.y < window.top() + S16, at.y > window.bottom() - S16);
    if window.shrink(S8).contains(at) {
        return None;
    }
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        _ => ResizeDirection::South,
    })
}

/// From here Windows moves or resizes the window. egui may never hear that the button was released.
fn hand_to_windows(ui: &Ui, command: ViewportCommand) {
    ui.send_viewport_cmd(command);
    ui.stop_dragging();
}

fn resize_strip(ui: &Ui, name: &str, strip: Rect, window: Rect) {
    let response = ui.interact(strip, Id::unique(("edge", name)), Sense::DRAG);
    let at = ui.input(|input| input.pointer.press_origin().or(input.pointer.hover_pos()));
    let Some(direction) = at.and_then(|at| edge(at, window)) else {
        return;
    };
    let response = response.on_hover_cursor(match direction {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    });
    if response.drag_started_by(egui::PointerButton::Primary) {
        hand_to_windows(ui, ViewportCommand::BeginResize(direction));
    }
}

/// Above everything, because the window can also be moved while a panel is open.
fn layer(name: &str, at: Pos2) -> Area {
    Area::new(Id::unique(("frame", name)))
        .order(Order::Tooltip)
        .movable(false)
        .constrain(false)
        .fixed_pos(at)
}

/// The part of the screen without the taskbar, in screen pixels.
fn screen_around(window: isize) -> Option<Rect> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let found = unsafe {
        let monitor = MonitorFromWindow(window as HWND, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info) != 0
    };
    found.then(|| to_rect(info.rcWork))
}

fn to_rect(rect: RECT) -> Rect {
    Rect::from_min_max(
        pos2(rect.left as f32, rect.top as f32),
        pos2(rect.right as f32, rect.bottom as f32),
    )
}

/// Where a window goes to show `picture`, in screen pixels.
fn new_place(window: isize, picture: Vec2, points: f32, enlarge: bool) -> Option<Rect> {
    let mut now = RECT::default();
    if unsafe { GetWindowRect(window as HWND, &mut now) } == 0 {
        return None;
    }
    let screen = screen_around(window)?;
    let size = window_for(picture, screen.size(), LEAST * points, enlarge);
    let place = place_for(to_rect(now).center(), size, screen);
    Some(Rect::from_min_size(place, size))
}

impl Eyesight {
    /// Waits for the first picture while the window is still hidden, so it opens in the right shape.
    pub fn open_in_shape(&mut self, ctx: &Context) {
        let started = Instant::now();
        let mut mail = Vec::new();
        let mut picture = None;
        while picture.is_none() && started.elapsed() < CURTAIN {
            if let Ok(letter) = self.inbox.recv_timeout(Duration::from_millis(5)) {
                if let Mail::Photo(_, photo) = &letter {
                    picture = Some(photo.as_ref().map(|photo| (photo.size(), false)));
                }
                mail.push(letter);
            }
            if let Some(player) = &self.player {
                let state = player.state();
                if state.open.is_some() || state.failed.is_some() {
                    picture = Some(
                        state
                            .size
                            .map(|size| (size, !state.still && !self.is_gif())),
                    );
                }
            }
        }
        // The first frame reads it.
        for letter in mail {
            self.post.send(letter);
        }
        let Some(Some((picture, enlarge))) = picture else {
            return;
        };
        let points = ctx.pixels_per_point();
        if let Some(place) = new_place(self.window, picture, points, enlarge) {
            let (corner, window) = (place.min, place.size());
            unsafe {
                SetWindowPos(
                    self.window as HWND,
                    std::ptr::null_mut(),
                    corner.x as i32,
                    corner.y as i32,
                    window.x as i32,
                    window.y as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            self.fitted = Some(Fitted { picture, window });
        }
    }

    /// Gives the window the shape of a picture that just opened or turned.
    /// A window that was resized by hand stays as it is until a file is opened from elsewhere.
    pub fn fit_window(&mut self, ctx: &Context, picture: Option<Vec2>, enlarge: bool) {
        let (Some(picture), None) = (picture, self.loading) else {
            return;
        };
        let free = ctx.input(|input| {
            let window = input.viewport();
            let filled = [window.fullscreen, window.maximized, window.minimized];
            !filled.contains(&Some(true))
        });
        if !free || self.fitted.is_some_and(|fitted| fitted.picture == picture) {
            return;
        }
        let points = ctx.pixels_per_point();
        let now = ctx.content_rect().size() * points;
        if let Some(fitted) = &mut self.fitted
            && (fitted.window - now).abs().max_elem() > 2.0
        {
            fitted.picture = picture;
            return;
        }
        let Some(place) = new_place(self.window, picture, points, enlarge) else {
            return;
        };
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(place.size() / points));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(place.min / points));
        self.fitted = Some(Fitted {
            picture,
            window: place.size(),
        });
    }

    /// The title bar and the edges. Returns how far the title bar is in.
    pub fn show_frame(&mut self, ctx: &Context) -> f32 {
        let (full, maximized, pointer) = ctx.input(|input| {
            let is = |flag: Option<bool>| flag.unwrap_or(false);
            let window = input.viewport();
            (
                is(window.fullscreen),
                is(window.maximized),
                input.pointer.hover_pos(),
            )
        });
        let window = ctx.content_rect();
        let near = !full && pointer.is_some_and(|at| at.y < window.top() + NEAR);
        // Dragging a zoomed picture to the top is not about the window.
        let pulled = ctx.dragged_id() == Some(Id::unique("picture")) && !self.view.is_whole();
        self.title_bar = near && (self.title_bar || !pulled);
        let shown = look::ease(
            ctx,
            Id::unique("title bar shown"),
            self.title_bar,
            look::QUICK,
        );

        if !full && !maximized {
            let inner = window.shrink(S8);
            for (name, strip) in [
                ("left", Rect::everything_left_of(inner.left())),
                ("right", Rect::everything_right_of(inner.right())),
                ("bottom", Rect::everything_below(inner.bottom())),
            ] {
                let strip = strip.intersect(window);
                layer(name, strip.min).show(ctx, |ui| {
                    ui.allocate_rect(strip, Sense::hover());
                    resize_strip(ui, name, strip, window);
                });
            }
        }
        if shown > 0.0 {
            let place = window.min - vec2(0.0, (1.0 - shown) * S8);
            layer("title", place).show(ctx, |ui| {
                ui.set_opacity(shown);
                let bar = Rect::from_min_size(place, vec2(window.width(), CONTROL));
                self.title(ui, bar, maximized);
                if !maximized {
                    let strip = bar.with_max_y(bar.top() + S8);
                    resize_strip(ui, "top", strip, window);
                }
            });
        }
        shown
    }

    fn title(&self, ui: &mut Ui, bar: Rect, maximized: bool) {
        let surface = look::surface(0, Margin::ZERO);
        let line = bar.bottom() - 0.5;
        ui.painter().rect_filled(bar, 0.0, surface.fill);
        ui.painter().hline(bar.x_range(), line, surface.stroke);
        ui.allocate_rect(bar, Sense::hover());
        // Added before the buttons, so they win where the two overlap.
        let handle = ui.interact(
            bar,
            Id::unique("title bar"),
            // Leaves out the keyboard, which has the shortcuts of Windows for all of this.
            Sense::CLICK | Sense::DRAG,
        );
        if handle.double_clicked() {
            ui.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if handle.drag_started_by(egui::PointerButton::Primary) {
            hand_to_windows(ui, ViewportCommand::StartDrag);
        }
        let layout = Layout::right_to_left(Align::Center);
        ui.scope_builder(UiBuilder::new().max_rect(bar).layout(layout), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if look::window_button(ui, icon::CLOSE, "Close", "Alt+F4") {
                ui.send_viewport_cmd(ViewportCommand::Close);
            }
            let (glyph, label, keys) = if maximized {
                (icon::RESTORE, "Restore", "Win+Down")
            } else {
                (icon::MAXIMIZE, "Maximize", "Win+Up")
            };
            if look::window_button(ui, glyph, label, keys) {
                ui.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            }
            if look::window_button(ui, icon::MINIMIZE, "Minimize", "") {
                ui.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            let name = match (&self.shown, &self.current) {
                (Shown::Start, None) | (_, None) => "Eyesight".into(),
                (_, Some(path)) => path.file_name().unwrap_or_default().to_string_lossy(),
            };
            let room = ui.available_rect_before_wrap().shrink2(vec2(S16, 0.0));
            let mut text = egui::text::LayoutJob::simple_singleline(
                name.into_owned(),
                look::body(),
                look::TEXT,
            );
            text.wrap = egui::text::TextWrapping::truncate_at_width(room.width());
            let galley = ui.painter().layout_job(text);
            let place = Align2::LEFT_CENTER.align_size_within_rect(galley.size(), room);
            ui.painter().galley(place.min, galley, look::TEXT);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Vec2 = vec2(2000.0, 1000.0);

    #[test]
    fn the_window_gets_the_shape_of_the_picture() {
        let fit = |x, y, enlarge| window_for(vec2(x, y), SCREEN, LEAST, enlarge);
        assert_eq!(fit(800.0, 600.0, false), vec2(800.0, 600.0));
        assert_eq!(fit(4000.0, 3000.0, false), vec2(1200.0, 900.0));
        assert_eq!(fit(1080.0, 1920.0, true), vec2(506.0, 900.0));
        // A small video grows, a small photo keeps its own size.
        assert_eq!(fit(320.0, 180.0, true), vec2(640.0, 360.0));
        assert_eq!(fit(320.0, 180.0, false), LEAST);
    }

    #[test]
    fn the_window_stays_on_its_screen() {
        let screen = Rect::from_min_size(pos2(2000.0, 0.0), SCREEN);
        let place = |x, y| place_for(pos2(x, y), vec2(800.0, 600.0), screen);
        assert_eq!(place(3000.0, 500.0), pos2(2600.0, 200.0));
        assert_eq!(place(2100.0, 950.0), pos2(2000.0, 400.0));
    }

    #[test]
    fn finds_edges_and_corners() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0));
        let at = |x, y| edge(pos2(x, y), window);
        assert_eq!(at(200.0, 200.0), None);
        assert_eq!(at(2.0, 200.0), Some(ResizeDirection::West));
        assert_eq!(at(200.0, 398.0), Some(ResizeDirection::South));
        assert_eq!(at(398.0, 390.0), Some(ResizeDirection::SouthEast));
    }
}
