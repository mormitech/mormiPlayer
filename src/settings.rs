//! Settings kept between runs (settings.json in the config folder): Recent Files and the
//! View / Play choices MPC-HC remembers. Window size and position are kept by eframe itself
//! (`persist_window`), playback positions by mpv's watch-later files (see ui.rs).

use std::{fs, path::PathBuf};

use serde_json::{json, Value};

use crate::remind::config_dir;

pub const MAX_RECENT: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub recent: Vec<String>,
    pub show_seek: bool,
    pub show_controls: bool,
    pub show_status: bool,
    pub show_playlist: bool,
    /// "nothing", "exit" or "next"
    pub after_playback: String,
    pub volume: f64,
    /// status bar shows the time left instead of the time played (MPC-BE)
    pub remaining_time: bool,
    /// status bar shows milliseconds (MPC-BE)
    pub show_ms: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            recent: Vec::new(),
            show_seek: true,
            show_controls: true,
            show_status: true,
            show_playlist: false,
            after_playback: "nothing".into(),
            volume: 100.0,
            remaining_time: false,
            show_ms: false,
        }
    }
}

fn path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("settings.json"))
}

impl Settings {
    pub fn from_json(v: &Value) -> Settings {
        let d = Settings::default();
        let b = |k: &str, def: bool| v[k].as_bool().unwrap_or(def);
        Settings {
            recent: v["recent"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(MAX_RECENT).collect())
                .unwrap_or_default(),
            show_seek: b("show_seek", d.show_seek),
            show_controls: b("show_controls", d.show_controls),
            show_status: b("show_status", d.show_status),
            show_playlist: b("show_playlist", d.show_playlist),
            after_playback: v["after_playback"].as_str().unwrap_or(&d.after_playback).to_string(),
            volume: v["volume"].as_f64().unwrap_or(d.volume).clamp(0.0, 100.0),
            remaining_time: b("remaining_time", d.remaining_time),
            show_ms: b("show_ms", d.show_ms),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "recent": self.recent,
            "show_seek": self.show_seek,
            "show_controls": self.show_controls,
            "show_status": self.show_status,
            "show_playlist": self.show_playlist,
            "after_playback": self.after_playback,
            "volume": self.volume,
            "remaining_time": self.remaining_time,
            "show_ms": self.show_ms,
        })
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

    /// Puts a file at the top of Recent Files.
    pub fn add_recent(&mut self, file: &str) {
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
    }
    #[test]
    fn json_round_trip() {
        let mut s = Settings::default();
        s.add_recent("/a.mp4");
        s.show_status = false;
        s.after_playback = "next".into();
        assert_eq!(Settings::from_json(&s.to_json()), s);
        assert_eq!(Settings::from_json(&serde_json::json!({})), Settings::default());
    }
}
