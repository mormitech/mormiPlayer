//! Dialogs in windows of their own (egui viewports), as mormiAmp and mormiCommander open them,
//! instead of panels drawn over the video. A child module of ui.rs.

use eframe::egui::{self, Key, Pos2, Vec2};

/// How a dialog window looks.
pub struct Win<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub size: Vec2,
    pub resizable: bool,
    /// keeps the dialog above the player when the player is on top
    pub on_top: bool,
}

/// Shows `body` in its own window. The first time a dialog opens it sits in the middle of the
/// player window; after that it stays where it is put. Returns true when the user closes it
/// (the window's close button, or Escape).
pub fn show(ctx: &egui::Context, w: Win, mut body: impl FnMut(&mut egui::Ui)) -> bool {
    let id = egui::ViewportId::from_hash_of(("mormiplayer-dialog", w.key));
    let pos_key = egui::Id::unique(("mormiplayer-dialog-pos", w.key));
    let frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
    // the position is kept only while the dialog is open: shown again later, it centres again
    let kept = ctx.data(|d| d.get_temp::<(Pos2, u64)>(pos_key)).filter(|(_, f)| frame <= f + 1).map(|(p, _)| p);
    let main = ctx.input(|i| i.viewport().outer_rect);
    let pos = kept.or_else(|| main.map(|r| r.center() - w.size / 2.0 - Vec2::new(0.0, 20.0)));
    if let Some(p) = pos {
        ctx.data_mut(|d| d.insert_temp(pos_key, (p, frame)));
    }
    let mut builder = egui::ViewportBuilder::default()
        .with_title(w.title)
        .with_inner_size(w.size)
        .with_min_inner_size(w.size.min(Vec2::new(420.0, 200.0)))
        .with_resizable(w.resizable)
        .with_minimize_button(false)
        .with_maximize_button(false)
        .with_window_level(if w.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal });
    if let Some(p) = pos {
        builder = builder.with_position(p);
    }
    let (closed, focused) = ctx.show_viewport_immediate(id, builder, |ui, _class| {
        let focused = ui.input(|i| i.viewport().focused.unwrap_or(false));
        if focused {
            if let Some(e) = ui.ctx().data_mut(|d| d.remove_temp::<&'static str>(edit_id())) {
                let ev = match e {
                    "copy" => Some(egui::Event::Copy),
                    "cut" => Some(egui::Event::Cut),
                    "paste" => arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok().map(egui::Event::Paste),
                    "selectall" => Some(egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }),
                    _ => None,
                };
                if let Some(ev) = ev {
                    ui.ctx().input_mut(|i| i.events.push(ev));
                }
            }
        }
        egui::CentralPanel::default().show(ui, |ui| body(ui));
        (ui.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)), focused)
    });
    // which dialog has the keyboard, for the macOS menu bar's ⌘C / ⌘V / ⌘X / ⌘A
    let key = w.key.to_string();
    ctx.data_mut(|d| {
        let cur = d.get_temp::<(u64, String)>(focus_id());
        if focused && !closed {
            d.insert_temp(focus_id(), (frame, key));
        } else if cur.is_some_and(|(_, k)| k == key) {
            d.remove_temp::<(u64, String)>(focus_id());
        }
    });
    closed
}

fn focus_id() -> egui::Id {
    egui::Id::unique("mormiplayer-dialog-focused")
}

fn edit_id() -> egui::Id {
    egui::Id::unique("mormiplayer-dialog-edit")
}

/// A dialog window had the keyboard when the player last drew its windows.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn any_focused(ctx: &egui::Context) -> bool {
    let now = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
    ctx.data(|d| d.get_temp::<(u64, String)>(focus_id())).is_some_and(|(f, _)| f + 1 >= now)
}

/// Hands a text-editing key ("copy", "cut", "paste", "selectall") to the focused dialog.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn send_edit(ctx: &egui::Context, what: &'static str) {
    ctx.data_mut(|d| d.insert_temp(edit_id(), what));
}

/// A height for a message dialog that fits its text, within reason.
pub fn message_size(text: &str) -> Vec2 {
    let lines = text.lines().map(|l| 1 + l.chars().count() / 70).sum::<usize>().max(1);
    let widest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0).min(90);
    Vec2::new((widest as f32 * 7.2 + 60.0).clamp(380.0, 680.0), (lines as f32 * 18.0 + 120.0).clamp(160.0, 560.0))
}
