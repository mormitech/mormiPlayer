//! The playlist panel (MPC-HC Ctrl+7, with MPC-BE's extras): search, sort, randomize and restore,
//! remove missing files, copy to and paste from the clipboard, open the containing folder, drag
//! to reorder; and MPC-BE's playlists in tabs, with Explorer tabs that list a folder.
//!
//! mpv holds one list: the playing tab's. The other tabs' lists are kept here (playlists.json)
//! and go into mpv when one of their files is played; sorting mpv's list is a series of
//! `playlist-move` commands.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use eframe::egui;

use serde_json::{json, Value};

use super::{clipboard_items, folder, paths, Player, VIDEO_EXTS};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SortBy {
    Name,
    Path,
    Modified,
    Size,
}

/// MPC-HC's own playlist file (.mpcpl): a "MPCPLAYLIST" line, then "n,filename,path" per entry
/// (with "n,type,0" and other fields, which are skipped). Relative paths are taken from `base`.
pub fn parse_mpcpl(text: &str, base: &Path) -> Vec<String> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next().map(str::trim) != Some("MPCPLAYLIST") {
        return Vec::new();
    }
    let mut v: Vec<(u64, String)> = lines
        .filter_map(|l| {
            let mut f = l.trim_end_matches('\r').splitn(3, ',');
            let n = f.next()?.trim().parse::<u64>().ok()?;
            (f.next()? == "filename").then_some(())?;
            let name = f.next()?.trim();
            let full = if name.contains("://") || Path::new(name).has_root() { name.to_string() } else { base.join(name).to_string_lossy().into_owned() };
            Some((n, full))
        })
        .collect();
    v.sort_by_key(|(n, _)| *n);
    v.into_iter().map(|(_, f)| f).collect()
}

/// A playlist file's text: .mpcpl in MPC-HC's format, anything else as M3U.
pub fn playlist_text(path: &Path, items: &[String]) -> String {
    let mpcpl = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("mpcpl"));
    let mut out = String::from(if mpcpl { "MPCPLAYLIST\r\n" } else { "#EXTM3U\n" });
    for (i, e) in items.iter().enumerate() {
        if mpcpl {
            out.push_str(&format!("{n},type,0\r\n{n},filename,{e}\r\n", n = i + 1));
        } else {
            out.push_str(e);
            out.push('\n');
        }
    }
    out
}

/// Save Playlist: asks where, M3U or MPC-HC's .mpcpl, and writes the list.
pub fn save_dialog(items: &[String]) -> Option<Result<(), String>> {
    let f = rfd::FileDialog::new()
        .set_file_name("playlist.m3u")
        .add_filter("M3U playlist", &["m3u", "m3u8"])
        .add_filter("MPC-HC playlist", &["mpcpl"])
        .save_file()?;
    Some(std::fs::write(&f, playlist_text(&f, items)).map_err(|e| e.to_string()))
}

/// One playlist entry as the sort sees it.
pub struct Entry {
    pub filename: String,
    pub title: String,
}

pub(super) fn local(f: &str) -> Option<PathBuf> {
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

    pub(super) fn reveal(&self, f: &str) {
        let Some(p) = local(f) else { return };
        let _ = if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg("-R").arg(&p).spawn()
        } else if cfg!(windows) {
            std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(Path::new("."))).spawn()
        };
    }

    /// The list the panel shows: mpv's for the playing tab, the kept one for the others.
    fn view_entries(&self) -> Vec<Entry> {
        let t = &self.tabs;
        if t.view == t.playing {
            self.entries()
        } else {
            t.list[t.view].items.iter().map(|f| Entry { filename: f.clone(), title: title_of(f) }).collect()
        }
    }

    /// Puts a kept tab's list into mpv and plays entry `at`; the tab that was playing keeps its list.
    fn play_tab(&mut self, tab: usize, items: Vec<String>, at: usize) {
        if items.is_empty() {
            return;
        }
        self.snapshot_playing();
        let first = &items[at];
        if first.contains("://") {
            self.cmd(&["loadfile", first, "replace"]);
            self.mpv.set_flag("pause", !self.set.auto_play);
        } else {
            self.no_folder_once = true;
            self.open(Path::new(first));
        }
        for (i, f) in items[..at].iter().enumerate() {
            let i = i.to_string();
            self.cmd(&["loadfile", f, "insert-at", &i]);
        }
        for f in &items[at + 1..] {
            self.cmd(&["loadfile", f, "append"]);
        }
        // open() moved to Main; this list belongs to the tab it came from
        self.tabs.playing = tab;
        self.tabs.view = tab;
        self.save_tabs();
    }

    /// A file opened from outside the playlist (Open, Finder, the command line) starts a new list in
    /// the Main tab, as in MPC-BE; the tab that was playing keeps its own.
    pub(super) fn to_main(&mut self) {
        if self.tabs.playing != 0 {
            self.snapshot_playing();
            self.tabs.playing = 0;
            self.tabs.view = 0;
            self.save_tabs();
        }
    }

    /// Copies mpv's list into the playing tab, so it is kept when another tab plays or on quit.
    pub(super) fn snapshot_playing(&mut self) {
        let items: Vec<String> = self.entries().into_iter().map(|e| e.filename).collect();
        let t = &mut self.tabs;
        if let Some(tab) = t.list.get_mut(t.playing) {
            if tab.kind == Kind::List {
                tab.items = items;
            }
        }
    }

    pub(super) fn save_tabs(&self) {
        if self.smoke.is_none() {
            self.tabs.save();
        }
    }

    fn apply_op(&mut self, op: Op) {
        let live = self.tabs.view == self.tabs.playing;
        if live {
            match op {
                Op::Play(i) => self.cmd(&["playlist-play-index", &i.to_string()]),
                Op::Move(from, to) => {
                    // mpv puts the entry before `to`: one further down when it moves down
                    let to = if from < to { to + 1 } else { to };
                    self.cmd(&["playlist-move", &from.to_string(), &to.to_string()]);
                }
                Op::Remove(i) => self.cmd(&["playlist-remove", &i.to_string()]),
                Op::Sort(by) => self.sort_playlist(by),
                Op::Randomize => self.cmd(&["playlist-shuffle"]),
                Op::Restore => self.cmd(&["playlist-unshuffle"]),
                Op::Missing => self.remove_missing(),
                Op::Paste => self.paste_to_playlist(),
                Op::Save => self.save_playlist(),
                Op::Clear => self.cmd(&["playlist-clear"]),
                Op::Add(files) => {
                    for f in files {
                        if self.st.idle {
                            self.open(Path::new(&f));
                        } else {
                            self.cmd(&["loadfile", &f, "append"]);
                        }
                    }
                }
            }
            return;
        }
        let view = self.tabs.view;
        let mut items = std::mem::take(&mut self.tabs.list[view].items);
        let mut play = None;
        match op {
            Op::Play(i) => play = Some(i),
            Op::Move(from, to) if from < items.len() && to < items.len() => {
                let v = items.remove(from);
                items.insert(to, v);
            }
            Op::Move(..) => {}
            Op::Remove(i) if i < items.len() => {
                items.remove(i);
            }
            Op::Remove(_) => {}
            Op::Sort(by) => {
                let entries: Vec<Entry> = items.iter().map(|f| Entry { filename: f.clone(), title: title_of(f) }).collect();
                let o: Vec<usize> = match by {
                    Some(by) => order(&entries, by),
                    None => (0..items.len()).rev().collect(),
                };
                items = o.into_iter().map(|i| items[i].clone()).collect();
            }
            Op::Randomize => shuffle(&mut items),
            Op::Restore => {}
            Op::Missing => {
                let before = items.len();
                items.retain(|f| local(f).is_none_or(|p| p.exists()));
                let n = before - items.len();
                self.set_osd(if n == 0 { "No missing files".to_string() } else { format!("Removed missing files: {n}") });
            }
            Op::Paste => {
                let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
                items.extend(clipboard_items(&text));
            }
            Op::Save => self.save_m3u(&items),
            Op::Clear => items.clear(),
            Op::Add(files) => items.extend(files),
        }
        self.tabs.list[view].items = items;
        self.save_tabs();
        if let Some(i) = play {
            let items = self.tabs.list[view].items.clone();
            if i < items.len() {
                self.play_tab(view, items, i);
            }
        }
    }

    fn save_m3u(&mut self, items: &[String]) {
        match save_dialog(items) {
            Some(Ok(())) => self.set_osd("Playlist saved"),
            Some(Err(e)) => self.set_osd(format!("Could not save the playlist: {e}")),
            None => {}
        }
    }


    /// The tab strip: one tab per playlist (▶ marks the one playing), + to add one, right click to
    /// rename or delete.
    fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let mut select = None;
        let mut delete = None;
        let mut add = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (i, tab) in self.tabs.list.iter().enumerate() {
                if let Some((ri, text)) = &mut self.pl_rename {
                    if *ri == i {
                        let r = ui.add(egui::TextEdit::singleline(text).desired_width(110.0));
                        r.request_focus();
                        if r.lost_focus() {
                            let name = text.trim().to_string();
                            if !name.is_empty() {
                                select = Some((i, Some(name)));
                            } else {
                                select = Some((i, None));
                            }
                        }
                        continue;
                    }
                }
                let mark = if i == self.tabs.playing { "▶ " } else { "" };
                let slash = if tab.kind == Kind::Folder { "/" } else { "" };
                let r = ui.selectable_label(i == self.tabs.view, format!("{mark}{}{slash}", tab.name));
                if r.clicked() {
                    select = Some((i, None));
                }
                r.context_menu(|ui| {
                    if ui.button("Rename").clicked() {
                        self.pl_rename = Some((i, tab.name.clone()));
                    }
                    if ui.add_enabled(i != 0, egui::Button::new("Delete Playlist")).clicked() {
                        delete = Some(i);
                    }
                });
            }
            ui.menu_button("+", |ui| {
                if ui.button("New Playlist").clicked() {
                    add = Some(Kind::List);
                }
                if ui.button("New Explorer Playlist").clicked() {
                    add = Some(Kind::Folder);
                }
            });
        });
        if let Some((i, name)) = select {
            if let Some(name) = name {
                self.tabs.list[i].name = name;
                self.pl_rename = None;
            } else if self.pl_rename.as_ref().is_some_and(|(r, _)| *r == i) {
                self.pl_rename = None;
            }
            self.tabs.view = i;
            self.save_tabs();
        }
        if let Some(kind) = add {
            let n = self.tabs.list.len() + 1;
            let dir = self.st.path.as_ref().and_then(|p| p.parent()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            let name = if kind == Kind::Folder { "Explorer".to_string() } else { format!("Playlist {n}") };
            self.tabs.list.push(Tab { name, kind, items: Vec::new(), dir });
            self.tabs.view = self.tabs.list.len() - 1;
            self.save_tabs();
        }
        if let Some(i) = delete {
            if i == self.tabs.playing {
                // its list stays in mpv and plays on as the Main tab's
                self.tabs.playing = 0;
                self.snapshot_playing();
            }
            self.tabs.list.remove(i);
            if self.tabs.playing > i {
                self.tabs.playing -= 1;
            }
            self.tabs.view = self.tabs.view.min(self.tabs.list.len() - 1);
            if self.tabs.view >= i && self.tabs.view > 0 {
                self.tabs.view -= 1;
            }
            self.save_tabs();
        }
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
        self.tab_strip(ui);
        ui.separator();
        if self.tabs.list[self.tabs.view].kind == Kind::Folder {
            self.explorer(ui);
            return;
        }
        let live = self.tabs.view == self.tabs.playing;
        let mut op: Option<Op> = None;
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Add…").clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("Media files", VIDEO_EXTS).pick_files() {
                    op = Some(Op::Add(files.into_iter().map(|f| f.to_string_lossy().into_owned()).collect()));
                }
            }
            ui.menu_button("Sort", |ui| {
                for (label, by) in [("By Name", SortBy::Name), ("By Path", SortBy::Path), ("By Date Modified", SortBy::Modified), ("By Size", SortBy::Size)] {
                    if ui.button(label).clicked() {
                        op = Some(Op::Sort(Some(by)));
                    }
                }
                ui.separator();
                if ui.button("Reverse").clicked() {
                    op = Some(Op::Sort(None));
                }
            });
            if ui.small_button("Randomize").clicked() {
                op = Some(Op::Randomize);
            }
            if ui.add_enabled(live, egui::Button::new("Restore").small()).on_hover_text("The order before Randomize").clicked() {
                op = Some(Op::Restore);
            }
            ui.menu_button("More", |ui| {
                if ui.button("Remove Missing Files").clicked() {
                    op = Some(Op::Missing);
                }
                if ui.button("Copy to Clipboard").clicked() {
                    let text: Vec<String> = self.view_entries().into_iter().map(|e| e.filename).collect();
                    if let Ok(mut c) = arboard::Clipboard::new() {
                        let _ = c.set_text(text.join("\n"));
                    }
                }
                if ui.button("Paste from Clipboard").clicked() {
                    op = Some(Op::Paste);
                }
                if ui.button("Save…").clicked() {
                    op = Some(Op::Save);
                }
                if ui.button("Clear").on_hover_text(if live { "Removes every entry but the playing one" } else { "Removes every entry" }).clicked() {
                    op = Some(Op::Clear);
                }
                ui.separator();
                ui.checkbox(&mut self.set.playlist_left, "Dock on the Left");
            });
        });
        ui.add(egui::TextEdit::singleline(&mut self.pl_filter).hint_text("Search").desired_width(f32::INFINITY));
        ui.separator();
        let entries = self.view_entries();
        let n = entries.len();
        let cur = if live { self.mpv.get_i64("playlist-pos").unwrap_or(-1) } else { -1 };
        let needle = self.pl_filter.trim().to_lowercase();
        let mut copy: Option<usize> = None;
        let mut reveal: Option<usize> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if n == 0 {
                ui.weak("Empty: Add… or drop files on the player");
            }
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
                        op = Some(Op::Move(*from, i));
                    }
                }
                if r.double_clicked() {
                    op = Some(Op::Play(i));
                }
                r.context_menu(|ui| {
                    if ui.button("Play").clicked() {
                        op = Some(Op::Play(i));
                    }
                    if ui.add_enabled(i > 0, egui::Button::new("Move Up")).clicked() {
                        op = Some(Op::Move(i, i - 1));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("Move Down")).clicked() {
                        op = Some(Op::Move(i, i + 1));
                    }
                    if ui.button("Remove").clicked() {
                        op = Some(Op::Remove(i));
                    }
                    ui.separator();
                    if ui.button("Copy Path").clicked() {
                        copy = Some(i);
                    }
                    if ui.add_enabled(local(&e.filename).is_some(), egui::Button::new("Open Containing Folder")).clicked() {
                        reveal = Some(i);
                    }
                });
            }
        });
        if let Some(i) = copy {
            if let Ok(mut c) = arboard::Clipboard::new() {
                let _ = c.set_text(entries[i].filename.clone());
                self.set_osd("Path copied");
            }
        }
        if let Some(i) = reveal {
            self.reveal(&entries[i].filename);
        }
        if let Some(op) = op {
            self.apply_op(op);
        }
    }

    /// An Explorer tab (MPC-BE): the folder's subfolders and media files; double click opens a
    /// folder or plays a file, with the folder's other files as its playlist.
    fn explorer(&mut self, ui: &mut egui::Ui) {
        let view = self.tabs.view;
        let dir = PathBuf::from(&self.tabs.list[view].dir);
        let mut go: Option<PathBuf> = None;
        let mut play: Option<(Vec<String>, usize)> = None;
        ui.horizontal(|ui| {
            if ui.small_button("Folder…").clicked() {
                let mut d = rfd::FileDialog::new();
                if dir.is_dir() {
                    d = d.set_directory(&dir);
                }
                go = d.pick_folder();
            }
            if ui.add_enabled(dir.parent().is_some(), egui::Button::new("Up").small()).clicked() {
                go = dir.parent().map(PathBuf::from);
            }
            // Refresh is simply drawing again: the folder is read every frame
            ui.add(egui::Label::new(egui::RichText::new(dir.to_string_lossy()).weak()).truncate()).on_hover_text(dir.to_string_lossy());
        });
        ui.add(egui::TextEdit::singleline(&mut self.pl_filter).hint_text("Search").desired_width(f32::INFINITY));
        ui.separator();
        if !dir.is_dir() {
            ui.weak("Choose a folder with Folder…");
        } else {
            let mut dirs: Vec<PathBuf> = std::fs::read_dir(&dir)
                .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect())
                .unwrap_or_default();
            dirs.sort_by(|a, b| folder::natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
            let files: Vec<String> = folder::media_in(&dir).into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let playing = self.mpv.get_str("path").unwrap_or_default();
            let needle = self.pl_filter.trim().to_lowercase();
            let hit = |name: &str| needle.is_empty() || name.to_lowercase().contains(&needle);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for d in &dirs {
                    let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if !hit(&name) {
                        continue;
                    }
                    if ui.add(egui::Button::selectable(false, format!("{name}/")).truncate()).double_clicked() {
                        go = Some(d.clone());
                    }
                }
                for (i, f) in files.iter().enumerate() {
                    let name = title_of(f);
                    if !hit(&name) {
                        continue;
                    }
                    let r = ui.add(egui::Button::selectable(*f == playing, name).truncate()).on_hover_text(f);
                    if r.double_clicked() {
                        play = Some((files.clone(), i));
                    }
                }
                if dirs.is_empty() && files.is_empty() {
                    ui.weak("No folders or media files here");
                }
            });
        }
        if let Some(d) = go {
            let tab = &mut self.tabs.list[view];
            tab.name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Explorer".into());
            tab.dir = d.to_string_lossy().into_owned();
            self.pl_filter.clear();
            self.save_tabs();
        }
        if let Some((files, i)) = play {
            self.play_tab(view, files, i);
        }
    }
}

fn title_of(f: &str) -> String {
    if f.contains("://") {
        return f.to_string();
    }
    Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| f.to_string())
}

/// A shuffle without a random-number crate: xorshift seeded by the clock.
fn shuffle(v: &mut [String]) {
    let mut x = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

/// What the panel asks for; done on mpv's list or on a kept one (apply_op).
enum Op {
    Play(usize),
    /// move the entry at .0 to position .1
    Move(usize, usize),
    Remove(usize),
    Sort(Option<SortBy>),
    Randomize,
    Restore,
    Missing,
    Paste,
    Save,
    Clear,
    Add(Vec<String>),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    List,
    Folder,
}

pub struct Tab {
    pub name: String,
    pub kind: Kind,
    /// a kept list's files (the playing tab's are in mpv)
    pub items: Vec<String>,
    /// an Explorer tab's folder
    pub dir: String,
}

/// The playlists in tabs. The first, Main, is always there and is the one playing at start.
pub struct Tabs {
    pub list: Vec<Tab>,
    pub view: usize,
    pub playing: usize,
}

impl Default for Tabs {
    fn default() -> Tabs {
        Tabs { list: vec![Tab { name: "Main".into(), kind: Kind::List, items: Vec::new(), dir: String::new() }], view: 0, playing: 0 }
    }
}

fn tabs_file() -> Option<PathBuf> {
    paths::config_dir().map(|d| d.join("playlists.json"))
}

impl Tabs {
    pub fn load() -> Tabs {
        let mut t = Tabs::default();
        let Some(v) = tabs_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok()) else { return t };
        for (i, e) in v["tabs"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            let kind = if e["kind"].as_str() == Some("folder") && i > 0 { Kind::Folder } else { Kind::List };
            let tab = Tab {
                name: e["name"].as_str().unwrap_or("Playlist").to_string(),
                kind,
                // Main's list is whatever mpv plays now, not what was kept
                items: if i == 0 { Vec::new() } else { e["items"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() },
                dir: e["dir"].as_str().unwrap_or("").to_string(),
            };
            if i == 0 {
                t.list[0].name = tab.name;
            } else {
                t.list.push(tab);
            }
        }
        t.view = (v["view"].as_u64().unwrap_or(0) as usize).min(t.list.len() - 1);
        t
    }

    pub fn save(&self) {
        let Some(f) = tabs_file() else { return };
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tabs: Vec<Value> = self
            .list
            .iter()
            .map(|t| json!({"name": t.name, "kind": if t.kind == Kind::Folder { "folder" } else { "list" }, "items": t.items, "dir": t.dir}))
            .collect();
        let tmp = f.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(&json!({"tabs": tabs, "view": self.view})).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(tmp, f);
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

    #[test]
    fn mpcpl_round_trip() {
        let items = vec!["/v/b.mkv".to_string(), "https://example.com/x.mp4".to_string()];
        let text = playlist_text(Path::new("/tmp/p.mpcpl"), &items);
        assert!(text.starts_with("MPCPLAYLIST\r\n1,type,0\r\n1,filename,/v/b.mkv"));
        assert_eq!(parse_mpcpl(&text, Path::new("/v")), items);
        let mpc = "MPCPLAYLIST\r\n2,type,0\r\n2,filename,second.mkv\r\n1,filename,first.mkv\r\n1,subtitle,first.srt\r\n";
        let base = Path::new("/v");
        let want: Vec<String> = ["first.mkv", "second.mkv"].iter().map(|f| base.join(f).to_string_lossy().into_owned()).collect();
        assert_eq!(parse_mpcpl(mpc, base), want);
        assert!(parse_mpcpl("#EXTM3U\n/x.mkv\n", Path::new("/")).is_empty());
        assert!(playlist_text(Path::new("p.m3u"), &items).starts_with("#EXTM3U\n/v/b.mkv\n"));
    }

    #[test]
    fn shuffle_keeps_everything() {
        let mut v: Vec<String> = (0..50).map(|i| i.to_string()).collect();
        shuffle(&mut v);
        let mut back = v.clone();
        back.sort_by_key(|x| x.parse::<u32>().unwrap());
        assert_eq!(back, (0..50).map(|i| i.to_string()).collect::<Vec<_>>());
    }
}
