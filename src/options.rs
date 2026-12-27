//! View → Options (MPC-HC `ID_VIEW_OPTIONS`): the settings window, with MPC-HC's pages for
//! what mormiPlayer has so far. Changes are made on a copy and take effect with OK or Apply.
//! A child module of ui.rs, so it can reach the player's state.

use std::path::PathBuf;

use eframe::egui;

use super::Player;
use crate::{paths, settings::{self, Settings}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Player,
    Formats,
    Playback,
    Subtitles,
    Tweaks,
    Mouse,
    Keys,
    Advanced,
}

const PAGES: &[(Page, &str)] = &[
    (Page::Player, "Player"),
    (Page::Formats, "Formats"),
    (Page::Playback, "Playback"),
    (Page::Subtitles, "Subtitles"),
    (Page::Tweaks, "Tweaks"),
    (Page::Mouse, "Mouse"),
    (Page::Keys, "Keys"),
    (Page::Advanced, "Advanced"),
];

/// A page by its name in the list ("Subtitles"), case ignored.
pub fn page_named(name: &str) -> Option<Page> {
    PAGES.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)).map(|(p, _)| *p)
}

pub struct OptionsDlg {
    page: Page,
    draft: Settings,
    portable: bool,
    /// a line under the page: what the last button did
    note: Option<String>,
    confirm_reset: bool,
    /// Keys page: the search text, and the command waiting for a key press
    key_filter: String,
    recording: Option<&'static str>,
}

/// Code pages for subtitles without a byte-order mark (MPC-HC's list, the common ones).
const CODEPAGES: &[(&str, &str)] = &[
    ("auto", "Detect automatically"),
    ("utf-8", "Unicode (UTF-8)"),
    ("cp1250", "Central European (Windows-1250)"),
    ("cp1251", "Cyrillic (Windows-1251)"),
    ("cp1252", "Western European (Windows-1252)"),
    ("cp1253", "Greek (Windows-1253)"),
    ("cp1254", "Turkish (Windows-1254)"),
    ("cp1255", "Hebrew (Windows-1255)"),
    ("cp1256", "Arabic (Windows-1256)"),
    ("iso-8859-2", "Central European (ISO-8859-2)"),
    ("koi8-r", "Cyrillic (KOI8-R)"),
    ("gb18030", "Chinese Simplified (GB18030)"),
    ("big5", "Chinese Traditional (Big5)"),
    ("shift_jis", "Japanese (Shift-JIS)"),
    ("euc-kr", "Korean (EUC-KR)"),
];

fn label_of(key: &str, value: &str) -> String {
    match (key, value) {
        (_, "none") | (_, "nothing") => "Nothing".into(),
        (_, "playpause") => "Play / Pause".into(),
        (_, "fullscreen") => "Full Screen".into(),
        (_, "mute") => "Mute".into(),
        (_, "volume") => "Volume".into(),
        ("mouse_wheel", "seek") => "Jump (medium)".into(),
        (_, "jump") => "Jump (large)".into(),
        ("mouse_xbuttons", "file") => "Previous / Next File".into(),
        (_, "exit") => "Exit".into(),
        (_, "next") => "Play the next file in the folder".into(),
        ("loop_mode", "off") => "Once".into(),
        ("loop_mode", "count") => "A number of times".into(),
        ("loop_mode", "forever") => "Forever".into(),
        ("auto_zoom", "50") => "50%".into(),
        ("auto_zoom", "100") => "100%".into(),
        ("auto_zoom", "200") => "200%".into(),
        ("auto_zoom", "fit") => "Auto Fit".into(),
        ("auto_zoom", "fit_larger") => "Auto Fit (larger only)".into(),
        _ => value.into(),
    }
}

/// A ComboBox over a setting's choices (settings::choices).
fn choice(ui: &mut egui::Ui, key: &'static str, value: &mut String) {
    let Some(list) = settings::choices(key) else { return };
    egui::ComboBox::from_id_salt(key).selected_text(label_of(key, value)).width(220.0).show_ui(ui, |ui| {
        for c in list {
            ui.selectable_value(value, c.to_string(), label_of(key, c));
        }
    });
}

fn ms_field(ui: &mut egui::Ui, v: &mut u32) {
    ui.add(egui::DragValue::new(v).range(10..=3_600_000).speed(50).suffix(" ms"));
}

impl Player {
    pub(super) fn open_options(&mut self, page: Option<Page>) {
        let page = page.or(self.options.as_ref().map(|o| o.page)).unwrap_or(Page::Player);
        self.options = Some(OptionsDlg { page, draft: self.set.clone(), portable: paths::portable_dir().is_some(), note: None, confirm_reset: false, key_filter: String::new(), recording: None });
    }

    /// Pushes the settings that live in mpv (languages, subtitle search, loop, resume).
    pub(super) fn apply_settings(&mut self) {
        let s = self.set.clone();
        let m = &self.mpv;
        m.set_str("alang", &s.audio_langs.replace(' ', ""));
        m.set_str("slang", &s.sub_langs.replace(' ', ""));
        m.set_str("sub-file-paths", &s.sub_paths);
        m.set_str("sub-codepage", &s.sub_codepage);
        m.set_str("subs-fallback-forced", if s.sub_prefer_forced { "yes" } else { "no" });
        let lp = match s.loop_mode.as_str() {
            "forever" => "inf".to_string(),
            "count" => (s.loop_count.max(1) - 1).to_string(),
            _ => "no".to_string(),
        };
        m.set_str("loop-file", if lp == "0" { "no" } else { &lp });
        m.set_str("loop-playlist", if s.repeat_playlist { "inf" } else { "no" });
        m.set_flag("mute", s.mute);
        m.set_flag("sub-forced-events-only", s.sub_forced_only);
        m.set_str("sub-ass-override", if s.sub_override_styles { "force" } else { "yes" });
        let resume = s.remember_position && self.smoke.is_none();
        m.set_str("resume-playback", if resume { "yes" } else { "no" });
        m.set_str("save-position-on-quit", if resume { "yes" } else { "no" });
        m.set_str("ytdl-format", &super::ytdl_format(s.web_height));
        self.keys = super::keys::bindings(&s.keys);
    }

    /// After a file opened: the Options that act per file.
    pub(super) fn on_file_loaded(&mut self, ctx: &egui::Context) {
        self.mpv.set_flag("sub-visibility", self.set.sub_show);
        let subs: Vec<_> = self.st.tracks.iter().filter(|t| t.kind == "sub").cloned().collect();
        let selected = subs.iter().find(|t| t.selected);
        let external = subs.iter().find(|t| t.external);
        if self.set.sub_prefer_external {
            if let (Some(sel), Some(ext)) = (selected, external) {
                if !sel.external {
                    self.select_track("sub", Some(ext.id));
                }
            }
        }
        if self.set.sub_ignore_embedded && selected.is_some_and(|t| !t.external) {
            // a track inside the video was picked: take a subtitle file instead, or none
            self.select_track("sub", external.map(|t| t.id));
        }
        if !self.fullscreen && self.st.width > 0 && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            match self.set.auto_zoom.as_str() {
                "50" => self.zoom(ctx, 0.5),
                "100" => self.zoom(ctx, 1.0),
                "200" => self.zoom(ctx, 2.0),
                "fit" => self.auto_fit(ctx, false),
                "fit_larger" => self.auto_fit(ctx, true),
                _ => {}
            }
        }
    }

    pub(super) fn draw_options(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.options.take() else { return };
        let mut result: Option<bool> = None; // Some(true) = OK, Some(false) = Cancel
        let mut apply = false;
        let win = super::dialogs::Win { key: "options", title: "Options", size: egui::Vec2::new(720.0, 500.0), resizable: true, on_top: self.top_now };
        let closed = super::dialogs::show(ctx, win, |ui| {
            let page_h = (ui.available_height() - 62.0).max(120.0);
            ui.horizontal_top(|ui| {
                // the page list, as MPC-HC's tree
                ui.vertical(|ui| {
                    ui.set_width(140.0);
                    for (p, name) in PAGES {
                        let b = egui::Button::selectable(dlg.page == *p, *name).min_size(egui::vec2(140.0, 30.0)).right_text("");
                        if ui.add(b).clicked() {
                            dlg.page = *p;
                            dlg.note = None;
                            dlg.confirm_reset = false;
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().max_height(page_h).min_scrolled_height(page_h).auto_shrink([false, false]).show(ui, |ui| {
                        self.options_page(ui, &mut dlg);
                    });
                    if let Some(n) = &dlg.note {
                        ui.label(egui::RichText::new(n).weak());
                    }
                });
            });
            ui.separator();
            super::dialogs::footer(ui, |ui| {
                if ui.add(super::dialogs::primary("OK")).clicked() {
                    result = Some(true);
                }
                if ui.add(super::dialogs::secondary("Cancel")).clicked() {
                    result = Some(false);
                }
                if ui.add(super::dialogs::secondary("Apply")).clicked() {
                    apply = true;
                }
            });
        });
        if closed {
            result = result.or(Some(false));
        }
        if apply || result == Some(true) {
            self.set = dlg.draft.clone();
            self.apply_settings();
        }
        if result.is_none() {
            self.options = Some(dlg);
        }
    }

    fn options_page(&mut self, ui: &mut egui::Ui, dlg: &mut OptionsDlg) {
        let d = &mut dlg.draft;
        let grid = |id: &str| egui::Grid::new(id).num_columns(2).spacing([16.0, 8.0]);
        match dlg.page {
            Page::Player => {
                ui.heading("Player");
                ui.checkbox(&mut d.single_instance, "Use the same player for each media file");
                ui.checkbox(&mut d.remember_position, "Remember the position in each file");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut d.keep_history, "Keep history (Recent Files, File → History), at most");
                    ui.add_enabled(d.keep_history, egui::DragValue::new(&mut d.history_max).range(1..=100_000).suffix(" files"));
                });
                ui.checkbox(&mut d.hide_pointer, "Hide the pointer while playing, in a window too");
                ui.checkbox(&mut d.title_full_path, "Show the full path in the title bar");
                if ui.button("Check for Updates Now…").clicked() {
                    self.check_updates();
                }
                ui.add_space(10.0);
                ui.strong("Location of settings");
                let mut p = dlg.portable;
                let shown = paths::player_dir().map(|d| d.join(paths::PORTABLE_DIR).display().to_string()).unwrap_or_default();
                if ui.checkbox(&mut p, "In the player's folder (portable)").on_hover_text(shown).changed() {
                    self.set.save();
                    match paths::set_portable(p) {
                        Ok(to) => {
                            dlg.portable = p;
                            dlg.note = Some(format!("Settings are now kept in {}. Restart mormiPlayer for every part to use it.", to.display()));
                        }
                        Err(e) => dlg.note = Some(format!("Could not move the settings: {e}")),
                    }
                }
                ui.label(egui::RichText::new(format!("Now: {}", paths::config_dir().map(|d| d.display().to_string()).unwrap_or_else(|| "-".into()))).weak());
            }
            Page::Formats => {
                ui.heading("Formats");
                ui.label("mormiPlayer opens these types. They are offered to the system, but mormiPlayer never makes itself the default player on its own.");
                ui.add_space(6.0);
                for (kind, name) in [("video", "Video"), ("audio", "Audio"), ("playlist", "Playlists")] {
                    let exts: Vec<&str> = formats().filter(|(_, k)| *k == kind).map(|(e, _)| e).collect();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("{name}:"));
                        ui.label(exts.join(", "));
                    });
                }
                ui.add_space(10.0);
                if cfg!(target_os = "macos") {
                    ui.label("Finder offers mormiPlayer in Open With for each of them. To make it the default for a type: select a file, File → Get Info, Open with: mormiPlayer, Change All…");
                } else if cfg!(windows) {
                    ui.label("The installer registers them. For the portable copy, register this copy for your user here; then choose mormiPlayer in Settings → Default apps.");
                    ui.horizontal(|ui| {
                        if ui.button("Register for Me").clicked() {
                            dlg.note = Some(match register_windows(true) { Ok(n) => format!("Registered {n} types."), Err(e) => e });
                        }
                        if ui.button("Unregister").clicked() {
                            dlg.note = Some(match register_windows(false) { Ok(_) => "Removed.".into(), Err(e) => e });
                        }
                        if ui.button("Default Apps…").clicked() {
                            let _ = std::process::Command::new("cmd").args(["/c", "start", "", "ms-settings:defaultapps"]).spawn();
                        }
                    });
                } else {
                    ui.label("install.sh adds mormiPlayer to the menu and Open With for these types.");
                    let script = paths::player_dir().map(|d| d.join("install.sh")).filter(|p| p.exists());
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(script.is_some(), |ui| {
                            if ui.button("Add to Open With").clicked() {
                                dlg.note = Some(run_script(script.as_ref().unwrap(), &[]));
                            }
                            if ui.button("Make mormiPlayer the Default").clicked() {
                                dlg.note = Some(run_script(script.as_ref().unwrap(), &["--default"]));
                            }
                        });
                    });
                    if script.is_none() {
                        ui.label(egui::RichText::new("(install.sh is not next to this copy)").weak());
                    }
                }
            }
            Page::Playback => {
                ui.heading("Playback");
                ui.checkbox(&mut d.auto_play, "Start playing when a file opens");
                ui.checkbox(&mut d.auto_load_folder, "Add the other files in the folder to the playlist");
                grid("playback").show(ui, |ui| {
                    ui.label("Play each file");
                    ui.horizontal(|ui| {
                        choice(ui, "loop_mode", &mut d.loop_mode);
                        if d.loop_mode == "count" {
                            ui.add(egui::DragValue::new(&mut d.loop_count).range(1..=999).suffix(" times"));
                        }
                    });
                    ui.end_row();
                    ui.label("When playback ends");
                    choice(ui, "after_playback", &mut d.after_playback);
                    ui.end_row();
                    ui.label("Auto-zoom on open");
                    choice(ui, "auto_zoom", &mut d.auto_zoom);
                    ui.end_row();
                    ui.label("Audio languages");
                    ui.add(egui::TextEdit::singleline(&mut d.audio_langs).hint_text("e.g. hun,eng").desired_width(220.0))
                        .on_hover_text("Language codes in order of preference: the first one the file has is picked");
                    ui.end_row();
                    ui.label("Web video height");
                    egui::ComboBox::from_id_salt("webh")
                        .selected_text(super::WEB_HEIGHTS.iter().find(|(h, _)| *h == d.web_height).map(|(_, n)| *n).unwrap_or("Custom"))
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for (h, n) in super::WEB_HEIGHTS {
                                ui.selectable_value(&mut d.web_height, *h, *n);
                            }
                        });
                    ui.end_row();
                });
                ui.checkbox(&mut d.normalize, "Normalize volume");
            }
            Page::Subtitles => {
                ui.heading("Subtitles");
                ui.checkbox(&mut d.sub_show, "Show subtitles when a file opens");
                grid("subs").show(ui, |ui| {
                    ui.label("Languages");
                    ui.add(egui::TextEdit::singleline(&mut d.sub_langs).hint_text("e.g. hun,eng").desired_width(240.0))
                        .on_hover_text("Language codes in order of preference");
                    ui.end_row();
                    ui.label("Code page");
                    egui::ComboBox::from_id_salt("cp")
                        .selected_text(CODEPAGES.iter().find(|(c, _)| *c == d.sub_codepage).map(|(_, n)| *n).unwrap_or(&d.sub_codepage))
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for (c, n) in CODEPAGES {
                                ui.selectable_value(&mut d.sub_codepage, c.to_string(), *n);
                            }
                        });
                    ui.end_row();
                    ui.label("Autoload paths");
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut d.sub_paths).desired_width(240.0))
                            .on_hover_text("Folders next to the video that are searched for subtitle files, separated by ':'");
                        if ui.button("Reset").clicked() {
                            d.sub_paths = settings::SUB_PATHS.into();
                        }
                    });
                    ui.end_row();
                });
                ui.checkbox(&mut d.sub_prefer_forced, "Use a forced track when no language matches");
                ui.checkbox(&mut d.sub_prefer_external, "Prefer subtitle files over tracks in the video");
                ui.checkbox(&mut d.sub_ignore_embedded, "Ignore subtitle tracks in the video");
                ui.checkbox(&mut d.sub_to_clipboard, "Copy each subtitle line to the clipboard");
            }
            Page::Tweaks => {
                ui.heading("Tweaks");
                ui.checkbox(&mut d.seek_preview, "Show a preview picture over the seek bar");
                ui.add_space(6.0);
                ui.strong("Jump distances");
                grid("jumps").show(ui, |ui| {
                    ui.label("Small");
                    ms_field(ui, &mut d.jump_small_ms);
                    ui.end_row();
                    ui.label("Medium (Left / Right)");
                    ms_field(ui, &mut d.jump_medium_ms);
                    ui.end_row();
                    ui.label("Large (Ctrl+wheel)");
                    ms_field(ui, &mut d.jump_large_ms);
                    ui.end_row();
                });
                ui.checkbox(&mut d.jump_keyframes, "Fast seek: jumps land on keyframes");
                ui.add_space(6.0);
                ui.strong("On-screen messages (OSD)");
                grid("osd").show(ui, |ui| {
                    ui.label("Text size");
                    ui.add(egui::DragValue::new(&mut d.osd_size).range(8..=72).suffix(" pt"));
                    ui.end_row();
                    ui.label("Font");
                    egui::ComboBox::from_id_salt("osd-font").selected_text(if d.osd_mono { "Fixed width" } else { "Normal" }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.osd_mono, false, "Normal");
                        ui.selectable_value(&mut d.osd_mono, true, "Fixed width");
                    });
                    ui.end_row();
                });
                ui.checkbox(&mut d.zero_hours, "Show zero hours (00:) for files under an hour");
                if ui.button("Reset Jumps").clicked() {
                    let def = Settings::default();
                    d.jump_small_ms = def.jump_small_ms;
                    d.jump_medium_ms = def.jump_medium_ms;
                    d.jump_large_ms = def.jump_large_ms;
                    d.jump_keyframes = def.jump_keyframes;
                }
            }
            Page::Mouse => {
                ui.heading("Mouse");
                grid("mouse").show(ui, |ui| {
                    ui.label("Double click");
                    choice(ui, "mouse_double", &mut d.mouse_double);
                    ui.end_row();
                    ui.label("Middle click");
                    choice(ui, "mouse_middle_button", &mut d.mouse_middle_button);
                    ui.end_row();
                    ui.label("Wheel");
                    choice(ui, "mouse_wheel", &mut d.mouse_wheel);
                    ui.end_row();
                    ui.label("Ctrl+wheel");
                    choice(ui, "mouse_ctrl_wheel", &mut d.mouse_ctrl_wheel);
                    ui.end_row();
                    ui.label("Back / Forward buttons");
                    choice(ui, "mouse_xbuttons", &mut d.mouse_xbuttons);
                    ui.end_row();
                    ui.label("Right click");
                    ui.label("The menu");
                    ui.end_row();
                });
            }
            Page::Keys => keys_page(ui, dlg),
            Page::Advanced => {
                ui.heading("Advanced");
                ui.label("Every setting, as kept in settings.json.");
                ui.add_space(4.0);
                let mut v = d.to_json();
                let mut changed = false;
                egui::Grid::new("adv").num_columns(2).striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
                    for key in Settings::KEYS {
                        ui.monospace(*key);
                        let val = &mut v[*key];
                        if let Some(list) = settings::choices(key) {
                            let mut s = val.as_str().unwrap_or("").to_string();
                            egui::ComboBox::from_id_salt(("adv", *key)).selected_text(&s).show_ui(ui, |ui| {
                                for c in list {
                                    ui.selectable_value(&mut s, c.to_string(), *c);
                                }
                            });
                            if val.as_str() != Some(s.as_str()) {
                                *val = s.into();
                                changed = true;
                            }
                        } else if let Some(mut b) = val.as_bool() {
                            if ui.checkbox(&mut b, "").changed() {
                                *val = b.into();
                                changed = true;
                            }
                        } else if let Some(n) = val.as_f64() {
                            let mut n2 = n;
                            if ui.add(egui::DragValue::new(&mut n2)).changed() {
                                *val = if val.is_u64() { serde_json::json!(n2.max(0.0).round() as u64) } else { serde_json::json!(n2) };
                                changed = true;
                            }
                        } else if let Some(s) = val.as_str() {
                            let mut s2 = s.to_string();
                            if ui.add(egui::TextEdit::singleline(&mut s2).desired_width(260.0)).changed() {
                                *val = s2.into();
                                changed = true;
                            }
                        } else {
                            ui.label("-");
                        }
                        ui.end_row();
                    }
                });
                if changed {
                    *d = Settings::from_json(&v);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Export Settings…").clicked() {
                        if let Some(f) = rfd::FileDialog::new().set_file_name("mormiPlayer-settings.json").add_filter("JSON", &["json"]).save_file() {
                            let text = serde_json::to_string_pretty(&d.to_json()).unwrap_or_default();
                            dlg.note = Some(match std::fs::write(&f, text) { Ok(()) => format!("Saved {}", f.display()), Err(e) => e.to_string() });
                        }
                    }
                    if ui.button("Import Settings…").clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                            dlg.note = Some(match std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) {
                                Some(v) => {
                                    *d = Settings::from_json(&v);
                                    "Imported. OK or Apply to use them.".into()
                                }
                                None => format!("{} is not a settings file", f.display()),
                            });
                        }
                    }
                    let label = if dlg.confirm_reset { "Click again to reset everything" } else { "Reset All Settings" };
                    if ui.button(label).clicked() {
                        if dlg.confirm_reset {
                            let recent = d.recent.clone();
                            *d = Settings { recent, ..Settings::default() };
                            dlg.confirm_reset = false;
                            dlg.note = Some("All settings are back to their defaults (Recent Files kept). OK or Apply to use them.".into());
                        } else {
                            dlg.confirm_reset = true;
                        }
                    }
                });
            }
        }
    }
}

/// packaging/formats.tsv: (extension, kind)
fn formats() -> impl Iterator<Item = (&'static str, &'static str)> {
    include_str!("../packaging/formats.tsv").lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(|l| {
        let mut f = l.split('\t');
        Some((f.next()?, f.next()?))
    })
}

fn run_script(script: &PathBuf, args: &[&str]) -> String {
    match std::process::Command::new("/bin/bash").arg(script).args(args).output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Ok(o) => format!("install.sh failed: {}", String::from_utf8_lossy(&o.stderr).trim()),
        Err(e) => format!("install.sh: {e}"),
    }
}

/// The portable copy's "Open with" entries for this user (what the installer writes, see
/// packaging/windows/make-installer.ps1), through reg.exe.
fn register_windows(on: bool) -> Result<usize, String> {
    if !cfg!(windows) {
        return Err("Windows only".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.display().to_string();
    let reg = |args: &[&str]| -> bool {
        let mut c = std::process::Command::new("reg");
        c.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x08000000);
        }
        c.output().map(|o| o.status.success()).unwrap_or(false)
    };
    let classes = r"HKCU\Software\Classes";
    if !on {
        for kind in ["video", "audio", "playlist"] {
            reg(&["delete", &format!(r"{classes}\mormiPlayer.{kind}"), "/f"]);
        }
        reg(&["delete", &format!(r"{classes}\Applications\mormiplayer.exe"), "/f"]);
        reg(&["delete", r"HKCU\Software\mormiPlayer", "/f"]);
        reg(&["delete", r"HKCU\Software\RegisteredApplications", "/v", "mormiPlayer", "/f"]);
        for (ext, kind) in formats() {
            reg(&["delete", &format!(r"{classes}\.{ext}\OpenWithProgids"), "/v", &format!("mormiPlayer.{kind}"), "/f"]);
        }
        return Ok(0);
    }
    let open = format!("\"{exe}\" \"%1\"");
    let add = format!("\"{exe}\" --add \"%1\"");
    let icon = format!("\"{exe}\",0");
    for (kind, name) in [("video", "Video file"), ("audio", "Audio file"), ("playlist", "Playlist")] {
        let id = format!(r"{classes}\mormiPlayer.{kind}");
        reg(&["add", &id, "/ve", "/d", name, "/f"]);
        reg(&["add", &format!(r"{id}\DefaultIcon"), "/ve", "/d", &icon, "/f"]);
        reg(&["add", &format!(r"{id}\shell\open"), "/v", "FriendlyAppName", "/d", "mormiPlayer", "/f"]);
        reg(&["add", &format!(r"{id}\shell\open\command"), "/ve", "/d", &open, "/f"]);
        reg(&["add", &format!(r"{id}\shell\enqueue"), "/ve", "/d", "Add to mormiPlayer playlist", "/f"]);
        reg(&["add", &format!(r"{id}\shell\enqueue\command"), "/ve", "/d", &add, "/f"]);
    }
    let app = format!(r"{classes}\Applications\mormiplayer.exe");
    reg(&["add", &app, "/v", "FriendlyAppName", "/d", "mormiPlayer", "/f"]);
    reg(&["add", &format!(r"{app}\shell\open\command"), "/ve", "/d", &open, "/f"]);
    let caps = r"HKCU\Software\mormiPlayer\Capabilities";
    reg(&["add", caps, "/v", "ApplicationName", "/d", "mormiPlayer", "/f"]);
    reg(&["add", caps, "/v", "ApplicationDescription", "/d", "An MPC-HC style video player", "/f"]);
    reg(&["add", r"HKCU\Software\RegisteredApplications", "/v", "mormiPlayer", "/d", r"Software\mormiPlayer\Capabilities", "/f"]);
    let mut n = 0;
    for (ext, kind) in formats() {
        let ok = reg(&["add", &format!(r"{classes}\.{ext}\OpenWithProgids"), "/v", &format!("mormiPlayer.{kind}"), "/d", "", "/f"]);
        reg(&["add", &format!(r"{app}\SupportedTypes"), "/v", &format!(".{ext}"), "/d", "", "/f"]);
        reg(&["add", &format!(r"{caps}\FileAssociations"), "/v", &format!(".{ext}"), "/d", &format!("mormiPlayer.{kind}"), "/f"]);
        n += ok as usize;
    }
    Ok(n)
}

/// Options → Keys: every command with its keys, as text ("Ctrl+O, F11") or recorded.
fn keys_page(ui: &mut egui::Ui, dlg: &mut OptionsDlg) {
    use super::keys::{self, COMMANDS};
    ui.heading("Keys");
    ui.label("Keys are separated by commas. Ctrl is ⌘ on macOS. Record takes the next key you press.");
    ui.horizontal(|ui| {
        ui.add_sized([240.0, 30.0], super::dialogs::field(&mut dlg.key_filter).hint_text("Search commands and keys"));
        if ui.add(super::dialogs::secondary("Reset All Keys")).clicked() {
            dlg.draft.keys.clear();
            dlg.recording = None;
        }
    });
    let mut own: std::collections::BTreeMap<String, Vec<String>> = serde_json::from_str(&dlg.draft.keys).unwrap_or_default();
    let mut changed = false;
    // a key pressed while recording goes to that command
    if let Some(id) = dlg.recording {
        let pressed = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } if *key != egui::Key::Escape => Some(keys::combo_of(*key, *modifiers)),
                _ => None,
            })
        });
        if let Some(c) = pressed {
            let cmd = COMMANDS.iter().find(|c| c.id == id).unwrap();
            let list = own.entry(id.to_string()).or_insert_with(|| keys::defaults(cmd));
            let n = keys::name(c);
            if !list.contains(&n) {
                list.push(n);
            }
            dlg.recording = None;
            changed = true;
        }
    }
    let f = dlg.key_filter.to_lowercase();
    egui::Grid::new("keys").num_columns(3).striped(true).spacing([12.0, 2.0]).show(ui, |ui| {
        for cmd in COMMANDS {
            if !f.is_empty() && !cmd.label.to_lowercase().contains(&f) && !own.get(cmd.id).map_or(keys::defaults(cmd), |v| v.clone()).join(", ").to_lowercase().contains(&f) {
                continue;
            }
            ui.allocate_ui_with_layout(egui::vec2(190.0, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(190.0);
                ui.label(cmd.label);
            });
            let mut text = own.get(cmd.id).map_or_else(|| keys::defaults(cmd), |v| v.clone()).join(", ");
            let custom = own.contains_key(cmd.id);
            let r = ui.add_sized([220.0, 28.0], egui::TextEdit::singleline(&mut text).margin(egui::vec2(8.0, 4.0)).align(egui::Align2::LEFT_CENTER).text_color_opt(custom.then_some(egui::Color32::from_rgb(0x9f, 0xc4, 0xf0))));
            if r.changed() {
                own.insert(cmd.id.to_string(), text.split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect());
                changed = true;
            }
            if r.lost_focus() {
                // written the way the player writes keys, and unknown keys dropped
                if let Some(list) = own.get_mut(cmd.id) {
                    *list = list.iter().filter_map(|k| keys::parse(k).map(keys::name)).collect();
                    changed = true;
                }
            }
            ui.horizontal(|ui| {
                let rec = dlg.recording == Some(cmd.id);
                let b = egui::Button::new(if rec { "Press a key…" } else { "Record" }).selected(rec).min_size(egui::vec2(96.0, 24.0));
                if ui.add(b).clicked() {
                    dlg.recording = if rec { None } else { Some(cmd.id) };
                }
                if ui.add_enabled(custom, egui::Button::new("Default").min_size(egui::vec2(72.0, 24.0))).clicked() {
                    own.remove(cmd.id);
                    changed = true;
                }
            });
            ui.end_row();
        }
    });
    // only what differs from the defaults is kept
    own.retain(|id, v| COMMANDS.iter().find(|c| c.id == id).is_some_and(|c| keys::defaults(c) != *v));
    if changed || dlg.draft.keys.is_empty() != own.is_empty() {
        dlg.draft.keys = if own.is_empty() { String::new() } else { serde_json::to_string(&own).unwrap_or_default() };
    }
    let clashes = keys::clashes(&keys::bindings(&dlg.draft.keys));
    if !clashes.is_empty() {
        ui.add_space(6.0);
        ui.colored_label(egui::Color32::from_rgb(0xe8, 0xb0, 0x60), "Keys used twice (the first command in the list gets the key):");
        for (k, ids) in clashes {
            ui.label(format!("{}: {}", super::sc(&keys::name(k)), ids.iter().map(|i| keys::label(i)).collect::<Vec<_>>().join(", ")));
        }
    }
}
