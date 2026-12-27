//! Settings kept between runs (settings.json in the config folder): Recent Files, the View /
//! Play choices MPC-HC remembers, and everything in View → Options. Window size and position
//! are kept by eframe itself (`persist_window`), playback positions by mpv's watch-later files
//! (see ui.rs).

use std::{fs, path::PathBuf};

use serde_json::{json, Map, Value};

use crate::paths::config_dir;

pub const MAX_RECENT: usize = 20;

/// mpv's subtitle folders by default (MPC-HC's ".;.\subtitles;.\subs")
pub const SUB_PATHS: &str = "subtitles:Subtitles:subs:Subs";

/// Declares the settings once: the struct, its defaults and its JSON keys stay in step.
macro_rules! settings {
    ($( $(#[doc = $doc:literal])* $name:ident : $ty:ty = $def:expr ),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Settings {
            pub recent: Vec<String>,
            $( $(#[doc = $doc])* pub $name: $ty, )*
        }

        impl Default for Settings {
            fn default() -> Self {
                Settings { recent: Vec::new(), $( $name: $def.into(), )* }
            }
        }

        impl Settings {
            /// Every setting but Recent Files, in declaration order, for Options → Advanced.
            pub const KEYS: &'static [&'static str] = &[$( stringify!($name), )*];

            pub fn from_json(v: &Value) -> Settings {
                let d = Settings::default();
                let mut s = Settings {
                    recent: v["recent"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(MAX_RECENT).collect())
                        .unwrap_or_default(),
                    $( $name: Field::read(&v[stringify!($name)]).unwrap_or(d.$name), )*
                };
                s.clamp();
                s
            }

            pub fn to_json(&self) -> Value {
                let mut m = Map::new();
                m.insert("recent".into(), json!(self.recent));
                $( m.insert(stringify!($name).into(), Field::write(&self.$name)); )*
                Value::Object(m)
            }
        }
    };
}

/// A setting's JSON form.
trait Field: Sized {
    fn read(v: &Value) -> Option<Self>;
    fn write(&self) -> Value;
}
impl Field for bool {
    fn read(v: &Value) -> Option<bool> {
        v.as_bool()
    }
    fn write(&self) -> Value {
        json!(self)
    }
}
impl Field for f64 {
    fn read(v: &Value) -> Option<f64> {
        v.as_f64()
    }
    fn write(&self) -> Value {
        json!(self)
    }
}
impl Field for u32 {
    fn read(v: &Value) -> Option<u32> {
        v.as_u64().map(|n| n.min(u32::MAX as u64) as u32)
    }
    fn write(&self) -> Value {
        json!(self)
    }
}
impl Field for String {
    fn read(v: &Value) -> Option<String> {
        v.as_str().map(String::from)
    }
    fn write(&self) -> Value {
        json!(self)
    }
}

settings! {
    // View
    show_seek: bool = true,
    show_controls: bool = true,
    show_status: bool = true,
    show_playlist: bool = false,
    /// the playlist panel docks on the left instead of the right (MPC-BE)
    playlist_left: bool = false,
    /// status bar shows the time left instead of the time played (MPC-BE)
    remaining_time: bool = false,
    /// status bar shows milliseconds (MPC-BE)
    show_ms: bool = false,
    /// status bar and OSD times show the hours (00:) for files under an hour too (MPC-BE)
    zero_hours: bool = true,
    /// OSD text size in points, and a fixed-width font instead of the normal one (MPC-HC Tweaks)
    osd_size: u32 = 18u32,
    osd_mono: bool = false,
    /// a picture of the video at the time under the pointer, over the seek bar (MPC-HC)
    seek_preview: bool = true,

    // Options → Player
    /// one player for every file opened (MPC-HC "Use the same player for each media file")
    single_instance: bool = true,
    /// View → Caption & Menu
    caption: bool = true,
    /// Play → Volume → Mute
    mute: bool = false,
    /// Play → Repeat → Playlist (the file's own repeat is loop_mode)
    repeat_playlist: bool = false,
    /// Subtitles → Forced Only
    sub_forced_only: bool = false,
    /// Subtitles → Override All Styles
    sub_override_styles: bool = false,
    /// View → On Top, kept between runs: "default", "always", "playing", "playing_video"
    on_top: String = "default",
    /// hide the pointer over the video while playing, in a window too (MPC-BE)
    hide_pointer: bool = true,
    /// remember where each file was left and start there next time
    remember_position: bool = true,
    /// keep Recent Files
    keep_history: bool = true,
    /// File → History keeps at most this many files (MPC-BE)
    history_max: u32 = 500u32,
    /// the window title shows the full path instead of the file's title
    title_full_path: bool = false,

    // Options → Playback
    /// start playing when a file opens (otherwise it opens paused)
    auto_play: bool = true,
    /// opening one file puts the other media files of its folder in the playlist around it
    auto_load_folder: bool = false,
    /// "off", "count" (play loop_count times) or "forever"
    loop_mode: String = "off",
    loop_count: u32 = 2u32,
    /// window size when a video opens: "none", "50", "100", "200", "fit", "fit_larger"
    auto_zoom: String = "none",
    /// preferred audio languages, in order, comma separated ("hun,eng")
    audio_langs: String = "",
    /// "nothing", "exit" or "next"
    after_playback: String = "nothing",
    volume: f64 = 100.0,
    /// even out loud and quiet parts (mpv dynaudnorm)
    normalize: bool = false,
    /// web video through yt-dlp: the tallest video to ask for, 0 = best
    web_height: u32 = 1080u32,

    // Options → Subtitles
    /// preferred subtitle languages, in order, comma separated
    sub_langs: String = "",
    /// show subtitles when a file opens
    sub_show: bool = true,
    /// pick a forced track when no subtitle language matches
    sub_prefer_forced: bool = true,
    /// prefer subtitle files next to the video over tracks inside it
    sub_prefer_external: bool = true,
    /// never pick a subtitle track inside the video by itself
    sub_ignore_embedded: bool = false,
    /// folders searched for subtitle files, relative to the video, ":"-separated
    sub_paths: String = SUB_PATHS,
    /// "auto" or a code page such as "cp1250"
    sub_codepage: String = "auto",
    /// copy each subtitle line to the clipboard (MPC-HC "auto-copy subtitles")
    sub_to_clipboard: bool = false,

    // Options → Tweaks (jump distances, MPC-BE)
    jump_small_ms: u32 = 1000u32,
    jump_medium_ms: u32 = 5000u32,
    jump_large_ms: u32 = 20000u32,
    /// jumps land on keyframes (fast, less exact)
    jump_keyframes: bool = false,

    // Options → Keys
    /// the user's own keys: a JSON object of command → keys, see keys.rs ("" = all defaults)
    keys: String = "",

    // Options → Mouse (a single click only drags the window)
    /// "fullscreen", "playpause", "none"
    mouse_double: String = "fullscreen",
    /// "fullscreen", "mute", "playpause", "none" (a new name, so the old default "none" is not kept)
    mouse_middle_button: String = "fullscreen",
    /// "volume", "seek", "none"
    mouse_wheel: String = "volume",
    /// "jump", "volume", "none" (Ctrl+wheel)
    mouse_ctrl_wheel: String = "jump",
    /// back / forward buttons: "file" (previous/next file), "jump", "none"
    mouse_xbuttons: String = "file",
}

const CHOICES: &[(&str, &[&str])] = &[
    ("loop_mode", &["off", "count", "forever"]),
    ("auto_zoom", &["none", "50", "100", "200", "fit", "fit_larger"]),
    ("after_playback", &["nothing", "exit", "next"]),
    ("on_top", &["default", "always", "playing", "playing_video"]),
    ("mouse_double", &["fullscreen", "playpause", "none"]),
    ("mouse_middle_button", &["fullscreen", "mute", "playpause", "none"]),
    ("mouse_wheel", &["volume", "seek", "none"]),
    ("mouse_ctrl_wheel", &["jump", "volume", "none"]),
    ("mouse_xbuttons", &["file", "jump", "none"]),
];

/// The values a setting may take, for those that are a choice.
pub fn choices(key: &str) -> Option<&'static [&'static str]> {
    CHOICES.iter().find(|(k, _)| *k == key).map(|(_, c)| *c)
}

fn path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("settings.json"))
}

impl Settings {
    /// Keeps values that came from the file (or Options → Advanced) in range.
    fn clamp(&mut self) {
        let d = Settings::default();
        self.volume = self.volume.clamp(0.0, 100.0);
        self.web_height = self.web_height.min(4320);
        self.loop_count = self.loop_count.clamp(1, 999);
        self.history_max = self.history_max.clamp(1, 100_000);
        self.osd_size = self.osd_size.clamp(8, 72);
        self.jump_small_ms = self.jump_small_ms.clamp(10, 3_600_000);
        self.jump_medium_ms = self.jump_medium_ms.clamp(10, 3_600_000);
        self.jump_large_ms = self.jump_large_ms.clamp(10, 3_600_000);
        macro_rules! choice {
            ($($f:ident),*) => {$(
                if !choices(stringify!($f)).is_some_and(|c| c.contains(&self.$f.as_str())) {
                    self.$f = d.$f.clone();
                }
            )*};
        }
        choice!(on_top, loop_mode, auto_zoom, after_playback, mouse_double, mouse_middle_button, mouse_wheel, mouse_ctrl_wheel, mouse_xbuttons);
        if self.sub_codepage.trim().is_empty() {
            self.sub_codepage = d.sub_codepage;
        }
    }

    pub fn load() -> Settings {
        path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .map(|v| Settings::from_json(&v))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(d) = p.parent() {
            let _ = fs::create_dir_all(d);
        }
        let tmp = p.with_extension("json.tmp");
        if fs::write(&tmp, serde_json::to_string_pretty(&self.to_json()).unwrap_or_default()).is_ok() {
            let _ = fs::rename(tmp, p);
        }
    }

    /// Puts a file at the top of Recent Files (unless Options → Player turns history off).
    pub fn add_recent(&mut self, file: &str) {
        if !self.keep_history {
            return;
        }
        self.recent.retain(|f| f != file);
        self.recent.insert(0, file.to_string());
        self.recent.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_order_and_limit() {
        let mut s = Settings::default();
        for i in 0..25 {
            s.add_recent(&format!("/v/{i}.mkv"));
        }
        s.add_recent("/v/10.mkv");
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], "/v/10.mkv");
        assert_eq!(s.recent.iter().filter(|f| *f == "/v/10.mkv").count(), 1);
        s.keep_history = false;
        s.add_recent("/v/new.mkv");
        assert_ne!(s.recent[0], "/v/new.mkv");
    }
    #[test]
    fn json_round_trip() {
        let mut s = Settings::default();
        s.add_recent("/a.mp4");
        s.show_status = false;
        s.after_playback = "next".into();
        s.jump_large_ms = 30000;
        s.sub_langs = "hun,eng".into();
        assert_eq!(Settings::from_json(&s.to_json()), s);
        assert_eq!(Settings::from_json(&serde_json::json!({})), Settings::default());
    }
    #[test]
    fn bad_values_fall_back() {
        let s = Settings::from_json(&serde_json::json!({"mouse_wheel": "explode", "volume": 900, "loop_count": 0, "sub_codepage": " "}));
        assert_eq!(s.mouse_wheel, "volume");
        assert_eq!(s.volume, 100.0);
        assert_eq!(s.loop_count, 1);
        assert_eq!(s.sub_codepage, "auto");
        assert_eq!(Settings::KEYS.len(), s.to_json().as_object().unwrap().len() - 1);
    }
}
