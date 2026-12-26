//! The seek bar's preview picture (MPC-HC Options → Theme "video preview on seek bar hover"):
//! a second, hidden mpv in its own thread opens the same file, seeks to the time under the
//! pointer (to the nearest keyframe, which is quick) and writes a small screenshot, which comes
//! back to the window as a texture. Only local files: a network stream is not opened twice.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use super::read_png;
use crate::mpv::{self, Mpv};

const PLAYBACK_RESTART: i32 = 21;
/// The preview's width in pixels.
pub const WIDTH: u32 = 240;

struct Shot {
    path: String,
    time: f64,
    image: egui::ColorImage,
}

pub struct Preview {
    tx: Sender<(String, f64)>,
    rx: Receiver<Shot>,
    /// the last request, so the same one is not sent again
    asked: Option<(String, f64)>,
    /// the latest picture: for which file and time
    pub shown: Option<(String, f64, egui::TextureHandle)>,
}

impl Preview {
    pub fn start(ctx: &egui::Context) -> Preview {
        let (tx, rx_req) = channel::<(String, f64)>();
        let (tx_shot, rx) = channel::<Shot>();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("seek-preview".into())
            .spawn(move || worker(rx_req, tx_shot, ctx))
            .ok();
        Preview { tx, rx, asked: None, shown: None }
    }

    /// Asks for the picture at `time` in `path` (only the latest request is worked on).
    pub fn ask(&mut self, path: &str, time: f64) {
        let req = (path.to_string(), time);
        if self.asked.as_ref() != Some(&req) {
            self.asked = Some(req.clone());
            let _ = self.tx.send(req);
        }
    }

    /// Takes the pictures that arrived.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(s) = self.rx.try_recv() {
            let tex = ctx.load_texture("seek-preview", s.image, egui::TextureOptions::LINEAR);
            self.shown = Some((s.path, s.time, tex));
        }
    }
}

fn wait_for(m: &Mpv, event: i32, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        while let Some(e) = m.next_event() {
            if e.event_id == event {
                return true;
            }
            if e.event_id == mpv::EVENT_END_FILE && event == mpv::EVENT_FILE_LOADED {
                return false;
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    false
}

fn worker(rx: Receiver<(String, f64)>, tx: Sender<Shot>, ctx: egui::Context) {
    let vf = format!("scale=w={WIDTH}:h=-2");
    let opts: Vec<(&str, &str)> = vec![
        ("vo", "null"),
        ("ao", "null"),
        ("aid", "no"),
        ("sid", "no"),
        ("pause", "yes"),
        ("idle", "yes"),
        ("keep-open", "always"),
        ("config", "no"),
        ("terminal", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("osc", "no"),
        ("resume-playback", "no"),
        ("hwdec", "no"),
        ("hr-seek", "no"),
        ("vd-lavc-threads", "2"),
        ("vf", &vf),
        ("screenshot-format", "png"),
        ("screenshot-png-compression", "1"),
    ];
    let Ok(m) = Mpv::new(&opts, Box::new(|| {})) else { return };
    let file: PathBuf = std::env::temp_dir().join(format!("mormiplayer-preview-{}.png", std::process::id()));
    let mut loaded = String::new();
    while let Ok(mut req) = rx.recv() {
        // only the newest request matters
        while let Ok(r) = rx.try_recv() {
            req = r;
        }
        let (path, time) = req;
        if path != loaded {
            loaded.clear();
            if m.command(&["loadfile", &path, "replace"]).is_err() || !wait_for(&m, mpv::EVENT_FILE_LOADED, Duration::from_secs(5)) {
                continue;
            }
            loaded = path.clone();
        }
        let t = format!("{time}");
        if m.command(&["seek", &t, "absolute+keyframes"]).is_err() {
            continue;
        }
        if !wait_for(&m, PLAYBACK_RESTART, Duration::from_secs(3)) {
            continue;
        }
        let f = file.to_string_lossy().into_owned();
        if m.command(&["screenshot-to-file", &f, "video"]).is_err() {
            continue;
        }
        if let Ok((w, h, rgba)) = read_png(&file) {
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let _ = tx.send(Shot { path, time, image });
            ctx.request_repaint();
        }
    }
    let _ = std::fs::remove_file(&file);
}
