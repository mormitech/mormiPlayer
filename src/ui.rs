//! The main window, laid out like MPC-HC: menu bar, video, seek bar, toolbar and status bar.
//! Menu names, order and default shortcuts follow MPC-HC (src/mpc-hc/mpc-hc.rc and
//! AppSettings.cpp in clsid2/mpc-hc); see docs/mpc-hc-parity.md.

use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use eframe::{
    egui::{self, Color32, Key, Modifiers, Sense, Vec2},
    egui_glow,
};

#[path = "options.rs"]
mod options;

use crate::{
    cmdline, instance, look,
    folder,
    mpv::{self, Mpv, Track},
    remind,
    settings::Settings,
    updater,
    video::{Shared, Video},
    Args,
};

pub const VIDEO_EXTS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "mov", "webm", "ts", "m2ts", "mts", "mpg", "mpeg", "vob", "ogv", "ogg", "ogm",
    "flv", "wmv", "asf", "3gp", "divx", "xvid", "rm", "rmvb", "mxf", "y4m", "h264", "h265", "hevc", "mp3",
    "flac", "m4a", "aac", "opus", "wav", "mka", "mk3d", "3g2", "oga", "ac3", "dts", "wma", "m3u", "m3u8", "pls",
];
pub const SUB_EXTS: &[&str] = &["srt", "ass", "ssa", "sub", "idx", "vtt", "sup", "smi", "txt", "lrc"];
pub const AUDIO_EXTS: &[&str] = &["mka", "ac3", "eac3", "dts", "aac", "m4a", "mp3", "flac", "opus", "ogg", "wav", "thd"];

/// MPC-BE's three jump sizes (Options → Tweaks)
#[derive(Clone, Copy)]
enum Jump {
    Small,
    Medium,
    Large,
}
const SUB_DELAY_STEP: f64 = 0.5; // MPC-HC's default subtitle delay step, 500 ms (F1/F2)
const AUDIO_DELAY_STEP: f64 = 0.01;
const NORMALIZE: &str = "@norm:lavfi=[dynaudnorm]";
const RATES: &[f64] = &[0.25, 0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0, 6.0, 8.0];
const WEB_HEIGHTS: &[(u32, &str)] = &[(0, "Best"), (2160, "2160p"), (1440, "1440p"), (1080, "1080p"), (720, "720p"), (480, "480p")];
const ASPECTS: &[(&str, &str)] = &[("Default (DAR)", "no"), ("4:3", "4:3"), ("5:4", "5:4"), ("16:9", "16:9"), ("2.35:1", "2.35:1"), ("1.85:1", "1.85:1")];

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Close,
    CheckNow,
    InstallUpdate,
    OpenReleasePage,
    Trash,
}

/// MPC-HC's Open dialog (Ctrl+O): a file or URL, and an optional dub (audio) file.
struct OpenDlg {
    target: String,
    dub: String,
    focus: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum OnTop {
    Default,
    Always,
    WhilePlaying,
    WhilePlayingVideo,
}

/// The Go To dialog (MPC-HC's GoToDlg): a time or a frame number.
struct GoTo {
    time: String,
    frame: String,
    error: Option<String>,
    focus: bool,
}

/// Menu shortcut text: MPC-HC's Ctrl/Alt become ⌘/⌥ on macOS.
fn sc(s: &str) -> String {
    if cfg!(target_os = "macos") {
        s.replace("Ctrl+", "⌘").replace("Alt+", "⌥")
    } else {
        s.to_string()
    }
}

/// Parses MPC-HC Go To times: "90", "1:30", "01:02:03.5".
pub fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut total = 0f64;
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    for (i, p) in parts.iter().enumerate() {
        let v: f64 = p.trim().parse().ok()?;
        if v < 0.0 || (i > 0 && v >= 60.0) {
            return None;
        }
        total = total * 60.0 + v;
    }
    Some(total)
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
    /// network streams: waiting for the cache to fill, and how full it is (0-100)
    buffering: Option<i64>,
    /// network streams: seconds cached ahead of the playback position
    cached_ahead: f64,
    network: bool,
}

pub struct Player {
    mpv: Arc<Mpv>,
    video: Shared,
    st: State,
    set: Settings,
    saved: Settings,
    on_top: OnTop,
    /// Caption & Menu (Ctrl+0): menu bar and window title bar shown
    caption: bool,
    goto: Option<GoTo>,
    pointer_moved: Instant,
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
    report: Option<PathBuf>,
    screenshot_asked: bool,
    shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    last_title: String,
    /// external subtitle files and their modification time, for auto-reload (MPC-BE)
    sub_files: Vec<(i64, String, Option<SystemTime>)>,
    sub_checked: Instant,
    open_dlg: Option<OpenDlg>,
    ytdl: Option<PathBuf>,
    last_sub_text: String,
    awake: Option<keepawake::KeepAwake>,
    trash_target: Option<PathBuf>,
    /// --close: quit when playback ends
    close_at_end: bool,
    /// when files last came from another start, to gather a multi-file open into one playlist
    last_forward: Option<Instant>,
    options: Option<options::OptionsDlg>,
    /// a file just opened: the per-file Options run once its tracks are known
    loaded_pending: bool,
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
        let settings = if smoke { Settings::default() } else { Settings::load() };
        // playback positions are kept by mpv's watch-later files (MPC-HC: remember file position)
        let watch_dir = remind::config_dir().map(|d| d.join("positions").to_string_lossy().into_owned()).unwrap_or_default();
        let volume = format!("{}", settings.volume);
        // web pages (YouTube and the rest) open through yt-dlp when it is installed (MPC-BE)
        let ytdl_path = find_ytdl().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let ytdl_opts = format!("ytdl_hook-ytdl_path={ytdl_path}");
        let ytdl_format = ytdl_format(settings.web_height);
        let opts: Vec<(&str, &str)> = vec![
            ("watch-later-dir", &watch_dir),
            ("watch-later-options", "start"),
            ("resume-playback", if smoke || watch_dir.is_empty() { "no" } else { "yes" }),
            ("volume", &volume),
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
            ("ytdl", if ytdl_path.is_empty() { "no" } else { "yes" }),
            ("script-opts", &ytdl_opts),
            ("ytdl-format", &ytdl_format),
            // subtitles: auto-load external files next to the video and in MPC-HC's default
            // sub folders (".;.\subtitles;.\subs"), detect the encoding
            ("sub-auto", "fuzzy"),
            ("sub-file-paths", "subtitles:Subtitles:subs:Subs"),
            ("sub-codepage", "auto"),
            // external audio next to the video, and in MPC-BE's dub folder (".\fandub")
            ("audio-file-auto", "exact"),
            ("audio-file-paths", "fandub:audio:Audio"),
            ("volume-max", "200"),
            ("screenshot-directory", "~~desktop/"),
            // network streams: a large read-ahead buffer, filled before playback starts and
            // refilled (paused) when the network stalls, so audio and video never drift: audio
            // is the clock (video-sync=audio) and playback only resumes with 3 s in hand
            ("cache", "auto"),
            ("cache-secs", "120"),
            ("demuxer-readahead-secs", "30"),
            ("demuxer-max-bytes", "500MiB"),
            ("demuxer-max-back-bytes", "150MiB"),
            ("cache-pause", "yes"),
            ("cache-pause-initial", "yes"),
            ("cache-pause-wait", "3"),
            ("video-sync", "audio"),
            ("network-timeout", "30"),
            // HTTP(S): reconnect a dropped connection instead of ending the stream
            ("stream-lavf-o", "reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,reconnect_delay_max=5"),
        ];
        let mpv = Arc::new(Mpv::new(&opts, wake).map_err(|e| format!("Could not start libmpv: {e}"))?);
        for (i, p) in ["track-list", "pause", "duration", "media-title", "idle-active", "dwidth", "dheight", "playlist", "chapter-list"].iter().enumerate() {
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
            set: settings.clone(),
            saved: settings,
            on_top: OnTop::Default,
            caption: true,
            goto: None,
            pointer_moved: Instant::now(),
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
            screenshot: args.screenshot.clone(),
            report: args.report.clone(),
            screenshot_asked: false,
            shot: Arc::default(),
            last_title: String::new(),
            sub_files: Vec::new(),
            sub_checked: Instant::now(),
            open_dlg: None,
            ytdl: find_ytdl(),
            last_sub_text: String::new(),
            awake: None,
            trash_target: None,
            close_at_end: false,
            last_forward: None,
            options: None,
            loaded_pending: false,
        };
        // for screenshots of the Options pages in a smoke run (scripts/options-shots.sh)
        if smoke {
            if let Ok(page) = std::env::var("MORMIPLAYER_SMOKE_OPTIONS") {
                p.open_options(options::page_named(&page));
            }
        }
        if p.set.normalize {
            p.cmd(&["af", "add", NORMALIZE]);
        }
        p.apply_settings();
        look::apply(&cc.egui_ctx);
        instance::set_context(&cc.egui_ctx);
        // the player's own command line goes through the same queue as forwarded ones
        instance::push(instance::Request { args, forwarded: false });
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
        self.save_position();
        let p = path.to_string_lossy().into_owned();
        self.cmd(&["loadfile", &p, "replace"]);
        self.mpv.set_flag("pause", !self.set.auto_play);
        self.st.path = Some(path.to_path_buf());
        if self.smoke.is_none() {
            self.set.add_recent(&p);
        }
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

    fn audio_dialog(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter("Audio", AUDIO_EXTS).add_filter("All files", &["*"]);
        if let Some(dir) = self.st.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        if let Some(f) = d.pick_file() {
            let p = f.to_string_lossy().into_owned();
            self.cmd(&["audio-add", &p, "select"]);
            self.set_osd(format!("Audio: {}", f.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
        }
    }

    /// MPC-BE "Copy image to clipboard": the current video frame, without subtitles.
    fn copy_image(&mut self) {
        let tmp = std::env::temp_dir().join(format!("mormiplayer-frame-{}.png", std::process::id()));
        let p = tmp.to_string_lossy().into_owned();
        let res = self.mpv.command(&["screenshot-to-file", &p, "video"]).and_then(|_| read_png(&tmp)).and_then(|(w, h, rgba)| {
            arboard::Clipboard::new()
                .and_then(|mut c| c.set_image(arboard::ImageData { width: w, height: h, bytes: rgba.into() }))
                .map_err(|e| e.to_string())
        });
        let _ = std::fs::remove_file(&tmp);
        self.set_osd(match res {
            Ok(()) => "Image copied to the clipboard".to_string(),
            Err(e) => format!("Could not copy the image: {e}"),
        });
    }

    /// MPC-BE "Add to playlist from clipboard": file paths or URLs, one per line.
    fn paste_to_playlist(&mut self) {
        let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
        let items = clipboard_items(&text);
        if items.is_empty() {
            self.set_osd("No files or URLs in the clipboard");
            return;
        }
        let n = items.len();
        for (i, it) in items.into_iter().enumerate() {
            if i == 0 && self.st.idle {
                self.cmd(&["loadfile", &it, "replace"]);
                self.mpv.set_flag("pause", !self.set.auto_play);
                if !it.contains("://") {
                    self.st.path = Some(PathBuf::from(&it));
                }
            } else {
                self.cmd(&["loadfile", &it, "append"]);
            }
        }
        self.set_osd(format!("Added to the playlist: {n}"));
    }

    /// MPC-BE Jump Forward/Backward (keyframe): to the next or previous keyframe.
    fn keyframe_step(&mut self, forward: bool) {
        if self.st.idle {
            return;
        }
        // going back from a keyframe while playing would land on the same one, so step back further
        let d = if forward { "0.05" } else if self.st.paused { "-0.05" } else { "-1" };
        self.cmd(&["seek", d, "relative+keyframes"]);
    }

    fn toggle_forced_only(&mut self) {
        let on = !self.mpv.get_flag("sub-forced-events-only").unwrap_or(false);
        self.mpv.set_flag("sub-forced-events-only", on);
        self.set_osd(if on { "Forced subtitles only: on" } else { "Forced subtitles only: off" });
    }

    fn reload_subtitles(&mut self) {
        if let Some(t) = self.st.tracks.iter().find(|t| t.kind == "sub" && t.selected && t.external) {
            let id = t.id.to_string();
            self.cmd(&["sub-reload", &id]);
            self.set_osd("Subtitles reloaded");
        }
    }

    /// MPC-BE "Auto-reload subtitle files after detecting modification", checked once a second.
    fn watch_subtitles(&mut self) {
        if self.sub_checked.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.sub_checked = Instant::now();
        let mtime = |f: &str| std::fs::metadata(f).and_then(|m| m.modified()).ok();
        let current: Vec<(i64, String)> = self.st.tracks.iter().filter(|t| t.kind == "sub" && t.external).filter_map(|t| Some((t.id, t.file.clone()?))).collect();
        let mut reload = Vec::new();
        let mut next = Vec::new();
        for (id, f) in current {
            let now = mtime(&f);
            if let Some((_, _, before)) = self.sub_files.iter().find(|(i, g, _)| *i == id && *g == f) {
                if now.is_some() && now != *before {
                    reload.push(id);
                }
            }
            next.push((id, f, now));
        }
        self.sub_files = next;
        for id in reload {
            let id = id.to_string();
            self.cmd(&["sub-reload", &id]);
            self.set_osd("Subtitle file changed: reloaded");
        }
    }

    /// The status bar time: played or left (MPC-BE), with or without milliseconds.
    fn time_text(&self) -> String {
        let f = if self.set.show_ms { fmt_time_ms } else { fmt_time };
        if self.set.remaining_time {
            format!("-{} / {}", f((self.st.duration - self.st.time).max(0.0)), f(self.st.duration))
        } else {
            format!("{} / {}", f(self.st.time), f(self.st.duration))
        }
    }

    /// Opens a URL (or a path typed in the Open dialog).
    fn open_target(&mut self, target: &str, dub: &str) {
        let t = target.trim().trim_matches('"');
        if t.is_empty() {
            return;
        }
        let dub = dub.trim().trim_matches('"');
        if !dub.is_empty() {
            // a per-file option, so the dub belongs to this file only; %len% quotes the path
            self.error = None;
            self.save_position();
            let opt = format!("audio-file=%{}%{dub}", dub.len());
            self.cmd(&["loadfile", t, "replace", "-1", &opt]);
            self.mpv.set_flag("pause", !self.set.auto_play);
            self.st.path = (!t.contains("://")).then(|| PathBuf::from(t));
            if self.smoke.is_none() {
                self.set.add_recent(t);
            }
            return;
        }
        if !t.contains("://") {
            self.open(Path::new(t));
        } else {
            if !self.video.lock().unwrap().is_ready() {
                return;
            }
            self.error = None;
            self.save_position();
            if self.ytdl.is_none() && is_web_page(t) {
                self.set_osd("Install yt-dlp to play web pages (YouTube and others)");
            }
            self.cmd(&["loadfile", t, "replace"]);
            self.mpv.set_flag("pause", !self.set.auto_play);
            self.st.path = None;
            if self.smoke.is_none() {
                self.set.add_recent(t);
            }
        }
    }

    /// Carries out a command line (cmdline.rs): this run's own, or one handed over by another
    /// start of the program or by the system (instance.rs).
    fn apply_request(&mut self, ctx: &egui::Context, r: instance::Request) {
        let a = r.args;
        if r.forwarded {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if let Some((w, h)) = a.fixed_size {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w, h)));
            }
        }
        if a.help {
            self.dialog("Command Line Switches", cmdline::HELP, &[("OK", Act::Close)]);
        }
        if a.fullscreen && !self.fullscreen {
            self.toggle_fullscreen(ctx);
        }
        if a.minimized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if a.close {
            self.close_at_end = true;
        }
        if let Some(v) = a.volume {
            self.set_volume(v);
        }
        if a.mute && !self.st.mute {
            self.toggle_mute();
        }
        // several files picked in Explorer or a file manager can arrive as one start each:
        // the ones that follow the first within a moment join its playlist
        let gather = r.forwarded && self.last_forward.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        if r.forwarded && !a.files.is_empty() {
            self.last_forward = Some(Instant::now());
        }
        let (subs, media): (Vec<PathBuf>, Vec<PathBuf>) = a.files.iter().cloned().partition(|p| {
            SUB_EXTS.contains(&p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str())
        });
        let append = (a.add || gather) && !self.st.idle;
        for (i, f) in media.iter().enumerate() {
            let target = f.to_string_lossy().into_owned();
            if i == 0 && !append {
                let mut opts = Vec::new();
                if let Some(s) = a.start {
                    opts.push(format!("start={s}"));
                }
                for d in &a.dubs {
                    let d = d.to_string_lossy();
                    opts.push(format!("audio-files-append=%{}%{d}", d.len()));
                }
                for s in a.subs.iter().chain(subs.iter()) {
                    let s = s.to_string_lossy();
                    opts.push(format!("sub-files-append=%{}%{s}", s.len()));
                }
                self.error = None;
                self.save_position();
                if opts.is_empty() {
                    self.cmd(&["loadfile", &target, "replace"]);
                } else {
                    self.cmd(&["loadfile", &target, "replace", "-1", &opts.join(",")]);
                }
                self.st.path = (!target.contains("://")).then(|| f.clone());
                if self.smoke.is_none() {
                    self.set.add_recent(&target);
                }
            } else {
                self.cmd(&["loadfile", &target, "append"]);
            }
        }
        if media.is_empty() && !self.st.idle {
            // subtitles or dubs alone go to what is playing
            for s in a.subs.iter().chain(subs.iter()) {
                self.load_subtitle(s);
            }
            for d in &a.dubs {
                self.cmd(&["audio-add", &d.to_string_lossy(), "select"]);
            }
        }
        if let Some(d) = a.audio_delay {
            self.mpv.set_f64("audio-delay", d);
        }
        if a.randomize {
            self.cmd(&["playlist-shuffle"]);
        }
        if !media.is_empty() && !append {
            self.mpv.set_flag("pause", (a.open_only || !self.set.auto_play) && !a.play && self.smoke.is_none());
        }
        if append && !media.is_empty() {
            self.set_osd(format!("Added to the playlist: {}", media.len()));
            self.set.show_playlist = true;
        }
    }

    fn open_url_dialog(&mut self) {
        let clip = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
        let clip = clip.trim();
        let target = if clip.starts_with("http://") || clip.starts_with("https://") { clip.lines().next().unwrap_or("").to_string() } else { String::new() };
        self.open_dlg = Some(OpenDlg { target, dub: String::new(), focus: true });
    }

    fn draw_open(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.open_dlg else { return };
        let mut ok = false;
        let mut close = false;
        let mut browse = 0;
        let mut height = self.set.web_height;
        let has_ytdl = self.ytdl.is_some();
        let resp = egui::Modal::new(egui::Id::unique("open")).show(ctx, |ui| {
            ui.set_min_width(460.0);
            ui.heading("Open");
            ui.add_space(6.0);
            egui::Grid::new(egui::Id::unique("open-grid")).num_columns(3).show(ui, |ui| {
                ui.label("Open:");
                let t = ui.add(egui::TextEdit::singleline(&mut d.target).desired_width(320.0).hint_text("file or URL"));
                if d.focus {
                    t.request_focus();
                    d.focus = false;
                }
                if t.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ok = true;
                }
                if ui.button("Browse…").clicked() {
                    browse = 1;
                }
                ui.end_row();
                ui.label("Dub:");
                ui.add(egui::TextEdit::singleline(&mut d.dub).desired_width(320.0).hint_text("optional audio file"));
                if ui.button("Browse…").clicked() {
                    browse = 2;
                }
                ui.end_row();
                ui.label("Web video:");
                egui::ComboBox::from_id_salt("web-height")
                    .selected_text(WEB_HEIGHTS.iter().find(|(h, _)| *h == height).map_or("Best", |(_, l)| *l))
                    .show_ui(ui, |ui| {
                        for (h, l) in WEB_HEIGHTS {
                            ui.selectable_value(&mut height, *h, *l);
                        }
                    });
                ui.end_row();
            });
            if !has_ytdl {
                ui.weak("YouTube and other web pages need yt-dlp (not found). Direct media URLs work without it.");
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    ok = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if resp.should_close() {
            close = true;
        }
        if browse == 1 {
            if let Some(f) = rfd::FileDialog::new().add_filter("Media files", VIDEO_EXTS).add_filter("All files", &["*"]).pick_file() {
                d.target = f.to_string_lossy().into_owned();
            }
        } else if browse == 2 {
            if let Some(f) = rfd::FileDialog::new().add_filter("Audio", AUDIO_EXTS).add_filter("All files", &["*"]).pick_file() {
                d.dub = f.to_string_lossy().into_owned();
            }
        }
        if height != self.set.web_height {
            self.set.web_height = height;
            self.mpv.set_str("ytdl-format", &ytdl_format(height));
        }
        if ok {
            let (t, dub) = (d.target.clone(), d.dub.clone());
            self.open_dlg = None;
            self.open_target(&t, &dub);
        } else if close {
            self.open_dlg = None;
        }
    }

    /// File → Open Directory: the folder's media files, in natural order, as the playlist.
    fn open_directory(&mut self) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else { return };
        let files = folder::media_in(&dir);
        let Some(first) = files.first() else {
            self.set_osd("No media files in this folder");
            return;
        };
        self.open(first);
        for f in &files[1..] {
            let p = f.to_string_lossy().into_owned();
            self.cmd(&["loadfile", &p, "append"]);
        }
        self.set.show_playlist = files.len() > 1 || self.set.show_playlist;
    }

    /// File → Move to Trash (MPC-HC: Move to Recycle Bin, Del), after asking.
    fn ask_trash(&mut self) {
        let Some(p) = self.st.path.clone().filter(|p| p.is_file()) else { return };
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.trash_target = Some(p);
        let bin = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
        self.dialog("Move to Trash", format!("Move \"{name}\" to the {bin}?"), &[("Move", Act::Trash), ("Cancel", Act::Close)]);
    }

    fn trash_now(&mut self) {
        let Some(p) = self.trash_target.take() else { return };
        let next = if self.mpv.get_i64("playlist-count").unwrap_or(0) > 1 { None } else { folder::next_in_folder(&p, true) };
        let multi = self.mpv.get_i64("playlist-count").unwrap_or(0) > 1;
        self.close_file_keep_list();
        match trash::delete(&p) {
            Ok(()) => {
                self.set_osd("Moved to the Trash");
                self.set.recent.retain(|r| Path::new(r) != p);
                if multi {
                    let _ = self.mpv.command(&["playlist-remove", "current"]);
                } else if let Some(n) = next {
                    self.open(&n);
                }
            }
            Err(e) => self.set_osd(format!("Could not move to the Trash: {e}")),
        }
    }

    fn close_file_keep_list(&mut self) {
        self.save_position();
        self.mpv.set_flag("pause", true);
        // release the file so it can be moved
        if self.mpv.get_i64("playlist-count").unwrap_or(0) <= 1 {
            self.cmd(&["stop"]);
            self.st.path = None;
        }
    }

    /// Next/previous aspect-ratio preset (MPC-HC "Next AR Preset").
    fn next_aspect(&mut self) {
        let cur = self.mpv.get_str("video-aspect-override").unwrap_or_else(|| "no".into());
        let i = ASPECTS.iter().position(|(_, v)| aspect_eq(v, &cur)).map_or(0, |i| (i + 1) % ASPECTS.len());
        self.mpv.set_str("video-aspect-override", ASPECTS[i].1);
        self.set_osd(format!("Aspect ratio: {}", ASPECTS[i].0));
    }

    /// Playback rate so the video runs at `fps` (MPC-HC's 23.976 / 24 / 25 … presets).
    fn rate_for_fps(&mut self, fps: f64) {
        let src = self.mpv.get_f64("container-fps").unwrap_or(0.0);
        if src > 0.0 {
            self.set_speed(fps / src);
        }
    }

    fn toggle_normalize(&mut self) {
        self.set.normalize = !self.set.normalize;
        self.cmd(&["af", "toggle", NORMALIZE]);
        self.set_osd(if self.set.normalize { "Normalize: on" } else { "Normalize: off" });
    }

    /// Per-frame housekeeping: keep the display awake while a video plays, copy subtitle lines.
    fn housekeeping(&mut self) {
        let playing_video = !self.st.idle && !self.st.paused && self.st.width > 0;
        if playing_video && self.awake.is_none() && self.smoke.is_none() {
            self.awake = keepawake::Builder::default()
                .display(true)
                .idle(true)
                .reason("Playing video")
                .app_name("mormiPlayer")
                .app_reverse_domain("com.mormitech.mormiplayer")
                .create()
                .ok();
        } else if !playing_video && self.awake.is_some() {
            self.awake = None;
        }
        if self.set.sub_to_clipboard && !self.st.idle {
            let t = self.mpv.get_str("sub-text").unwrap_or_default();
            if t != self.last_sub_text {
                if !t.trim().is_empty() {
                    if let Ok(mut c) = arboard::Clipboard::new() {
                        let _ = c.set_text(t.clone());
                    }
                }
                self.last_sub_text = t;
            }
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

    /// Saves where the current file is, or forgets it once it was played to the end.
    fn save_position(&mut self) {
        if self.smoke.is_some() || self.st.idle {
            return;
        }
        if self.mpv.get_flag("eof-reached") == Some(true) {
            let _ = self.mpv.command(&["delete-watch-later-config"]);
        } else {
            let _ = self.mpv.command(&["write-watch-later-config"]);
        }
    }

    fn close_file(&mut self) {
        self.save_position();
        self.cmd(&["stop"]);
        self.st.path = None;
    }

    /// A jump distance in seconds, from Options → Tweaks.
    fn jump(&self, j: Jump) -> f64 {
        let ms = match j {
            Jump::Small => self.set.jump_small_ms,
            Jump::Medium => self.set.jump_medium_ms,
            Jump::Large => self.set.jump_large_ms,
        };
        ms as f64 / 1000.0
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
            Act::Close => self.trash_target = None,
            Act::Trash => self.trash_now(),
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

    fn reopen(&mut self) {
        if let Some(p) = self.st.path.clone() {
            self.open(&p);
        }
    }

    /// Chapter skip, or the next/previous playlist entry when the file has no chapters
    /// (MPC-HC's Navigate → Previous / Next).
    fn skip(&mut self, forward: bool) {
        if self.mpv.get_i64("chapter-list/count").unwrap_or(0) > 0 {
            self.cmd(&["add", "chapter", if forward { "1" } else { "-1" }]);
        } else {
            self.next_file(forward);
        }
    }

    /// Next/previous playlist entry, or the next/previous file in the folder when the playlist
    /// has only this one (MPC-HC: Options → Tweaks).
    fn next_file(&mut self, forward: bool) {
        if self.mpv.get_i64("playlist-count").unwrap_or(0) > 1 {
            let _ = self.mpv.command(&[if forward { "playlist-next" } else { "playlist-prev" }]);
            return;
        }
        let Some(cur) = self.st.path.clone() else { return };
        match folder::next_in_folder(&cur, forward) {
            Some(f) => self.open(&f),
            None => self.set_osd(if forward { "The last file of the folder is already loaded." } else { "The first file of the folder is already loaded." }),
        }
    }

    fn open_goto(&mut self) {
        let fps = self.mpv.get_f64("container-fps").unwrap_or(0.0);
        self.goto = Some(GoTo {
            time: fmt_time_ms(self.st.time),
            frame: if fps > 0.0 { format!("{}", (self.st.time * fps).round() as i64) } else { String::new() },
            error: None,
            focus: true,
        });
    }

    fn ab_mark(&mut self, a: bool) {
        let t = format!("{}", self.st.time);
        self.mpv.set_str(if a { "ab-loop-a" } else { "ab-loop-b" }, &t);
        self.set_osd(format!("A-B: {} set at {}", if a { "A" } else { "B" }, fmt_time(self.st.time)));
    }

    fn ab_reset(&mut self) {
        self.mpv.set_str("ab-loop-a", "no");
        self.mpv.set_str("ab-loop-b", "no");
        self.set_osd("A-B: reset");
    }

    fn default_image_name(&self) -> String {
        let base = self.st.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
        format!("{base}_{}.png", fmt_time(self.st.time).replace(':', "."))
    }

    fn save_image_dialog(&mut self) {
        let mut d = rfd::FileDialog::new().set_file_name(self.default_image_name()).add_filter("PNG", &["png"]).add_filter("JPEG", &["jpg"]);
        if let Some(dir) = self.st.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        if let Some(f) = d.save_file() {
            let p = f.to_string_lossy().into_owned();
            self.cmd(&["screenshot-to-file", &p, "video"]);
            self.set_osd(format!("Image saved: {}", f.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
        }
    }

    /// F5: saves without asking, to the Desktop (mpv's screenshot-directory).
    fn save_image_auto(&mut self) {
        self.cmd(&["screenshot", "video"]);
        self.set_osd("Image saved to the Desktop");
    }

    fn open_location(&mut self) {
        let Some(p) = self.st.path.clone() else { return };
        let _ = if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg("-R").arg(&p).spawn()
        } else if cfg!(windows) {
            std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(Path::new("."))).spawn()
        };
    }

    fn toggle_caption(&mut self, ctx: &egui::Context) {
        self.caption = !self.caption;
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(self.caption));
    }

    /// Auto Fit: the window fits the video at up to 75% of the screen (MPC-HC's default auto-zoom).
    fn auto_fit(&mut self, ctx: &egui::Context, larger_only: bool) {
        if self.st.width <= 0 || self.fullscreen {
            return;
        }
        let Some(mon) = ctx.input(|i| i.viewport().monitor_size) else { return };
        let ppp = ctx.pixels_per_point();
        let extra = ctx.content_rect().size() - self.video_rect_size(ctx);
        let video = Vec2::new(self.st.width as f32, self.st.height as f32) / ppp;
        let room = mon * 0.75 - extra;
        let mut f = (room.x / video.x).min(room.y / video.y);
        if larger_only {
            f = f.min(1.0);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(video * f + extra));
    }

    fn apply_on_top_state(&mut self, ctx: &egui::Context) {
        let playing = !self.st.idle && !self.st.paused;
        let want = match self.on_top {
            OnTop::Default => false,
            OnTop::Always => true,
            OnTop::WhilePlaying => playing,
            OnTop::WhilePlayingVideo => playing && self.st.width > 0,
        };
        let key = egui::Id::unique("on-top-applied");
        let applied = ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        if want != applied {
            ctx.data_mut(|d| d.insert_temp(key, want));
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if want { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
        }
    }

    fn after_playback(&mut self, ctx: &egui::Context, was_idle: bool) {
        // keep-open=yes leaves the last file paused at its end: that is "playback ended"
        if was_idle || self.mpv.get_flag("eof-reached") != Some(true) {
            return;
        }
        let key = egui::Id::unique("after-playback-done");
        let path = self.st.path.clone();
        if ctx.data(|d| d.get_temp::<Option<PathBuf>>(key)).flatten() == path {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(key, path.clone()));
        if self.close_at_end {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        match self.set.after_playback.as_str() {
            "exit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "next" => {
                if let Some(next) = path.as_deref().and_then(|p| folder::next_in_folder(p, true)) {
                    self.open(&next);
                } else {
                    self.set_osd("No more media in the current folder.");
                }
            }
            _ => {}
        }
    }

    fn playlist_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Playlist");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Hide").on_hover_text("Ctrl+7").clicked() {
                    self.set.show_playlist = false;
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Add…").clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("Media files", VIDEO_EXTS).pick_files() {
                    for f in files {
                        let p = f.to_string_lossy().into_owned();
                        if self.st.idle {
                            self.open(&f);
                        } else {
                            self.cmd(&["loadfile", &p, "append"]);
                        }
                    }
                }
            }
            if ui.small_button("Shuffle").clicked() {
                self.cmd(&["playlist-shuffle"]);
            }
            if ui.small_button("Clear").on_hover_text("Removes every entry but the playing one").clicked() {
                self.cmd(&["playlist-clear"]);
            }
            if ui.small_button("Save…").clicked() {
                self.save_playlist();
            }
        });
        ui.separator();
        let n = self.mpv.get_i64("playlist-count").unwrap_or(0);
        let cur = self.mpv.get_i64("playlist-pos").unwrap_or(-1);
        let mut action: Option<(&str, i64)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for i in 0..n {
                let f = self.mpv.get_str(&format!("playlist/{i}/filename")).unwrap_or_default();
                let title = self.mpv.get_str(&format!("playlist/{i}/title")).unwrap_or_else(|| {
                    Path::new(&f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(f.clone())
                });
                let r = ui.add(egui::Button::selectable(i == cur, format!("{}. {title}", i + 1)).truncate()).on_hover_text(&f);
                if r.double_clicked() {
                    action = Some(("play", i));
                }
                r.context_menu(|ui| {
                    if ui.button("Play").clicked() {
                        action = Some(("play", i));
                    }
                    if ui.add_enabled(i > 0, egui::Button::new("Move Up")).clicked() {
                        action = Some(("up", i));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("Move Down")).clicked() {
                        action = Some(("down", i));
                    }
                    if ui.button("Remove").clicked() {
                        action = Some(("remove", i));
                    }
                });
            }
        });
        match action {
            Some(("play", i)) => self.cmd(&["playlist-play-index", &i.to_string()]),
            Some(("up", i)) => self.cmd(&["playlist-move", &i.to_string(), &(i - 1).to_string()]),
            Some(("down", i)) => self.cmd(&["playlist-move", &i.to_string(), &(i + 2).to_string()]),
            Some(("remove", i)) => self.cmd(&["playlist-remove", &i.to_string()]),
            _ => {}
        }
    }

    fn save_playlist(&mut self) {
        let Some(f) = rfd::FileDialog::new().set_file_name("playlist.m3u").add_filter("M3U playlist", &["m3u", "m3u8"]).save_file() else { return };
        let n = self.mpv.get_i64("playlist-count").unwrap_or(0);
        let mut out = String::from("#EXTM3U\n");
        for i in 0..n {
            if let Some(e) = self.mpv.get_str(&format!("playlist/{i}/filename")) {
                out.push_str(&e);
                out.push('\n');
            }
        }
        match std::fs::write(&f, out) {
            Ok(()) => self.set_osd("Playlist saved"),
            Err(e) => self.dialog("Save Playlist", format!("Could not save the playlist.\n\n{e}"), &[("OK", Act::Close)]),
        }
    }

    fn draw_goto(&mut self, ctx: &egui::Context) {
        let Some(g) = &mut self.goto else { return };
        let fps = self.mpv.get_f64("container-fps").unwrap_or(0.0);
        let mut go: Option<f64> = None;
        let mut close = false;
        let resp = egui::Modal::new(egui::Id::unique("goto")).show(ctx, |ui| {
            ui.heading("Go To…");
            ui.add_space(6.0);
            egui::Grid::new(egui::Id::unique("goto-grid")).num_columns(3).show(ui, |ui| {
                ui.label("Time (hh:mm:ss.ms):");
                let t = ui.text_edit_singleline(&mut g.time);
                if g.focus {
                    t.request_focus();
                    g.focus = false;
                }
                let enter = t.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.button("Go!").clicked() || enter {
                    match parse_time(&g.time) {
                        Some(v) => go = Some(v),
                        None => g.error = Some("Not a time: use hh:mm:ss.ms".into()),
                    }
                }
                ui.end_row();
                ui.label("Frame:");
                let f = ui.add_enabled(fps > 0.0, egui::TextEdit::singleline(&mut g.frame));
                let enter = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.add_enabled(fps > 0.0, egui::Button::new("Go!")).clicked() || enter {
                    match g.frame.trim().parse::<f64>() {
                        Ok(n) if n >= 0.0 => go = Some(n / fps),
                        _ => g.error = Some("Not a frame number".into()),
                    }
                }
                ui.end_row();
            });
            if let Some(e) = &g.error {
                ui.colored_label(Color32::LIGHT_RED, e);
            }
            if fps > 0.0 {
                ui.weak(format!("{fps:.3} fps"));
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
        if resp.should_close() {
            close = true;
        }
        if let Some(t) = go {
            let s = format!("{}", t.min(self.st.duration.max(t)));
            self.cmd(&["seek", &s, "absolute+exact"]);
            close = true;
        }
        if close {
            self.goto = None;
        }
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
                    self.loaded_pending = true;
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
        self.st.network = !self.st.idle && m.get_flag("demuxer-via-network").unwrap_or(false);
        if self.st.network {
            self.st.buffering = m.get_flag("paused-for-cache").unwrap_or(false).then(|| m.get_i64("cache-buffering-state").unwrap_or(0));
            self.st.cached_ahead = m.get_f64("demuxer-cache-duration").unwrap_or(0.0);
        } else {
            self.st.buffering = None;
            self.st.cached_ahead = 0.0;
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
            "network": self.st.network,
            "cached_ahead": self.st.cached_ahead,
            "avsync": self.mpv.get_f64("avsync"),
            "frame_drops": self.mpv.get_i64("frame-drop-count"),
        });
        let text = serde_json::to_string_pretty(&out).unwrap_or_default();
        match &self.report {
            Some(path) => {
                if let Err(e) = std::fs::write(path, format!("{text}\n")) {
                    eprintln!("report: {e}");
                }
            }
            None => println!("{text}"),
        }
        std::process::exit(if ok { 0 } else { 1 });
    }

    // ---------------------------------------------------------------- input

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.dialog.is_some() || self.goto.is_some() || self.open_dlg.is_some() || self.options.is_some() {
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
            self.keyframe_step(true);
        }
        if k(shift, Key::ArrowLeft) {
            self.keyframe_step(false);
        }
        if k(Modifiers::NONE, Key::ArrowRight) {
            self.seek_rel(self.jump(Jump::Medium), self.set.jump_keyframes);
        }
        if k(Modifiers::NONE, Key::ArrowLeft) {
            self.seek_rel(-self.jump(Jump::Medium), self.set.jump_keyframes);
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
            self.open_url_dialog();
        } else if k(Modifiers::NONE, Key::O) || (cfg!(target_os = "macos") && k(cmd, Key::Comma)) {
            self.open_options(None);
        }
        if k(Modifiers::NONE, Key::Delete) || (cfg!(target_os = "macos") && k(cmd, Key::Backspace)) {
            self.ask_trash();
        }
        if k(cmd, Key::L) {
            self.subtitle_dialog();
        }
        if k(cmd, Key::C) {
            self.close_file();
        }
        if k(cmd, Key::V) {
            self.paste_to_playlist();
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
            self.on_top = if self.on_top == OnTop::Always { OnTop::Default } else { OnTop::Always };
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
        // subtitle position (Ctrl+Shift+±) before font size (Ctrl+±) before audio delay (±)
        if k(cmd | shift, Key::Plus) || k(cmd | shift, Key::Equals) {
            self.cmd(&["add", "sub-pos", "-1"]);
        } else if k(cmd | shift, Key::Minus) {
            self.cmd(&["add", "sub-pos", "1"]);
        } else if k(cmd, Key::Plus) || k(cmd, Key::Equals) {
            self.cmd(&["add", "sub-scale", "0.1"]);
            self.set_osd(format!("Subtitle size: {:.0}%", self.mpv.get_f64("sub-scale").unwrap_or(1.0) * 100.0));
        } else if k(cmd, Key::Minus) {
            self.cmd(&["add", "sub-scale", "-0.1"]);
            self.set_osd(format!("Subtitle size: {:.0}%", self.mpv.get_f64("sub-scale").unwrap_or(1.0) * 100.0));
        } else if k(Modifiers::NONE, Key::Plus) || k(Modifiers::NONE, Key::Equals) {
            self.add_audio_delay(AUDIO_DELAY_STEP);
        } else if k(Modifiers::NONE, Key::Minus) {
            self.add_audio_delay(-AUDIO_DELAY_STEP);
        }
        // Alt+PgUp/PgDn subresync shift, Ctrl+PgUp/PgDn file, PgUp/PgDn chapter
        if k(alt, Key::PageDown) {
            self.cmd(&["sub-step", "1"]);
        } else if k(alt, Key::PageUp) {
            self.cmd(&["sub-step", "-1"]);
        } else if k(cmd, Key::PageDown) {
            self.next_file(true);
        } else if k(cmd, Key::PageUp) {
            self.next_file(false);
        } else if k(Modifiers::NONE, Key::PageDown) {
            self.skip(true);
        } else if k(Modifiers::NONE, Key::PageUp) {
            self.skip(false);
        }
        if k(alt, Key::Backtick) {
            self.zoom(ctx, 0.25);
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
        if k(alt, Key::Num4) {
            self.auto_fit(ctx, false);
        }
        if k(alt, Key::Num5) {
            self.auto_fit(ctx, true);
        }
        if k(cmd, Key::Num0) {
            self.toggle_caption(ctx);
        }
        if k(cmd, Key::Num1) {
            self.set.show_seek = !self.set.show_seek;
        }
        if k(cmd, Key::Num2) {
            self.set.show_controls = !self.set.show_controls;
        }
        if k(cmd, Key::Num5) {
            self.set.show_status = !self.set.show_status;
        }
        if k(cmd, Key::Num7) {
            self.set.show_playlist = !self.set.show_playlist;
        }
        if k(Modifiers::NONE, Key::OpenBracket) {
            self.ab_mark(true);
        }
        if k(Modifiers::NONE, Key::CloseBracket) {
            self.ab_mark(false);
        }
        if k(cmd, Key::G) {
            self.open_goto();
        }
        if k(cmd, Key::Q) {
            self.open_dialog();
        }
        if k(cmd, Key::E) {
            self.reopen();
        }
        if k(alt, Key::I) {
            self.save_image_dialog();
        }
        if k(Modifiers::NONE, Key::F5) {
            self.save_image_auto();
        }
        if k(cmd | shift, Key::F10) {
            self.open_location();
        } else if k(shift, Key::F10) && !self.st.idle {
            let t = self.properties();
            self.dialog("Properties", t, &[("OK", Act::Close)]);
        }
        if k(cmd, Key::I) {
            self.set_osd(format!("{} / {}", fmt_time(self.st.time), fmt_time(self.st.duration)));
        }
        if k(Modifiers::NONE, Key::N) && !self.st.idle {
            let name = self.st.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.st.title.clone());
            self.set_osd(name);
        }
        if k(Modifiers::NONE, Key::Y) {
            self.cmd(&["sub-seek", "-1"]);
        }
        if k(Modifiers::NONE, Key::U) {
            self.cmd(&["sub-seek", "1"]);
        }
        if k(Modifiers::NONE, Key::B) {
            // boss key: pause and get out of sight
            self.mpv.set_flag("pause", true);
            if self.fullscreen {
                self.toggle_fullscreen(ctx);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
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
        egui::MenuBar::new().ui(ui, |ui| self.all_menus(ui));
    }

    /// File … Help, shared by the menu bar and the right-click menu (MPC-HC's IDR_POPUP).
    fn all_menus(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("File", |ui| self.file_menu(ui));
        ui.menu_button("View", |ui| self.view_menu(ui));
        ui.menu_button("Play", |ui| self.play_menu(ui));
        ui.menu_button("Navigate", |ui| self.navigate_menu(ui));
        ui.menu_button("Favorites", |ui| {
            ui.add_enabled(false, egui::Button::new("Add to Favorites…").shortcut_text("Shift+Q"));
            ui.add_enabled(false, egui::Button::new("Organize Favorites…"));
        });
        ui.menu_button("Help", |ui| self.help_menu(ui));
    }

    fn file_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let idle = self.st.idle;
        if ui.add(egui::Button::new("Quick Open File…").shortcut_text(sc("Ctrl+Q"))).clicked() {
            self.open_dialog();
        }
        ui.separator();
        if ui.add(egui::Button::new("Open File/URL…").shortcut_text(sc("Ctrl+O"))).clicked() {
            self.open_url_dialog();
        }
        if ui.add(egui::Button::new("Open Directory…")).clicked() {
            self.open_directory();
        }
        ui.add_enabled(false, egui::Button::new("Open DVD/BD…").shortcut_text(sc("Ctrl+D")));
        ui.menu_button("Recent Files", |ui| {
            if self.set.recent.is_empty() {
                ui.add_enabled(false, egui::Button::new("(empty)"));
            }
            let mut chosen = None;
            for (i, f) in self.set.recent.iter().enumerate() {
                let name = Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| f.clone());
                if ui.button(format!("{} {name}", i + 1)).on_hover_text(f).clicked() {
                    chosen = Some(PathBuf::from(f));
                }
            }
            if let Some(f) = chosen {
                self.open(&f);
            }
            ui.separator();
            if ui.add_enabled(!self.set.recent.is_empty(), egui::Button::new("Clear Recent Files")).clicked() {
                self.set.recent.clear();
            }
        });
        if ui.add_enabled(!idle, egui::Button::new("Close").shortcut_text(sc("Ctrl+C"))).clicked() {
            self.close_file();
        }
        if ui.add_enabled(self.st.path.is_some(), egui::Button::new("Reopen").shortcut_text(sc("Ctrl+E"))).clicked() {
            self.reopen();
        }
        ui.separator();
        if ui.add_enabled(!idle, egui::Button::new("Save Image…").shortcut_text(sc("Alt+I"))).clicked() {
            self.save_image_dialog();
        }
        if ui.add_enabled(!idle, egui::Button::new("Save Image (Auto)").shortcut_text("F5")).clicked() {
            self.save_image_auto();
        }
        if ui.add_enabled(!idle, egui::Button::new("Copy Image to Clipboard")).clicked() {
            self.copy_image();
        }
        if ui.add(egui::Button::new("Add to Playlist from Clipboard").shortcut_text(sc("Ctrl+V"))).clicked() {
            self.paste_to_playlist();
        }
        ui.separator();
        ui.menu_button("Subtitles", |ui| {
            if ui.add_enabled(!idle, egui::Button::new("Load Subtitles…").shortcut_text(sc("Ctrl+L"))).clicked() {
                self.subtitle_dialog();
            }
            let ext = self.st.tracks.iter().any(|t| t.kind == "sub" && t.selected && t.external);
            if ui.add_enabled(ext, egui::Button::new("Reload Subtitles")).clicked() {
                self.reload_subtitles();
            }
        });
        if ui.add_enabled(!idle, egui::Button::new("Load Audio…")).clicked() {
            self.audio_dialog();
        }
        ui.separator();
        if ui.add_enabled(!idle, egui::Button::new("Properties").shortcut_text("Shift+F10")).clicked() {
            let t = self.properties();
            self.dialog("Properties", t, &[("OK", Act::Close)]);
        }
        let trash_key = if cfg!(target_os = "macos") { "⌘⌫" } else { "Del" };
        if ui.add_enabled(self.st.path.as_ref().is_some_and(|p| p.is_file()), egui::Button::new("Move to Trash…").shortcut_text(trash_key)).clicked() {
            self.ask_trash();
        }
        if ui.add_enabled(self.st.path.is_some(), egui::Button::new("Open File Location").shortcut_text(sc("Ctrl+Shift+F10"))).clicked() {
            self.open_location();
        }
        ui.separator();
        if ui.add(egui::Button::new("Exit").shortcut_text(sc("Alt+X"))).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn view_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if ui.add(egui::Button::selectable(self.caption, "Caption & Menu").shortcut_text(sc("Ctrl+0"))).clicked() {
            self.toggle_caption(&ctx);
        }
        ui.add(egui::Checkbox::new(&mut self.set.show_seek, "Seek Bar"));
        ui.add(egui::Checkbox::new(&mut self.set.show_controls, "Controls"));
        ui.add(egui::Checkbox::new(&mut self.set.show_status, "Status"));
        ui.add(egui::Checkbox::new(&mut self.set.show_playlist, "Playlist"));
        ui.separator();
        ui.add(egui::Checkbox::new(&mut self.set.remaining_time, "Remaining Time"));
        ui.add(egui::Checkbox::new(&mut self.set.show_ms, "Show Milliseconds"));
        ui.add(egui::Checkbox::new(&mut self.set.hide_pointer, "Hide Pointer While Playing"));
        ui.separator();
        if ui.add(egui::Button::new("Options…").shortcut_text(if cfg!(target_os = "macos") { "O, ⌘," } else { "O" })).clicked() {
            self.open_options(None);
        }
        ui.separator();
        if ui.add(egui::Button::new("Full Screen").shortcut_text(sc("Alt+Enter"))).clicked() {
            self.toggle_fullscreen(&ctx);
        }
        ui.menu_button("Zoom", |ui| {
            for (label, f, key) in [("25%", 0.25, "Alt+`"), ("50%", 0.5, "Alt+1"), ("100%", 1.0, "Alt+2"), ("200%", 2.0, "Alt+3")] {
                if ui.add(egui::Button::new(label).shortcut_text(sc(key))).clicked() {
                    self.zoom(&ctx, f);
                }
            }
            if ui.add(egui::Button::new("Auto Fit").shortcut_text(sc("Alt+4"))).clicked() {
                self.auto_fit(&ctx, false);
            }
            if ui.add(egui::Button::new("Auto Fit (Larger Only)").shortcut_text(sc("Alt+5"))).clicked() {
                self.auto_fit(&ctx, true);
            }
        });
        ui.menu_button("Video Frame", |ui| {
            for (label, aspect, panscan) in [("Normal Size", true, 0.0), ("Stretch To Window", false, 0.0), ("Touch Window From Inside", true, 0.0), ("Touch Window From Outside", true, 1.0)] {
                if ui.button(label).clicked() {
                    self.mpv.set_flag("keepaspect", aspect);
                    self.mpv.set_f64("panscan", panscan);
                    self.set_osd(label);
                }
            }
            ui.separator();
            ui.menu_button("Aspect Ratio", |ui| {
                for (label, v) in ASPECTS {
                    if ui.button(*label).clicked() {
                        self.mpv.set_str("video-aspect-override", v);
                        self.set_osd(format!("Aspect ratio: {label}"));
                    }
                }
                ui.separator();
                if ui.button("Next Preset").clicked() {
                    self.next_aspect();
                }
            });
            if ui.button("Rotate Clockwise").clicked() {
                self.cmd(&["cycle-values", "video-rotate", "90", "180", "270", "0"]);
            }
            if ui.button("Reset").clicked() {
                self.mpv.set_str("video-aspect-override", "no");
                self.mpv.set_str("video-rotate", "0");
                self.mpv.set_flag("keepaspect", true);
                self.mpv.set_f64("panscan", 0.0);
            }
        });
        ui.separator();
        ui.menu_button("On Top", |ui| {
            for (label, v) in [("Default", OnTop::Default), ("Always", OnTop::Always), ("While Playing", OnTop::WhilePlaying), ("While Playing Video", OnTop::WhilePlayingVideo)] {
                let key = if v == OnTop::Always { sc("Ctrl+A") } else { String::new() };
                if ui.add(egui::Button::selectable(self.on_top == v, label).shortcut_text(key)).clicked() {
                    self.on_top = v;
                }
            }
        });
    }

    fn play_menu(&mut self, ui: &mut egui::Ui) {
        let idle = self.st.idle;
        if ui.add(egui::Button::new(if self.st.paused || idle { "Play" } else { "Pause" }).shortcut_text("Space")).clicked() {
            self.play_pause();
        }
        if ui.add_enabled(!idle, egui::Button::new("Stop").shortcut_text(".")).clicked() {
            self.stop();
        }
        if ui.add_enabled(!idle, egui::Button::new("Frame Step").shortcut_text(sc("Ctrl+Right"))).clicked() {
            self.cmd(&["frame-step"]);
        }
        if ui.add_enabled(!idle, egui::Button::new("Frame Step Back").shortcut_text(sc("Ctrl+Left"))).clicked() {
            self.cmd(&["frame-back-step"]);
        }
        ui.menu_button("Repeat", |ui| {
            let file = self.mpv.get_str("loop-file").is_some_and(|s| s != "no");
            let list = self.mpv.get_str("loop-playlist").is_some_and(|s| s != "no");
            if ui.add(egui::Button::selectable(file || list, "Forever")).clicked() {
                if file || list {
                    self.mpv.set_str("loop-file", "no");
                    self.mpv.set_str("loop-playlist", "no");
                } else {
                    self.mpv.set_str("loop-file", "inf");
                }
            }
            ui.separator();
            if ui.radio(file, "File").clicked() {
                self.mpv.set_str("loop-playlist", "no");
                self.mpv.set_str("loop-file", "inf");
            }
            if ui.radio(list, "Playlist").clicked() {
                self.mpv.set_str("loop-file", "no");
                self.mpv.set_str("loop-playlist", "inf");
            }
            ui.separator();
            if ui.add_enabled(!idle, egui::Button::new("A-B (Reset)")).clicked() {
                self.ab_reset();
            }
            if ui.add_enabled(!idle, egui::Button::new("A-B (Mark A)").shortcut_text("[")).clicked() {
                self.ab_mark(true);
            }
            if ui.add_enabled(!idle, egui::Button::new("A-B (Mark B)").shortcut_text("]")).clicked() {
                self.ab_mark(false);
            }
        });
        ui.separator();
        ui.menu_button("Playback Rate", |ui| {
            for &r in RATES {
                if ui.radio((self.st.speed - r).abs() < 1e-6, format!("{r:.2} x")).clicked() {
                    self.set_speed(r);
                }
            }
            ui.separator();
            let src = self.mpv.get_f64("container-fps").unwrap_or(0.0);
            ui.add_enabled_ui(src > 0.0, |ui| {
                for fps in [23.976, 24.0, 25.0, 29.97, 30.0, 50.0, 59.94, 60.0] {
                    if ui.button(format!("Play at {fps} fps")).on_hover_text(format!("source: {src:.3} fps")).clicked() {
                        self.rate_for_fps(fps);
                    }
                }
            });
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
        ui.menu_button("Secondary Subtitle Track", |ui| self.secondary_sub_menu(ui));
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
            ui.separator();
            if ui.add(egui::Button::selectable(self.set.normalize, "Normalize")).clicked() {
                self.toggle_normalize();
            }
            if ui.add(egui::Button::new("Boost to 150%")).clicked() {
                self.mpv.set_f64("volume", 150.0);
                self.set_osd("Volume: 150%");
            }
        });
        ui.menu_button("After Playback", |ui| {
            for (label, v) in [("Do Nothing", "nothing"), ("Play Next File in the Folder", "next"), ("Exit", "exit")] {
                if ui.radio(self.set.after_playback == v, label).clicked() {
                    self.set.after_playback = v.into();
                }
            }
        });
    }

    fn navigate_menu(&mut self, ui: &mut egui::Ui) {
        let idle = self.st.idle;
        if ui.add_enabled(!idle, egui::Button::new("Previous").shortcut_text("PgUp")).clicked() {
            self.skip(false);
        }
        if ui.add_enabled(!idle, egui::Button::new("Next").shortcut_text("PgDn")).clicked() {
            self.skip(true);
        }
        if ui.add_enabled(self.st.path.is_some(), egui::Button::new("Previous File").shortcut_text(sc("Ctrl+PgUp"))).clicked() {
            self.next_file(false);
        }
        if ui.add_enabled(self.st.path.is_some(), egui::Button::new("Next File").shortcut_text(sc("Ctrl+PgDn"))).clicked() {
            self.next_file(true);
        }
        if ui.add_enabled(!idle, egui::Button::new("Go To…").shortcut_text(sc("Ctrl+G"))).clicked() {
            self.open_goto();
        }
        ui.add_enabled_ui(!idle, |ui| {
            ui.menu_button("Jump", |ui| {
                for (label, d, key) in [
                    ("Forward (small)", self.jump(Jump::Small), ""),
                    ("Backward (small)", -self.jump(Jump::Small), ""),
                    ("Forward (medium)", self.jump(Jump::Medium), "Right"),
                    ("Backward (medium)", -self.jump(Jump::Medium), "Left"),
                    ("Forward (large)", self.jump(Jump::Large), ""),
                    ("Backward (large)", -self.jump(Jump::Large), ""),
                ] {
                    if ui.add(egui::Button::new(label).shortcut_text(key)).clicked() {
                        self.seek_rel(d, false);
                    }
                }
                ui.separator();
                if ui.add(egui::Button::new("Next Keyframe").shortcut_text("Shift+Right")).clicked() {
                    self.keyframe_step(true);
                }
                if ui.add(egui::Button::new("Previous Keyframe").shortcut_text("Shift+Left")).clicked() {
                    self.keyframe_step(false);
                }
                ui.separator();
                if ui.add(egui::Button::new("Jump to Beginning").shortcut_text("Home")).clicked() {
                    self.cmd(&["seek", "0", "absolute"]);
                }
            });
        });
        ui.separator();
        ui.menu_button("Chapters", |ui| {
            let n = self.mpv.get_i64("chapter-list/count").unwrap_or(0);
            if n == 0 {
                ui.add_enabled(false, egui::Button::new("No chapters"));
            }
            let cur = self.mpv.get_i64("chapter").unwrap_or(-1);
            for i in 0..n {
                let t = self.mpv.get_f64(&format!("chapter-list/{i}/time")).unwrap_or(0.0);
                let title = self.mpv.get_str(&format!("chapter-list/{i}/title")).unwrap_or_else(|| format!("Chapter {}", i + 1));
                if ui.radio(cur == i, format!("{}  {title}", fmt_time(t))).clicked() {
                    self.mpv.set_str("chapter", &i.to_string());
                }
            }
        });
    }

    fn help_menu(&mut self, ui: &mut egui::Ui) {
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
        if ui.button("Command Line Switches…").clicked() {
            self.dialog("Command Line Switches", cmdline::HELP, &[("OK", Act::Close)]);
        }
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
    }

    fn secondary_sub_menu(&mut self, ui: &mut egui::Ui) {
        let subs: Vec<Track> = self.st.tracks.iter().filter(|t| t.kind == "sub").cloned().collect();
        let cur = self.mpv.get_i64("secondary-sid");
        if ui.radio(cur.is_none(), "Off").clicked() {
            self.mpv.set_str("secondary-sid", "no");
        }
        for t in subs {
            if ui.radio(cur == Some(t.id), t.label()).clicked() {
                self.mpv.set_str("secondary-sid", &t.id.to_string());
            }
        }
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
        let audio_extra = kind == "audio";
        if kind == "video" && list.len() > 1 {
            ui.separator();
            if ui.button("Next Video Stream").clicked() {
                self.cycle_track("video", true);
            }
            if ui.button("Previous Video Stream").clicked() {
                self.cycle_track("video", false);
            }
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
            ui.checkbox(&mut self.set.sub_to_clipboard, "Copy Lines to Clipboard");
            let mut forced = self.mpv.get_flag("sub-forced-events-only").unwrap_or(false);
            if ui.checkbox(&mut forced, "Forced Only").changed() {
                self.toggle_forced_only();
            }
            let ext = self.st.tracks.iter().any(|t| t.kind == "sub" && t.selected && t.external);
            if ui.add_enabled(ext, egui::Button::new("Reload")).clicked() {
                self.reload_subtitles();
            }
            let mut ov = self.mpv.get_str("sub-ass-override").is_some_and(|s| s == "force");
            if ui.checkbox(&mut ov, "Override All Styles").changed() {
                self.mpv.set_str("sub-ass-override", if ov { "force" } else { "yes" });
            }
            ui.label(format!("Delay: {:.0} ms  (F1 / F2)", self.st.sub_delay * 1000.0));
        }
        if audio_extra {
            ui.separator();
            if ui.add_enabled(!self.st.idle, egui::Button::new("Load Audio…")).clicked() {
                self.audio_dialog();
            }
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
        p.rect_filled(track, 2.0, look::SEEK_TRACK);
        let dur = self.st.duration;
        if dur > 0.0 {
            let shown = self.seeking.unwrap_or(self.st.time);
            let x = track.left() + (shown / dur).clamp(0.0, 1.0) as f32 * track.width();
            let fill = egui::Rect::from_min_max(track.min, egui::pos2(x, track.max.y));
            if self.st.network && self.st.cached_ahead > 0.0 {
                // what is downloaded ahead, as a lighter band after the position
                let x2 = track.left() + ((self.st.time + self.st.cached_ahead) / dur).clamp(0.0, 1.0) as f32 * track.width();
                p.rect_filled(egui::Rect::from_min_max(egui::pos2(x, track.top()), egui::pos2(x2, track.bottom())), 2.0, look::SEEK_CACHE);
            }
            p.rect_filled(fill, 2.0, look::SEEK_FILL);
            let thumb = egui::Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::new(6.0, h - 4.0));
            p.rect_filled(thumb, 2.0, if resp.hovered() || resp.dragged() { look::ICON_HOVER } else { look::ICON });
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

    /// MPC-BE's toolbar: Play/Pause, Stop, Previous, Next, Frame Step, Open; the AUD and SUB
    /// track menus; the volume on the right.
    fn controls(&mut self, ui: &mut egui::Ui) {
        let idle = self.st.idle;
        let btn = |ui: &mut egui::Ui, icon: Icon, tip: &str, enabled: bool| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(34.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
            let hot = enabled && resp.hovered();
            if hot {
                ui.painter().rect_stroke(r.shrink(2.0), 4.0, egui::Stroke::new(1.5, look::ICON), egui::StrokeKind::Inside);
            }
            let color = if !enabled { look::ICON_OFF } else if hot { look::ICON_HOVER } else { look::ICON };
            draw_icon(ui.painter(), r, icon, color);
            resp.on_hover_text(tip).clicked()
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(4.0);
            let playing = !idle && !self.st.paused;
            if btn(ui, if playing { Icon::Pause } else { Icon::Play }, if playing { "Pause" } else { "Play" }, true) {
                self.play_pause();
            }
            if btn(ui, Icon::Stop, "Stop", !idle) {
                self.stop();
            }
            ui.add_space(6.0);
            if btn(ui, Icon::Prev, "Previous", !idle) {
                self.skip(false);
            }
            if btn(ui, Icon::Next, "Next", !idle) {
                self.skip(true);
            }
            if btn(ui, Icon::FrameStep, "Frame Step", !idle) {
                self.cmd(&["frame-step"]);
            }
            if btn(ui, Icon::Eject, "Open File…", true) {
                self.open_dialog();
            }
            ui.add_space(14.0);
            for (label, kind, tip) in [("AUD", "audio", "Audio track"), ("SUB", "sub", "Subtitles")] {
                let n = self.st.tracks.iter().filter(|t| t.kind == kind).count();
                let text = egui::RichText::new(label).monospace().size(13.0).color(if idle { look::ICON_OFF } else { look::ICON });
                let r = ui
                    .add_enabled_ui(!idle, |ui| {
                        // plain text, as MPC-BE's AUD / SUB, with a frame only while hovered or open
                        let w = &mut ui.style_mut().visuals.widgets;
                        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                        w.inactive.bg_stroke = egui::Stroke::NONE;
                        ui.menu_button(text, |ui| self.track_menu(ui, kind))
                    })
                    .inner;
                r.response.on_hover_text(format!("{tip}: {n} track{}", if n == 1 { "" } else { "s" }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                self.volume_wedge(ui);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
                let color = if resp.hovered() { look::ICON_HOVER } else { look::ICON };
                draw_icon(ui.painter(), r, if self.st.mute { Icon::Muted } else { Icon::Speaker }, color);
                if resp.on_hover_text(if self.st.mute { "Unmute" } else { "Mute" }).clicked() {
                    self.toggle_mute();
                }
            });
        });
    }

    /// The volume as MPC-BE draws it: a wedge that fills from the left; click or drag to set,
    /// wheel to step.
    fn volume_wedge(&mut self, ui: &mut egui::Ui) {
        let (r, resp) = ui.allocate_exact_size(Vec2::new(76.0, 20.0), Sense::click_and_drag());
        let p = ui.painter();
        let base = egui::Rect::from_min_max(egui::pos2(r.left() + 2.0, r.top() + 3.0), egui::pos2(r.right() - 2.0, r.bottom() - 3.0));
        let wedge = |x1: f32| {
            let f = (x1 - base.left()) / base.width();
            vec![base.left_bottom(), egui::pos2(x1, base.bottom()), egui::pos2(x1, base.bottom() - base.height() * f)]
        };
        p.add(egui::Shape::convex_polygon(wedge(base.right()), look::SEEK_TRACK, egui::Stroke::NONE));
        let level = if self.st.mute { 0.0 } else { (self.st.volume / 100.0).clamp(0.0, 1.0) as f32 };
        if level > 0.0 {
            p.add(egui::Shape::convex_polygon(wedge(base.left() + base.width() * level), look::ICON, egui::Stroke::NONE));
        }
        if let Some(pos) = resp.interact_pointer_pos() {
            if resp.dragged() || resp.clicked() {
                let v = ((pos.x - base.left()) / base.width()).clamp(0.0, 1.0) as f64 * 100.0;
                self.set_volume(v.round());
            }
        }
        if resp.hovered() {
            let d: f32 = ui.input(|i| i.raw.events.iter().filter_map(|e| if let egui::Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None }).sum());
            if d != 0.0 {
                self.set_volume(self.st.volume + d.signum() as f64 * 5.0);
            }
        }
        resp.on_hover_text(format!("Volume: {:.0}%", self.st.volume));
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let buffering = self.st.buffering.map(|p| format!("Buffering… {p}%"));
            let state = if self.error.is_some() {
                "Error"
            } else if let Some(b) = buffering.as_deref() {
                b
            } else if self.st.idle {
                if self.st.path.is_some() { "Stopped" } else { "No file" }
            } else if self.st.paused {
                "Paused"
            } else {
                "Playing"
            };
            ui.label(egui::RichText::new(state).color(look::TEXT_WEAK));
            if !self.st.idle && (self.st.speed - 1.0).abs() > 1e-6 {
                ui.label(format!("[{:.2}x]", self.st.speed));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.st.network {
                    // as MPC-BE's buffer readout for streams
                    ui.label(egui::RichText::new(format!("Buffer: {:.0} s", self.st.cached_ahead)).color(look::TEXT_WEAK))
                        .on_hover_text("Seconds downloaded ahead of the playback position");
                    ui.add_space(8.0);
                }
                if !self.st.idle {
                    let t = ui.add(egui::Label::new(self.time_text()).sense(Sense::click())).on_hover_text("Click: time played / time left");
                    if t.clicked() {
                        self.set.remaining_time = !self.set.remaining_time;
                    }
                }
            });
        });
    }

    fn video_area(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let ctx = ui.ctx().clone();
        let size = rect.size();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("video-size"), size));
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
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
            if let Some(e) = self.error.clone() {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(15.0), Color32::from_gray(170));
            } else if let Some(logo) = look::logo(&ctx) {
                // MPC-BE: the logo in the middle of the black area, nothing else
                let side = (rect.width().min(rect.height()) * 0.35).clamp(48.0, 180.0);
                let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(side));
                ui.painter().image(logo.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha(235));
            }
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

        // Options → Mouse
        if resp.double_clicked() {
            let a = self.set.mouse_double.clone();
            self.mouse_action(&ctx, &a);
        } else if resp.clicked() && !self.st.idle {
            let a = self.set.mouse_click.clone();
            self.mouse_action(&ctx, &a);
        }
        if resp.middle_clicked() {
            let a = self.set.mouse_middle.clone();
            self.mouse_action(&ctx, &a);
        }
        if resp.hovered() {
            let (back, fwd) = ctx.input(|i| (i.pointer.button_clicked(egui::PointerButton::Extra1), i.pointer.button_clicked(egui::PointerButton::Extra2)));
            for (pressed, forward) in [(back, false), (fwd, true)] {
                if !pressed {
                    continue;
                }
                match self.set.mouse_xbuttons.as_str() {
                    "file" => self.next_file(forward),
                    "jump" => {
                        let j = self.jump(Jump::Large);
                        self.seek_rel(if forward { j } else { -j }, self.set.jump_keyframes);
                    }
                    _ => {}
                }
            }
        }
        // with Caption & Menu hidden the video is the handle to move the window
        if resp.drag_started_by(egui::PointerButton::Primary) && !self.caption && !self.fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        // right-click: the whole menu, as MPC-HC's IDR_POPUP
        resp.context_menu(|ui| {
            if ui.add(egui::Button::new(if self.st.paused || self.st.idle { "Play" } else { "Pause" }).shortcut_text("Space")).clicked() {
                self.play_pause();
            }
            if ui.add(egui::Button::new(if self.fullscreen { "Exit Full Screen" } else { "Full Screen" }).shortcut_text(sc("Alt+Enter"))).clicked() {
                let c = ui.ctx().clone();
                self.toggle_fullscreen(&c);
            }
            ui.separator();
            self.all_menus(ui);
        });
        if resp.hovered() {
            // one volume step per wheel notch (Ctrl+wheel: large jump, as MPC-HC)
            let (notches, ctrl) = ctx.input(|i| {
                let n: f32 = i
                    .raw
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { delta, unit, .. } => Some(match unit {
                            egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y.signum(),
                            egui::MouseWheelUnit::Point => delta.y / 40.0,
                        }),
                        _ => None,
                    })
                    .sum();
                (n, i.modifiers.command)
            });
            let acc_key = egui::Id::unique("wheel-acc");
            let acc = ctx.data(|d| d.get_temp::<f32>(acc_key)).unwrap_or(0.0) + notches;
            let steps = acc.trunc();
            ctx.data_mut(|d| d.insert_temp(acc_key, acc - steps));
            if steps != 0.0 {
                let what = if ctrl { self.set.mouse_ctrl_wheel.clone() } else { self.set.mouse_wheel.clone() };
                match what.as_str() {
                    "volume" => self.set_volume(self.st.volume + steps as f64 * 5.0),
                    "seek" => self.seek_rel(steps as f64 * self.jump(Jump::Medium), self.set.jump_keyframes),
                    "jump" => self.seek_rel(steps as f64 * self.jump(Jump::Large), true),
                    _ => {}
                }
            }
        }
        // hide the pointer after 2 s without moving: always in full screen, in a window if chosen
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.pointer_moved = Instant::now();
        }
        if (self.fullscreen || self.set.hide_pointer) && !self.st.idle && !self.st.paused {
            if self.pointer_moved.elapsed() > Duration::from_secs(2) && resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::None);
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
    }

    fn mouse_action(&mut self, ctx: &egui::Context, a: &str) {
        match a {
            "playpause" if !self.st.idle => self.play_pause(),
            "fullscreen" => self.toggle_fullscreen(ctx),
            "mute" => self.toggle_mute(),
            _ => {}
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
        if !self.st.idle {
            self.watch_subtitles();
        }
        self.housekeeping();
        // the per-file Options wait for the video size (auto-zoom), or go at once without video
        let has_video = self.st.tracks.iter().any(|t| t.kind == "video");
        if self.loaded_pending && (self.st.width > 0 || (!has_video && !self.st.tracks.is_empty())) {
            self.loaded_pending = false;
            if self.smoke.is_none() {
                self.on_file_loaded(&ctx);
            }
        }
        // command lines (this run's, other starts', Finder's) wait until the video output is up
        if self.video.lock().unwrap().is_ready() {
            for r in instance::take() {
                self.apply_request(&ctx, r);
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if self.pending_open.is_some() && self.video.lock().unwrap().is_ready() {
            let f = self.pending_open.take().unwrap();
            self.open(&f);
        } else if self.pending_open.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        self.poll_updates(&ctx);
        self.smoke_test(&ctx);
        self.after_playback(&ctx, was_idle);
        self.apply_on_top_state(&ctx);
        if self.smoke.is_none() && self.set != self.saved {
            self.saved = self.set.clone();
            self.set.save();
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
            t if t.is_empty() => format!("mormiPlayer {}", updater::VERSION),
            _ if self.set.title_full_path && self.st.path.is_some() => format!("{} - mormiPlayer", self.st.path.as_ref().unwrap().display()),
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
        let show_menu = (!self.fullscreen && self.caption) || (self.fullscreen && near_top);
        let show_bottom = !self.fullscreen || near_bottom;

        if show_menu {
            egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        }
        if show_bottom && (self.set.show_seek || self.set.show_controls || self.set.show_status) {
            egui::Panel::bottom("bottom").frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 3))).show(ui, |ui| {
                let full = ui.max_rect().expand2(Vec2::new(4.0, 3.0));
                look::gradient(ui.painter(), full, look::BAR_TOP, look::BAR_BOTTOM);
                ui.painter().hline(full.x_range(), full.top(), egui::Stroke::new(1.0, Color32::from_rgb(0x3c, 0x3f, 0x46)));
                if self.set.show_seek {
                    self.seek_bar(ui);
                }
                if self.set.show_controls {
                    self.controls(ui);
                }
                if self.set.show_status {
                    let y = ui.cursor().top();
                    ui.painter().hline(full.x_range(), y, egui::Stroke::new(1.0, Color32::from_rgb(0x0c, 0x0c, 0x0e)));
                    ui.add_space(2.0);
                    self.status_bar(ui);
                }
            });
        }
        if self.set.show_playlist && !self.fullscreen {
            egui::Panel::right("playlist").resizable(true).default_size(260.0).show(ui, |ui| self.playlist_panel(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| self.video_area(ui));
        self.draw_goto(&ctx);
        self.draw_open(&ctx);
        self.draw_options(&ctx);
        self.draw_dialog(&ctx);

        if !self.st.idle && !self.st.paused {
            ctx.request_repaint_after(Duration::from_millis(250)); // keeps the clock moving
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.save_position();
        if self.smoke.is_none() {
            self.set.volume = self.st.volume;
            self.set.save();
        }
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
    FrameStep,
    Speaker,
    Muted,
    Eject,
}

/// Toolbar icons drawn as shapes, so they look the same on every system and font.
fn draw_icon(p: &egui::Painter, rect: egui::Rect, icon: Icon, color: Color32) {
    use egui::{pos2, Shape, Stroke};
    let c = rect.center();
    let s = 7.0; // half size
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
        Icon::Eject => {
            p.add(Shape::convex_polygon(vec![pos2(c.x - s, c.y + 1.0), pos2(c.x, c.y - s), pos2(c.x + s, c.y + 1.0)], color, Stroke::NONE));
            p.rect_filled(egui::Rect::from_min_max(pos2(c.x - s, c.y + 3.0), pos2(c.x + s, c.y + s)), 0.0, color);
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

/// yt-dlp on PATH, in the usual install places, or next to the player.
fn find_ytdl() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let mut dirs: Vec<PathBuf> = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).into_iter().collect();
    dirs.extend(std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default());
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    if let Some(h) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(h).join(".local/bin"));
    }
    dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file())
}

/// yt-dlp's format for a height limit (0 = best).
fn ytdl_format(height: u32) -> String {
    if height == 0 { "bestvideo+bestaudio/best".into() } else { format!("bestvideo[height<=?{height}]+bestaudio/best[height<=?{height}]/best") }
}

/// A URL that is a web page rather than a media file, so it needs yt-dlp.
fn is_web_page(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let ext = path.rsplit('/').next().and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_lowercase());
    !ext.is_some_and(|e| VIDEO_EXTS.contains(&e.as_str()) || ["m3u8", "mpd", "m3u", "pls"].contains(&e.as_str()))
}

/// mpv reports aspect overrides as numbers ("1.778") or as typed ("16:9").
fn aspect_eq(preset: &str, cur: &str) -> bool {
    let n = |s: &str| -> Option<f64> {
        if s == "no" || s == "-1" || s == "-1.000000" {
            return Some(-1.0);
        }
        match s.split_once(':') {
            Some((a, b)) => Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?),
            None => s.parse().ok(),
        }
    };
    matches!((n(preset), n(cur)), (Some(a), Some(b)) if (a - b).abs() < 0.01)
}

/// The window and taskbar icon (packaging/icon).
pub fn app_icon() -> Option<egui::IconData> {
    let (w, h, rgba) = decode_png(std::io::Cursor::new(include_bytes!("../packaging/icon/mormiplayer-256.png"))).ok()?;
    Some(egui::IconData { rgba, width: w as u32, height: h as u32 })
}

fn read_png(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    decode_png(std::io::BufReader::new(f))
}

pub fn decode_png_bytes(b: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    decode_png(std::io::Cursor::new(b))
}

fn decode_png(r: impl std::io::BufRead + std::io::Seek) -> Result<(usize, usize, Vec<u8>), String> {
    let mut dec = png::Decoder::new(r);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("indexed PNG".into()),
    };
    Ok((w, h, rgba))
}

/// Paths (existing files) and URLs from clipboard text, one per line; file:// URLs become paths.
pub fn clipboard_items(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim().trim_matches('"'))
        .filter(|l| !l.is_empty())
        .filter_map(|l| {
            if let Some(p) = l.strip_prefix("file://") {
                Some(p.replace("%20", " "))
            } else if l.contains("://") {
                Some(l.to_string())
            } else if Path::new(l).exists() {
                Some(l.to_string())
            } else {
                None
            }
        })
        .collect()
}

/// hh:mm:ss.mmm, for the Go To dialog.
pub fn fmt_time_ms(t: f64) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn fmt_time(t: f64) -> String {
    let t = t.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn registered_formats_open() {
        // every type the packages register for (packaging/formats.tsv) is one the player opens
        for line in include_str!("../packaging/formats.tsv").lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let ext = line.split('\t').next().unwrap();
            assert!(super::VIDEO_EXTS.contains(&ext), "{ext} is registered but not in VIDEO_EXTS");
        }
    }

    #[test]
    fn icon() {
        let i = super::app_icon().unwrap();
        assert_eq!((i.width, i.height), (256, 256));
    }

    use super::*;
    #[test]
    fn goto_times() {
        assert_eq!(parse_time("90"), Some(90.0));
        assert_eq!(parse_time("1:30"), Some(90.0));
        assert_eq!(parse_time("01:02:03.5"), Some(3723.5));
        assert_eq!(parse_time(""), None);
        assert_eq!(parse_time("a:b"), None);
        assert_eq!(parse_time("1:2:3:4"), None);
        assert_eq!(fmt_time_ms(3723.5), "01:02:03.500");
    }
    #[test]
    fn clipboard() {
        let items = clipboard_items("https://example.com/a.mp4\n\n  /no/such/file.mkv\nfile:///tmp/a%20b.mkv\n\"http://x/y\"\n");
        assert_eq!(items, vec!["https://example.com/a.mp4", "/tmp/a b.mkv", "http://x/y"]);
    }
    #[test]
    fn web() {
        assert!(is_web_page("https://www.youtube.com/watch?v=abc"));
        assert!(!is_web_page("https://example.com/v/clip.mp4?x=1"));
        assert!(!is_web_page("https://example.com/live/index.m3u8"));
        assert!(ytdl_format(720).contains("height<=?720"));
        assert!(aspect_eq("16:9", "1.777778"));
        assert!(aspect_eq("no", "-1.000000"));
        assert!(!aspect_eq("4:3", "1.777778"));
    }
    #[test]
    fn times() {
        assert_eq!(fmt_time(0.0), "00:00:00");
        assert_eq!(fmt_time(3725.9), "01:02:05");
    }
}
