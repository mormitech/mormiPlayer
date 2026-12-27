//! Keyboard shortcuts (MPC-HC Options → Keys): every command with its default keys, the user's
//! own keys on top (settings `keys`), and the code that runs a command. The key handling, the
//! menus' shortcut text and the macOS menu bar's key equivalents all read the same table. A
//! child module of ui.rs.
//!
//! A key is written as "Ctrl+Shift+Right": "Ctrl" is Cmd on macOS, as everywhere in the player.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, Key, Modifiers};

use super::{sc, Act, Jump, OnTop, Player, AUDIO_DELAY_STEP, SUB_DELAY_STEP};

pub struct Cmd {
    pub id: &'static str,
    pub label: &'static str,
    /// "mac:…" only on macOS, "pc:…" only on Windows and Linux
    pub keys: &'static [&'static str],
}

const fn c(id: &'static str, label: &'static str, keys: &'static [&'static str]) -> Cmd {
    Cmd { id, label, keys }
}

/// MPC-HC's default keys, in the order Options → Keys lists them.
pub const COMMANDS: &[Cmd] = &[
    // File
    c("quick_open", "Quick Open File", &["pc:Ctrl+Q"]),
    c("open_file", "Open File/URL", &["Ctrl+O"]),
    c("close", "Close", &["Ctrl+C"]),
    c("reopen", "Reopen", &["Ctrl+E"]),
    c("save_image", "Save Image", &["Alt+I"]),
    c("save_image_auto", "Save Image (Auto)", &["F5"]),
    c("paste_playlist", "Add to Playlist from Clipboard", &["Ctrl+V"]),
    c("load_subs", "Load Subtitles", &["Ctrl+L"]),
    c("properties", "Properties", &["Shift+F10"]),
    c("trash", "Move to Trash", &["pc:Delete", "mac:Ctrl+Backspace"]),
    c("open_location", "Open File Location", &["Ctrl+Shift+F10"]),
    c("history", "History", &[]),
    c("exit", "Exit", &["pc:Alt+X"]),
    // View
    c("caption", "Caption & Menu", &["Ctrl+0"]),
    c("seek_bar", "Seek Bar", &["Ctrl+1"]),
    c("controls", "Controls", &["Ctrl+2"]),
    c("status", "Status", &["Ctrl+5"]),
    c("playlist", "Playlist", &["Ctrl+7"]),
    c("options", "Options", &["O"]),
    c("fullscreen", "Full Screen", &["F", "Alt+Enter", "F11"]),
    c("zoom_25", "Zoom 25%", &["Alt+`"]),
    c("zoom_50", "Zoom 50%", &["Alt+1"]),
    c("zoom_100", "Zoom 100%", &["Alt+2"]),
    c("zoom_200", "Zoom 200%", &["Alt+3"]),
    c("zoom_in", "Zoom Window +", &["Alt++"]),
    c("zoom_out", "Zoom Window -", &["Alt+-"]),
    c("auto_fit", "Auto Fit", &["Alt+4"]),
    c("auto_fit_larger", "Auto Fit (Larger Only)", &["Alt+5"]),
    c("on_top", "Always on Top", &["Ctrl+A"]),
    c("osd_time", "Show Current Time", &["Ctrl+I"]),
    c("osd_name", "Show File Name", &["N"]),
    c("osd_clock", "Show Local Time", &[]),
    c("boss", "Boss Key (pause and minimize)", &["B"]),
    // Play
    c("play_pause", "Play / Pause", &["Space"]),
    c("stop", "Stop", &["."]),
    c("frame_step", "Frame Step", &["Ctrl+Right", "Ctrl+Shift+Right"]),
    c("frame_back", "Frame Step Back", &["Ctrl+Left"]),
    c("ab_a", "A-B: Mark A", &["["]),
    c("ab_b", "A-B: Mark B", &["]"]),
    c("rate_down", "Decrease Rate", &["Ctrl+Down"]),
    c("rate_up", "Increase Rate", &["Ctrl+Up"]),
    c("rate_reset", "Reset Rate", &["Ctrl+R"]),
    c("audio_next", "Next Audio Track", &["A"]),
    c("audio_prev", "Previous Audio Track", &["Shift+A"]),
    c("audio_delay_plus", "Audio Delay +10 ms", &["+"]),
    c("audio_delay_minus", "Audio Delay -10 ms", &["-"]),
    c("sub_next", "Next Subtitle Track", &["S"]),
    c("sub_prev", "Previous Subtitle Track", &["Shift+S"]),
    c("sub_toggle", "Subtitles On / Off", &["W"]),
    c("sub_delay_minus", "Subtitle Delay -500 ms", &["F1"]),
    c("sub_delay_plus", "Subtitle Delay +500 ms", &["F2"]),
    c("sub_bigger", "Subtitle Size +", &["Ctrl++"]),
    c("sub_smaller", "Subtitle Size -", &["Ctrl+-"]),
    c("sub_up", "Subtitle Position Up", &["Ctrl+Shift++"]),
    c("sub_down", "Subtitle Position Down", &["Ctrl+Shift+-"]),
    c("sub_left", "Subtitle Position Left", &[]),
    c("sub_right", "Subtitle Position Right", &[]),
    c("sub_pos_reset", "Subtitle Position Restore", &[]),
    c("sub_step_next", "Subtitle: Shift to Next Line", &["Alt+PgDn"]),
    c("sub_step_prev", "Subtitle: Shift to Previous Line", &["Alt+PgUp"]),
    c("sub_seek_prev", "Seek to Previous Subtitle", &["Y"]),
    c("sub_seek_next", "Seek to Next Subtitle", &["U"]),
    c("volume_up", "Volume Up", &["Up"]),
    c("volume_down", "Volume Down", &["Down"]),
    c("mute", "Mute", &["Ctrl+M"]),
    // Navigate
    c("prev", "Previous", &["PgUp"]),
    c("next", "Next", &["PgDn"]),
    c("prev_file", "Previous File", &["Ctrl+PgUp"]),
    c("next_file", "Next File", &["Ctrl+PgDn"]),
    c("goto", "Go To", &["Ctrl+G"]),
    c("jump_fwd_small", "Jump Forward (small)", &[]),
    c("jump_back_small", "Jump Backward (small)", &[]),
    c("jump_fwd", "Jump Forward (medium)", &["Right"]),
    c("jump_back", "Jump Backward (medium)", &["Left"]),
    c("jump_fwd_large", "Jump Forward (large)", &[]),
    c("jump_back_large", "Jump Backward (large)", &[]),
    c("keyframe_next", "Next Keyframe", &["Shift+Right"]),
    c("keyframe_prev", "Previous Keyframe", &["Shift+Left"]),
    c("home", "Jump to Beginning", &["Home"]),
];

/// The default keys of a command on this system.
pub fn defaults(cmd: &Cmd) -> Vec<String> {
    cmd.keys
        .iter()
        .filter_map(|k| match k.split_once(':') {
            Some(("mac", k)) => (cfg!(target_os = "macos") && !super::pc_look()).then_some(k),
            Some(("pc", k)) => (!cfg!(target_os = "macos") || super::pc_look()).then_some(k),
            _ => Some(*k),
        })
        .map(String::from)
        .collect()
}

/// A key as the player matches it: Ctrl (Cmd on macOS), Shift, Alt and the key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Combo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

/// "Ctrl+Shift+Right" → Combo. Names as egui knows them, and PgUp / PgDn / Del as the menus
/// show them.
pub fn parse(s: &str) -> Option<Combo> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (mut ctrl, mut shift, mut alt) = (false, false, false);
    let mut rest = s;
    loop {
        let lower = rest.to_ascii_lowercase();
        let strip = |p: &str| rest.get(p.len()..).filter(|_| lower.starts_with(p));
        if let Some(r) = strip("ctrl+").or_else(|| strip("cmd+")).or_else(|| rest.strip_prefix('⌘')) {
            ctrl = true;
            rest = r;
        } else if let Some(r) = strip("shift+").or_else(|| rest.strip_prefix('⇧')) {
            shift = true;
            rest = r;
        } else if let Some(r) = strip("alt+").or_else(|| strip("option+")).or_else(|| rest.strip_prefix('⌥')) {
            alt = true;
            rest = r;
        } else {
            break;
        }
    }
    let key = match rest {
        "PgUp" => Key::PageUp,
        "PgDn" => Key::PageDown,
        "Del" => Key::Delete,
        "⌫" => Key::Backspace,
        "=" => Key::Plus,
        r if r.len() == 1 && r.chars().all(|c| c.is_ascii_alphabetic()) => Key::from_name(&r.to_ascii_uppercase())?,
        r => Key::from_name(r)?,
    };
    Some(Combo { ctrl, shift, alt, key: if key == Key::Equals { Key::Plus } else { key } })
}

/// Combo → "Ctrl+Shift+Right" (or "⌘⇧→"-style on macOS, through `sc`, for the menus).
pub fn name(c: Combo) -> String {
    let key = match c.key {
        Key::ArrowRight => "Right".to_string(),
        Key::ArrowLeft => "Left".to_string(),
        Key::ArrowUp => "Up".to_string(),
        Key::ArrowDown => "Down".to_string(),
        Key::PageUp => "PgUp".to_string(),
        Key::PageDown => "PgDn".to_string(),
        Key::Delete => "Del".to_string(),
        Key::Backspace if cfg!(target_os = "macos") => "⌫".to_string(),
        k => k.symbol_or_name().to_string(),
    };
    let mut s = String::new();
    if c.ctrl {
        s.push_str("Ctrl+");
    }
    if c.shift {
        s.push_str("Shift+");
    }
    if c.alt {
        s.push_str("Alt+");
    }
    s.push_str(&key);
    s
}

/// The keys of every command: the defaults, or the user's own (settings `keys`, a JSON object
/// of command → list of keys; an empty list turns a command's keys off).
pub fn bindings(user: &str) -> HashMap<&'static str, Vec<Combo>> {
    let own: HashMap<String, Vec<String>> = serde_json::from_str(user).unwrap_or_default();
    COMMANDS
        .iter()
        .map(|c| {
            let keys = own.get(c.id).cloned().unwrap_or_else(|| defaults(c));
            (c.id, keys.iter().filter_map(|k| parse(k)).collect())
        })
        .collect()
}

/// Keys given to more than one command.
pub fn clashes(b: &HashMap<&'static str, Vec<Combo>>) -> Vec<(Combo, Vec<&'static str>)> {
    let mut by: HashMap<Combo, Vec<&'static str>> = HashMap::new();
    for c in COMMANDS {
        for k in b.get(c.id).into_iter().flatten().collect::<HashSet<_>>() {
            by.entry(*k).or_default().push(c.id);
        }
    }
    let mut v: Vec<_> = by.into_iter().filter(|(_, ids)| ids.len() > 1).collect();
    v.sort_by_key(|(k, _)| name(*k));
    v
}

pub fn label(id: &str) -> &'static str {
    COMMANDS.iter().find(|c| c.id == id).map_or("", |c| c.label)
}

/// The combo a key event is, Equals counted as Plus (the same key on most keyboards).
pub fn combo_of(key: Key, m: Modifiers) -> Combo {
    Combo { ctrl: m.command, shift: m.shift, alt: m.alt, key: if key == Key::Equals { Key::Plus } else { key } }
}

impl Player {
    /// The first key of a command, as the menus show it.
    pub(super) fn key(&self, id: &str) -> String {
        self.keys.get(id).and_then(|v| v.first()).map(|c| sc(&name(*c))).unwrap_or_default()
    }

    /// Takes the key presses that are commands out of this frame's input and runs them.
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.dialog.is_some() || self.goto.is_some() || self.open_dlg.is_some() || self.options.is_some() {
            return;
        }
        if self.fullscreen && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.toggle_fullscreen(ctx);
        }
        let mut by_key: HashMap<Combo, &'static str> = HashMap::new();
        for c in COMMANDS {
            for k in self.keys.get(c.id).into_iter().flatten() {
                by_key.entry(*k).or_insert(c.id);
            }
        }
        let hits: Vec<&'static str> = ctx.input_mut(|i| {
            let mut hits = Vec::new();
            i.events.retain(|e| match e {
                // '+' and other symbols often need Shift: try the key without it too
                egui::Event::Key { key, pressed: true, modifiers, .. } => match by_key.get(&combo_of(*key, *modifiers)).or_else(|| by_key.get(&Combo { shift: false, ..combo_of(*key, *modifiers) })) {
                    Some(id) => {
                        hits.push(*id);
                        false
                    }
                    None => true,
                },
                _ => true,
            });
            hits
        });
        for id in hits {
            self.run_command(ctx, id);
        }
    }

    pub(super) fn run_command(&mut self, ctx: &egui::Context, id: &str) {
        let idle = self.st.idle;
        match id {
            "quick_open" => self.open_dialog(),
            "open_file" => self.open_url_dialog(),
            "close" => self.close_file(),
            "reopen" => self.reopen(),
            "save_image" => self.save_image_dialog(),
            "save_image_auto" => self.save_image_auto(),
            "paste_playlist" => self.paste_to_playlist(),
            "load_subs" => self.subtitle_dialog(),
            "history" => self.open_history(),
            "properties" if !idle => {
                let t = self.properties();
                self.dialog("Properties", t, &[("OK", Act::Close)]);
            }
            "trash" => self.ask_trash(),
            "open_location" => self.open_location(),
            "exit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "caption" => self.toggle_caption(ctx),
            "seek_bar" => self.set.show_seek = !self.set.show_seek,
            "controls" => self.set.show_controls = !self.set.show_controls,
            "status" => self.set.show_status = !self.set.show_status,
            "playlist" => self.set.show_playlist = !self.set.show_playlist,
            "options" => self.open_options(None),
            "fullscreen" => self.toggle_fullscreen(ctx),
            "zoom_25" => self.zoom(ctx, 0.25),
            "zoom_50" => self.zoom(ctx, 0.5),
            "zoom_100" => self.zoom(ctx, 1.0),
            "zoom_200" => self.zoom(ctx, 2.0),
            "zoom_in" => self.zoom_step(ctx, true),
            "zoom_out" => self.zoom_step(ctx, false),
            "auto_fit" => self.auto_fit(ctx, false),
            "auto_fit_larger" => self.auto_fit(ctx, true),
            "on_top" => self.on_top = if self.on_top == OnTop::Always { OnTop::Default } else { OnTop::Always },
            "osd_time" => self.set_osd(format!("{} / {}", self.fmt(self.st.time), self.fmt(self.st.duration))),
            "osd_clock" => self.set_osd(chrono::Local::now().format("%H:%M:%S").to_string()),
            "osd_name" if !idle => {
                let name = self.st.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.st.title.clone());
                self.set_osd(name);
            }
            "boss" => {
                // pause and get out of sight
                self.mpv.set_flag("pause", true);
                if self.fullscreen {
                    self.toggle_fullscreen(ctx);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            "play_pause" => self.play_pause(),
            "stop" => self.stop(),
            "frame_step" => self.cmd(&["frame-step"]),
            "frame_back" => self.cmd(&["frame-back-step"]),
            "ab_a" => self.ab_mark(true),
            "ab_b" => self.ab_mark(false),
            "rate_down" => self.step_rate(false),
            "rate_up" => self.step_rate(true),
            "rate_reset" => self.set_speed(1.0),
            "audio_next" => self.cycle_track("audio", true),
            "audio_prev" => self.cycle_track("audio", false),
            "audio_delay_plus" => self.add_audio_delay(AUDIO_DELAY_STEP),
            "audio_delay_minus" => self.add_audio_delay(-AUDIO_DELAY_STEP),
            "sub_next" => self.cycle_track("sub", true),
            "sub_prev" => self.cycle_track("sub", false),
            "sub_toggle" => {
                self.mpv.set_flag("sub-visibility", !self.st.sub_visible);
                self.set.sub_show = !self.st.sub_visible;
                self.set_osd(if self.st.sub_visible { "Subtitles: off" } else { "Subtitles: on" });
            }
            "sub_delay_minus" => self.add_sub_delay(-SUB_DELAY_STEP),
            "sub_delay_plus" => self.add_sub_delay(SUB_DELAY_STEP),
            "sub_bigger" | "sub_smaller" => {
                self.cmd(&["add", "sub-scale", if id == "sub_bigger" { "0.1" } else { "-0.1" }]);
                self.set_osd(format!("Subtitle size: {:.0}%", self.mpv.get_f64("sub-scale").unwrap_or(1.0) * 100.0));
            }
            "sub_up" => self.cmd(&["add", "sub-pos", "-1"]),
            "sub_down" => self.cmd(&["add", "sub-pos", "1"]),
            "sub_left" => self.sub_side(false),
            "sub_right" => self.sub_side(true),
            "sub_pos_reset" => {
                self.mpv.set_f64("sub-pos", 100.0);
                self.mpv.set_str("sub-align-x", "center");
                self.set_osd("Subtitle position restored");
            }
            "sub_step_next" => self.cmd(&["sub-step", "1"]),
            "sub_step_prev" => self.cmd(&["sub-step", "-1"]),
            "sub_seek_prev" => self.cmd(&["sub-seek", "-1"]),
            "sub_seek_next" => self.cmd(&["sub-seek", "1"]),
            "volume_up" => self.set_volume(self.st.volume + 5.0),
            "volume_down" => self.set_volume(self.st.volume - 5.0),
            "mute" => self.toggle_mute(),
            "prev" => self.skip(false),
            "next" => self.skip(true),
            "prev_file" => self.next_file(false),
            "next_file" => self.next_file(true),
            "goto" => self.open_goto(),
            "jump_fwd_small" => self.seek_rel(self.jump(Jump::Small), self.set.jump_keyframes),
            "jump_back_small" => self.seek_rel(-self.jump(Jump::Small), self.set.jump_keyframes),
            "jump_fwd" => self.seek_rel(self.jump(Jump::Medium), self.set.jump_keyframes),
            "jump_back" => self.seek_rel(-self.jump(Jump::Medium), self.set.jump_keyframes),
            "jump_fwd_large" => self.seek_rel(self.jump(Jump::Large), self.set.jump_keyframes),
            "jump_back_large" => self.seek_rel(-self.jump(Jump::Large), self.set.jump_keyframes),
            "keyframe_next" => self.keyframe_step(true),
            "keyframe_prev" => self.keyframe_step(false),
            "home" => self.cmd(&["seek", "0", "absolute"]),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_and_name() {
        for s in ["Ctrl+Shift+Right", "Alt+`", "Shift+F10", "Ctrl+0", "Space", "PgDn", "Ctrl++", "Ctrl+Shift+-", "[", "."] {
            let c = parse(s).unwrap_or_else(|| panic!("{s}"));
            assert_eq!(parse(&name(c)), Some(c), "{s}");
        }
        assert_eq!(parse("ctrl+a"), parse("Ctrl+A"));
        assert_eq!(parse("Ctrl+="), parse("Ctrl++"));
        assert_eq!(parse("Nope+Q"), None);
        assert_eq!(parse(""), None);
    }
    #[test]
    fn defaults_do_not_clash() {
        let b = bindings("");
        assert!(clashes(&b).is_empty(), "{:?}", clashes(&b));
        assert!(COMMANDS.iter().all(|c| c.keys.iter().all(|k| parse(k.split_once(':').map_or(k, |(_, k)| k)).is_some())));
        let own = bindings(r#"{"play_pause": ["P"], "stop": []}"#);
        assert_eq!(own["play_pause"], vec![parse("P").unwrap()]);
        assert!(own["stop"].is_empty());
    }
}
