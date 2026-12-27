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
pub fn show(ctx: &egui::Context, w: Win, body: impl FnMut(&mut egui::Ui)) -> bool {
    show_inner(ctx, w, false, body)
}

/// A small alert in the style of mormiView's: no title bar, the app icon, a bold heading, the
/// text and full-width buttons. The window follows the height of what it shows, and the
/// background drags it.
pub fn alert(ctx: &egui::Context, w: Win, body: impl FnMut(&mut egui::Ui)) -> bool {
    show_inner(ctx, w, true, body)
}

fn show_inner(ctx: &egui::Context, w: Win, alert: bool, mut body: impl FnMut(&mut egui::Ui)) -> bool {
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
    if alert {
        builder = builder
            .with_resizable(false)
            .with_min_inner_size(Vec2::new(w.size.x, 80.0))
            .with_title_shown(false)
            .with_titlebar_shown(false)
            .with_titlebar_buttons_shown(false)
            .with_fullsize_content_view(true);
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
        if alert {
            let frame = egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::symmetric(22, 22));
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                let bg = ui.interact(ui.max_rect(), egui::Id::unique("mormiplayer-alert-drag"), egui::Sense::drag());
                if bg.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                body(ui);
                // the window takes the height of what it shows
                let want = ui.min_rect().height() + 44.0;
                let have = ui.input(|i| i.viewport().inner_rect).map(|r| r.height()).unwrap_or(want);
                if (want - have).abs() > 1.0 {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w.size.x, want)));
                }
            });
        } else {
            let frame = egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::same(MARGIN as i8));
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                style(ui);
                body(ui);
                // a dialog that cannot be resized takes the height of what it shows
                if !w.resizable && !ui.ctx().embed_viewports() {
                    let want = (ui.min_rect().height() + 2.0 * MARGIN).ceil();
                    let have = ui.input(|i| i.viewport().inner_rect).map(|r| r.height()).unwrap_or(want);
                    if (want - have).abs() > 1.0 {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w.size.x, want)));
                    }
                }
            });
        }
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

/// The room around a dialog's content.
const MARGIN: f32 = 18.0;

/// The blue of the main button, as macOS and the other mormi apps show it.
pub const BLUE: egui::Color32 = egui::Color32::from_rgb(0x0a, 0x7a, 0xff);

/// One look for every dialog: roomier rows, larger controls, rounded corners.
fn style(ui: &mut egui::Ui) {
    let s = ui.style_mut();
    s.spacing.item_spacing = Vec2::new(8.0, 8.0);
    s.spacing.button_padding = Vec2::new(14.0, 5.0);
    s.spacing.interact_size.y = 24.0;
    s.spacing.combo_width = 160.0;
    for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active, &mut s.visuals.widgets.open, &mut s.visuals.widgets.noninteractive] {
        w.corner_radius = egui::CornerRadius::same(6);
    }
    for (t, size) in [(egui::TextStyle::Body, 14.0), (egui::TextStyle::Button, 14.0)] {
        if let Some(f) = s.text_styles.get_mut(&t) {
            f.size = size;
        }
    }
}

/// The main button of a dialog: blue, white text.
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).color(egui::Color32::WHITE)).fill(BLUE).min_size(Vec2::new(90.0, 28.0))
}

/// Any other button of a dialog's button row.
pub fn secondary(text: &str) -> egui::Button<'static> {
    egui::Button::new(text.to_string()).min_size(Vec2::new(90.0, 28.0))
}

/// A text field of a dialog form: full height, room inside.
pub fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(Vec2::new(8.0, 6.0)).align(egui::Align2::LEFT_CENTER)
}

/// The button row at the bottom right: `f` adds the buttons right to left, the main one first.
pub fn footer<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(6.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), f).inner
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

