//! The main window, laid out like MPC-HC: menu bar, video, seek bar, toolbar and status bar.
//! Menu names, order and default shortcuts follow MPC-HC (src/mpc-hc/mpc-hc.rc and
//! AppSettings.cpp in clsid2/mpc-hc); see docs/mpc-hc-parity.md.

use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use eframe::{
    egui::{self, Color32, Key, Sense, Vec2},
    egui_glow,
};

#[path = "options.rs"]
mod options;
#[path = "dialogs.rs"]
mod dialogs;
#[path = "menus.rs"]
mod menus;
#[path = "keys.rs"]
mod keys;
#[path = "playlist.rs"]
mod playlist;
#[path = "history.rs"]
mod history;
#[path = "preview.rs"]
mod preview;
#[cfg(target_os = "macos")]
#[path = "macmenu.rs"]
mod macmenu;

use crate::{
    cmdline, instance, look,
    folder,
    mpv::{self, Mpv, Track},
    paths,
    settings::Settings,
    updater,
    video::{Shared, Video},
    Args,
};

pub const VIDEO_EXTS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "mov", "webm", "ts", "m2ts", "mts", "mpg", "mpeg", "vob", "ogv", "ogg", "ogm",
    "flv", "wmv", "asf", "3gp", "divx", "xvid", "rm", "rmvb", "mxf", "y4m", "h264", "h265", "hevc", "mp3",
    "flac", "m4a", "aac", "opus", "wav", "mka", "mk3d", "3g2", "oga", "ac3", "dts", "wma", "m3u", "m3u8", "pls", "mpcpl",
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

impl OnTop {
    /// The name settings.json keeps it under.
    fn name(self) -> &'static str {
        match self {
            OnTop::Default => "default",
            OnTop::Always => "always",
            OnTop::WhilePlaying => "playing",
            OnTop::WhilePlayingVideo => "playing_video",
        }
    }

    fn from_name(s: &str) -> OnTop {
        [OnTop::Always, OnTop::WhilePlaying, OnTop::WhilePlayingVideo].into_iter().find(|v| v.name() == s).unwrap_or(OnTop::Default)
    }
}

/// The Go To dialog (MPC-HC's GoToDlg): a time or a frame number.
struct GoTo {
    time: String,
    frame: String,
    error: Option<String>,
    focus: bool,
    /// the frame field was used last: Go goes to the frame
    by_frame: bool,
}

/// Menu shortcut text: MPC-HC's Ctrl/Alt become ⌘/⌥ on macOS.
/// macOS "natural" scrolling (on by default) turns the wheel's direction around before it
/// reaches the app, so fingers moving up would turn the volume down. The player wants the hand's
/// direction: up is louder and forward, as on a mouse wheel without natural scrolling.
fn wheel_sign() -> f32 {
    static SIGN: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SIGN.get_or_init(|| {
        if !cfg!(target_os = "macos") {
            return 1.0;
        }
        let out = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", "com.apple.swipescrolldirection"]).output();
        // not set at all means the default, natural scrolling
        let natural = out.map(|o| !o.status.success() || String::from_utf8_lossy(&o.stdout).trim() != "0").unwrap_or(true);
        if natural {
            -1.0
        } else {
            1.0
        }
    })
}

/// Site screenshots of the Windows and Linux look, taken on a Mac (MORMIPLAYER_SMOKE_PC_LOOK in a
/// smoke run): the menus in the window, with Ctrl and Alt key names.
pub(crate) fn pc_look() -> bool {
    static PC: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PC.get_or_init(|| std::env::var_os("MORMIPLAYER_SMOKE_PC_LOOK").is_some() && std::env::args().any(|a| a == "--smoke-test"))
}

/// Site screenshots: the menu named in MORMIPLAYER_SMOKE_MENU is drawn open.
pub(crate) fn smoke_menu() -> Option<String> {
    static M: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    M.get_or_init(|| std::env::var("MORMIPLAYER_SMOKE_MENU").ok().filter(|_| std::env::args().any(|a| a == "--smoke-test"))).clone()
}

fn sc(s: &str) -> String {
    if cfg!(target_os = "macos") && !pc_look() {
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
    pointer_hidden: bool,
    /// the full-screen bottom bar's height, measured as it is drawn
    bar_height: f32,
    fullscreen: bool,
    osd: Option<(String, Instant)>,
    error: Option<String>,
    dialog: Option<Dialog>,
    update_rx: Option<mpsc::Receiver<updater::Msg>>,
    update_pending: Option<updater::Release>,
    /// the update step shown in the title bar while Check for Updates / Download and Install runs
    update_status: Option<String>,
    started: Instant,
    seeking: Option<f64>,
    smoke: Option<f64>,
    smoke_loaded: bool,
    smoke_error: Option<String>,
    /// a file to open once the video output is ready (libmpv's vo needs the render context)
    pending_open: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    report: Option<PathBuf>,
    screenshot_asked: bool,
    smoke_key_sent: bool,
    fullscreen_asked: Option<Instant>,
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
    /// a click on the video waiting to see whether a second one makes it a double click
    /// the playlist panel's search text
    pl_filter: String,
    /// the playlists in tabs (MPC-BE), and the tab being renamed
    tabs: playlist::Tabs,
    pl_rename: Option<(usize, String)>,
    history: history::History,
    history_dlg: Option<history::HistoryDlg>,
    /// the path last put in the history, so a file is added once when it starts
    history_last: String,
    /// the seek bar's preview picture, started the first time it is wanted
    preview: Option<preview::Preview>,
    /// the playing file is on a network share (SMB, NFS…): buffered like a stream
    netfs: bool,
    /// frames drawn so far, up to a few (the startup focus on Windows)
    startup_frames: u32,
    /// frames to wait before a system message box opens (the title updates first)
    dialog_delay: u8,
    /// the display rate handed to mpv, and when it was last looked up
    display_hz: f64,
    display_checked: Instant,
    /// dropped and late frames so far, and when that count last went up (status bar)
    drops: i64,
    drops_seen: Option<Instant>,
    /// the chapters of the playing file: (start, title), and the path they belong to
    chapters: (String, Vec<(f64, String)>),
    /// the next open() is one of several files given together: no folder around it
    no_folder_once: bool,
    /// when the playback position was last written (see housekeeping)
    position_saved: Instant,
    was_paused: bool,
    /// the player window is on top now, so its dialogs must be too
    top_now: bool,
    /// every command's keys (Options → Keys)
    keys: std::collections::HashMap<&'static str, Vec<keys::Combo>>,
    /// macOS: the menus in the system menu bar
    #[cfg(target_os = "macos")]
    mac_menu: Option<macmenu::MacMenu>,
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
        // a smoke run keeps the user's settings out, unless a test hands it its own
        let settings = if smoke {
            std::env::var_os("MORMIPLAYER_SMOKE_SETTINGS")
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|t| serde_json::from_str(&t).ok())
                .map(|v| Settings::from_json(&v))
                .unwrap_or_default()
        } else {
            Settings::load()
        };
        // playback positions are kept by mpv's watch-later files (MPC-HC: remember file position)
        let watch_dir = paths::config_dir().map(|d| d.join("positions").to_string_lossy().into_owned()).unwrap_or_default();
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
            // on macOS the zero-copy VideoToolbox textures are rectangle textures that the
            // gpu-next scalers cannot sample (the scaler is then switched off), so decode in
            // hardware and copy the frames back; elsewhere keep zero-copy
            ("hwdec", if cfg!(target_os = "macos") { "auto-copy-safe" } else { "auto-safe" }),
            ("keep-open", "yes"), // stay on the last frame at the end, like MPC-HC
            ("idle", "yes"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("config", "no"),
            ("terminal", if smoke { "yes" } else { "no" }),
            // the smoke test also logs which renderer (gpu-next or gpu) draws the video
            ("msg-level", if smoke { "all=warn,libmpv_render=v" } else { "all=warn" }),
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
            // 120 s of 4K HDR (40-60 Mbit/s) is up to ~900 MB
            ("demuxer-max-bytes", "1GiB"),
            ("demuxer-max-back-bytes", "150MiB"),
            ("cache-pause", "yes"),
            ("cache-pause-initial", "yes"),
            ("cache-pause-wait", "3"),
            // audio is the clock. Display sync (display-resample, interpolation) was measured
            // in 0.17.0: with the render API's frames drawn from egui's loop, mpv sees them late
            // (1300+ delayed frames in 12 s, A/V off by 0.3 s), audio sync drops none
            ("video-sync", "audio"),
            ("network-timeout", "30"),
            // HTTP(S): reconnect a dropped connection instead of ending the stream
            ("stream-lavf-o", "reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,reconnect_delay_max=5"),
        ];
        // MORMIPLAYER_MPV_OPTS="name=value,name=value": extra mpv options, for troubleshooting
        let extra = std::env::var("MORMIPLAYER_MPV_OPTS").unwrap_or_default();
        let mut opts = opts;
        for kv in extra.split(',').filter(|s| !s.is_empty()) {
            if let Some((k, v)) = kv.split_once('=') {
                opts.push((k, v));
            }
        }
        let mpv = Arc::new(Mpv::new(&opts, wake).map_err(|e| format!("Could not start libmpv: {e}"))?);
        // a file on a network share: turn the cache on before it opens (see poll_mpv)
        mpv.hook_add("on_load", 0, 50);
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
            pointer_hidden: false,
            bar_height: 70.0,
            fullscreen: false,
            osd: None,
            error: None,
            dialog: None,
            update_rx: None,
            update_status: None,
            update_pending: None,
            started: Instant::now(),
            seeking: None,
            smoke: args.smoke_test,
            smoke_loaded: false,
            smoke_error: None,
            pending_open: None,
            screenshot: args.screenshot.clone(),
            report: args.report.clone(),
            screenshot_asked: false,
            smoke_key_sent: false,
            fullscreen_asked: None,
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
            pl_filter: String::new(),
            // a smoke run reads the tabs only when a test gives it its own settings (and home)
            tabs: if smoke && std::env::var_os("MORMIPLAYER_SMOKE_SETTINGS").is_none() { playlist::Tabs::default() } else { playlist::Tabs::load() },
            pl_rename: None,
            history: history::History::load(),
            history_dlg: None,
            history_last: String::new(),
            preview: None,
            netfs: false,
            startup_frames: 0,
            dialog_delay: 0,
            display_hz: 0.0,
            display_checked: Instant::now() - Duration::from_secs(10),
            drops: 0,
            drops_seen: None,
            chapters: (String::new(), Vec::new()),
            no_folder_once: false,
            position_saved: Instant::now(),
            was_paused: false,
            top_now: false,
            keys: Default::default(),
            #[cfg(target_os = "macos")]
            mac_menu: Some(macmenu::MacMenu::install(&cc.egui_ctx)),
            loaded_pending: false,
        };
        // for screenshots of the Options pages in a smoke run (scripts/options-shots.sh)
        if smoke {
            if let Ok(page) = std::env::var("MORMIPLAYER_SMOKE_OPTIONS") {
                // drawn inside the player window so the screenshot shows it, unless asked not to
                cc.egui_ctx.set_embed_viewports(std::env::var_os("MORMIPLAYER_SMOKE_WINDOWS").is_none());
                p.open_options(options::page_named(&page));
            }
            if std::env::var_os("MORMIPLAYER_SMOKE_HISTORY").is_some() {
                cc.egui_ctx.set_embed_viewports(true);
                p.open_history();
            }
            if std::env::var_os("MORMIPLAYER_SMOKE_OPEN").is_some() {
                cc.egui_ctx.set_embed_viewports(true);
                p.open_url_dialog();
            }
            if std::env::var_os("MORMIPLAYER_SMOKE_GOTO").is_some() {
                cc.egui_ctx.set_embed_viewports(true);
                p.open_goto();
            }
            if std::env::var_os("MORMIPLAYER_SMOKE_ALERT").is_some() {
                cc.egui_ctx.set_embed_viewports(true);
                p.dialog("Check for Updates", format!("mormiPlayer {} is the latest version.", updater::VERSION), &[("OK", Act::Close)]);
            }
        }
        if p.set.normalize {
            p.cmd(&["af", "add", NORMALIZE]);
        }
        p.on_top = OnTop::from_name(&p.set.on_top);
        if !p.set.caption {
            p.caption = false;
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
        }
        p.apply_settings();
        look::apply(&cc.egui_ctx);
        instance::set_context(&cc.egui_ctx);
        #[cfg(unix)]
        quit_on_signal(&cc.egui_ctx);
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
        self.to_main();
        let p = path.to_string_lossy().into_owned();
        if ext == "mpcpl" {
            // MPC-HC's playlist: mpv does not read it, so its entries go in one by one
            let items = std::fs::read_to_string(path).map(|t| playlist::parse_mpcpl(&t, path.parent().unwrap_or(Path::new(".")))).unwrap_or_default();
            if items.is_empty() {
                self.set_osd("The playlist is empty or could not be read");
                return;
            }
            for (i, f) in items.iter().enumerate() {
                self.cmd(&["loadfile", f, if i == 0 { "replace" } else { "append" }]);
            }
        } else {
            self.cmd(&["loadfile", &p, "replace"]);
        }
        if self.set.auto_load_folder && !self.no_folder_once {
            self.load_folder_around(path);
        }
        self.no_folder_once = false;
        self.mpv.set_flag("pause", !self.set.auto_play);
        self.st.path = Some(path.to_path_buf());
        if self.smoke.is_none() {
            self.set.add_recent(&p);
        }
    }

    /// Options → Playback → Add the other files in the folder (MPC-HC): the folder's media files,
    /// in natural order, go into the playlist before and after the file that opened.
    fn load_folder_around(&mut self, path: &Path) {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if !path.is_file() || matches!(ext.as_str(), "m3u" | "m3u8" | "pls" | "mpcpl") {
            return;
        }
        let Some(dir) = path.parent() else { return };
        let files: Vec<PathBuf> = folder::media_in(dir).into_iter().filter(|f| {
            let e = f.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            !matches!(e.as_str(), "m3u" | "m3u8" | "pls" | "mpcpl")
        }).collect();
        let Some(at) = files.iter().position(|f| f == path) else { return };
        for (i, f) in files[..at].iter().enumerate() {
            let s = f.to_string_lossy().into_owned();
            let i = i.to_string();
            self.cmd(&["loadfile", &s, "insert-at", &i]);
        }
        for f in &files[at + 1..] {
            let s = f.to_string_lossy().into_owned();
            self.cmd(&["loadfile", &s, "append"]);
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
        self.set.sub_forced_only = on;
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
        let f = |t: f64| {
            let s = if self.set.show_ms { fmt_time_ms(t) } else { fmt_time(t) };
            self.drop_hours(s)
        };
        if self.set.remaining_time {
            format!("-{} / {}", f((self.st.duration - self.st.time).max(0.0)), f(self.st.duration))
        } else {
            format!("{} / {}", f(self.st.time), f(self.st.duration))
        }
    }

    /// A time for the status bar or the OSD, without "00:" for files under an hour unless
    /// Show Zero Hours is on (MPC-BE).
    pub(super) fn fmt(&self, t: f64) -> String {
        self.drop_hours(fmt_time(t))
    }

    fn drop_hours(&self, s: String) -> String {
        if self.set.zero_hours || self.st.duration >= 3600.0 {
            s
        } else {
            s.strip_prefix("00:").map(String::from).unwrap_or(s)
        }
    }

    /// Subtitle Position Left / Right: mpv cannot move a line sideways step by step, so the lines
    /// go to the left edge, the middle or the right edge.
    pub(super) fn sub_side(&mut self, right: bool) {
        let now = self.mpv.get_str("sub-align-x").unwrap_or_default();
        let next = match (now.as_str(), right) {
            ("left", true) | ("right", false) => "center",
            (_, true) => "right",
            (_, false) => "left",
        };
        self.mpv.set_str("sub-align-x", next);
        self.set_osd(format!("Subtitles: {next}"));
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
                self.to_main();
                if opts.is_empty() {
                    self.cmd(&["loadfile", &target, "replace"]);
                } else {
                    self.cmd(&["loadfile", &target, "replace", "-1", &opts.join(",")]);
                }
                self.st.path = (!target.contains("://")).then(|| f.clone());
                if self.smoke.is_none() {
                    self.set.add_recent(&target);
                }
                if media.len() == 1 && self.set.auto_load_folder {
                    self.load_folder_around(f);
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
        let on_top = self.top_now;
        let Some(d) = &mut self.open_dlg else { return };
        let mut ok = false;
        let mut close = false;
        let mut browse = 0;
        let mut height = self.set.web_height;
        let has_ytdl = self.ytdl.is_some();
        let win = dialogs::Win { key: "open", title: "Open", size: Vec2::new(600.0, 220.0), resizable: false, on_top };
        let closed = dialogs::show(ctx, win, |ui| {
            egui::Grid::new(egui::Id::unique("open-grid")).num_columns(3).spacing([12.0, 10.0]).show(ui, |ui| {
                ui.label("File or URL");
                let t = ui.add_sized([360.0, 30.0], dialogs::field(&mut d.target).hint_text("File, folder or web address"));
                if d.focus {
                    t.request_focus();
                    d.focus = false;
                }
                if t.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ok = true;
                }
                if ui.add(dialogs::secondary("Browse…")).clicked() {
                    browse = 1;
                }
                ui.end_row();
                ui.label("Dub audio");
                ui.add_sized([360.0, 30.0], dialogs::field(&mut d.dub).hint_text("Optional"));
                if ui.add(dialogs::secondary("Browse…")).clicked() {
                    browse = 2;
                }
                ui.end_row();
                ui.label("Web video");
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
                ui.weak("YouTube and other web pages need yt-dlp, which was not found. Direct media URLs work without it.");
            }
            dialogs::footer(ui, |ui| {
                if ui.add(dialogs::primary("Open")).clicked() {
                    ok = true;
                }
                if ui.add(dialogs::secondary("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if closed {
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
        self.record_history();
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
        // the position is saved on pause and every 30 s too, not only on close and quit, so a
        // crash or a forced stop does not lose it
        if !self.st.idle && self.set.remember_position {
            let paused_now = self.st.paused && !self.was_paused;
            if paused_now || (!self.st.paused && self.position_saved.elapsed() > Duration::from_secs(30)) {
                self.save_position();
                self.position_saved = Instant::now();
            }
        }
        self.was_paused = self.st.paused;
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

    /// The seek bar, the controls and the status bar, on their gradient; `full` is the bar's
    /// whole rectangle, margins included.
    fn bottom_bar(&mut self, ui: &mut egui::Ui, full: egui::Rect) {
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
        if self.smoke.is_some() || self.st.idle || !self.set.remember_position {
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
        self.set.mute = m;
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
        // the system takes a moment to switch: until then the window's own state is not read back
        self.fullscreen_asked = Some(Instant::now());
        // the 5 s before the pointer hides start now, not at the next mouse move
        self.pointer_moved = Instant::now();
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        ctx.request_repaint_after(Duration::from_millis(100));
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

    /// Zoom Window + / − (MPC-HC): the window grows or shrinks in steps of 10% of the video size.
    fn zoom_step(&mut self, ctx: &egui::Context, bigger: bool) {
        if self.st.width <= 0 || self.fullscreen {
            return;
        }
        let now = self.video_rect_size(ctx).x * ctx.pixels_per_point() / self.st.width as f32;
        let steps = (now * 10.0).round() + if bigger { 1.0 } else { -1.0 };
        let f = (steps / 10.0).clamp(0.1, 4.0);
        self.zoom(ctx, f);
        self.set_osd(format!("Zoom: {:.0}%", f * 100.0));
    }

    fn video_rect_size(&self, ctx: &egui::Context) -> Vec2 {
        ctx.data(|d| d.get_temp::<Vec2>(egui::Id::unique("video-size"))).unwrap_or(Vec2::ZERO)
    }

    fn check_updates(&mut self) {
        let (tx, rx) = mpsc::channel();
        updater::check(tx);
        self.update_rx = Some(rx);
        self.update_status = Some("Checking for updates…".into());
    }

    fn dialog(&mut self, title: &str, text: impl Into<String>, buttons: &[(&str, Act)]) {
        // the system box blocks the window: let the title catch up first (e.g. drop "Checking
        // for updates…")
        self.dialog_delay = 2;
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
            Act::OpenReleasePage => {
                let page = self.update_pending.take().map_or(updater::PAGE.to_string(), |r| r.page);
                updater::open_page(&page);
            }
            Act::InstallUpdate => {
                if let Some(r) = &self.update_pending {
                    let (tx, rx) = mpsc::channel();
                    updater::download(r, tx);
                    self.update_rx = Some(rx);
                    let v = r.version.clone();
                    self.update_status = Some(updater::progress_text(&v, 0, 1));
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
            by_frame: false,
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
        self.set.caption = self.caption;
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
        // macOS resets a window's level when it leaves full screen, gets or loses its title bar
        // or comes back from being hidden: the level is sent again after each of those
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        // and once more when a full-screen switch has finished (the system animates it)
        let switching = self.fullscreen_asked.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        let state = (want, self.fullscreen, self.caption, focused, switching);
        let key = egui::Id::unique("on-top-applied");
        let applied = ctx.data(|d| d.get_temp::<(bool, bool, bool, bool, bool)>(key));
        self.top_now = want;
        if applied != Some(state) && (want || applied.is_some_and(|a| a.0)) {
            ctx.data_mut(|d| d.insert_temp(key, state));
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

    fn save_playlist(&mut self) {
        let n = self.mpv.get_i64("playlist-count").unwrap_or(0);
        let items: Vec<String> = (0..n).filter_map(|i| self.mpv.get_str(&format!("playlist/{i}/filename"))).collect();
        match playlist::save_dialog(&items) {
            Some(Ok(())) => self.set_osd("Playlist saved"),
            Some(Err(e)) => self.dialog("Save Playlist", format!("Could not save the playlist.\n\n{e}"), &[("OK", Act::Close)]),
            None => {}
        }
    }

    fn draw_goto(&mut self, ctx: &egui::Context) {
        let on_top = self.top_now;
        let Some(g) = &mut self.goto else { return };
        let fps = self.mpv.get_f64("container-fps").unwrap_or(0.0);
        let mut go: Option<f64> = None;
        let mut close = false;
        let win = dialogs::Win { key: "goto", title: "Go To", size: Vec2::new(420.0, 200.0), resizable: false, on_top };
        let closed = dialogs::show(ctx, win, |ui| {
            let mut enter = None;
            egui::Grid::new(egui::Id::unique("goto-grid")).num_columns(3).spacing([12.0, 10.0]).show(ui, |ui| {
                ui.label("Time");
                let t = ui.add_sized([160.0, 30.0], dialogs::field(&mut g.time));
                if g.focus {
                    t.request_focus();
                    g.focus = false;
                }
                if t.gained_focus() || t.changed() {
                    g.by_frame = false;
                }
                if t.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    enter = Some(false);
                }
                ui.weak("hh:mm:ss.ms");
                ui.end_row();
                ui.label("Frame");
                let f = ui.add_enabled_ui(fps > 0.0, |ui| ui.add_sized([160.0, 30.0], dialogs::field(&mut g.frame))).inner;
                if f.gained_focus() || f.changed() {
                    g.by_frame = true;
                }
                if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    enter = Some(true);
                }
                ui.weak(if fps > 0.0 { format!("{fps:.3} fps") } else { "no frame rate".into() });
                ui.end_row();
            });
            if let Some(e) = &g.error {
                ui.colored_label(Color32::from_rgb(0xff, 0x6b, 0x6b), e);
            }
            let mut go_by = enter;
            dialogs::footer(ui, |ui| {
                if ui.add(dialogs::primary("Go")).clicked() {
                    go_by = Some(g.by_frame && fps > 0.0);
                }
                if ui.add(dialogs::secondary("Cancel")).clicked() {
                    close = true;
                }
            });
            match go_by {
                Some(true) => match g.frame.trim().parse::<f64>() {
                    Ok(n) if n >= 0.0 => go = Some(n / fps),
                    _ => g.error = Some("Not a frame number.".into()),
                },
                Some(false) => match parse_time(&g.time) {
                    Some(v) => go = Some(v),
                    None => g.error = Some("Not a time: use hh:mm:ss.ms.".into()),
                },
                None => {}
            }
        });
        if closed {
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
                mpv::EVENT_HOOK => {
                    // on_load: mpv is about to open the file. A file on a mounted network share
                    // looks local to mpv, which then reads it without a cache, so a slow moment
                    // of the share stalls playback: buffer it like a network stream
                    let h = unsafe { &*(e.data as *const mpv::EventHook) };
                    let id = h.id;
                    let path = self.mpv.get_str("stream-open-filename").unwrap_or_default();
                    self.netfs = crate::netfs::is_network_path(&path);
                    if self.netfs {
                        self.mpv.set_str("file-local-options/cache", "yes");
                        // fewer, larger reads over SMB/NFS
                        self.mpv.set_str("file-local-options/stream-buffer-size", "4MiB");
                    }
                    self.mpv.hook_continue(id);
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
        self.st.network = !self.st.idle && (self.netfs || m.get_flag("demuxer-via-network").unwrap_or(false));
        if self.st.network {
            self.st.buffering = m.get_flag("paused-for-cache").unwrap_or(false).then(|| m.get_i64("cache-buffering-state").unwrap_or(0));
            self.st.cached_ahead = m.get_f64("demuxer-cache-duration").unwrap_or(0.0);
        } else {
            self.st.buffering = None;
            self.st.cached_ahead = 0.0;
        }
    }

    /// Keeps mpv told the display's refresh rate (the window may move to another display) and
    /// notices dropped or late frames, which the status bar then shows for a few seconds.
    fn watch_timing(&mut self, ctx: &egui::Context) {
        if self.display_checked.elapsed() >= Duration::from_secs(2) {
            self.display_checked = Instant::now();
            let at = ctx.input(|i| i.viewport().outer_rect).map(|r| (r.center().x as f64, r.center().y as f64));
            if let Some(hz) = crate::display::refresh_rate(at) {
                if (hz - self.display_hz).abs() > 0.01 {
                    self.display_hz = hz;
                    self.mpv.set_str("display-fps-override", &format!("{hz}"));
                }
            }
        }
        if self.st.idle {
            self.drops = 0;
            self.drops_seen = None;
            return;
        }
        let m = &self.mpv;
        let n = m.get_i64("frame-drop-count").unwrap_or(0) + m.get_i64("decoder-frame-drop-count").unwrap_or(0) + m.get_i64("vo-delayed-frame-count").unwrap_or(0);
        if n < self.drops {
            self.drops = n; // a new file
        } else if n > self.drops {
            self.drops = n;
            // the first frames of a file or a seek are not a stutter
            if self.st.time > 2.0 && !self.st.paused && self.st.buffering.is_none() {
                self.drops_seen = Some(Instant::now());
            }
        }
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.update_rx else { return };
        let Ok(msg) = rx.try_recv() else { return };
        if let updater::Msg::Progress(text) = msg {
            self.update_status = Some(text);
            ctx.request_repaint();
            return;
        }
        self.update_rx = None;
        self.osd = None;
        self.update_status = None;
        match msg {
            updater::Msg::Progress(_) => {}
            updater::Msg::UpToDate => {
                self.dialog("Check for Updates", format!("mormiPlayer {} is the latest version.", updater::VERSION), &[("OK", Act::Close)])
            }
            updater::Msg::Failed(e) => self.dialog("Check for Updates", format!("The update did not work.\n\n{e}"), &[("OK", Act::Close)]),
            updater::Msg::Available(rel) => {
                let all = updater::plain_notes(&rel.notes);
                let mut notes: String = all.chars().take(800).collect();
                if notes.len() < all.len() {
                    notes.push('…');
                }
                let mut head = format!("mormiPlayer {} is available. You have {}.", rel.version, updater::VERSION);
                if !notes.is_empty() {
                    head.push_str(&format!("\n\nWhat's new:\n{notes}"));
                }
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
            updater::Msg::Downloaded(pkg) => match {
                // the title shows each step; the window closes right after
                let v = self.update_pending.as_ref().map(|r| r.version.clone()).unwrap_or_default();
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("Installing mormiPlayer {v}… - mormiPlayer")));
                updater::install(&pkg)
            } {
                Ok(()) => {
                    let v = self.update_pending.as_ref().map(|r| r.version.clone()).unwrap_or_default();
                    self.update_status = Some(format!("Restarting with mormiPlayer {v}…"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("Restarting with mormiPlayer {v}… - mormiPlayer")));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close)
                }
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
        #[cfg(target_os = "macos")]
        let menu_bar = self.mac_menu.as_ref().map(|m| m.titles());
        #[cfg(not(target_os = "macos"))]
        let menu_bar: Option<Vec<String>> = None;
        let out = serde_json::json!({
            "ok": ok,
            "system_menu_bar": menu_bar,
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
            "decoder_drops": self.mpv.get_i64("decoder-frame-drop-count"),
            "vo_delayed": self.mpv.get_i64("vo-delayed-frame-count"),
            "mistimed": self.mpv.get_i64("mistimed-frame-count"),
            "video_sync": self.mpv.get_str("video-sync"),
            "display_fps": self.mpv.get_f64("display-fps"),
            "estimated_vf_fps": self.mpv.get_f64("estimated-vf-fps"),
            "cache": self.mpv.get_str("cache"),
            "fullscreen": self.fullscreen,
            "preview": self.preview.as_ref().and_then(|p| p.shown.as_ref()).map(|(_, t, tex)| serde_json::json!({"time": t, "size": tex.resolution()})),
            "chapters": self.chapters.1.len(),
            "playlist_count": self.mpv.get_i64("playlist-count"),
            "playlist_pos": self.mpv.get_i64("playlist-pos"),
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

    fn dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        // a video first, then any subtitle that came with it
        let (subs, media): (Vec<_>, Vec<_>) = files.into_iter().partition(|p| {
            SUB_EXTS.contains(&p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str())
        });
        if let Some(m) = media.first() {
            self.no_folder_once = media.len() > 1;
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
            // chapter marks (MPC-HC): a small notch at each chapter's start
            self.load_chapters();
            let tick = Color32::from_rgb(0xd8, 0xdb, 0xe0);
            for (ct, _) in &self.chapters.1 {
                if *ct > 0.0 {
                    let cx = track.left() + (ct / dur).clamp(0.0, 1.0) as f32 * track.width();
                    p.vline(cx, egui::Rangef::new(track.top() - 2.0, track.bottom() + 2.0), egui::Stroke::new(1.0, tick));
                }
            }
            let thumb = egui::Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::new(6.0, h - 4.0));
            p.rect_filled(thumb, 2.0, if resp.hovered() || resp.dragged() { look::ICON_HOVER } else { look::ICON });
            // a smoke run can show the preview at the middle without a pointer
            if self.smoke.is_some() && std::env::var_os("MORMIPLAYER_SMOKE_PREVIEW").is_some() {
                self.seek_preview(ui, rect, track.center().x, dur / 2.0, &fmt_time(dur / 2.0));
            }
            if let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos()) {
                let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64 * dur;
                if resp.hovered() || resp.dragged() {
                    // the chapter under the pointer, by its name
                    let chapter = self.chapters.1.iter().rev().find(|(ct, _)| *ct <= t).map(|(_, n)| n.clone()).filter(|n| !n.is_empty());
                    let label = match chapter {
                        Some(c) => format!("{}  {c}", fmt_time(t)),
                        None => fmt_time(t),
                    };
                    if !self.seek_preview(ui, rect, pos.x, t, &label) {
                        resp.clone().on_hover_text_at_pointer(label);
                    }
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

    /// The chapters of the playing file, read again when the file or their count changes.
    fn load_chapters(&mut self) {
        let path = self.mpv.get_str("path").unwrap_or_default();
        let n = self.mpv.get_i64("chapter-list/count").unwrap_or(0).max(0) as usize;
        if path == self.chapters.0 && n == self.chapters.1.len() {
            return;
        }
        let list = (0..n)
            .filter_map(|i| {
                let t = self.mpv.get_f64(&format!("chapter-list/{i}/time"))?;
                Some((t, self.mpv.get_str(&format!("chapter-list/{i}/title")).unwrap_or_default()))
            })
            .collect();
        self.chapters = (path, list);
    }

    /// Draws the preview picture above the seek bar at `x`, with `label` under it. False when there
    /// is no picture to show (turned off, not a local video, or not made yet).
    fn seek_preview(&mut self, ui: &egui::Ui, bar: egui::Rect, x: f32, t: f64, label: &str) -> bool {
        if !self.set.seek_preview || self.st.network || self.st.width <= 0 || self.smoke.is_some() && std::env::var_os("MORMIPLAYER_SMOKE_PREVIEW").is_none() {
            return false;
        }
        let Some(path) = self.mpv.get_str("path").filter(|p| !p.contains("://")) else { return false };
        let ctx = ui.ctx().clone();
        let pv = self.preview.get_or_insert_with(|| preview::Preview::start(&ctx));
        // ask in small steps, so a slow pointer does not ask for every pixel
        let step = (self.st.duration / 400.0).max(0.5);
        pv.ask(&path, (t / step).round() * step);
        pv.poll(&ctx);
        let Some((p, _, tex)) = &pv.shown else { return false };
        if *p != path {
            return false;
        }
        let size = tex.resolution_vec2();
        let screen = ctx.content_rect();
        let w = size.x + 8.0;
        let left = (x - w / 2.0).clamp(screen.left() + 2.0, screen.right() - w - 2.0);
        let top = bar.top() - size.y - 30.0;
        let tex = tex.clone();
        egui::Area::new(egui::Id::unique("mormiplayer-seek-preview"))
            .order(egui::Order::Tooltip)
            .fixed_pos(egui::pos2(left, top))
            .interactable(false)
            .show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                    ui.image((tex.id(), size));
                    ui.vertical_centered(|ui| ui.label(label));
                });
            });
        true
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
                        ui.menu_button(text, |ui| self.track_menu(&mut menus::EguiMenu(ui), kind))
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
            let d: f32 = wheel_sign() * ui.input(|i| i.raw.events.iter().filter_map(|e| if let egui::Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None }).sum::<f32>());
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
                if let Some(at) = self.drops_seen.filter(|t| t.elapsed() < Duration::from_secs(5)) {
                    let _ = at;
                    ui.label(egui::RichText::new(format!("Dropped frames: {}", self.drops)).color(look::TEXT_WEAK))
                        .on_hover_text("Frames dropped or shown late by the decoder or the display");
                    ui.add_space(8.0);
                    ctx_repaint_later(ui.ctx());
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
                let size = self.set.osd_size as f32;
                let font = if self.set.osd_mono { egui::FontId::monospace(size) } else { egui::FontId::proportional(size) };
                ui.painter().text(pos + Vec2::splat((size / 12.0).max(1.0)), egui::Align2::LEFT_TOP, text, font.clone(), Color32::BLACK);
                ui.painter().text(pos, egui::Align2::LEFT_TOP, text, font, Color32::WHITE);
                ctx.request_repaint_after(Duration::from_millis(100));
            } else {
                self.osd = None;
            }
        }

        // Options → Mouse. A single click does nothing: it only drags the window.
        if resp.double_clicked() {
            let a = self.set.mouse_double.clone();
            self.mouse_action(&ctx, &a);
        }
        if resp.middle_clicked() {
            let a = self.set.mouse_middle_button.clone();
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
        // dragging the picture moves the window (MPC-HC does it with the title bar shown too)
        if resp.drag_started_by(egui::PointerButton::Primary) && !self.fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        // right-click: the whole menu, as MPC-HC's IDR_POPUP
        resp.context_menu(|ui| {
            if ui.add(egui::Button::new(if self.st.paused || self.st.idle { "Play" } else { "Pause" }).shortcut_text(self.key("play_pause"))).clicked() {
                self.play_pause();
            }
            if ui.add(egui::Button::new(if self.fullscreen { "Exit Full Screen" } else { "Full Screen" }).shortcut_text(self.key("fullscreen"))).clicked() {
                let c = ui.ctx().clone();
                self.toggle_fullscreen(&c);
            }
            ui.separator();
            self.all_menus(&mut menus::EguiMenu(ui));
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
                            egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => wheel_sign() * delta.y.signum(),
                            egui::MouseWheelUnit::Point => wheel_sign() * delta.y / 40.0,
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
        // hide the pointer while a file plays: in full screen after 5 s without moving (the
        // bottom bar goes with it), in a window after 2 s over the picture if chosen
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.pointer_moved = Instant::now();
        }
        let mut hide = false;
        if !self.st.idle && !self.st.paused {
            hide = if self.fullscreen {
                self.pointer_moved.elapsed() > FULLSCREEN_IDLE
            } else {
                self.set.hide_pointer && resp.hovered() && self.pointer_moved.elapsed() > Duration::from_secs(2)
            };
            if hide {
                ctx.set_cursor_icon(egui::CursorIcon::None);
            } else if self.fullscreen || self.set.hide_pointer {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        // egui applies the cursor only while it knows the pointer is in the window; after the
        // switch to full screen it does not until the mouse moves, so tell the window directly
        if hide != self.pointer_hidden {
            self.pointer_hidden = hide;
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(!hide));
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
        let on_top = self.top_now;
        let Some(d) = &self.dialog else { return };
        if self.dialog_delay > 0 {
            self.dialog_delay -= 1;
            ctx.request_repaint();
            return;
        }
        // the system's own message box, as mormiAmp and the other mormi apps show them (a smoke
        // run draws it in the window instead, as it must not wait for an answer)
        if self.smoke.is_none() {
            let d = self.dialog.take().unwrap();
            let label = |i: usize| d.buttons.get(i).map(|b| b.0.clone()).unwrap_or_default();
            let buttons = match d.buttons.len() {
                0 | 1 => rfd::MessageButtons::OkCustom(if d.buttons.is_empty() { "OK".into() } else { label(0) }),
                2 => rfd::MessageButtons::OkCancelCustom(label(0), label(1)),
                _ => rfd::MessageButtons::YesNoCancelCustom(label(0), label(1), label(2)),
            };
            let error = ["did not", "could not", "Could not"].iter().any(|p| d.text.contains(p));
            let answer = rfd::MessageDialog::new()
                .set_level(if error { rfd::MessageLevel::Error } else { rfd::MessageLevel::Info })
                .set_title(&d.title)
                .set_description(&d.text)
                .set_buttons(buttons)
                .show();
            let pick = |i: usize| d.buttons.get(i).map(|b| b.1);
            let act = match answer {
                rfd::MessageDialogResult::Custom(l) => d.buttons.iter().find(|b| b.0 == l).map(|b| b.1),
                rfd::MessageDialogResult::Ok | rfd::MessageDialogResult::Yes => pick(0),
                rfd::MessageDialogResult::No => pick(1),
                rfd::MessageDialogResult::Cancel => None,
            };
            self.run_act(ctx, act.unwrap_or(Act::Close));
            return;
        }
        let mut chosen = None;
        let win = dialogs::Win { key: "message", title: &d.title, size: egui::vec2(300.0, 200.0), resizable: false, on_top };
        let closed = dialogs::alert(ctx, win, |ui| {
            if let Some(icon) = look::app_icon(ui.ctx()) {
                ui.add(egui::Image::new(&icon).fit_to_exact_size(egui::vec2(52.0, 52.0)));
                ui.add_space(14.0);
            }
            // the heading in bold: egui's font has no bold face, so it is drawn twice, a hair apart
            let head = ui.painter().layout(d.title.clone(), egui::FontId::proportional(15.0), ui.visuals().strong_text_color(), ui.available_width());
            let (r, _) = ui.allocate_exact_size(head.size() + egui::vec2(0.6, 0.0), egui::Sense::hover());
            ui.painter().galley(r.min, head.clone(), Color32::PLACEHOLDER);
            ui.painter().galley(r.min + egui::vec2(0.6, 0.0), head, Color32::PLACEHOLDER);
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.label(egui::RichText::new(&d.text).size(14.0));
            });
            ui.add_space(16.0);
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            for (n, (label, act)) in d.buttons.iter().enumerate() {
                if n > 0 {
                    ui.add_space(6.0);
                }
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::click());
                let (fill, text) = if n == 0 {
                    let blue = if resp.hovered() { Color32::from_rgb(0x2b, 0x8e, 0xff) } else { Color32::from_rgb(0x0a, 0x7a, 0xff) };
                    (blue, Color32::WHITE)
                } else {
                    let w = &ui.visuals().widgets;
                    (if resp.hovered() { w.hovered.weak_bg_fill } else { w.inactive.weak_bg_fill }, ui.visuals().text_color())
                };
                ui.painter().rect_filled(r, 14.0, fill);
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(14.0), text);
                if resp.clicked() || (n == 0 && enter) {
                    chosen = Some(*act);
                }
            }
        });
        if closed && chosen.is_none() {
            chosen = Some(Act::Close);
        }
        if let Some(a) = chosen {
            self.run_act(ctx, a);
        }
    }
}

impl eframe::App for Player {
    /// A smoke run can press a key after a second (MORMIPLAYER_SMOKE_KEY), as egui input, not
    /// as a system key press, to check the shortcuts with nothing loaded.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.smoke.is_none() || self.smoke_key_sent || self.started.elapsed() < Duration::from_secs(1) {
            return;
        }
        if let Some(key) = std::env::var("MORMIPLAYER_SMOKE_KEY").ok().and_then(|k| egui::Key::from_name(&k)) {
            self.smoke_key_sent = true;
            for pressed in [true, false] {
                raw.events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Windows: eframe creates the window hidden and shows it after the first frame, and
        // Windows then often leaves it inactive (white title bar, no keyboard focus until it is
        // clicked). Ask for focus once it is on screen
        if self.startup_frames < 4 {
            self.startup_frames += 1;
            if cfg!(windows) && self.startup_frames == 3 && self.smoke.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            ctx.request_repaint();
        }
        let was_idle = self.st.idle;
        self.poll_mpv();
        self.watch_timing(&ctx);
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
        if self.on_top.name() != self.set.on_top {
            self.set.on_top = self.on_top.name().to_string();
        }
        if self.smoke.is_none() && self.set != self.saved {
            self.saved = self.set.clone();
            self.set.save();
        }
        self.dropped_files(&ctx);
        #[cfg(target_os = "macos")]
        self.native_menu(&ctx);
        self.shortcuts(&ctx);

        let mut title = match &self.st.title {
            t if t.is_empty() => format!("mormiPlayer {}", updater::VERSION),
            _ if self.set.title_full_path && self.st.path.is_some() => format!("{} - mormiPlayer", self.st.path.as_ref().unwrap().display()),
            t => format!("{t} - mormiPlayer"),
        };
        // Check for Updates / Download and Install: the step in front ("Downloading… 42%")
        if let Some(s) = &self.update_status {
            title = format!("{s} — {title}");
        }
        if title != self.last_title {
            // only on change: every viewport command makes eframe paint again
            self.last_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        let switching = self.fullscreen_asked.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        if switching {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if let Some(fs) = ctx.input(|i| i.viewport().fullscreen) {
            self.fullscreen = fs;
        }

        // in full screen the bars hide and come back when the mouse is near the bottom / top
        let (near_top, near_bottom) = ctx.input(|i| {
            let r = i.content_rect();
            i.pointer.hover_pos().map_or((false, false), |p| (p.y < r.top() + 40.0, p.y > r.bottom() - 90.0))
        });
        // on macOS the menus are in the system menu bar
        let show_menu = (!cfg!(target_os = "macos") || pc_look()) && ((!self.fullscreen && self.caption) || (self.fullscreen && near_top));
        // in full screen the bottom bar floats over the picture (it never pushes the video up) and
        // goes away, with the pointer, after 5 s without the mouse moving while a file plays
        let resting = !self.st.idle && !self.st.paused && self.pointer_moved.elapsed() > FULLSCREEN_IDLE;
        let show_bottom = !self.fullscreen || (near_bottom && !resting);
        let any_bar = self.set.show_seek || self.set.show_controls || self.set.show_status;

        if show_menu {
            egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        }
        if show_bottom && any_bar && !self.fullscreen {
            egui::Panel::bottom("bottom").frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 3))).show(ui, |ui| {
                let full = ui.max_rect().expand2(Vec2::new(4.0, 3.0));
                self.bottom_bar(ui, full);
            });
        }
        if show_bottom && any_bar && self.fullscreen {
            // the height is the one measured last frame; a change is drawn again at once
            let screen = ctx.content_rect();
            let h = self.bar_height;
            let pos = egui::pos2(screen.left(), screen.bottom() - h);
            let r = egui::Area::new(egui::Id::unique("mormiplayer-bottom-overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .constrain(false)
                .show(&ctx, |ui| {
                    let full = egui::Rect::from_min_size(pos, Vec2::new(screen.width(), h));
                    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 3)).show(ui, |ui| {
                        ui.set_width(screen.width() - 8.0);
                        self.bottom_bar(ui, full);
                    });
                });
            let measured = r.response.rect.height();
            if (measured - self.bar_height).abs() > 0.5 {
                self.bar_height = measured;
                ctx.request_repaint();
            }
        }
        if self.set.show_playlist && !self.fullscreen {
            let panel = if self.set.playlist_left { egui::Panel::left("playlist") } else { egui::Panel::right("playlist") };
            panel.resizable(true).default_size(260.0).show(ui, |ui| self.playlist_panel(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| self.video_area(ui));
        self.draw_goto(&ctx);
        self.draw_open(&ctx);
        self.draw_options(&ctx);
        self.draw_history(&ctx);
        self.draw_dialog(&ctx);

        if !self.st.idle && !self.st.paused {
            ctx.request_repaint_after(Duration::from_millis(250)); // keeps the clock moving
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.save_position();
        self.snapshot_playing();
        self.save_tabs();
        if self.smoke.is_none() {
            self.set.volume = self.st.volume;
            self.set.save();
        }
        if let Some(gl) = gl {
            self.video.lock().unwrap().destroy(gl);
        }
    }
}

/// A stop signal (kill, logout, Ctrl+C in a terminal) closes the window the normal way, so the
/// position and the settings are saved as on Quit.
#[cfg(unix)]
fn quit_on_signal(ctx: &egui::Context) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let flag = Arc::new(AtomicBool::new(false));
    for sig in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT, signal_hook::consts::SIGHUP] {
        let _ = signal_hook::flag::register(sig, Arc::clone(&flag));
    }
    let ctx = ctx.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(100));
        if flag.load(Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx.request_repaint();
            // if the window has not closed by then, end the player anyway
            std::thread::sleep(Duration::from_secs(3));
            std::process::exit(1);
        }
    });
}

/// How long the pointer rests in full screen before it and the bottom bar hide.
const FULLSCREEN_IDLE: Duration = Duration::from_secs(5);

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

pub(crate) fn read_png(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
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

/// Asks for one more frame in a second, so a status note that times out disappears.
fn ctx_repaint_later(ctx: &egui::Context) {
    ctx.request_repaint_after(Duration::from_secs(1));
}
