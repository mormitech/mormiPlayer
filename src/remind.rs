//! The weekly reminder of Check for Updates (Help → Remind Me to Check Weekly, off at first),
//! as in mormiCommander and mormiView. It never goes online by itself: once a week, when the
//! window opens, it only asks whether to check now. The time it asked is saved before the
//! question shows, so "Not now" waits a week too.

use std::{fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

use serde_json::json;

pub const EVERY_SECS: u64 = 7 * 24 * 3600;

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Prefs {
    pub remind: bool,
    pub asked: u64,
}

pub fn config_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "APPDATA" } else { "HOME" }).map(PathBuf::from)?;
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Application Support/mormiPlayer")
    } else if cfg!(windows) {
        home.join("mormiPlayer")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("mormiPlayer")
    })
}

fn path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("update.json"))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn load() -> Prefs {
    let Some(v) = path().and_then(|p| fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else {
        return Prefs::default();
    };
    Prefs { remind: v["remind"].as_bool().unwrap_or(false), asked: v["asked"].as_u64().unwrap_or(0) }
}

pub fn save(p: Prefs) {
    let Some(path) = path() else { return };
    if let Some(d) = path.parent() {
        let _ = fs::create_dir_all(d);
    }
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, json!({"remind": p.remind, "asked": p.asked}).to_string()).is_ok() {
        let _ = fs::rename(tmp, path);
    }
}

/// Turns the reminder on or off; the first question comes a week after it is turned on.
pub fn set(on: bool) -> Prefs {
    let mut p = load();
    p.remind = on;
    if on && p.asked == 0 {
        p.asked = now();
    }
    save(p);
    p
}

pub fn due(p: Prefs, now: u64) -> bool {
    p.remind && now.saturating_sub(p.asked) >= EVERY_SECS
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reminder_due() {
        assert!(!due(Prefs { remind: false, asked: 0 }, EVERY_SECS * 10));
        assert!(!due(Prefs { remind: true, asked: 100 }, 100 + EVERY_SECS - 1));
        assert!(due(Prefs { remind: true, asked: 100 }, 100 + EVERY_SECS));
    }
}
