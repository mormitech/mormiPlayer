//! MPC-BE's look: a dark window, a black video area with the logo when nothing plays, and a
//! dark control bar with light icons. Colours and the bits of painting shared by ui.rs.

use eframe::egui::{self, Color32, Rect};

pub const BAR_TOP: Color32 = Color32::from_rgb(0x2c, 0x2e, 0x33);
pub const BAR_BOTTOM: Color32 = Color32::from_rgb(0x16, 0x17, 0x1a);
pub const PANEL: Color32 = Color32::from_rgb(0x1c, 0x1d, 0x20);
pub const ICON: Color32 = Color32::from_rgb(0xc4, 0xc7, 0xcc);
pub const ICON_HOVER: Color32 = Color32::WHITE;
pub const ICON_OFF: Color32 = Color32::from_rgb(0x5a, 0x5d, 0x63);
pub const TEXT: Color32 = Color32::from_rgb(0xd8, 0xda, 0xde);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(0x8e, 0x92, 0x99);
pub const SEEK_TRACK: Color32 = Color32::from_rgb(0x3a, 0x3c, 0x42);
pub const SEEK_CACHE: Color32 = Color32::from_rgb(0x55, 0x59, 0x62);
pub const SEEK_FILL: Color32 = Color32::from_rgb(0x6f, 0x93, 0xc2);
pub const ACCENT: Color32 = Color32::from_rgb(0x4f, 0x7f, 0xc0);

/// Dark visuals for the whole window: menus, dialogs, panels.
pub fn apply(ctx: &egui::Context) {
    symbol_font(ctx);
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        let v = &mut s.visuals;
        v.panel_fill = PANEL;
        v.window_fill = Color32::from_rgb(0x26, 0x28, 0x2c);
        v.extreme_bg_color = Color32::from_rgb(0x12, 0x13, 0x15);
        v.faint_bg_color = Color32::from_rgb(0x22, 0x24, 0x28);
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT;
        v.hyperlink_color = SEEK_FILL;
        v.widgets.noninteractive.bg_fill = PANEL;
        v.widgets.noninteractive.weak_bg_fill = PANEL;
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x2e, 0x30, 0x35);
        v.widgets.inactive.bg_fill = Color32::from_rgb(0x2e, 0x30, 0x35);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x3a, 0x3d, 0x44);
        v.widgets.hovered.bg_fill = Color32::from_rgb(0x3a, 0x3d, 0x44);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(0x44, 0x48, 0x50);
        v.widgets.open.weak_bg_fill = Color32::from_rgb(0x3a, 0x3d, 0x44);
        s.spacing.menu_margin = egui::Margin::symmetric(6, 4);
    });
}

/// The control bar's background: a vertical gradient, as MPC-BE's dark toolbar.
pub fn gradient(p: &egui::Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(r.left_top(), top);
    m.colored_vertex(r.right_top(), top);
    m.colored_vertex(r.right_bottom(), bottom);
    m.colored_vertex(r.left_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(m));
}

/// The logo shown on the black video area when nothing plays (packaging/icon).
pub fn logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("mormiplayer-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let (w, h, rgba) = crate::ui::decode_png_bytes(include_bytes!("../packaging/icon/mormiplayer-logo.png")).ok()?;
    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    let t = ctx.load_texture("logo", img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// The app icon, for the alerts (packaging/icon).
pub fn app_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("mormiplayer-app-icon");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let (w, h, rgba) = crate::ui::decode_png_bytes(include_bytes!("../packaging/icon/mormiplayer-256.png")).ok()?;
    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    let t = ctx.load_texture("app-icon", img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// macOS: the system's symbol font as the last fallback, for the ⌘ ⌥ ⇧ ⌫ of shortcuts, which
/// egui's own fonts do not have.
fn symbol_font(ctx: &egui::Context) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let Ok(data) = std::fs::read("/System/Library/Fonts/Apple Symbols.ttf") else { return };
    use egui::epaint::text::{FontData, FontInsert, FontPriority, InsertFontFamily};
    ctx.add_font(FontInsert {
        name: "apple-symbols".into(),
        data: FontData::from_owned(data),
        families: [egui::FontFamily::Proportional, egui::FontFamily::Monospace].into_iter().map(|family| InsertFontFamily { family, priority: FontPriority::Lowest }).collect(),
    });
}
