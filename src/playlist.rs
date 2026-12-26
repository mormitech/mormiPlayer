//! The playlist panel (MPC-HC Ctrl+7, with MPC-BE's extras): search, sort, randomize and restore,
//! remove missing files, copy to and paste from the clipboard, open the containing folder, drag
//! to reorder.
//! mpv keeps the list itself; sorting is a series of `playlist-move` commands.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use eframe::egui;

use super::{folder, Player, VIDEO_EXTS};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SortBy {
    Name,
    Path,
    Modified,
    Size,
}

/// One playlist entry as the sort sees it.
pub struct Entry {
    pub filename: String,
    pub title: String,
}

fn local(f: &str) -> Option<PathBuf> {
    (!f.contains("://")).then(|| PathBuf::from(f))
}

fn modified(f: &str) -> Option<SystemTime> {
    local(f).and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok())
}

fn size(f: &str) -> Option<u64> {
    local(f).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len())
}

/// The entries' indices in sorted order. Names and paths sort naturally ("2" before "10");
/// entries without a date or size (web addresses) go last; ties keep the list order.
pub fn order(entries: &[Entry], by: SortBy) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..entries.len()).collect();
    match by {
        SortBy::Name => idx.sort_by(|&a, &b| folder::natural_cmp(&entries[a].title, &entries[b].title)),
        SortBy::Path => idx.sort_by(|&a, &b| folder::natural_cmp(&entries[a].filename, &entries[b].filename)),
        SortBy::Modified => {
            let keys: Vec<_> = entries.iter().map(|e| modified(&e.filename)).collect();
            idx.sort_by(|&a, &b| last_none(keys[a], keys[b]));
        }
        SortBy::Size => {
            let keys: Vec<_> = entries.iter().map(|e| size(&e.filename)).collect();
            idx.sort_by(|&a, &b| last_none(keys[a], keys[b]));
        }
    }
    idx
}

fn last_none<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// The `playlist-move from to` commands that put the list in `order` (order[t] is the entry
/// that should end at position t). mpv's move puts the entry before `to`.
pub fn moves(order: &[usize]) -> Vec<(usize, usize)> {
    let mut cur: Vec<usize> = (0..order.len()).collect();
    let mut out = Vec::new();
    for (t, &want) in order.iter().enumerate() {
        let p = cur.iter().position(|&c| c == want).unwrap();
        if p != t {
            out.push((p, t));
            let v = cur.remove(p);
            cur.insert(t, v);
        }
    }
    out
}

impl Player {
    fn entries(&self) -> Vec<Entry> {
        let n = self.mpv.get_i64("playlist-count").unwrap_or(0);
        (0..n)
            .map(|i| {
                let filename = self.mpv.get_str(&format!("playlist/{i}/filename")).unwrap_or_default();
                let title = self.mpv.get_str(&format!("playlist/{i}/title")).unwrap_or_else(|| {
                    Path::new(&filename).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(filename.clone())
                });
                Entry { filename, title }
            })
            .collect()
    }

    fn apply_order(&mut self, order: &[usize]) {
        for (from, to) in moves(order) {
            self.cmd(&["playlist-move", &from.to_string(), &to.to_string()]);
        }
    }

    fn sort_playlist(&mut self, by: Option<SortBy>) {
        let entries = self.entries();
        let order: Vec<usize> = match by {
            Some(by) => order(&entries, by),
            None => (0..entries.len()).rev().collect(),
        };
        self.apply_order(&order);
    }

    /// Removes the local files that are no longer there; web addresses stay.
    fn remove_missing(&mut self) {
        let entries = self.entries();
        let mut n = 0;
        for (i, e) in entries.iter().enumerate().rev() {
            if local(&e.filename).is_some_and(|p| !p.exists()) {
                self.cmd(&["playlist-remove", &i.to_string()]);
                n += 1;
            }
        }
        self.set_osd(match n {
            0 => "No missing files".to_string(),
            1 => "Removed 1 missing file".to_string(),
            n => format!("Removed {n} missing files"),
        });
    }

    fn copy_playlist(&mut self, only: Option<usize>) {
        let entries = self.entries();
        let text: Vec<&str> = entries.iter().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)).map(|(_, e)| e.filename.as_str()).collect();
        if let Ok(mut c) = arboard::Clipboard::new() {
            let _ = c.set_text(text.join("\n"));
            self.set_osd(if only.is_some() { "Path copied" } else { "Playlist copied" });
        }
    }

    /// Adds the files and web addresses on the clipboard, one per line.
    fn paste_playlist(&mut self) {
        let Some(text) = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()) else { return };
        let mut added = 0;
        for line in text.lines().map(|l| l.trim().trim_matches('"')).filter(|l| !l.is_empty()) {
            let ok = line.contains("://") || Path::new(line).exists();
            if !ok {
                continue;
            }
            if self.st.idle && added == 0 {
                if line.contains("://") {
                    self.cmd(&["loadfile", line, "replace"]);
                } else {
                    self.open(Path::new(line));
                }
            } else {
                self.cmd(&["loadfile", line, "append"]);
            }
            added += 1;
        }
        if added == 0 {
            self.set_osd("Nothing to add on the clipboard");
        }
    }

    fn reveal(&self, f: &str) {
        let Some(p) = local(f) else { return };
        let _ = if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg("-R").arg(&p).spawn()
        } else if cfg!(windows) {
            std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(Path::new("."))).spawn()
        };
    }

    pub(super) fn playlist_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Playlist");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Hide").on_hover_text(self.key("playlist")).clicked() {
                    self.set.show_playlist = false;
                }
            });
        });
        let mut sort: Option<Option<SortBy>> = None;
        let mut list_cmd: Option<&str> = None;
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
            ui.menu_button("Sort", |ui| {
                for (label, by) in [("By Name", SortBy::Name), ("By Path", SortBy::Path), ("By Date Modified", SortBy::Modified), ("By Size", SortBy::Size)] {
                    if ui.button(label).clicked() {
                        sort = Some(Some(by));
                    }
                }
                ui.separator();
                if ui.button("Reverse").clicked() {
                    sort = Some(None);
                }
            });
            if ui.small_button("Randomize").clicked() {
                list_cmd = Some("playlist-shuffle");
            }
            if ui.small_button("Restore").on_hover_text("The order before Randomize").clicked() {
                list_cmd = Some("playlist-unshuffle");
            }
            ui.menu_button("More", |ui| {
                if ui.button("Remove Missing Files").clicked() {
                    list_cmd = Some("missing");
                }
                if ui.button("Copy to Clipboard").clicked() {
                    list_cmd = Some("copy");
                }
                if ui.button("Paste from Clipboard").clicked() {
                    list_cmd = Some("paste");
                }
                if ui.button("Save…").clicked() {
                    list_cmd = Some("save");
                }
                if ui.button("Clear").on_hover_text("Removes every entry but the playing one").clicked() {
                    list_cmd = Some("playlist-clear");
                }
                ui.separator();
                ui.checkbox(&mut self.set.playlist_left, "Dock on the Left");
            });
        });
        ui.add(egui::TextEdit::singleline(&mut self.pl_filter).hint_text("Search").desired_width(f32::INFINITY));
        ui.separator();
        let entries = self.entries();
        let n = entries.len();
        let cur = self.mpv.get_i64("playlist-pos").unwrap_or(-1);
        let needle = self.pl_filter.trim().to_lowercase();
        let mut action: Option<(&str, usize)> = None;
        let mut drop_move: Option<(usize, usize)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, e) in entries.iter().enumerate() {
                if !needle.is_empty() && !e.title.to_lowercase().contains(&needle) && !e.filename.to_lowercase().contains(&needle) {
                    continue;
                }
                let r = ui
                    .add(egui::Button::selectable(i as i64 == cur, format!("{}. {}", i + 1, e.title)).truncate())
                    .interact(egui::Sense::click_and_drag())
                    .on_hover_text(&e.filename);
                // drag an entry onto another to move it there
                r.dnd_set_drag_payload(i);
                if r.dnd_hover_payload::<usize>().is_some_and(|from| *from != i) {
                    let y = if r.dnd_hover_payload::<usize>().is_some_and(|from| *from < i) { r.rect.bottom() } else { r.rect.top() };
                    ui.painter().hline(r.rect.x_range(), y, egui::Stroke::new(2.0, ui.visuals().selection.bg_fill));
                }
                if let Some(from) = r.dnd_release_payload::<usize>() {
                    if *from != i {
                        drop_move = Some((*from, i));
                    }
                }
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
                    ui.separator();
                    if ui.button("Copy Path").clicked() {
                        action = Some(("copy", i));
                    }
                    if ui.add_enabled(local(&e.filename).is_some(), egui::Button::new("Open Containing Folder")).clicked() {
                        action = Some(("reveal", i));
                    }
                });
            }
        });
        match action {
            Some(("play", i)) => self.cmd(&["playlist-play-index", &i.to_string()]),
            Some(("up", i)) => self.cmd(&["playlist-move", &i.to_string(), &(i - 1).to_string()]),
            Some(("down", i)) => self.cmd(&["playlist-move", &i.to_string(), &(i + 2).to_string()]),
            Some(("remove", i)) => self.cmd(&["playlist-remove", &i.to_string()]),
            Some(("copy", i)) => self.copy_playlist(Some(i)),
            Some(("reveal", i)) => self.reveal(&entries[i].filename),
            _ => {}
        }
        if let Some((from, to)) = drop_move {
            // mpv puts the entry before `to`: one further down when it moves down
            let to = if from < to { to + 1 } else { to };
            self.cmd(&["playlist-move", &from.to_string(), &to.to_string()]);
        }
        if let Some(by) = sort {
            self.sort_playlist(by);
        }
        match list_cmd {
            Some("missing") => self.remove_missing(),
            Some("copy") => self.copy_playlist(None),
            Some("paste") => self.paste_playlist(),
            Some("save") => self.save_playlist(),
            Some(c) => self.cmd(&[c]),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str) -> Entry {
        Entry { filename: format!("/x/{name}"), title: name.into() }
    }

    #[test]
    fn sort_and_moves() {
        let list = [e("ep 10.mkv"), e("ep 2.mkv"), e("ep 1.mkv")];
        let o = order(&list, SortBy::Name);
        assert_eq!(o, vec![2, 1, 0]);
        // apply the moves to a plain list the way mpv does and check the result
        let mut l: Vec<usize> = (0..3).collect();
        for (from, to) in moves(&o) {
            let v = l.remove(from);
            l.insert(if to > from { to - 1 } else { to }, v);
        }
        assert_eq!(l, o);
        assert!(moves(&[0, 1, 2]).is_empty());
    }
}
