//! The main window, laid out like MPC-HC: menu bar, video, seek bar, toolbar and status bar.
//! Menu names, order and default shortcuts follow MPC-HC (src/mpc-hc/mpc-hc.rc and
//! AppSettings.cpp in clsid2/mpc-hc); see docs/mpc-hc-parity.md.

use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

use eframe::{
    egui::{self, Color32, Key, Modifiers, Sense, Vec2},
    egui_glow,
};

use crate::{
    mpv::{self, Mpv, Track},
    remind, updater,
    video::{Shared, Video},
    Args,
};

pub const VIDEO_EXTS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "mov", "webm", "ts", "m2ts", "mts", "mpg", "mpeg", "vob", "ogv", "ogg", "ogm",
    "flv", "wmv", "asf", "3gp", "divx", "xvid", "rm", "rmvb", "mxf", "y4m", "h264", "h265", "hevc", "mp3",
    "flac", "m4a", "aac", "opus", "wav", "mka",
];
pub const SUB_EXTS: &[&str] = &["srt", "ass", "ssa", "sub", "idx", "vtt", "sup", "smi", "txt"];

const SEEK_STEP: f64 = 5.0; // MPC-HC's "medium" jump (Left/Right)
const SUB_DELAY_STEP: f64 = 0.5; // MPC-HC's default subtitle delay step, 500 ms (F1/F2)
const AUDIO_DELAY_STEP: f64 = 0.01;
const RATES: &[f64] = &[0.25, 0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0];

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Close,
    CheckNow,
    InstallUpdate,
    OpenReleasePage,
}

struct Dialog {
    title: String,
    text: String,
    buttons: Vec<(String, Act)>,
}

#[derive(Default)]
struct State {
    path: Option<PathBuf>,
    title: String,
    time: f64,
    duration: f64,
    paused: bool,
    idle: bool,
    volume: f64,
    mute: bool,
    speed: f64,
    sub_delay: f64,
    audio_delay: f64,
    sub_visible: bool,
    looping: bool,
    width: i64,
    height: i64,
    tracks: Vec<Track>,
}

pub struct Player {
    mpv: Arc<Mpv>,
    video: Shared,
    st: State,
    show_seek: bool,
    show_controls: bool,
    show_status: bool,
    on_top: bool,
    exit_after: bool,
    fullscreen: bool,
    osd: Option<(String, Instant)>,
    error: Option<String>,
    dialog: Option<Dialog>,
    update_rx: Option<mpsc::Receiver<updater::Msg>>,
    update_pending: Option<updater::Release>,
    remind: remind::Prefs,
    started: Instant,
    reminder_done: bool,
    seeking: Option<f64>,
    smoke: Option<f64>,
    smoke_loaded: bool,
    smoke_error: Option<String>,
    /// a file to open once the video output is ready (libmpv's vo needs the render context)
    pending_open: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    screenshot_asked: bool,
    shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    last_title: String,
}

impl Player {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Result<Player, Box<dyn std::error::Error + Send + Sync>> {
        // mpv calls this from its own threads, sometimes while the UI thread waits on mpv, so it
        // must never block: it only pokes a thread that asks egui for a repaint
        let ctx = cc.egui_ctx.clone();
        let (wtx, wrx) = mpsc::sync_channel::<()>(1);
        std::thread::Builder::new()
            .name("mpv-wakeup".into())
            .spawn(move || {
                while wrx.recv().is_ok() {
                    ctx.request_repaint();
                }
            })
            .ok();
        let wake = Box::new(move || {
            let _ = wtx.try_send(());
        });
        let smoke = args.smoke_test.is_some();
        let opts: Vec<(&str, &str)> = vec![
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            ("keep-open", "yes"), // stay on the last frame at the end, like MPC-HC
            ("idle", "yes"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("config", "no"),
            ("terminal", if smoke { "yes" } else { "no" }),
            ("msg-level", "all=warn"),
            ("ytdl", "no"),
            // subtitles: auto-load external files next to the video and in MPC-HC's default
            // sub folders (".;.\subtitles;.\subs"), detect the encoding
            ("sub-auto", "fuzzy"),
            ("sub-file-paths", "subtitles:Subtitles:subs:Subs"),
            ("sub-codepage", "auto"),
            ("audio-file-auto", "no"),
            ("volume-max", "200"),
            ("screenshot-directory", "~~desktop/"),
        ];
        let mpv = Arc::new(Mpv::new(&opts, wake).map_err(|e| format!("Could not start libmpv: {e}"))?);
        for (i, p) in ["track-list", "pause", "duration", "media-title", "idle-active", "dwidth", "dheight"].iter().enumerate() {
            mpv.observe(i as u64 + 1, p);
        }
        let video = Arc::new(Mutex::new(Video::new(mpv.clone(), cc.get_proc_address.clone())));
        if smoke {
            video.lock().unwrap().want_probe = true;
        }
        let mut p = Player {
            mpv,
            video,
            st: State { volume: 100.0, speed: 1.0, sub_visible: true, idle: true, ..Default::default() },
            show_seek: true,
            show_controls: true,
            show_status: true,
            on_top: false,
            exit_after: false,
            fullscreen: false,
            osd: None,
            error: None,
            dialog: None,
            update_rx: None,
            update_pending: None,
            remind: remind::load(),
            started: Instant::now(),
            reminder_done: smoke,
            seeking: None,
            smoke: args.smoke_test,
            smoke_loaded: false,
            smoke_error: None,
            pending_open: None,
            screenshot: args.screenshot,
            screenshot_asked: false,
            shot: Arc::default(),
            last_title: String::new(),
        };
        p.pending_open = args.file;
        Ok(p)
    }

    // ---------------------------------------------------------------- commands

    fn cmd(&mut self, args: &[&str]) {
        if let Err(e) = self.mpv.command(args) {
            self.set_osd(e);
        }
    }

    fn set_osd(&mut self, s: impl Into<String>) {
        self.osd = Some((s.into(), Instant::now()));
    }

    pub fn open(&mut self, path: &Path) {
        if !self.video.lock().unwrap().is_ready() {
            self.pending_open = Some(path.to_path_buf());
            return;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if SUB_EXTS.contains(&ext.as_str()) && !self.st.idle {
            self.load_subtitle(path);
            return;
        }
        self.error = None;
        let p = path.to_string_lossy().into_owned();
        self.cmd(&["loadfile", &p, "replace"]);
        self.mpv.set_flag("pause", false);
        self.st.path = Some(path.to_path_buf());
    }

    fn load_subtitle(&mut self, path: &Path) {
        let p = path.to_string_lossy().into_owned();
        self.cmd(&["sub-add", &p, "select"]);
        self.set_osd(format!("Subtitle: {}", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
    }

    fn open_dialog(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter("Media files", VIDEO_EXTS).add_filter("All files", &["*"]);
        if let Some(dir) = self.st.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        if let Some(f) = d.pick_file() {
            self.open(&f);
        }
    }

    fn subtitle_dialog(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter("Subtitles", SUB_EXTS).add_filter("All files", &["*"]);
        if let Some(dir) = self.st.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        if let Some(f) = d.pick_file() {
            self.load_subtitle(&f);
        }
    }

    fn play_pause(&mut self) {
        if self.st.idle {
            if let Some(p) = self.st.path.clone() {
                self.open(&p);
            } else {
                self.open_dialog();
            }
            return;
        }
        if self.mpv.get_flag("eof-reached") == Some(true) {
            self.cmd(&["seek", "0", "absolute"]);
        }
        self.mpv.set_flag("pause", !self.st.paused);
    }

    fn stop(&mut self) {
        // MPC-HC's Stop rewinds to the start and pauses, keeping the file open
        if !self.st.idle {
            self.mpv.set_flag("pause", true);
            self.cmd(&["seek", "0", "absolute", "exact"]);
            self.set_osd("Stop");
        }
    }

    fn close_file(&mut self) {
        self.cmd(&["stop"]);
        self.st.path = None;
    }

    fn seek_rel(&mut self, s: f64, keyframes: bool) {
        if !self.st.idle {
            let s = format!("{s}");
            self.cmd(&["seek", &s, if keyframes { "relative+keyframes" } else { "relative+exact" }]);
        }
    }

    fn set_volume(&mut self, v: f64) {
        let v = v.clamp(0.0, 100.0);
        self.mpv.set_f64("volume", v);
        self.st.volume = v;
        self.set_osd(format!("Volume: {v:.0}%"));
    }

    fn toggle_mute(&mut self) {
        let m = !self.st.mute;
        self.mpv.set_flag("mute", m);
        self.set_osd(if m { "Mute: on" } else { "Mute: off" });
    }

    fn set_speed(&mut self, s: f64) {
        self.mpv.set_f64("speed", s);
        self.set_osd(format!("Rate: {s:.2}x"));
    }

    fn step_rate(&mut self, up: bool) {
        let cur = self.st.speed;
        let next = if up { RATES.iter().find(|&&r| r > cur + 1e-6) } else { RATES.iter().rev().find(|&&r| r < cur - 1e-6) };
        if let Some(&r) = next {
            self.set_speed(r);
        }
    }

    fn add_sub_delay(&mut self, d: f64) {
        let v = self.st.sub_delay + d;
        self.mpv.set_f64("sub-delay", v);
        self.set_osd(format!("Subtitle delay: {:.0} ms", v * 1000.0));
    }

    fn add_audio_delay(&mut self, d: f64) {
        let v = self.st.audio_delay + d;
        self.mpv.set_f64("audio-delay", v);
        self.set_osd(format!("Audio delay: {:.0} ms", v * 1000.0));
    }

    fn select_track(&mut self, kind: &str, id: Option<i64>) {
        let prop = match kind {
            "audio" => "aid",
            "sub" => "sid",
            _ => "vid",
        };
        self.mpv.set_str(prop, &id.map_or("no".to_string(), |i| i.to_string()));
        let label = id
            .and_then(|i| self.st.tracks.iter().find(|t| t.kind == kind && t.id == i))
            .map_or("Off".to_string(), |t| t.label());
        self.set_osd(format!("{}: {label}", if kind == "audio" { "Audio" } else { "Subtitle" }));
    }

    /// Next/previous track of a kind, as MPC-HC's A / Shift+A and S / Shift+S. Subtitles cycle
    /// through "off" too.
    fn cycle_track(&mut self, kind: &str, forward: bool) {
        let list: Vec<i64> = self.st.tracks.iter().filter(|t| t.kind == kind).map(|t| t.id).collect();
        if list.is_empty() {
            return;
        }
        let mut options: Vec<Option<i64>> = list.into_iter().map(Some).collect();
        if kind == "sub" {
            options.push(None);
        }
        let cur = self.st.tracks.iter().find(|t| t.kind == kind && t.selected).map(|t| t.id);
        let i = options.iter().position(|o| *o == cur).unwrap_or(options.len() - 1);
        let n = options.len();
        let next = options[if forward { (i + 1) % n } else { (i + n - 1) % n }];
        self.select_track(kind, next);
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
    }

    fn zoom(&mut self, ctx: &egui::Context, factor: f32) {
        if self.st.width <= 0 || self.fullscreen {
            return;
        }
        let ppp = ctx.pixels_per_point();
        let extra = ctx.content_rect().size() - self.video_rect_size(ctx);
        let size = Vec2::new(self.st.width as f32, self.st.height as f32) * factor / ppp + extra;
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
    }

    fn video_rect_size(&self, ctx: &egui::Context) -> Vec2 {
        ctx.data(|d| d.get_temp::<Vec2>(egui::Id::unique("video-size"))).unwrap_or(Vec2::ZERO)
    }

    fn check_updates(&mut self) {
        let (tx, rx) = mpsc::channel();
        updater::check(tx);
        self.update_rx = Some(rx);
        self.set_osd("Checking for updates…");
    }

    fn dialog(&mut self, title: &str, text: impl Into<String>, buttons: &[(&str, Act)]) {
        self.dialog = Some(Dialog {
            title: title.into(),
            text: text.into(),
            buttons: buttons.iter().map(|(l, a)| (l.to_string(), *a)).collect(),
        });
    }

    fn run_act(&mut self, ctx: &egui::Context, a: Act) {
        self.dialog = None;
        match a {
            Act::Close => {}
            Act::CheckNow => self.check_updates(),
            Act::OpenReleasePage => {
                let page = self.update_pending.take().map_or(updater::PAGE.to_string(), |r| r.page);
                updater::open_page(&page);
            }
            Act::InstallUpdate => {
                if let Some(r) = &self.update_pending {
                    let (tx, rx) = mpsc::channel();
                    updater::download(r, tx);
                    self.update_rx = Some(rx);
                    self.set_osd(format!("Downloading mormiPlayer {}…", r.version));
                }
            }
        }
        ctx.request_repaint();
    }

    // ---------------------------------------------------------------- mpv state

    fn poll_mpv(&mut self) {
        let mut tracks_changed = false;
        while let Some(e) = self.mpv.next_event() {
            match e.event_id {
                mpv::EVENT_PROPERTY_CHANGE => {
                    let p = unsafe { &*(e.data as *const mpv::EventProperty) };
                    if unsafe { std::ffi::CStr::from_ptr(p.name) }.to_bytes() == b"track-list" {
                        tracks_changed = true;
                    }
                }
                mpv::EVENT_FILE_LOADED => {
                    tracks_changed = true;
                    self.smoke_loaded = true;
                }
                mpv::EVENT_END_FILE => {
                    let ef = unsafe { &*(e.data as *const mpv::EventEndFile) };
                    if ef.reason == mpv::END_FILE_REASON_ERROR {
                        let msg = format!("Cannot play this file: {}", self.mpv.error(ef.error));
                        self.smoke_error = Some(msg.clone());
                        self.error = Some(msg);
                    }
                }
                mpv::EVENT_SHUTDOWN => {}
                _ => {}
            }
        }
        let m = &self.mpv;
        self.st.idle = m.get_flag("idle-active").unwrap_or(true);
        self.st.paused = m.get_flag("pause").unwrap_or(false);
        self.st.time = m.get_f64("time-pos").unwrap_or(0.0);
        self.st.duration = m.get_f64("duration").unwrap_or(0.0);
        self.st.volume = m.get_f64("volume").unwrap_or(100.0);
        self.st.mute = m.get_flag("mute").unwrap_or(false);
        self.st.speed = m.get_f64("speed").unwrap_or(1.0);
        self.st.sub_delay = m.get_f64("sub-delay").unwrap_or(0.0);
        self.st.audio_delay = m.get_f64("audio-delay").unwrap_or(0.0);
        self.st.sub_visible = m.get_flag("sub-visibility").unwrap_or(true);
        self.st.looping = m.get_str("loop-file").is_some_and(|s| s != "no");
        self.st.width = m.get_i64("dwidth").unwrap_or(0);
        self.st.height = m.get_i64("dheight").unwrap_or(0);
        self.st.title = if self.st.idle { String::new() } else { m.get_str("media-title").unwrap_or_default() };
        if tracks_changed {
            self.st.tracks = m.tracks();
        }
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.update_rx else { return };
        let Ok(msg) = rx.try_recv() else { return };
        self.update_rx = None;
        self.osd = None;
        match msg {
            updater::Msg::UpToDate => {
                self.dialog("Check for Updates", format!("mormiPlayer {} is the latest version.", updater::VERSION), &[("OK", Act::Close)])
            }
            updater::Msg::Failed(e) => self.dialog("Check for Updates", format!("The update did not work.\n\n{e}"), &[("OK", Act::Close)]),
            updater::Msg::Available(rel) => {
                let mut notes: String = rel.notes.chars().take(800).collect();
                if notes.len() < rel.notes.len() {
                    notes.push('…');
                }
                let head = format!("mormiPlayer {} is available (you have {}).\n\n{notes}", rel.version, updater::VERSION);
                let can = rel.asset.is_some() && rel.sums_url.is_some() && updater::can_install();
                self.update_pending = Some(rel);
                if can {
                    self.dialog(
                        "Check for Updates",
                        head,
                        &[("Download and Install", Act::InstallUpdate), ("Release Page", Act::OpenReleasePage), ("Not Now", Act::Close)],
                    );
                } else {
                    self.dialog("Check for Updates", head, &[("Open Release Page", Act::OpenReleasePage), ("Not Now", Act::Close)]);
                }
            }
            updater::Msg::Downloaded(pkg) => match updater::install(&pkg) {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.dialog("Check for Updates", format!("The update could not be installed.\n\n{e}"), &[("OK", Act::Close)]),
            },
        }
    }

    fn smoke_test(&mut self, ctx: &egui::Context) {
        let Some(secs) = self.smoke else { return };
        ctx.request_repaint_after(Duration::from_millis(50));
        let elapsed = self.started.elapsed().as_secs_f64();
        let failed = self.smoke_error.is_some();
        if elapsed < secs && !failed {
            return;
        }
        if let Some(path) = self.screenshot.clone() {
            if !self.screenshot_asked {
                self.screenshot_asked = true;
                let slot = self.shot.clone();
                let c = ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    *slot.lock().unwrap() = Some(img);
                    c.request_repaint();
                })));
                return;
            }
            let img = self.shot.lock().unwrap().take();
            let Some(img) = img else {
                if elapsed < secs + 5.0 {
                    return;
                }
                eprintln!("no screenshot arrived");
                self.screenshot = None;
                return;
            };
            if let Err(e) = save_png(&path, &img) {
                eprintln!("screenshot: {e}");
            }
            self.screenshot = None;
        }
        let v = self.video.lock().unwrap();
        let tracks: Vec<serde_json::Value> = self
            .st
            .tracks
            .iter()
            .map(|t| serde_json::json!({"id": t.id, "type": t.kind, "label": t.label(), "selected": t.selected}))
            .collect();
        let ok = self.smoke_loaded && !failed && self.st.time > 0.0 && v.stats.frames > 0 && v.stats.error.is_none();
        let out = serde_json::json!({
            "ok": ok,
            "version": updater::VERSION,
            "file_loaded": self.smoke_loaded,
            "time_pos": self.st.time,
            "duration": self.st.duration,
            "width": self.st.width,
            "height": self.st.height,
            "video_codec": self.mpv.get_str("video-codec"),
            "hwdec": self.mpv.get_str("hwdec-current"),
            "libmpv": self.mpv.lib_path().display().to_string(),
            "mpv_version": self.mpv.get_str("mpv-version"),
            "ffmpeg_version": self.mpv.get_str("ffmpeg-version"),
            "frames_rendered": v.stats.frames,
            "center_pixel": v.stats.probe,
            "render_error": v.stats.error,
            "error": self.smoke_error,
            "tracks": tracks,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        std::process::exit(if ok { 0 } else { 1 });
    }

    // ---------------------------------------------------------------- input

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.dialog.is_some() {
            return;
        }
        let cmd = Modifiers::COMMAND; // Ctrl in MPC-HC, Cmd on macOS
        let shift = Modifiers::SHIFT;
        let alt = Modifiers::ALT;
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        // most specific first: consume_key ignores modifiers that are not asked for
        if k(cmd | shift, Key::ArrowRight) || k(cmd, Key::ArrowRight) {
            self.cmd(&["frame-step"]);
        }
        if k(cmd, Key::ArrowLeft) {
            self.cmd(&["frame-back-step"]);
        }
        if k(shift, Key::ArrowRight) {
            self.seek_rel(SEEK_STEP, true);
        }
        if k(shift, Key::ArrowLeft) {
            self.seek_rel(-SEEK_STEP, true);
        }
        if k(Modifiers::NONE, Key::ArrowRight) {
            self.seek_rel(SEEK_STEP, false);
        }
        if k(Modifiers::NONE, Key::ArrowLeft) {
            self.seek_rel(-SEEK_STEP, false);
        }
        if k(cmd, Key::ArrowUp) {
            self.step_rate(true);
        }
        if k(cmd, Key::ArrowDown) {
            self.step_rate(false);
        }
        if k(Modifiers::NONE, Key::ArrowUp) {
            self.set_volume(self.st.volume + 5.0);
        }
        if k(Modifiers::NONE, Key::ArrowDown) {
            self.set_volume(self.st.volume - 5.0);
        }
        if k(Modifiers::NONE, Key::Space) {
            self.play_pause();
        }
        if k(Modifiers::NONE, Key::Period) {
            self.stop();
        }
        if k(Modifiers::NONE, Key::Home) {
            self.cmd(&["seek", "0", "absolute"]);
        }
        if k(alt, Key::Enter) || k(Modifiers::NONE, Key::F11) {
            self.toggle_fullscreen(ctx);
        }
        if self.fullscreen && k(Modifiers::NONE, Key::Escape) {
            self.toggle_fullscreen(ctx);
        }
        if k(cmd, Key::O) {
            self.open_dialog();
        }
        if k(cmd, Key::L) {
            self.subtitle_dialog();
        }
        if k(cmd, Key::C) {
            self.close_file();
        }
        if k(alt, Key::X) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if k(cmd, Key::M) {
            self.toggle_mute();
        }
        if k(cmd, Key::R) {
            self.set_speed(1.0);
        }
        if k(cmd, Key::A) {
            self.on_top = !self.on_top;
            self.apply_on_top(ctx);
        }
        if k(shift, Key::A) {
            self.cycle_track("audio", false);
        } else if k(Modifiers::NONE, Key::A) {
            self.cycle_track("audio", true);
        }
        if k(shift, Key::S) {
            self.cycle_track("sub", false);
        } else if k(Modifiers::NONE, Key::S) {
            self.cycle_track("sub", true);
        }
        if k(Modifiers::NONE, Key::W) {
            self.mpv.set_flag("sub-visibility", !self.st.sub_visible);
            self.set_osd(if self.st.sub_visible { "Subtitles: off" } else { "Subtitles: on" });
        }
        if k(Modifiers::NONE, Key::F1) {
            self.add_sub_delay(-SUB_DELAY_STEP);
        }
        if k(Modifiers::NONE, Key::F2) {
            self.add_sub_delay(SUB_DELAY_STEP);
        }
        if k(Modifiers::NONE, Key::Plus) || k(Modifiers::NONE, Key::Equals) {
            self.add_audio_delay(AUDIO_DELAY_STEP);
        }
        if k(Modifiers::NONE, Key::Minus) {
            self.add_audio_delay(-AUDIO_DELAY_STEP);
        }
        if k(Modifiers::NONE, Key::PageDown) {
            self.cmd(&["add", "chapter", "1"]);
        }
        if k(Modifiers::NONE, Key::PageUp) {
            self.cmd(&["add", "chapter", "-1"]);
        }
        if k(alt, Key::Num1) {
            self.zoom(ctx, 0.5);
        }
        if k(alt, Key::Num2) {
            self.zoom(ctx, 1.0);
        }
        if k(alt, Key::Num3) {
            self.zoom(ctx, 2.0);
        }
        if k(cmd, Key::Num1) {
            self.show_seek = !self.show_seek;
        }
        if k(cmd, Key::Num2) {
            self.show_controls = !self.show_controls;
        }
        if k(cmd, Key::Num5) {
            self.show_status = !self.show_status;
        }
        if k(Modifiers::NONE, Key::OpenBracket) {
            self.cmd(&["ab-loop"]);
        }
    }

    fn apply_on_top(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
    }

    fn dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        // a video first, then any subtitle that came with it
        let (subs, media): (Vec<_>, Vec<_>) = files.into_iter().partition(|p| {
            SUB_EXTS.contains(&p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str())
        });
        if let Some(m) = media.first() {
            self.open(m);
            for extra in &media[1..] {
                let p = extra.to_string_lossy().into_owned();
                self.cmd(&["loadfile", &p, "append"]);
            }
        }
        for s in subs {
            self.load_subtitle(&s);
        }
    }

    // ---------------------------------------------------------------- drawing

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let sc = |s: &str| if cfg!(target_os = "macos") { s.replace("Ctrl+", "⌘").replace("Alt+", "⌥") } else { s.to_string() };
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add(egui::Button::new("Open File…").shortcut_text(sc("Ctrl+O"))).clicked() {
                    self.open_dialog();
                }
                ui.add_enabled(false, egui::Button::new("Open DVD/BD…"));
                ui.add_enabled(false, egui::Button::new("Recent Files"));
                if ui.add_enabled(!self.st.idle, egui::Button::new("Close").shortcut_text(sc("Ctrl+C"))).clicked() {
                    self.close_file();
                }
                ui.separator();
                if ui.add_enabled(!self.st.idle, egui::Button::new("Save Image").shortcut_text(sc("Alt+I"))).clicked() {
                    self.cmd(&["screenshot", "video"]);
                    self.set_osd("Image saved to the Desktop");
                }
                ui.separator();
                ui.menu_button("Subtitles", |ui| {
                    if ui.add_enabled(!self.st.idle, egui::Button::new("Load Subtitles…").shortcut_text(sc("Ctrl+L"))).clicked() {
                        self.subtitle_dialog();
                    }
                });
                ui.separator();
                if ui.add_enabled(!self.st.idle, egui::Button::new("Properties")).clicked() {
                    let t = self.properties();
                    self.dialog("Properties", t, &[("OK", Act::Close)]);
                }
                ui.separator();
                if ui.add(egui::Button::new("Exit").shortcut_text(sc("Alt+X"))).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.show_seek, "Seek Bar");
                ui.checkbox(&mut self.show_controls, "Controls");
                ui.checkbox(&mut self.show_status, "Status");
                ui.separator();
                if ui.add(egui::Button::new("Full Screen").shortcut_text(sc("Alt+Enter"))).clicked() {
                    self.toggle_fullscreen(&ctx);
                }
                ui.menu_button("Zoom", |ui| {
                    for (label, f, key) in [("50%", 0.5, "Alt+1"), ("100%", 1.0, "Alt+2"), ("200%", 2.0, "Alt+3")] {
                        if ui.add(egui::Button::new(label).shortcut_text(sc(key))).clicked() {
                            self.zoom(&ctx, f);
                        }
                    }
                });
                ui.menu_button("Video Frame", |ui| {
                    ui.menu_button("Aspect Ratio", |ui| {
                        for (label, v) in [("Default (DAR)", "no"), ("4:3", "4:3"), ("5:4", "5:4"), ("16:9", "16:9"), ("2.35:1", "2.35:1"), ("1.85:1", "1.85:1")] {
                            if ui.button(label).clicked() {
                                self.mpv.set_str("video-aspect-override", v);
                                self.set_osd(format!("Aspect ratio: {label}"));
                            }
                        }
                    });
                    if ui.button("Rotate Clockwise").clicked() {
                        self.cmd(&["cycle-values", "video-rotate", "90", "180", "270", "0"]);
                    }
                    if ui.button("Reset").clicked() {
                        self.mpv.set_str("video-aspect-override", "no");
                        self.mpv.set_str("video-rotate", "0");
                    }
                });
                ui.separator();
                if ui.checkbox(&mut self.on_top, "On Top (Always)").changed() {
                    self.apply_on_top(&ctx);
                }
            });
            ui.menu_button("Play", |ui| {
                if ui.add(egui::Button::new(if self.st.paused || self.st.idle { "Play" } else { "Pause" }).shortcut_text("Space")).clicked() {
                    self.play_pause();
                }
                if ui.add_enabled(!self.st.idle, egui::Button::new("Stop").shortcut_text(".")).clicked() {
                    self.stop();
                }
                if ui.add_enabled(!self.st.idle, egui::Button::new("Frame Step").shortcut_text(sc("Ctrl+Right"))).clicked() {
                    self.cmd(&["frame-step"]);
                }
                if ui.add_enabled(!self.st.idle, egui::Button::new("Frame Step Back").shortcut_text(sc("Ctrl+Left"))).clicked() {
                    self.cmd(&["frame-back-step"]);
                }
                ui.menu_button("Repeat", |ui| {
                    let mut l = self.st.looping;
                    if ui.checkbox(&mut l, "Repeat File").changed() {
                        self.mpv.set_str("loop-file", if l { "inf" } else { "no" });
                    }
                    if ui.add(egui::Button::new("A-B Loop (Set / Clear)").shortcut_text("[")).clicked() {
                        self.cmd(&["ab-loop"]);
                    }
                });
                ui.separator();
                ui.menu_button("Playback Rate", |ui| {
                    for &r in RATES {
                        if ui.radio((self.st.speed - r).abs() < 1e-6, format!("{r:.2} x")).clicked() {
                            self.set_speed(r);
                        }
                    }
                });
                if ui.add(egui::Button::new("Decrease Rate").shortcut_text(sc("Ctrl+Down"))).clicked() {
                    self.step_rate(false);
                }
                if ui.add(egui::Button::new("Increase Rate").shortcut_text(sc("Ctrl+Up"))).clicked() {
                    self.step_rate(true);
                }
                if ui.add(egui::Button::new("Reset Rate").shortcut_text(sc("Ctrl+R"))).clicked() {
                    self.set_speed(1.0);
                }
                ui.separator();
                ui.menu_button("Audio Track", |ui| self.track_menu(ui, "audio"));
                ui.menu_button("Subtitle Track", |ui| self.track_menu(ui, "sub"));
                ui.menu_button("Video Track", |ui| self.track_menu(ui, "video"));
                ui.separator();
                ui.menu_button("Volume", |ui| {
                    if ui.add(egui::Button::new("Up").shortcut_text("Up")).clicked() {
                        self.set_volume(self.st.volume + 5.0);
                    }
                    if ui.add(egui::Button::new("Down").shortcut_text("Down")).clicked() {
                        self.set_volume(self.st.volume - 5.0);
                    }
                    if ui.add(egui::Button::new(if self.st.mute { "Unmute" } else { "Mute" }).shortcut_text(sc("Ctrl+M"))).clicked() {
                        self.toggle_mute();
                    }
                });
                ui.menu_button("After Playback", |ui| {
                    if ui.radio(!self.exit_after, "Do Nothing").clicked() {
                        self.exit_after = false;
                    }
                    if ui.radio(self.exit_after, "Exit").clicked() {
                        self.exit_after = true;
                    }
                });
            });
            ui.menu_button("Navigate", |ui| {
                if ui.add_enabled(!self.st.idle, egui::Button::new("Previous").shortcut_text("PgUp")).clicked() {
                    self.cmd(&["add", "chapter", "-1"]);
                }
                if ui.add_enabled(!self.st.idle, egui::Button::new("Next").shortcut_text("PgDn")).clicked() {
                    self.cmd(&["add", "chapter", "1"]);
                }
                ui.add_enabled(false, egui::Button::new("Go To…").shortcut_text(sc("Ctrl+G")));
            });
            ui.menu_button("Favorites", |ui| {
                ui.add_enabled(false, egui::Button::new("Add to Favorites…"));
                ui.add_enabled(false, egui::Button::new("Organize Favorites…"));
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Home Page").clicked() {
                    updater::open_page("https://github.com/mormitech/mormiPlayer");
                }
                if ui.button("Check for Updates…").clicked() {
                    self.check_updates();
                }
                let mut r = self.remind.remind;
                if ui.checkbox(&mut r, "Remind Me to Check Weekly").changed() {
                    self.remind = remind::set(r);
                }
                ui.separator();
                if ui.button("About mormiPlayer").clicked() {
                    self.dialog(
                        "About mormiPlayer",
                        format!(
                            "mormiPlayer {}\n\nAn open-source video player for Linux, macOS and Windows that carries on\nMPC-HC (Media Player Classic - Home Cinema).\n\nPlayback by libmpv and FFmpeg. GPL-3.0-or-later.\n\n{}",
                            updater::VERSION,
                            self.mpv.get_str("mpv-version").unwrap_or_default()
                        ),
                        &[("OK", Act::Close)],
                    );
                }
            });
        });
    }

    fn track_menu(&mut self, ui: &mut egui::Ui, kind: &str) {
        let list: Vec<Track> = self.st.tracks.iter().filter(|t| t.kind == kind).cloned().collect();
        if kind == "sub" {
            let none_sel = !list.iter().any(|t| t.selected);
            if ui.radio(none_sel, "Off").clicked() {
                self.select_track("sub", None);
            }
        }
        if list.is_empty() && kind != "sub" {
            ui.add_enabled(false, egui::Button::new("No tracks"));
        }
        for t in list {
            if ui.radio(t.selected, t.label()).clicked() {
                self.select_track(kind, Some(t.id));
            }
        }
        if kind == "sub" {
            ui.separator();
            let mut v = self.st.sub_visible;
            if ui.checkbox(&mut v, "Show Subtitles").changed() {
                self.mpv.set_flag("sub-visibility", v);
            }
            if ui.add_enabled(!self.st.idle, egui::Button::new("Load Subtitles…")).clicked() {
                self.subtitle_dialog();
            }
            let mut ov = self.mpv.get_str("sub-ass-override").is_some_and(|s| s == "force");
            if ui.checkbox(&mut ov, "Override All Styles").changed() {
                self.mpv.set_str("sub-ass-override", if ov { "force" } else { "yes" });
            }
            ui.label(format!("Delay: {:.0} ms  (F1 / F2)", self.st.sub_delay * 1000.0));
        }
    }

    fn properties(&self) -> String {
        let g = |p: &str| self.mpv.get_str(p).unwrap_or_else(|| "-".into());
        format!(
            "File: {}\nFormat: {}\nDuration: {}\nVideo: {} {}x{} @ {} fps\nHardware decoding: {}\nAudio: {} {} Hz, {} channels\n\nTracks:\n{}",
            g("path"),
            g("file-format"),
            fmt_time(self.st.duration),
            g("video-codec"),
            self.st.width,
            self.st.height,
            g("container-fps"),
            g("hwdec-current"),
            g("audio-codec-name"),
            g("audio-params/samplerate"),
            g("audio-params/channel-count"),
            self.st.tracks.iter().map(|t| format!("  {} #{}: {}", t.kind, t.id, t.label())).collect::<Vec<_>>().join("\n")
        )
    }

    fn seek_bar(&mut self, ui: &mut egui::Ui) {
        let h = 16.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
        let p = ui.painter();
        let track = rect.shrink2(Vec2::new(2.0, 5.0));
        p.rect_filled(track, 2.0, ui.visuals().extreme_bg_color);
        p.rect_stroke(track, 2.0, ui.visuals().widgets.inactive.bg_stroke, egui::StrokeKind::Inside);
        let dur = self.st.duration;
        if dur > 0.0 {
            let shown = self.seeking.unwrap_or(self.st.time);
            let x = track.left() + (shown / dur).clamp(0.0, 1.0) as f32 * track.width();
            let fill = egui::Rect::from_min_max(track.min, egui::pos2(x, track.max.y));
            p.rect_filled(fill, 2.0, ui.visuals().selection.bg_fill);
            let thumb = egui::Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::new(8.0, h));
            p.rect_filled(thumb, 2.0, ui.visuals().widgets.active.bg_fill);
            if let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos()) {
                let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64 * dur;
                if resp.hovered() || resp.dragged() {
                    resp.clone().on_hover_text_at_pointer(fmt_time(t));
                }
                if resp.dragged() || resp.drag_started() {
                    self.seeking = Some(t);
                    let s = format!("{t}");
                    self.cmd(&["seek", &s, "absolute+keyframes"]);
                }
                if resp.clicked() || resp.drag_stopped() {
                    self.seeking = None;
                    let s = format!("{t}");
                    self.cmd(&["seek", &s, "absolute+exact"]);
                }
            }
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let idle = self.st.idle;
            let btn = |ui: &mut egui::Ui, icon: Icon, tip: &str, enabled: bool| {
                let r = ui.add_enabled(enabled, egui::Button::new("").min_size(Vec2::new(30.0, 24.0))).on_hover_text(tip);
                let color = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
                draw_icon(ui.painter(), r.rect, icon, color);
                r.clicked()
            };
            if btn(ui, Icon::Play, "Play", true) && (self.st.paused || idle) {
                self.play_pause();
            }
            if btn(ui, Icon::Pause, "Pause", !idle) && !self.st.paused {
                self.play_pause();
            }
            if btn(ui, Icon::Stop, "Stop", !idle) {
                self.stop();
            }
            ui.separator();
            if btn(ui, Icon::Prev, "Previous", !idle) {
                self.cmd(&["add", "chapter", "-1"]);
            }
            if btn(ui, Icon::Rewind, "Rewind 5 s", !idle) {
                self.seek_rel(-SEEK_STEP, false);
            }
            if btn(ui, Icon::Forward, "Forward 5 s", !idle) {
                self.seek_rel(SEEK_STEP, false);
            }
            if btn(ui, Icon::Next, "Next", !idle) {
                self.cmd(&["add", "chapter", "1"]);
            }
            ui.separator();
            if btn(ui, Icon::FrameStep, "Frame Step", !idle) {
                self.cmd(&["frame-step"]);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut v = self.st.volume;
                if ui.add(egui::Slider::new(&mut v, 0.0..=100.0).show_value(false)).changed() {
                    self.set_volume(v);
                }
                let (r, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
                draw_icon(ui.painter(), r, if self.st.mute { Icon::Muted } else { Icon::Speaker }, ui.visuals().text_color());
                if resp.on_hover_text("Mute").clicked() {
                    self.toggle_mute();
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let state = if self.error.is_some() {
                "Error"
            } else if self.st.idle {
                if self.st.path.is_some() { "Stopped" } else { "No file" }
            } else if self.st.paused {
                "Paused"
            } else {
                "Playing"
            };
            ui.label(state);
            if !self.st.idle && (self.st.speed - 1.0).abs() > 1e-6 {
                ui.label(format!("[{:.2}x]", self.st.speed));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.st.idle {
                    ui.label(format!("{} / {}", fmt_time(self.st.time), fmt_time(self.st.duration)));
                }
            });
        });
    }

    fn video_area(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let ctx = ui.ctx().clone();
        let size = rect.size();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("video-size"), size));
        let resp = ui.allocate_rect(rect, Sense::click());
        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);

        // always painted: the first call creates mpv's render context
        let video = self.video.clone();
        let idle = self.st.idle;
        let cb = egui_glow::CallbackFn::new(move |info, painter| {
            let vp = info.viewport_in_pixels();
            video.lock().unwrap().paint(painter.gl(), vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px, !idle);
        });
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(cb) });
        if idle {
            let msg = self.error.clone().unwrap_or_else(|| "mormiPlayer\n\nOpen a file with File → Open, or drop one here".into());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                msg,
                egui::FontId::proportional(16.0),
                Color32::from_gray(150),
            );
        }
        if let Some(e) = self.video.lock().unwrap().stats.error.clone() {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(14.0), Color32::LIGHT_RED);
        }

        // OSD, top left of the video like MPC-HC's
        if let Some((text, at)) = &self.osd {
            let age = at.elapsed().as_secs_f32();
            if age < 2.0 {
                let pos = rect.left_top() + Vec2::new(12.0, 10.0);
                let font = egui::FontId::proportional(18.0);
                ui.painter().text(pos + Vec2::splat(1.5), egui::Align2::LEFT_TOP, text, font.clone(), Color32::BLACK);
                ui.painter().text(pos, egui::Align2::LEFT_TOP, text, font, Color32::WHITE);
                ctx.request_repaint_after(Duration::from_millis(100));
            } else {
                self.osd = None;
            }
        }

        if resp.double_clicked() {
            self.toggle_fullscreen(&ctx);
        } else if resp.clicked() && !self.st.idle {
            self.play_pause();
        }
        if resp.hovered() {
            let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.5 {
                self.set_volume(self.st.volume + if scroll > 0.0 { 5.0 } else { -5.0 });
            }
        }
    }

    fn draw_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.dialog else { return };
        let mut chosen = None;
        let resp = egui::Modal::new(egui::Id::unique("dialog")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.heading(&d.title);
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| ui.label(&d.text));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (label, act) in &d.buttons {
                    if ui.button(label).clicked() {
                        chosen = Some(*act);
                    }
                }
            });
        });
        if resp.should_close() && chosen.is_none() {
            chosen = Some(Act::Close);
        }
        if let Some(a) = chosen {
            self.run_act(ctx, a);
        }
    }
}

impl eframe::App for Player {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let was_idle = self.st.idle;
        self.poll_mpv();
        if self.pending_open.is_some() && self.video.lock().unwrap().is_ready() {
            let f = self.pending_open.take().unwrap();
            self.open(&f);
        } else if self.pending_open.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        self.poll_updates(&ctx);
        self.smoke_test(&ctx);
        if self.exit_after && !was_idle && self.mpv.get_flag("eof-reached") == Some(true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if !self.reminder_done && self.started.elapsed() > Duration::from_secs(2) {
            self.reminder_done = true;
            let mut p = remind::load();
            if remind::due(p, remind::now()) {
                p.asked = remind::now();
                remind::save(p);
                self.dialog(
                    "Check for Updates",
                    "mormiPlayer does not go online by itself. Ask GitHub now whether there is a newer version?",
                    &[("Check Now", Act::CheckNow), ("Not Now", Act::Close)],
                );
            }
        } else if !self.reminder_done {
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        self.dropped_files(&ctx);
        self.shortcuts(&ctx);

        let title = match &self.st.title {
            t if t.is_empty() => "mormiPlayer".to_string(),
            t => format!("{t} - mormiPlayer"),
        };
        if title != self.last_title {
            // only on change: every viewport command makes eframe paint again
            self.last_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        if let Some(fs) = ctx.input(|i| i.viewport().fullscreen) {
            self.fullscreen = fs;
        }

        // in full screen the bars hide and come back when the mouse is near the bottom / top
        let (near_top, near_bottom) = ctx.input(|i| {
            let r = i.content_rect();
            i.pointer.hover_pos().map_or((false, false), |p| (p.y < r.top() + 40.0, p.y > r.bottom() - 90.0))
        });
        let show_menu = !self.fullscreen || near_top;
        let show_bottom = !self.fullscreen || near_bottom;

        if show_menu {
            egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        }
        if show_bottom && (self.show_seek || self.show_controls || self.show_status) {
            egui::Panel::bottom("bottom").show(ui, |ui| {
                ui.add_space(3.0);
                if self.show_seek {
                    self.seek_bar(ui);
                }
                if self.show_controls {
                    self.controls(ui);
                }
                if self.show_status {
                    ui.separator();
                    self.status_bar(ui);
                }
                ui.add_space(2.0);
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| self.video_area(ui));
        self.draw_dialog(&ctx);

        if !self.st.idle && !self.st.paused {
            ctx.request_repaint_after(Duration::from_millis(250)); // keeps the clock moving
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.video.lock().unwrap().destroy(gl);
        }
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    Rewind,
    Forward,
    FrameStep,
    Speaker,
    Muted,
}

/// Toolbar icons drawn as shapes, so they look the same on every system and font.
fn draw_icon(p: &egui::Painter, rect: egui::Rect, icon: Icon, color: Color32) {
    use egui::{pos2, Shape, Stroke};
    let c = rect.center();
    let s = 5.5; // half size
    let tri = |x0: f32, x1: f32| {
        Shape::convex_polygon(vec![pos2(x0, c.y - s), pos2(x1, c.y), pos2(x0, c.y + s)], color, Stroke::NONE)
    };
    let bar = |x: f32, w: f32| egui::Rect::from_min_max(pos2(x, c.y - s), pos2(x + w, c.y + s));
    match icon {
        Icon::Play => {
            p.add(tri(c.x - s * 0.7, c.x + s));
        }
        Icon::Pause => {
            p.rect_filled(bar(c.x - s * 0.8, 3.5), 0.0, color);
            p.rect_filled(bar(c.x + s * 0.8 - 3.5, 3.5), 0.0, color);
        }
        Icon::Stop => {
            p.rect_filled(egui::Rect::from_center_size(c, Vec2::splat(s * 1.8)), 0.0, color);
        }
        Icon::Next | Icon::FrameStep => {
            p.add(tri(c.x - s, c.x + s * 0.6));
            p.rect_filled(bar(c.x + s * 0.6, 2.5), 0.0, color);
        }
        Icon::Prev => {
            p.rect_filled(bar(c.x - s * 0.6 - 2.5, 2.5), 0.0, color);
            p.add(Shape::convex_polygon(vec![pos2(c.x + s, c.y - s), pos2(c.x + s, c.y + s), pos2(c.x - s * 0.6, c.y)], color, Stroke::NONE));
        }
        Icon::Forward => {
            p.add(tri(c.x - s, c.x));
            p.add(tri(c.x, c.x + s));
        }
        Icon::Rewind => {
            for x in [c.x, c.x + s] {
                p.add(Shape::convex_polygon(vec![pos2(x, c.y - s), pos2(x, c.y + s), pos2(x - s, c.y)], color, Stroke::NONE));
            }
        }
        Icon::Speaker | Icon::Muted => {
            let l = c.x - s;
            p.add(Shape::convex_polygon(
                vec![pos2(l, c.y - 2.5), pos2(l + 3.5, c.y - 2.5), pos2(l + 7.5, c.y - s), pos2(l + 7.5, c.y + s), pos2(l + 3.5, c.y + 2.5), pos2(l, c.y + 2.5)],
                color,
                Stroke::NONE,
            ));
            let st = Stroke::new(1.5, color);
            if matches!(icon, Icon::Muted) {
                p.line_segment([pos2(c.x + 3.0, c.y - 3.0), pos2(c.x + 8.0, c.y + 3.0)], st);
                p.line_segment([pos2(c.x + 3.0, c.y + 3.0), pos2(c.x + 8.0, c.y - 3.0)], st);
            } else {
                p.line_segment([pos2(c.x + 4.0, c.y - 3.0), pos2(c.x + 4.0, c.y + 3.0)], st);
                p.line_segment([pos2(c.x + 7.0, c.y - 5.0), pos2(c.x + 7.0, c.y + 5.0)], st);
            }
        }
    }
}

fn save_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), img.resolution()[0] as u32, img.resolution()[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
    w.write_image_data(&bytes).map_err(|e| e.to_string())
}

pub fn fmt_time(t: f64) -> String {
    let t = t.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times() {
        assert_eq!(fmt_time(0.0), "00:00:00");
        assert_eq!(fmt_time(3725.9), "01:02:05");
    }
}
