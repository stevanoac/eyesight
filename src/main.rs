#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod controls;
mod edit;
mod files;
mod frame;
mod handoff;
mod look;
mod marks;
mod panel;
mod photo;
mod player;
mod probe;
mod quick;
mod save;
mod settings;
mod swipe;
mod tools;
mod view;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use eframe::{
    egui::{
        self, Align2, Color32, CursorIcon, Event, Key, MouseWheelUnit, Sense, Vec2, ViewportCommand,
    },
    egui_glow,
};
use image::RgbaImage;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use edit::{Editing, Leave};
use panel::Panel;
use photo::{Decoded, Photo};
use player::{GetProc, Player, State};
use probe::Probe;
use settings::Settings;
use swipe::{Check, How, Progress, Sent};
use view::View;

/// How long the last picture stays while the next one is still loading.
const PATIENCE: Duration = Duration::from_millis(300);
const SPEEDS: [f64; 7] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// Work that finished on another thread.
enum Mail {
    /// The number says which opening it belongs to, because a slow photo can arrive too late.
    Photo(u64, Option<Decoded>),
    Files(Vec<PathBuf>),
    Open(PathBuf),
    Notice(String),
    Checked(Arc<Progress>, Result<Check, String>),
    Sent(Arc<Progress>, How, Sent),
    /// Of the opening with this number: a photo that mpv wrote to a file, and that file.
    StandIn(u64, Option<Decoded>, PathBuf),
    Edited(Result<PathBuf, String>),
    /// Of the opening with this number, to blur parts of.
    Pixels(u64, RgbaImage),
}

#[derive(Clone)]
struct Post {
    sender: Sender<Mail>,
    /// Missing until the window exists. The first frame looks for mail anyway.
    ctx: Arc<OnceLock<egui::Context>>,
}

impl Post {
    fn send(&self, mail: Mail) {
        let _ = self.sender.send(mail);
        if let Some(ctx) = self.ctx.get() {
            ctx.request_repaint();
        }
    }

    /// Runs `work` on a thread of its own and sends what it returns.
    fn work(&self, work: impl FnOnce() -> Option<Mail> + Send + 'static) {
        let post = self.clone();
        thread::spawn(move || {
            if let Some(mail) = work() {
                post.send(mail);
            }
        });
    }

    fn decode(&self, number: u64, path: PathBuf) {
        self.work(move || Some(Mail::Photo(number, photo::decode(&path).ok())));
    }

    fn list(&self, file: &Path) {
        if let Some(folder) = file.parent().map(Path::to_owned) {
            self.work(move || Some(Mail::Files(files::list(&folder))));
        }
    }
}

enum Shown {
    Start,
    Photo(Photo),
    /// Anything mpv draws, so also a GIF or a HEIC photo.
    Video,
    Broken,
}

struct Eyesight {
    post: Post,
    inbox: Receiver<Mail>,
    probe: Arc<Probe>,
    get_proc: Option<GetProc>,
    /// Started with the first file that needs it.
    player: Option<Player>,
    window: isize,

    current: Option<PathBuf>,
    files: Vec<PathBuf>,
    /// Next or previous, pressed before the folder was read.
    early_step: Option<bool>,
    shown: Shown,
    /// Since when `current` is loading. Until then `shown` is still the last file.
    loading: Option<Instant>,
    number: u64,
    fitted: Option<frame::Fitted>,
    /// Whether the title bar is wanted.
    title_bar: bool,

    view: View,
    /// The zoom, position and turn mpv was last told.
    sent_view: (f64, Vec2, u8),
    sent_subtitles: i32,
    /// How much of the window mpv leaves free on the right, for the panel.
    sent_margin: f32,
    looping: bool,
    notice: Option<controls::Notice>,
    controls: controls::Controls,
    panel: Option<Panel>,
    /// What had the keyboard before the panel opened.
    before_panel: Option<Option<egui::Id>>,
    editing: Option<Editing>,
    /// The user has decided what happens to anything unfinished.
    closing: bool,
    settings: Settings,
}

impl Eyesight {
    fn new(
        cc: &eframe::CreationContext<'_>,
        (post, inbox): (Post, Receiver<Mail>),
        first: Option<PathBuf>,
        settings: Settings,
    ) -> Self {
        let _ = post.ctx.set(cc.egui_ctx.clone());
        look::set_look(&cc.egui_ctx);
        let window = match cc.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
            _ => 0,
        };
        handoff::set_window(window);
        let mut app = Self {
            post,
            inbox,
            probe: Arc::new(Probe::from_env()),
            get_proc: cc.get_proc_address.clone(),
            player: None,
            window,
            current: None,
            files: Vec::new(),
            early_step: None,
            shown: Shown::Start,
            loading: None,
            number: 0,
            fitted: None,
            title_bar: false,
            view: View::default(),
            sent_view: (0.0, Vec2::ZERO, 0),
            sent_subtitles: 100,
            sent_margin: 0.0,
            looping: false,
            notice: None,
            controls: controls::Controls::default(),
            panel: None,
            before_panel: None,
            editing: None,
            closing: false,
            settings,
        };
        if let Some(path) = first {
            app.post.list(&path);
            // main() already started decoding it if it is a photo.
            app.begin(&cc.egui_ctx, path);
            if !app.settings.maximized {
                app.open_in_shape(&cc.egui_ctx);
            }
        }
        app
    }

    fn open(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.begin(ctx, path.clone());
        if files::is_photo(&path) {
            self.post.decode(self.number, path);
        }
    }

    /// Everything about opening a file except decoding a photo.
    fn begin(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.number += 1;
        // It is about the last file.
        self.close_panel();
        self.editing = None;
        self.loading = Some(Instant::now());
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        ctx.send_viewport_cmd(ViewportCommand::Title(format!("{name} - Eyesight")));
        let photo = files::is_photo(&path);
        self.current = Some(path);
        if !photo {
            self.start_player(ctx);
        }
    }

    fn start_player(&mut self, ctx: &egui::Context) {
        let Some(path) = self.current.clone() else {
            return;
        };
        if self.player.is_none()
            && let Some(get_proc) = self.get_proc.clone()
        {
            self.player = Player::new(ctx, get_proc, self.settings.volume, self.probe.clone())
                .inspect_err(|error| eprintln!("Could not start mpv: {error}"))
                .ok();
        }
        let (Some(player), Some(name)) = (&self.player, path.to_str()) else {
            self.show(Shown::Broken);
            return;
        };
        let gif = files::has_type(&path, &["gif"]);
        player.set("loop-file", if gif || self.looping { "inf" } else { "no" });
        player.load(name);
        self.sent_view = (0.0, Vec2::ZERO, 0);
        if matches!(self.shown, Shown::Video) {
            self.view = View::default();
        }
    }

    fn show(&mut self, shown: Shown) {
        if !matches!(shown, Shown::Video)
            && let Some(player) = &self.player
        {
            player.stop();
        }
        self.shown = shown;
        self.loading = None;
        self.view = View::default();
    }

    /// Opens a file from outside the current folder.
    fn visit(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.files.clear();
        self.fitted = None;
        self.post.list(&path);
        self.open(ctx, path);
    }

    fn step(&mut self, ctx: &egui::Context, forward: bool) {
        if self.files.is_empty() {
            self.early_step = Some(forward);
        }
        if let Some(current) = &self.current
            && let Some(next) = files::neighbor(&self.files, current, forward).cloned()
            && next != *current
        {
            self.open(ctx, next);
        }
    }

    fn delete(&mut self, ctx: &egui::Context) {
        // While the next file loads, the picture on screen is not the one that would go.
        if self.loading.is_some() {
            return;
        }
        let Some(doomed) = self.current.clone() else {
            return;
        };
        if let Some(player) = &self.player {
            player.stop();
        }
        self.step(ctx, true);
        self.files.retain(|file| *file != doomed);
        if self.current.as_ref() == Some(&doomed) {
            self.current = None;
            self.show(Shown::Start);
            ctx.send_viewport_cmd(ViewportCommand::Title("Eyesight".into()));
        }
        let window = self.window;
        let sender = self.post.sender.clone();
        self.post.work(move || {
            let name = doomed.file_name().unwrap_or_default().to_string_lossy();
            let notice = if files::recycle(window, &doomed) {
                format!("Moved {name} to the Recycle Bin")
            } else {
                format!("{name} was not deleted")
            };
            let _ = sender.send(Mail::Notice(notice));
            Some(Mail::Files(files::list(doomed.parent()?)))
        });
    }

    fn pick(&self) {
        let window = self.window;
        self.post.work(move || files::pick(window).map(Mail::Open));
    }

    fn read_mail(&mut self, ctx: &egui::Context) {
        while let Ok(mail) = self.inbox.try_recv() {
            match mail {
                Mail::Photo(number, _) if number != self.number => {}
                Mail::Photo(_, Some(decoded)) => self.show(Shown::Photo(decoded.upload(ctx))),
                // mpv may still know it, for example when the file has the wrong extension.
                Mail::Photo(_, None) => self.start_player(ctx),
                Mail::Files(files) => {
                    self.files = files;
                    if let Some(forward) = self.early_step.take()
                        && !self.files.is_empty()
                    {
                        self.step(ctx, forward);
                    }
                }
                Mail::Open(path) => self.leave_or_ask(ctx, Leave::Open(path)),
                Mail::Notice(text) => self.notify(text),
                Mail::Checked(progress, check) => self.checked(&progress, check),
                Mail::Sent(progress, how, sent) => self.sent(&progress, how, sent),
                Mail::StandIn(number, photo, path) => self.edit_stand_in(ctx, number, photo, path),
                Mail::Edited(saved) => self.edited(ctx, saved),
                Mail::Pixels(number, pixels) => self.edit_pixels(number, pixels),
            }
        }
    }

    /// What mpv is doing, if it has the current file.
    fn playing(&mut self) -> Option<State> {
        let state = self.player.as_ref()?.state();
        let current = self.current.as_deref()?.to_str();
        if self.loading.is_some() {
            if state.failed.is_some() && state.failed.as_deref() == current {
                self.show(Shown::Broken);
            } else if state.open.is_some() && state.open.as_deref() == current {
                self.show(Shown::Video);
            }
        }
        (matches!(self.shown, Shown::Video) && state.open.is_some()).then_some(state)
    }

    fn is_gif(&self) -> bool {
        self.current
            .as_deref()
            .is_some_and(|path| files::has_type(path, &["gif"]))
    }

    fn set_speed(&mut self, speed: f64) {
        if let Some(player) = &self.player {
            player.set("speed", speed);
        }
        self.confirm(format!("Speed {speed}×"));
    }

    fn set_volume(&mut self, volume: f64) {
        let volume = volume.clamp(0.0, 100.0);
        self.settings.volume = volume;
        if let Some(player) = &self.player {
            player.set("volume", volume);
            player.set("mute", "no");
        }
        self.confirm(format!("Volume {volume:.0}%"));
    }

    fn toggle_loop(&mut self) {
        self.looping = !self.looping;
        if let Some(player) = &self.player {
            player.set("loop-file", if self.looping { "inf" } else { "no" });
        }
        self.confirm(if self.looping { "Loop on" } else { "Loop off" });
    }

    fn keys(&mut self, ctx: &egui::Context, playing: Option<&State>, whole: f32) {
        // Also while typing, where it would delete a word. check_close still asks about unsaved work.
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::W)) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let popup = egui::Popup::is_any_open(ctx);
        if self.panel.is_some() && !self.is_sending() {
            // Everything else is typed into the panel. Escape closes an open menu first.
            if ctx.input(|input| input.key_pressed(Key::Escape)) && !popup {
                self.close_panel();
            }
            return;
        }
        if self.editing.is_some() {
            return self.edit_keys(ctx, whole);
        }
        let events = ctx.input(|input| input.events.clone());
        let full = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        // Then the arrows and the space bar belong to the control that Tab went to.
        let focused = ctx.memory(|memory| memory.focused().is_some());
        let video = playing.filter(|state| !state.still && !self.is_gif());
        let film = playing.filter(|state| !state.still);

        for event in events {
            // What Ctrl+C arrives as.
            if event == Event::Copy {
                self.copy_picture(playing);
            }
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
            if modifiers.command {
                match key {
                    Key::O if !repeat => self.pick(),
                    Key::S if !repeat => self.save_as(playing),
                    _ => {}
                }
                continue;
            }
            let arrows = matches!(
                key,
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
            );
            if focused && (arrows || key == Key::Space) {
                continue;
            }
            let command = |parts: &[&str]| {
                if let Some(player) = &self.player {
                    player.command(parts);
                }
            };
            match key {
                Key::ArrowLeft | Key::ArrowRight if video.is_some() => {
                    let step = if key == Key::ArrowLeft { "-5" } else { "5" };
                    command(&["seek", step, "relative+exact"]);
                }
                Key::ArrowLeft | Key::ArrowRight | Key::PageUp | Key::PageDown => {
                    // A held key waits for each file, or none would ever be seen.
                    if !(repeat && self.loading.is_some()) {
                        self.step(ctx, matches!(key, Key::ArrowRight | Key::PageDown));
                    }
                }
                Key::ArrowUp | Key::ArrowDown => {
                    if video.is_some() {
                        let step = if key == Key::ArrowUp { 5.0 } else { -5.0 };
                        self.set_volume(self.settings.volume + step);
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
                Key::Comma | Key::Period if film.is_some() => {
                    let back = key == Key::Comma;
                    command(&[if back {
                        "frame-back-step"
                    } else {
                        "frame-step"
                    }]);
                }
                Key::OpenBracket | Key::CloseBracket => {
                    if let Some(state) = video {
                        let next = if key == Key::CloseBracket {
                            SPEEDS.into_iter().find(|speed| *speed > state.speed)
                        } else {
                            SPEEDS.into_iter().rfind(|speed| *speed < state.speed)
                        };
                        if let Some(speed) = next {
                            self.set_speed(speed);
                        }
                    }
                }
                _ if repeat => {}
                Key::Space if film.is_some() => {
                    if let Some(player) = &self.player {
                        player.toggle_pause();
                    }
                }
                Key::Num0 => self.view.show_whole(),
                Key::Num1 => self.view.zoom_to(1.0, Vec2::ZERO, whole),
                Key::R => self.view.turn(),
                Key::M if video.is_some() => command(&["cycle", "mute"]),
                Key::L if video.is_some() => self.toggle_loop(),
                Key::S => self.open_send(),
                Key::E => self.start_editing(playing),
                Key::Delete => self.delete(ctx),
                Key::F => ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full)),
                Key::Enter if self.current.is_none() && !focused => self.pick(),
                Key::Escape if full && !focused && !popup => {
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                }
                _ => {}
            }
        }
    }

    fn mouse(&mut self, ui: &egui::Ui, video: bool, whole: f32) -> egui::Response {
        let ctx = ui.ctx();
        let window = self.stage(ctx);
        let response = ui.interact(
            window,
            egui::Id::unique("picture"),
            // Leaves out the keyboard: Tab should only stop at real controls.
            Sense::CLICK | Sense::DRAG,
        );
        let points = ctx.pixels_per_point();
        self.view.offset += response.drag_delta() * points;
        if response.double_clicked() {
            let full = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
        if !self.view.is_whole() && response.dragged() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }
        // One notch of a normal mouse wheel zooms about 1.2 times, or changes the volume by 5.
        let (factor, notches) = ctx.input(|input| {
            if video {
                (input.zoom_delta(), wheel_notches(&input.events))
            } else {
                let scrolled = (input.smooth_scroll_delta().y * 0.004).exp();
                (input.zoom_delta() * scrolled, 0.0)
            }
        });
        // Scrolling the panel is not about the volume.
        if notches != 0.0 && (self.panel.is_none() || response.contains_pointer()) {
            self.set_volume(self.settings.volume + f64::from(notches) * 5.0);
        }
        if factor != 1.0 && response.contains_pointer() {
            let pointer = ctx.pointer_hover_pos().unwrap_or(window.center());
            let at = (pointer - window.center()) * points;
            self.view.zoom_to(self.view.zoom(whole) * factor, at, whole);
        }
        response
    }

    fn remember_window(&mut self, ctx: &egui::Context) {
        // A window that has the shape of a picture is not for the next start.
        let own_size = self.fitted.is_none() && self.current.is_none();
        ctx.input(|input| {
            let window = input.viewport();
            let is = |flag: Option<bool>| flag.unwrap_or(false);
            if is(window.fullscreen) || is(window.minimized) {
                return;
            }
            self.settings.maximized = is(window.maximized);
            if let (true, false, Some(inside)) =
                (own_size, self.settings.maximized, window.inner_rect)
            {
                self.settings.size = inside.size().into();
            }
        });
    }

    /// Tells mpv about zoom, position and turning.
    fn send_view(&mut self, size: Vec2, window: Vec2, whole: f32, margin: f32) {
        let Some(player) = &self.player else { return };
        if margin != self.sent_margin {
            player.set("video-margin-ratio-right", margin);
            self.sent_margin = margin;
        }
        let fills = view::whole(size, window, true);
        let shown = size * self.view.zoom(whole);
        let zoom = f64::from(self.view.zoom(whole) / fills).log2();
        let view = (zoom, self.view.offset / shown, self.view.turns);
        if view == self.sent_view {
            return;
        }
        if view.2 != self.sent_view.2 {
            player.set("video-rotate", u32::from(view.2) * 90);
        }
        player.set("video-zoom", view.0);
        player.set("video-pan-x", view.1.x);
        player.set("video-pan-y", view.1.y);
        self.sent_view = view;
    }

    fn picture(&self, ui: &egui::Ui) {
        let window = self.stage(ui.ctx());
        let late = self.loading.is_some_and(|since| since.elapsed() > PATIENCE);
        let message = match &self.shown {
            _ if late => Some(("Opening…", "")),
            Shown::Broken => Some((
                "Can't open this file",
                "It may be damaged, or a type Eyesight doesn't know",
            )),
            _ => None,
        };
        if let Some((title, more)) = message {
            let painter = ui.painter();
            let place = window.center();
            painter.text(
                place,
                Align2::CENTER_BOTTOM,
                title,
                look::title(),
                look::TEXT,
            );
            let place = place + egui::vec2(0.0, look::S8);
            painter.text(place, Align2::CENTER_TOP, more, look::body(), look::QUIET);
        } else if let Shown::Photo(photo) = &self.shown {
            let points = ui.ctx().pixels_per_point();
            let turned = turned(photo.size, self.view.turns);
            let whole = view::whole(turned, window.size() * points, false);
            photo.paint(
                ui.painter(),
                window.center() + self.view.offset / points,
                self.view.zoom(whole) / points,
                self.view.turns,
            );
            if self.probe.is_on() {
                let probe = self.probe.clone();
                ui.painter().add(egui::PaintCallback {
                    rect: window,
                    callback: Arc::new(egui_glow::CallbackFn::new(move |_, painter| {
                        probe.painted(painter.gl(), true);
                    })),
                });
            }
        } else if let (Shown::Video, Some(player)) = (&self.shown, &self.player) {
            let (renderer, probe) = (player.renderer.clone(), self.probe.clone());
            ui.painter().add(egui::PaintCallback {
                rect: ui.ctx().content_rect(),
                callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                    if let Some(renderer) = renderer.lock().unwrap().as_ref() {
                        let new_frame = renderer.draw(info.screen_size_px);
                        probe.painted(painter.gl(), new_frame);
                    }
                })),
            });
        }
    }
}

/// Up is positive. Leaves out Ctrl, which zooms.
fn wheel_notches(events: &[Event]) -> f32 {
    events
        .iter()
        .map(|event| match event {
            Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } if !modifiers.command => match unit {
                MouseWheelUnit::Point => delta.y / 50.0,
                MouseWheelUnit::Line => delta.y,
                MouseWheelUnit::Page => delta.y * 3.0,
            },
            _ => 0.0,
        })
        .sum()
}

fn turned(size: Vec2, turns: u8) -> Vec2 {
    if turns % 2 == 1 { size.yx() } else { size }
}

impl eframe::App for Eyesight {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.read_mail(&ctx);
        let playing = self.playing();

        let (dropped, returned) = ctx.input(|input| {
            let dropped = input.raw.dropped_files.first();
            (
                dropped.map(|file| file.path().to_owned()),
                input.events.contains(&Event::WindowFocused(true)),
            )
        });
        if let Some(path) = dropped {
            self.leave_or_ask(&ctx, Leave::Open(path));
        } else if returned && let Some(current) = &self.current {
            // Files may have come and gone in the meantime.
            self.post.list(current);
        }

        let window = self.stage(&ctx).size() * ctx.pixels_per_point();
        let margin = 1.0 - self.stage(&ctx).width() / ctx.content_rect().width();
        let size = match (&self.shown, &playing) {
            (Shown::Photo(photo), _) => Some(turned(photo.size, self.view.turns)),
            (_, Some(state)) => state.size,
            _ => None,
        };
        let enlarge = playing
            .as_ref()
            .is_some_and(|state| !state.still && !self.is_gif());
        let whole = size.map_or(1.0, |size| view::whole(size, window, enlarge));
        self.fit_window(&ctx, size, enlarge);
        self.keys(&ctx, playing.as_ref(), whole);
        // A GIF counts as a picture here, like in the other controls.
        let response = self.mouse(ui, enlarge, whole);
        self.picture_menu(&response, playing.as_ref());
        if let Some(size) = size {
            self.view.settle(size, window, whole);
            if playing.is_some() && self.loading.is_none() {
                self.send_view(size, window, whole, margin);
            }
        }

        self.picture(ui);
        self.edit_picture(ui, whole);
        let title_bar = self.show_frame(&ctx);
        self.show_controls(ui, playing.as_ref(), size.map(|_| whole), title_bar);

        self.show_panel(&ctx);
        self.check_close(&ctx);

        self.remember_window(&ctx);
        if self.loading.is_some() {
            ctx.request_repaint_after(PATIENCE);
        }
        if self.probe.is_on() && matches!(self.shown, Shown::Photo(_)) {
            self.probe.report(None, &ctx);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let color = match self.shown {
            Shown::Start if self.loading.is_none() => look::SPRUCE,
            _ => Color32::BLACK,
        };
        color.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        handoff::close();
        self.settings.save();
        if let Some(player) = &self.player {
            player.renderer.lock().unwrap().take();
        }
    }
}

fn main() -> eframe::Result {
    let (sender, inbox) = mpsc::channel();
    let post = Post {
        sender,
        ctx: Arc::default(),
    };
    let first = std::env::args_os()
        .nth(1)
        .and_then(|path| std::path::absolute(path).ok());
    if handoff::hand_over(first.as_deref(), &post) {
        return Ok(());
    }
    // Making the window takes a while, so a photo gets a head start. It is opening number 1.
    if let Some(path) = first.clone().filter(|path| files::is_photo(path)) {
        post.decode(1, path);
    }

    let settings = Settings::load();
    let mut window = egui::ViewportBuilder::default()
        .with_inner_size(settings.size)
        .with_maximized(settings.maximized)
        .with_min_inner_size(frame::LEAST)
        .with_decorations(false);
    if let Ok(icon) =
        eframe::icon_data::from_png_bytes(include_bytes!("../design/kit/png/app-icon-64.png"))
    {
        window = window.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport: probe::place(window),
        ..Default::default()
    };
    eframe::run_native(
        "Eyesight",
        options,
        Box::new(|cc| Ok(Box::new(Eyesight::new(cc, (post, inbox), first, settings)))),
    )
}
