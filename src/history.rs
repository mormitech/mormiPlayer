//! File → History… (MPC-BE): every file played, newest first, with where it was left, searchable.
//! The list is history.json in the config folder; the positions are mpv's watch-later files,
//! named by the MD5 of the path.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Key, Vec2};
use md5::{Digest, Md5};
use serde_json::{json, Value};

use super::{dialogs, paths, playlist, Player};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: String,
    /// when it was last played, seconds since 1970
    pub played: u64,
}

#[derive(Default)]
pub struct History {
    pub items: Vec<Item>,
}

/// The History window's own state.
#[derive(Default)]
pub struct HistoryDlg {
    filter: String,
    selected: BTreeSet<usize>,
    focus: bool,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn file() -> Option<PathBuf> {
    paths::config_dir().map(|d| d.join("history.json"))
}

impl History {
    pub fn load() -> History {
        let items = file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|e| Some(Item { path: e["path"].as_str()?.to_string(), played: e["played"].as_u64().unwrap_or(0) }))
            .collect();
        History { items }
    }

    pub fn save(&self) {
        let Some(f) = file() else { return };
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let v: Vec<Value> = self.items.iter().map(|i| json!({"path": i.path, "played": i.played})).collect();
        let tmp = f.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(tmp, f);
        }
    }

    /// Puts a file at the top, keeping at most `max` entries.
    pub fn add(&mut self, path: &str, when: u64, max: usize) {
        self.items.retain(|i| i.path != path);
        self.items.insert(0, Item { path: path.to_string(), played: when });
        self.items.truncate(max.max(1));
    }
}

/// Where mpv left a file (its watch-later file's `start=`), if anywhere.
pub fn position(path: &str) -> Option<f64> {
    let dir = paths::config_dir()?.join("positions");
    let hash: String = Md5::digest(path.as_bytes()).iter().map(|b| format!("{b:02X}")).collect();
    let text = std::fs::read_to_string(dir.join(hash)).ok()?;
    text.lines().find_map(|l| l.strip_prefix("start=")).and_then(|v| v.trim().parse().ok())
}

fn clock(t: f64) -> String {
    let t = t.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

/// "5 min ago", "yesterday", "12 days ago", else the date.
pub fn ago(when: u64, now: u64) -> String {
    let d = now.saturating_sub(when);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => format!("{} h ago", d / 3600),
        86_400..=172_799 => "yesterday".into(),
        172_800..=2_591_999 => format!("{} days ago", d / 86_400),
        _ => {
            // civil date from days since 1970 (UTC), Howard Hinnant's algorithm
            let z = (when / 86_400) as i64 + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z - era * 146_097;
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let day = doy - (153 * mp + 2) / 5 + 1;
            let month = if mp < 10 { mp + 3 } else { mp - 9 };
            let year = yoe + era * 400 + i64::from(month <= 2);
            format!("{year}-{month:02}-{day:02}")
        }
    }
}

fn name(path: &str) -> String {
    if path.contains("://") {
        return path.to_string();
    }
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

impl Player {
    /// Called every frame: a file that starts playing goes to the top of the history.
    pub(super) fn record_history(&mut self) {
        if self.smoke.is_some() || !self.set.keep_history || self.st.idle {
            return;
        }
        let Some(p) = self.mpv.get_str("path") else { return };
        if p == self.history_last {
            return;
        }
        // mpv gives the path as it was opened; make a local one absolute like the positions are
        let p = if p.contains("://") { p } else { std::fs::canonicalize(&p).map(|c| c.to_string_lossy().into_owned()).unwrap_or(p) };
        self.history_last = self.mpv.get_str("path").unwrap_or_default();
        self.history.add(&p, now(), self.set.history_max as usize);
        self.history.save();
    }

    pub(super) fn open_history(&mut self) {
        self.history = History::load();
        self.history_dlg = Some(HistoryDlg { focus: true, ..Default::default() });
    }

    fn play_from_history(&mut self, path: &str) {
        if path.contains("://") {
            self.cmd(&["loadfile", path, "replace"]);
            self.mpv.set_flag("pause", !self.set.auto_play);
        } else if Path::new(path).exists() {
            self.open(Path::new(path));
        } else {
            self.set_osd(format!("Not found: {}", name(path)));
        }
    }

    pub(super) fn draw_history(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.history_dlg.take() else { return };
        let on_top = self.top_now;
        let t_now = now();
        let mut play: Option<String> = None;
        let mut remove = false;
        let mut copy = false;
        let mut clear = false;
        let mut reveal: Option<String> = None;
        let items = &self.history.items;
        let win = dialogs::Win { key: "history", title: "History", size: Vec2::new(700.0, 460.0), resizable: true, on_top };
        let closed = dialogs::show(ctx, win, |ui| {
            let needle = dlg.filter.trim().to_lowercase();
            let shown: Vec<usize> = (0..items.len()).filter(|&i| needle.is_empty() || items[i].path.to_lowercase().contains(&needle)).collect();
            ui.horizontal(|ui| {
                let f = ui.add(dialogs::field(&mut dlg.filter).hint_text("Search the history").desired_width(320.0));
                if dlg.focus {
                    f.request_focus();
                    dlg.focus = false;
                }
                ui.weak(format!("{} of {}", shown.len(), items.len()));
            });
            ui.separator();
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let delete = ui.input(|i| i.key_pressed(Key::Delete) || (i.modifiers.command && i.key_pressed(Key::Backspace))) && !ui.ctx().egui_wants_keyboard_input();
            let bottom = 50.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - bottom).show(ui, |ui| {
                // the file name takes the width the two narrow columns leave
                let (pos_w, when_w) = (80.0, 110.0);
                let name_w = (ui.available_width() - pos_w - when_w - 16.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(name_w, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(name_w);
                        ui.add_space(4.0);
                        ui.weak("File");
                    });
                    ui.add_sized([pos_w, 20.0], egui::Label::new(egui::RichText::new("Left at").weak()));
                    ui.add_sized([when_w, 20.0], egui::Label::new(egui::RichText::new("Played").weak()));
                });
                if shown.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| ui.weak(if items.is_empty() { "No files played yet." } else { "No file matches the search." }));
                }
                for &i in &shown {
                    let it = &items[i];
                    let sel = dlg.selected.contains(&i);
                    ui.horizontal(|ui| {
                        let r = ui
                            .add_sized([name_w, 26.0], egui::Button::selectable(sel, name(&it.path)).right_text("").truncate())
                            .on_hover_text(&it.path);
                        if r.clicked() {
                            if ui.input(|i| i.modifiers.command) {
                                if !dlg.selected.remove(&i) {
                                    dlg.selected.insert(i);
                                }
                            } else {
                                dlg.selected = BTreeSet::from([i]);
                            }
                        }
                        if r.double_clicked() {
                            play = Some(it.path.clone());
                        }
                        r.context_menu(|ui| {
                            if ui.button("Play").clicked() {
                                play = Some(it.path.clone());
                            }
                            if ui.add_enabled(playlist::local(&it.path).is_some(), egui::Button::new("Open Containing Folder")).clicked() {
                                reveal = Some(it.path.clone());
                            }
                        });
                        ui.add_sized([pos_w, 26.0], egui::Label::new(position(&it.path).map(clock).unwrap_or_default()));
                        ui.add_sized([when_w, 26.0], egui::Label::new(ago(it.played, t_now)));
                    });
                }
            });
            ui.separator();
            let any = !dlg.selected.is_empty();
            dialogs::footer(ui, |ui| {
                if ui.add_enabled(any, dialogs::primary("Play")).clicked() || (enter && any) {
                    play = dlg.selected.first().map(|&i| items[i].path.clone());
                }
                if ui.add_enabled(any, dialogs::secondary("Copy Paths")).clicked() {
                    copy = true;
                }
                if ui.add_enabled(any, dialogs::secondary("Remove")).clicked() || (delete && any) {
                    remove = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if ui.add_enabled(!items.is_empty(), dialogs::secondary("Clear History")).clicked() {
                        clear = true;
                    }
                });
            });
        });
        if copy {
            let text: Vec<&str> = dlg.selected.iter().map(|&i| self.history.items[i].path.as_str()).collect();
            if let Ok(mut c) = arboard::Clipboard::new() {
                let _ = c.set_text(text.join("\n"));
            }
        }
        if remove {
            let mut i = 0;
            self.history.items.retain(|_| {
                let keep = !dlg.selected.contains(&i);
                i += 1;
                keep
            });
            dlg.selected.clear();
            self.history.save();
        }
        if clear {
            self.history.items.clear();
            dlg.selected.clear();
            self.history.save();
        }
        if let Some(p) = reveal {
            self.reveal(&p);
        }
        if let Some(p) = play {
            self.play_from_history(&p);
        }
        if !closed {
            self.history_dlg = Some(dlg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_order_and_limit() {
        let mut h = History::default();
        for i in 0..5 {
            h.add(&format!("/v/{i}.mkv"), i, 3);
        }
        h.add("/v/3.mkv", 9, 3);
        let paths: Vec<&str> = h.items.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(paths, ["/v/3.mkv", "/v/4.mkv", "/v/2.mkv"]);
    }

    #[test]
    fn when() {
        assert_eq!(ago(1000, 1030), "just now");
        assert_eq!(ago(0, 7200), "2 h ago");
        assert_eq!(ago(0, 100_000), "yesterday");
        assert_eq!(ago(1_767_225_600, 1_800_000_000), "2026-01-01");
    }
}
