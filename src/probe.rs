//! Measurements for the playback test in tools/probe.ps1. Does nothing in normal use.
//! With EYESIGHT_PROBE=<path>, writes <path>.txt and <path>.ppm four seconds after the first picture, then quits.

use std::{
    env, fs,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use eframe::{
    egui::{Context, ViewportBuilder, ViewportCommand},
    glow::{self, HasContext as _},
};
use libmpv2::Mpv;

const STATS: &[&str] = &[
    "hwdec-current",
    "video-codec",
    "video-params/w",
    "video-params/h",
    "video-params/pixelformat",
    "video-params/gamma",
    "container-fps",
    "time-pos",
    "frame-drop-count",
    "decoder-frame-drop-count",
    "current-tracks/audio/codec",
    "current-tracks/sub/codec",
    "sub-text",
];

pub fn hwdec() -> String {
    env::var("EYESIGHT_HWDEC").unwrap_or_else(|_| "auto-safe".into())
}

/// Tests open where EYESIGHT_POSITION=<x>,<y> says, without taking the keyboard from the user.
pub fn place(window: ViewportBuilder) -> ViewportBuilder {
    let position = env::var("EYESIGHT_POSITION").ok().and_then(|text| {
        let (x, y) = text.split_once(',')?;
        Some([x.parse::<f32>().ok()?, y.parse::<f32>().ok()?])
    });
    match position {
        Some(position) => window.with_position(position).with_active(false),
        None => window,
    }
}

#[derive(Default)]
struct Seen {
    first: Option<(Instant, u128)>,
    last: Option<Instant>,
    frames: u32,
    longest_gap: Duration,
    reported: bool,
}

pub struct Probe {
    path: Option<String>,
    seen: Mutex<Seen>,
}

impl Probe {
    pub fn from_env() -> Self {
        Self {
            path: env::var("EYESIGHT_PROBE").ok(),
            seen: Mutex::default(),
        }
    }

    pub fn is_on(&self) -> bool {
        self.path.is_some()
    }

    /// Called right after a picture is drawn.
    pub fn painted(&self, gl: &glow::Context, new_frame: bool) {
        if self.path.is_none() || !new_frame {
            return;
        }
        let mut seen = self.seen.lock().unwrap();
        if seen.first.is_none() {
            // mpv also announces a frame before any file is open. That one is pure black.
            let mut pixel = [0; 4];
            unsafe {
                gl.finish();
                let mut view = [0; 4];
                gl.get_parameter_i32_slice(glow::VIEWPORT, &mut view);
                gl.read_pixels(
                    view[2] / 2,
                    view[3] / 2,
                    1,
                    1,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut pixel)),
                );
            }
            if pixel[..3] == [0; 3] {
                return;
            }
            let clock = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            seen.first = Some((Instant::now(), clock.as_millis()));
        }
        let now = Instant::now();
        // The first second is still warming up.
        if seen.first.unwrap().0.elapsed() > Duration::from_secs(1) {
            if let Some(last) = seen.last {
                seen.longest_gap = seen.longest_gap.max(now - last);
            }
            seen.last = Some(now);
            seen.frames += 1;
        }
    }

    /// Called from the thread that talks to mpv, or from the window for photos.
    pub fn report(&self, mpv: Option<&Mpv>, ctx: &Context) {
        let Some(path) = &self.path else { return };
        let mut seen = self.seen.lock().unwrap();
        let Some((first, clock)) = seen.first else {
            return;
        };
        if seen.reported || first.elapsed() < Duration::from_secs(4) {
            return;
        }
        seen.reported = true;
        let seconds = first.elapsed().as_secs_f32() - 1.0;
        let mut text = format!(
            "first-picture-at={clock}\ndrawn-fps={:.1}\nlongest-gap-ms={}\n",
            seen.frames as f32 / seconds,
            seen.longest_gap.as_millis()
        );
        drop(seen);
        for name in STATS {
            let value = mpv
                .and_then(|mpv| mpv.get_property::<String>(name).ok())
                .unwrap_or_else(|| "-".into());
            text += &format!("{name}={}\n", value.replace('\n', " / "));
        }
        fs::write(format!("{path}.txt"), text).unwrap();

        let (path, window) = (path.clone(), ctx.clone());
        ctx.request_screenshot(move |image| {
            let mut ppm = format!("P6 {} {} 255\n", image.width(), image.height()).into_bytes();
            ppm.extend(
                image
                    .pixels()
                    .iter()
                    .flat_map(|pixel| [pixel.r(), pixel.g(), pixel.b()]),
            );
            fs::write(format!("{path}.ppm"), ppm).unwrap();
            window.send_viewport_cmd(ViewportCommand::Close);
        });
        ctx.request_repaint();
    }
}
