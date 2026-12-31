//! Everything mpv does: videos, GIFs, and photo types the `image` crate doesn't read.

use std::{
    error::Error,
    ffi::{CStr, CString, c_void},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{Context, Vec2, vec2};
use libmpv2::{
    GetData, Mpv,
    render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType, mpv_render_update},
};

use crate::probe::{self, Probe};

pub type GetProc = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

/// Only used while the window's OpenGL context is current: when painting and on exit.
pub struct Renderer(RenderContext<'static>);
unsafe impl Send for Renderer {}

impl Renderer {
    /// Returns whether this is a new frame.
    pub fn draw(&self, [width, height]: [u32; 2]) -> bool {
        let new_frame = self
            .0
            .update()
            .is_ok_and(|flags| flags & mpv_render_update::Frame != 0);
        if let Err(error) = self
            .0
            .render::<GetProc>(0, width as i32, height as i32, true)
        {
            eprintln!("Could not draw the video: {error}");
        }
        new_frame
    }
}

#[derive(Clone, PartialEq)]
pub struct Track {
    pub sound: bool,
    pub id: String,
    pub name: String,
    pub selected: bool,
}

/// What mpv was doing a moment ago.
#[derive(Clone, Default, PartialEq)]
pub struct State {
    /// The file that is open, once there is something to show.
    pub open: Option<String>,
    pub failed: Option<String>,
    /// As shown, so turned. None for sound without a picture.
    pub size: Option<Vec2>,
    pub still: bool,
    pub paused: bool,
    pub ended: bool,
    pub time: f64,
    pub duration: f64,
    pub muted: bool,
    pub speed: f64,
    pub tracks: Vec<Track>,
    /// Changes whenever `tracks` has to be read again.
    chosen: [Option<String>; 3],
}

enum Message {
    Load(String),
    Stop,
    Command(Vec<String>),
    SavePicture(PathBuf, Box<dyn FnOnce(bool, u8) + Send>),
}

pub struct Player {
    pub renderer: Arc<Mutex<Option<Renderer>>>,
    messages: Sender<Message>,
    state: Arc<Mutex<State>>,
}

impl Player {
    /// The window's OpenGL context has to be current.
    pub fn new(
        ctx: &Context,
        get_proc: GetProc,
        volume: f64,
        probe: Arc<Probe>,
    ) -> Result<Self, Box<dyn Error>> {
        // Lives as long as the program, so the renderer and the thread can borrow it.
        let mpv: &'static Mpv = Box::leak(Box::new(Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv")?;
            init.set_option("hwdec", probe::hwdec().as_str())?;
            init.set_option("keep-open", "yes")?;
            init.set_option("volume", volume)?;
            init.set_option("image-display-duration", "inf")?;
            init.set_option(
                "reset-on-next-file",
                "pause,speed,video-zoom,video-pan-x,video-pan-y,video-rotate",
            )?;
            // Photos to edit: the other converter shifts their colors, and 16 bits add an empty alpha channel.
            init.set_option("sws-allow-zimg", "no")?;
            init.set_option("screenshot-high-bit-depth", "no")?;
            // Otherwise mpv makes the whole window wait until each frame is due.
            init.set_option("video-timing-offset", 0.0)
        })?));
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
        renderer.set_update_callback({
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        });

        // mpv may wait for the window to draw, so the window must never wait for mpv.
        let (messages, inbox) = mpsc::channel();
        let state = Arc::new(Mutex::new(State::default()));
        thread::spawn({
            let (state, ctx) = (state.clone(), ctx.clone());
            move || {
                let mut wanted: Option<(String, Instant)> = None;
                loop {
                    let before = state.lock().unwrap().clone();
                    let now = read(mpv, wanted.as_ref(), &before);
                    let patience = match (&wanted, now.open.is_some() || now.failed.is_some()) {
                        (None, _) => Duration::from_secs(3600),
                        (Some(_), false) => Duration::from_millis(10),
                        (Some(_), true) => Duration::from_millis(50),
                    };
                    if before != now {
                        *state.lock().unwrap() = now;
                        ctx.request_repaint();
                    }
                    if wanted.is_some() {
                        probe.report(Some(mpv), &ctx);
                    }
                    match inbox.recv_timeout(patience) {
                        Ok(Message::Load(path)) => {
                            run(mpv, &["loadfile", &path]);
                            wanted = Some((path, Instant::now()));
                        }
                        Ok(Message::Stop) => {
                            run(mpv, &["stop"]);
                            wanted = None;
                        }
                        Ok(Message::Command(command)) => {
                            let command: Vec<&str> = command.iter().map(String::as_str).collect();
                            run(mpv, &command);
                        }
                        Ok(Message::SavePicture(path, done)) => {
                            let colors: Option<String> = get(mpv, "video-params/primaries");
                            // shortcut: no file for HDR photos, until saving can keep their colors.
                            if colors.as_deref() != Some("bt.2020") {
                                // Without subtitles, and in the size of the file.
                                run(
                                    mpv,
                                    &["screenshot-to-file", &path.to_string_lossy(), "video"],
                                );
                            }
                            // Phones store upright videos on their side. mpv leaves that to us here.
                            let degrees: Option<i64> =
                                get(mpv, "current-tracks/video/demux-rotation");
                            let turns = degrees.unwrap_or(0).rem_euclid(360) / 90;
                            done(colors.as_deref() == Some("display-p3"), turns as u8);
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            }
        });
        Ok(Self {
            renderer: Arc::new(Mutex::new(Some(Renderer(renderer)))),
            messages,
            state,
        })
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    pub fn load(&self, path: &str) {
        // So that nothing about the last file is taken for this one.
        *self.state.lock().unwrap() = State::default();
        let _ = self.messages.send(Message::Load(path.into()));
    }

    pub fn stop(&self) {
        let _ = self.messages.send(Message::Stop);
    }

    pub fn command(&self, command: &[&str]) {
        let command = command.iter().map(|part| part.to_string()).collect();
        let _ = self.messages.send(Message::Command(command));
    }

    pub fn set(&self, name: &str, value: impl ToString) {
        self.command(&["set", name, &value.to_string()]);
    }

    /// Writes the picture on screen to a file. `done` runs on mpv's thread, also when that failed.
    /// The pixels as they are in the file. `done` hears whether they are in the wide colors of phones, and how
    /// often they have to be turned to be the right way up.
    pub fn save_picture(&self, path: PathBuf, done: impl FnOnce(bool, u8) + Send + 'static) {
        let _ = self
            .messages
            .send(Message::SavePicture(path, Box::new(done)));
    }

    pub fn toggle_pause(&self) {
        if self.state().ended {
            self.command(&["seek", "0", "absolute"]);
            self.set("pause", "no");
        } else {
            self.command(&["cycle", "pause"]);
        }
    }
}

fn run(mpv: &Mpv, command: &[&str]) {
    if let Err(error) = mpv.command(command[0], &command[1..]) {
        eprintln!("{command:?}: {error}");
    }
}

fn get<T: GetData>(mpv: &Mpv, name: &str) -> Option<T> {
    mpv.get_property(name).ok()
}

fn read(mpv: &Mpv, wanted: Option<&(String, Instant)>, before: &State) -> State {
    let mut state = State::default();
    let Some((wanted, since)) = wanted else {
        return state;
    };
    if get::<String>(mpv, "path").as_ref() != Some(wanted) {
        // mpv is briefly idle before it starts on a file too.
        let gave_up = since.elapsed() > Duration::from_millis(150)
            && get(mpv, "idle-active").unwrap_or(false);
        state.failed = gave_up.then(|| wanted.clone());
        return state;
    }

    let side = |name| get::<i64>(mpv, name).filter(|side| *side > 0);
    state.size = side("video-out-params/dw")
        .zip(side("video-out-params/dh"))
        .map(|(width, height)| {
            let turned = get::<i64>(mpv, "video-out-params/rotate").unwrap_or(0) % 180 != 0;
            let size = vec2(width as f32, height as f32);
            if turned { size.yx() } else { size }
        });
    let time = get::<f64>(mpv, "time-pos");
    let only_sound = time.is_some() && get::<String>(mpv, "vid").as_deref() == Some("no");
    if state.size.is_none() && !only_sound {
        // mpv goes through a broken photo to its end without ever having a picture.
        let nothing = get(mpv, "eof-reached").unwrap_or(false);
        state.failed = nothing.then(|| wanted.clone());
        return state;
    }
    state.open = Some(wanted.clone());
    state.time = time.unwrap_or(0.0);
    state.still = get(mpv, "current-tracks/video/image").unwrap_or(false);
    state.paused = get(mpv, "pause").unwrap_or(false);
    state.ended = get(mpv, "eof-reached").unwrap_or(false);
    state.duration = get(mpv, "duration").unwrap_or(0.0);
    state.muted = get(mpv, "mute").unwrap_or(false);
    state.speed = get(mpv, "speed").unwrap_or(1.0);
    state.chosen = ["track-list/count", "aid", "sid"].map(|name| get(mpv, name));
    state.tracks = if state.chosen == before.chosen {
        before.tracks.clone()
    } else {
        tracks(mpv)
    };
    state
}

fn tracks(mpv: &Mpv) -> Vec<Track> {
    let count: i64 = get(mpv, "track-list/count").unwrap_or(0);
    (0..count)
        .filter_map(|index| {
            let text = |name| get::<String>(mpv, &format!("track-list/{index}/{name}"));
            let kind = text("type")?;
            if kind != "audio" && kind != "sub" {
                return None;
            }
            let id = text("id")?;
            let name: Vec<String> = [text("title"), text("lang")]
                .into_iter()
                .flatten()
                .collect();
            Some(Track {
                sound: kind == "audio",
                name: if name.is_empty() {
                    format!("Track {id}")
                } else {
                    name.join(", ")
                },
                id,
                selected: text("selected").as_deref() == Some("yes"),
            })
        })
        .collect()
}
