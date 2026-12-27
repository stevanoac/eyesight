#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod probe;

use std::{
    ffi::{CStr, CString, c_void},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

use eframe::{
    egui::{self, Color32, Key, ViewportCommand},
    egui_glow,
};
use libmpv2::{
    Mpv,
    render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType, mpv_render_update},
};
use probe::Probe;

type GetProc = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

/// Only used while the window's OpenGL context is current: when painting and on exit.
struct Renderer(RenderContext<'static>);
unsafe impl Send for Renderer {}

struct Player {
    renderer: Arc<Mutex<Option<Renderer>>>,
    commands: Sender<&'static [&'static str]>,
    paused: Arc<AtomicBool>,
    probe: Arc<Probe>,
}

impl Player {
    fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        // Lives as long as the program, so the renderer and the threads can borrow it.
        let mpv: &'static Mpv = Box::leak(Box::new(Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv")?;
            init.set_option("hwdec", probe::hwdec().as_str())?;
            init.set_option("keep-open", "yes")?;
            init.set_option("image-display-duration", "inf")?;
            // Otherwise mpv makes the whole window wait until each frame is due.
            init.set_option("video-timing-offset", 0.0)
        })?));

        let get_proc: GetProc = cc.get_proc_address.clone().ok_or("OpenGL is missing")?;
        let mut renderer = mpv.create_render_context([
            RenderParam::ApiType(RenderParamApiType::OpenGl),
            RenderParam::InitParams(OpenGLInitParams {
                get_proc_address: |get_proc: &GetProc, name| {
                    CString::new(name)
                        .map_or(std::ptr::null_mut(), |name| get_proc(&name).cast_mut())
                },
                ctx: get_proc,
            }),
        ])?;
        let ctx = cc.egui_ctx.clone();
        renderer.set_update_callback(move || ctx.request_repaint());

        if let Some(file) = std::env::args_os().nth(1) {
            let file = file.to_str().ok_or("The file name is not valid text")?;
            mpv.command("loadfile", &[file])?;
        }

        // mpv may wait for the window to draw, so the window must never wait for mpv.
        let (commands, inbox) = mpsc::channel::<&'static [&'static str]>();
        let paused = Arc::new(AtomicBool::new(false));
        let probe = Arc::new(Probe::from_env());
        thread::spawn({
            let (paused, probe, ctx) = (paused.clone(), probe.clone(), cc.egui_ctx.clone());
            move || loop {
                match inbox.recv_timeout(Duration::from_millis(100)) {
                    Ok(command) => {
                        if let Err(error) = mpv.command(command[0], &command[1..]) {
                            eprintln!("{command:?}: {error}");
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                let now = mpv.get_property("pause").unwrap_or(false);
                if paused.swap(now, Ordering::Relaxed) != now {
                    ctx.request_repaint();
                }
                probe.report(mpv, &ctx);
            }
        });

        Ok(Self {
            renderer: Arc::new(Mutex::new(Some(Renderer(renderer)))),
            commands,
            paused,
            probe,
        })
    }

    fn toggle_pause(&self) {
        let _ = self.commands.send(&["cycle", "pause"]);
    }
}

impl eframe::App for Player {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let (renderer, probe) = (self.renderer.clone(), self.probe.clone());
        ui.painter().add(egui::PaintCallback {
            rect: ui.ctx().content_rect(),
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                let renderer = renderer.lock().unwrap();
                let Some(Renderer(renderer)) = renderer.as_ref() else {
                    return;
                };
                let new_frame = renderer
                    .update()
                    .is_ok_and(|flags| flags & mpv_render_update::Frame != 0);
                let [width, height] = info.screen_size_px.map(|side| side as i32);
                if let Err(error) = renderer.render::<GetProc>(0, width, height, true) {
                    eprintln!("Could not draw the video: {error}");
                }
                probe.painted(painter.gl(), new_frame);
            })),
        });

        let paused = self.paused.load(Ordering::Relaxed);
        egui::Area::new(egui::Id::unique("controls"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -24.0])
            .show(ui.ctx(), |ui| {
                if ui.button(if paused { "Play" } else { "Pause" }).clicked() {
                    self.toggle_pause();
                }
            });

        let (space, full, is_full) = ui.ctx().input(|input| {
            (
                input.key_pressed(Key::Space),
                input.key_pressed(Key::F),
                input.viewport().fullscreen.unwrap_or(false),
            )
        });
        // A focused button already reacts to the space bar by itself.
        if space && ui.ctx().memory(|memory| memory.focused().is_none()) {
            self.toggle_pause();
        }
        if full {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Fullscreen(!is_full));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Color32::BLACK.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.renderer.lock().unwrap().take();
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: probe::place(egui::ViewportBuilder::default().with_inner_size([1280.0, 720.0])),
        ..Default::default()
    };
    eframe::run_native(
        "Eyesight",
        options,
        Box::new(|cc| Ok(Box::new(Player::new(cc)?))),
    )
}
