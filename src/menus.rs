//! The menus (MPC-HC's File … Help), written once against [`Menu`] and drawn two ways: with
//! egui (the menu bar on Linux and Windows, and the right-click menu everywhere) and, on macOS,
//! as the system menu bar at the top of the screen (see macmenu.rs). A child module of ui.rs.

use std::path::{Path, PathBuf};

use eframe::egui;

use super::{cmdline, fmt_time, sc, updater, Act, Jump, OnTop, Player, Track, ASPECTS, RATES};

/// Where a menu is drawn. Each call returns true when that entry was chosen.
pub trait Menu {
    fn ctx(&self) -> egui::Context;
    fn item(&mut self, label: &str, key: &str, enabled: bool) -> bool;
    /// an entry with a check mark
    fn check(&mut self, label: &str, key: &str, checked: bool, enabled: bool) -> bool;
    /// one of a group, the chosen one marked
    fn radio(&mut self, label: &str, selected: bool, enabled: bool) -> bool;
    fn sub(&mut self, label: &str, enabled: bool, f: &mut dyn FnMut(&mut dyn Menu));
    fn sep(&mut self);
    /// a line of information, not an entry
    fn note(&mut self, text: &str);
    /// the macOS menu bar, whose application menu holds Settings, About, Check for Updates and Quit
    fn native(&self) -> bool {
        false
    }
}

/// [`Menu`] in egui: menu bar, context menu or a button's drop-down.
pub struct EguiMenu<'a>(pub &'a mut egui::Ui);

impl Menu for EguiMenu<'_> {
    fn ctx(&self) -> egui::Context {
        self.0.ctx().clone()
    }
    fn item(&mut self, label: &str, key: &str, enabled: bool) -> bool {
        self.0.add_enabled(enabled, egui::Button::new(label).shortcut_text(key)).clicked()
    }
    fn check(&mut self, label: &str, key: &str, checked: bool, enabled: bool) -> bool {
        // the same ✓ as the other checked entries, the shortcut on the right like an item's
        let mut c = checked;
        if key.is_empty() {
            return self.0.add_enabled(enabled, egui::Checkbox::new(&mut c, label)).clicked();
        }
        self.0
            .horizontal(|ui| {
                let clicked = ui.add_enabled(enabled, egui::Checkbox::new(&mut c, label)).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.weak(key));
                clicked
            })
            .inner
    }
    fn radio(&mut self, label: &str, selected: bool, enabled: bool) -> bool {
        self.0.add_enabled(enabled, egui::RadioButton::new(selected, label)).clicked()
    }
    fn sub(&mut self, label: &str, enabled: bool, f: &mut dyn FnMut(&mut dyn Menu)) {
        // a site screenshot shows one top-level menu open (super::smoke_menu)
        if super::smoke_menu().as_deref() == Some(label) && self.0.layout().main_dir() == egui::Direction::LeftToRight {
            let r = self.0.add(egui::Button::selectable(true, label));
            let ctx = self.0.ctx().clone();
            egui::Area::new(egui::Id::unique("mormiplayer-smoke-menu"))
                .order(egui::Order::Foreground)
                .fixed_pos(r.rect.left_bottom() + egui::vec2(0.0, 2.0))
                .show(&ctx, |ui| {
                    egui::Frame::menu(ui.style()).show(ui, |ui| {
                        ui.set_min_width(240.0);
                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| f(&mut EguiMenu(ui)));
                    });
                });
            return;
        }
        self.0.add_enabled_ui(enabled, |ui| {
            ui.menu_button(label, |ui| f(&mut EguiMenu(ui)));
        });
    }
    fn sep(&mut self) {
        self.0.separator();
    }
    fn note(&mut self, text: &str) {
        self.0.weak(text);
    }
}

impl Player {
    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| self.all_menus(&mut EguiMenu(ui)));
    }

    /// File … Help, shared by the menu bar and the right-click menu (MPC-HC's IDR_POPUP).
    pub(super) fn all_menus(&mut self, m: &mut dyn Menu) {
        m.sub("File", true, &mut |m| self.file_menu(m));
        m.sub("View", true, &mut |m| self.view_menu(m));
        m.sub("Play", true, &mut |m| self.play_menu(m));
        m.sub("Navigate", true, &mut |m| self.navigate_menu(m));
        m.sub("Favorites", true, &mut |m| {
            m.item("Add to Favorites…", "Shift+Q", false);
            m.item("Organize Favorites…", "", false);
        });
        m.sub("Help", true, &mut |m| self.help_menu(m));
    }

    fn file_menu(&mut self, m: &mut dyn Menu) {
        let ctx = m.ctx();
        let idle = self.st.idle;
        if m.item("Quick Open File…", &self.key("quick_open"), true) {
            self.open_dialog();
        }
        m.sep();
        if m.item("Open File/URL…", &self.key("open_file"), true) {
            self.open_url_dialog();
        }
        if m.item("Open Directory…", "", true) {
            self.open_directory();
        }
        m.item("Open DVD/BD…", &sc("Ctrl+D"), false);
        m.sub("Recent Files", true, &mut |m| {
            if self.set.recent.is_empty() {
                m.item("(empty)", "", false);
            }
            let mut chosen = None;
            for (i, f) in self.set.recent.iter().enumerate() {
                let name = Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| f.clone());
                if m.item(&format!("{} {name}", i + 1), "", true) {
                    chosen = Some(PathBuf::from(f));
                }
            }
            if let Some(f) = chosen {
                self.open(&f);
            }
            m.sep();
            if m.item("Clear Recent Files", "", !self.set.recent.is_empty()) {
                self.set.recent.clear();
            }
        });
        if m.item("History…", &self.key("history"), true) {
            self.open_history();
        }
        if m.item("Close", &self.key("close"), !idle) {
            self.close_file();
        }
        if m.item("Reopen", &self.key("reopen"), self.st.path.is_some()) {
            self.reopen();
        }
        m.sep();
        if m.item("Save Image…", &self.key("save_image"), !idle) {
            self.save_image_dialog();
        }
        if m.item("Save Image (Auto)", &self.key("save_image_auto"), !idle) {
            self.save_image_auto();
        }
        if m.item("Copy Image to Clipboard", "", !idle) {
            self.copy_image();
        }
        if m.item("Add to Playlist from Clipboard", &self.key("paste_playlist"), true) {
            self.paste_to_playlist();
        }
        m.sep();
        m.sub("Subtitles", true, &mut |m| {
            if m.item("Load Subtitles…", &self.key("load_subs"), !idle) {
                self.subtitle_dialog();
            }
            let ext = self.st.tracks.iter().any(|t| t.kind == "sub" && t.selected && t.external);
            if m.item("Reload Subtitles", "", ext) {
                self.reload_subtitles();
            }
        });
        if m.item("Load Audio…", "", !idle) {
            self.audio_dialog();
        }
        m.sep();
        if m.item("Properties", &self.key("properties"), !idle) {
            let t = self.properties();
            self.dialog("Properties", t, &[("OK", Act::Close)]);
        }
        if m.item("Move to Trash…", &self.key("trash"), self.st.path.as_ref().is_some_and(|p| p.is_file())) {
            self.ask_trash();
        }
        if m.item("Open File Location", &self.key("open_location"), self.st.path.is_some()) {
            self.open_location();
        }
        if !m.native() {
            // in the macOS menu bar Quit is in the application menu
            m.sep();
            if m.item("Exit", &self.key("exit"), true) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn view_menu(&mut self, m: &mut dyn Menu) {
        let ctx = m.ctx();
        if m.check("Caption & Menu", &self.key("caption"), self.caption, true) {
            self.toggle_caption(&ctx);
        }
        for (label, v) in [
            ("Seek Bar", &mut self.set.show_seek),
            ("Controls", &mut self.set.show_controls),
            ("Status", &mut self.set.show_status),
            ("Playlist", &mut self.set.show_playlist),
        ] {
            if m.check(label, "", *v, true) {
                *v = !*v;
            }
        }
        m.sep();
        for (label, v) in [
            ("Remaining Time", &mut self.set.remaining_time),
            ("Show Milliseconds", &mut self.set.show_ms),
            ("Show Zero Hours", &mut self.set.zero_hours),
            ("Hide Pointer While Playing", &mut self.set.hide_pointer),
        ] {
            if m.check(label, "", *v, true) {
                *v = !*v;
            }
        }
        m.sep();
        if !m.native() && m.item("Options…", &self.key("options"), true) {
            // in the macOS menu bar Options… is Settings… in the application menu (⌘,)
            self.open_options(None);
        }
        m.sep();
        if m.check("Full Screen", &self.key("fullscreen"), self.fullscreen, true) {
            self.toggle_fullscreen(&ctx);
        }
        m.sub("Zoom", true, &mut |m| {
            for (label, f, id) in [("25%", 0.25, "zoom_25"), ("50%", 0.5, "zoom_50"), ("100%", 1.0, "zoom_100"), ("200%", 2.0, "zoom_200")] {
                if m.item(label, &self.key(id), true) {
                    self.zoom(&ctx, f);
                }
            }
            m.sep();
            if m.item("Zoom Window +", &self.key("zoom_in"), true) {
                self.zoom_step(&ctx, true);
            }
            if m.item("Zoom Window -", &self.key("zoom_out"), true) {
                self.zoom_step(&ctx, false);
            }
            m.sep();
            if m.item("Auto Fit", &self.key("auto_fit"), true) {
                self.auto_fit(&ctx, false);
            }
            if m.item("Auto Fit (Larger Only)", &self.key("auto_fit_larger"), true) {
                self.auto_fit(&ctx, true);
            }
        });
        m.sub("Video Frame", true, &mut |m| {
            for (label, aspect, panscan) in [("Normal Size", true, 0.0), ("Stretch To Window", false, 0.0), ("Touch Window From Inside", true, 0.0), ("Touch Window From Outside", true, 1.0)] {
                if m.item(label, "", true) {
                    self.mpv.set_flag("keepaspect", aspect);
                    self.mpv.set_f64("panscan", panscan);
                    self.set_osd(label);
                }
            }
            m.sep();
            m.sub("Aspect Ratio", true, &mut |m| {
                for (label, v) in ASPECTS {
                    if m.item(label, "", true) {
                        self.mpv.set_str("video-aspect-override", v);
                        self.set_osd(format!("Aspect ratio: {label}"));
                    }
                }
                m.sep();
                if m.item("Next Preset", "", true) {
                    self.next_aspect();
                }
            });
            if m.item("Rotate Clockwise", "", true) {
                self.cmd(&["cycle-values", "video-rotate", "90", "180", "270", "0"]);
            }
            if m.item("Reset", "", true) {
                self.mpv.set_str("video-aspect-override", "no");
                self.mpv.set_str("video-rotate", "0");
                self.mpv.set_flag("keepaspect", true);
                self.mpv.set_f64("panscan", 0.0);
            }
        });
        m.sep();
        if m.check("Always on Top", &self.key("on_top"), self.on_top == OnTop::Always, true) {
            self.on_top = if self.on_top == OnTop::Always { OnTop::Default } else { OnTop::Always };
        }
        m.sub("On Top", true, &mut |m| {
            for (label, v) in [("Default", OnTop::Default), ("Always", OnTop::Always), ("While Playing", OnTop::WhilePlaying), ("While Playing Video", OnTop::WhilePlayingVideo)] {
                if m.radio(label, self.on_top == v, true) {
                    self.on_top = v;
                }
            }
        });
    }

    fn play_menu(&mut self, m: &mut dyn Menu) {
        let idle = self.st.idle;
        if m.item(if self.st.paused || idle { "Play" } else { "Pause" }, &self.key("play_pause"), true) {
            self.play_pause();
        }
        if m.item("Stop", &self.key("stop"), !idle) {
            self.stop();
        }
        if m.item("Frame Step", &self.key("frame_step"), !idle) {
            self.cmd(&["frame-step"]);
        }
        if m.item("Frame Step Back", &self.key("frame_back"), !idle) {
            self.cmd(&["frame-back-step"]);
        }
        m.sub("Repeat", true, &mut |m| {
            let file = self.mpv.get_str("loop-file").is_some_and(|s| s != "no");
            let list = self.mpv.get_str("loop-playlist").is_some_and(|s| s != "no");
            // kept in the settings (Options → Playback's loop and the playlist's), so a restart keeps it
            let mut pick = None;
            if m.check("Forever", "", file || list, true) {
                pick = Some(if file || list { ("off", false) } else { ("forever", false) });
            }
            m.sep();
            if m.radio("File", file, true) {
                pick = Some(("forever", false));
            }
            if m.radio("Playlist", list, true) {
                pick = Some(("off", true));
            }
            if let Some((mode, playlist)) = pick {
                self.set.loop_mode = mode.to_string();
                self.set.repeat_playlist = playlist;
                self.apply_settings();
            }
            m.sep();
            if m.item("A-B (Reset)", "", !idle) {
                self.ab_reset();
            }
            if m.item("A-B (Mark A)", &self.key("ab_a"), !idle) {
                self.ab_mark(true);
            }
            if m.item("A-B (Mark B)", &self.key("ab_b"), !idle) {
                self.ab_mark(false);
            }
        });
        m.sep();
        m.sub("Playback Rate", true, &mut |m| {
            for &r in RATES {
                if m.radio(&format!("{r:.2} x"), (self.st.speed - r).abs() < 1e-6, true) {
                    self.set_speed(r);
                }
            }
            m.sep();
            let src = self.mpv.get_f64("container-fps").unwrap_or(0.0);
            for fps in [23.976, 24.0, 25.0, 29.97, 30.0, 50.0, 59.94, 60.0] {
                if m.item(&format!("Play at {fps} fps"), "", src > 0.0) {
                    self.rate_for_fps(fps);
                }
            }
            if src > 0.0 {
                m.note(&format!("Source: {src:.3} fps"));
            }
        });
        if m.item("Decrease Rate", &self.key("rate_down"), true) {
            self.step_rate(false);
        }
        if m.item("Increase Rate", &self.key("rate_up"), true) {
            self.step_rate(true);
        }
        if m.item("Reset Rate", &self.key("rate_reset"), true) {
            self.set_speed(1.0);
        }
        m.sep();
        m.sub("Audio Track", true, &mut |m| self.track_menu(m, "audio"));
        m.sub("Subtitle Track", true, &mut |m| self.track_menu(m, "sub"));
        m.sub("Secondary Subtitle Track", true, &mut |m| self.secondary_sub_menu(m));
        m.sub("Video Track", true, &mut |m| self.track_menu(m, "video"));
        m.sep();
        m.sub("Volume", true, &mut |m| {
            if m.item("Up", &self.key("volume_up"), true) {
                self.set_volume(self.st.volume + 5.0);
            }
            if m.item("Down", &self.key("volume_down"), true) {
                self.set_volume(self.st.volume - 5.0);
            }
            if m.check("Mute", &self.key("mute"), self.st.mute, true) {
                self.toggle_mute();
            }
            m.sep();
            if m.check("Normalize", "", self.set.normalize, true) {
                self.toggle_normalize();
            }
            if m.item("Boost to 150%", "", true) {
                self.mpv.set_f64("volume", 150.0);
                self.set_osd("Volume: 150%");
            }
        });
        m.sub("After Playback", true, &mut |m| {
            for (label, v) in [("Do Nothing", "nothing"), ("Play Next File in the Folder", "next"), ("Exit", "exit")] {
                if m.radio(label, self.set.after_playback == v, true) {
                    self.set.after_playback = v.into();
                }
            }
        });
    }

    fn navigate_menu(&mut self, m: &mut dyn Menu) {
        let idle = self.st.idle;
        if m.item("Previous", &self.key("prev"), !idle) {
            self.skip(false);
        }
        if m.item("Next", &self.key("next"), !idle) {
            self.skip(true);
        }
        if m.item("Previous File", &self.key("prev_file"), self.st.path.is_some()) {
            self.next_file(false);
        }
        if m.item("Next File", &self.key("next_file"), self.st.path.is_some()) {
            self.next_file(true);
        }
        if m.item("Go To…", &self.key("goto"), !idle) {
            self.open_goto();
        }
        m.sub("Jump", !idle, &mut |m| {
            for (label, d, key) in [
                ("Forward (small)", self.jump(Jump::Small), "jump_fwd_small"),
                ("Backward (small)", -self.jump(Jump::Small), "jump_back_small"),
                ("Forward (medium)", self.jump(Jump::Medium), "jump_fwd"),
                ("Backward (medium)", -self.jump(Jump::Medium), "jump_back"),
                ("Forward (large)", self.jump(Jump::Large), "jump_fwd_large"),
                ("Backward (large)", -self.jump(Jump::Large), "jump_back_large"),
            ] {
                if m.item(label, &self.key(key), true) {
                    self.seek_rel(d, false);
                }
            }
            m.sep();
            if m.item("Next Keyframe", &self.key("keyframe_next"), true) {
                self.keyframe_step(true);
            }
            if m.item("Previous Keyframe", &self.key("keyframe_prev"), true) {
                self.keyframe_step(false);
            }
            m.sep();
            if m.item("Jump to Beginning", &self.key("home"), true) {
                self.cmd(&["seek", "0", "absolute"]);
            }
        });
        m.sep();
        m.sub("Chapters", true, &mut |m| {
            let n = self.mpv.get_i64("chapter-list/count").unwrap_or(0);
            if n == 0 {
                m.item("No chapters", "", false);
            }
            let cur = self.mpv.get_i64("chapter").unwrap_or(-1);
            for i in 0..n {
                let t = self.mpv.get_f64(&format!("chapter-list/{i}/time")).unwrap_or(0.0);
                let title = self.mpv.get_str(&format!("chapter-list/{i}/title")).unwrap_or_else(|| format!("Chapter {}", i + 1));
                if m.radio(&format!("{}  {title}", fmt_time(t)), cur == i, true) {
                    self.mpv.set_str("chapter", &i.to_string());
                }
            }
        });
    }

    fn help_menu(&mut self, m: &mut dyn Menu) {
        if m.item("Home Page", "", true) {
            updater::open_page("https://github.com/mormitech/mormiPlayer");
        }
        if !m.native() && m.item("Check for Updates…", "", true) {
            self.check_updates();
        }
        m.sep();
        if m.item("Command Line Switches…", "", true) {
            self.dialog("Command Line Switches", cmdline::HELP, &[("OK", Act::Close)]);
        }
        if !m.native() && m.item("About mormiPlayer", "", true) {
            self.show_about();
        }
    }

    pub(super) fn show_about(&mut self) {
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

    fn secondary_sub_menu(&mut self, m: &mut dyn Menu) {
        let subs: Vec<Track> = self.st.tracks.iter().filter(|t| t.kind == "sub").cloned().collect();
        let cur = self.mpv.get_i64("secondary-sid");
        if m.radio("Off", cur.is_none(), true) {
            self.mpv.set_str("secondary-sid", "no");
        }
        for t in subs {
            if m.radio(&t.label(), cur == Some(t.id), true) {
                self.mpv.set_str("secondary-sid", &t.id.to_string());
            }
        }
    }

    pub(super) fn track_menu(&mut self, m: &mut dyn Menu, kind: &str) {
        let list: Vec<Track> = self.st.tracks.iter().filter(|t| t.kind == kind).cloned().collect();
        if kind == "sub" {
            let none_sel = !list.iter().any(|t| t.selected);
            if m.radio("Off", none_sel, true) {
                self.select_track("sub", None);
            }
        }
        if list.is_empty() && kind != "sub" {
            m.item("No tracks", "", false);
        }
        if kind == "video" && list.len() > 1 {
            m.sep();
            if m.item("Next Video Stream", "", true) {
                self.cycle_track("video", true);
            }
            if m.item("Previous Video Stream", "", true) {
                self.cycle_track("video", false);
            }
        }
        for t in list {
            if m.radio(&t.label(), t.selected, true) {
                self.select_track(kind, Some(t.id));
            }
        }
        if kind == "sub" {
            m.sep();
            if m.check("Show Subtitles", "", self.st.sub_visible, true) {
                self.mpv.set_flag("sub-visibility", !self.st.sub_visible);
                self.set.sub_show = !self.st.sub_visible;
            }
            if m.item("Load Subtitles…", "", !self.st.idle) {
                self.subtitle_dialog();
            }
            if m.check("Copy Lines to Clipboard", "", self.set.sub_to_clipboard, true) {
                self.set.sub_to_clipboard = !self.set.sub_to_clipboard;
            }
            let forced = self.mpv.get_flag("sub-forced-events-only").unwrap_or(false);
            if m.check("Forced Only", "", forced, true) {
                self.toggle_forced_only();
            }
            let ext = self.st.tracks.iter().any(|t| t.kind == "sub" && t.selected && t.external);
            if m.item("Reload", "", ext) {
                self.reload_subtitles();
            }
            let ov = self.mpv.get_str("sub-ass-override").is_some_and(|s| s == "force");
            if m.check("Override All Styles", "", ov, true) {
                self.mpv.set_str("sub-ass-override", if ov { "yes" } else { "force" });
                self.set.sub_override_styles = !ov;
            }
            m.sub("Position", true, &mut |m| {
                for (label, id) in [("Up", "sub_up"), ("Down", "sub_down"), ("Left", "sub_left"), ("Right", "sub_right"), ("Restore", "sub_pos_reset")] {
                    if m.item(label, &self.key(id), true) {
                        let ctx = m.ctx();
                        self.run_command(&ctx, id);
                    }
                }
            });
            m.note(&format!("Delay: {:.0} ms  (F1 / F2)", self.st.sub_delay * 1000.0));
        }
        if kind == "audio" {
            m.sep();
            if m.item("Load Audio…", "", !self.st.idle) {
                self.audio_dialog();
            }
        }
    }
}
