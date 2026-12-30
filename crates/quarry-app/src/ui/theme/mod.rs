//! Modern look & feel: palette, fonts (system font + Phosphor icons) and widget styling.
//! Reusable styled widgets live in [`widgets`].

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle,
    Theme, Visuals,
};
pub use egui_phosphor::regular as ic;
use quarry_core::DbKind;
use std::sync::Arc;

mod cursor;
mod widgets;
pub use cursor::{apply_pointing_hand, keep_arrow};
pub use widgets::*;

/// Semantic colors that are not part of egui's `Visuals`.
#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub sidebar: Color32,
    pub toolbar: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub table_icon: Color32,
    pub view_icon: Color32,
    pub folder_icon: Color32,
}

pub const DARK: Palette = Palette {
    accent: Color32::from_rgb(0x4a, 0xde, 0x80),
    success: Color32::from_rgb(0x34, 0xd3, 0x99),
    warning: Color32::from_rgb(0xfb, 0xbf, 0x24),
    danger: Color32::from_rgb(0xf8, 0x71, 0x71),
    // Neutral grays after VS Code's "Dark Modern" theme.
    sidebar: Color32::from_rgb(0x18, 0x18, 0x18),
    toolbar: Color32::from_rgb(0x18, 0x18, 0x18),
    surface: Color32::from_rgb(0x18, 0x18, 0x18),
    border: Color32::from_rgb(0x2b, 0x2b, 0x2b),
    text: Color32::from_rgb(0xcc, 0xcc, 0xcc),
    muted: Color32::from_rgb(0x9d, 0x9d, 0x9d),
    table_icon: Color32::from_rgb(0x60, 0xa5, 0xfa),
    view_icon: Color32::from_rgb(0xc0, 0x84, 0xfc),
    folder_icon: Color32::from_rgb(0xfb, 0xbf, 0x24),
};

pub const LIGHT: Palette = Palette {
    accent: Color32::from_rgb(0x16, 0xa3, 0x4a),
    success: Color32::from_rgb(0x05, 0x96, 0x69),
    warning: Color32::from_rgb(0xd9, 0x77, 0x06),
    danger: Color32::from_rgb(0xdc, 0x26, 0x26),
    // After VS Code's "Light Modern" theme.
    sidebar: Color32::from_rgb(0xf8, 0xf8, 0xf8),
    toolbar: Color32::from_rgb(0xee, 0xee, 0xee),
    surface: Color32::from_rgb(0xf8, 0xf8, 0xf8),
    border: Color32::from_rgb(0xe5, 0xe5, 0xe5),
    text: Color32::from_rgb(0x3b, 0x3b, 0x3b),
    muted: Color32::from_rgb(0x6e, 0x6e, 0x6e),
    table_icon: Color32::from_rgb(0x25, 0x63, 0xeb),
    view_icon: Color32::from_rgb(0x93, 0x33, 0xea),
    folder_icon: Color32::from_rgb(0xd9, 0x77, 0x06),
};

/// Space left and right of a button's label (icon-only buttons are square instead).
pub const BUTTON_PADDING_X: f32 = 14.0;

/// A keyboard shortcut label for this platform: `⌘N` on macOS, `Ctrl+N` elsewhere.
pub fn key(k: &str) -> String {
    if cfg!(target_os = "macos") { format!("⌘{k}") } else { format!("Ctrl+{k}") }
}

/// The "quit app" shortcut label for this platform.
pub fn quit_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘Q" } else { "Alt+F4" }
}

pub fn palette(ui: &egui::Ui) -> Palette {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

pub fn kind_icon(kind: DbKind) -> &'static str {
    match kind {
        DbKind::Sqlite => ic::FEATHER,
        DbKind::Postgres => ic::DATABASE,
        DbKind::MySql => ic::DATABASE,
    }
}

pub fn kind_color(kind: DbKind) -> Color32 {
    match kind {
        DbKind::Sqlite => Color32::from_rgb(0x38, 0xbd, 0xf8),
        DbKind::Postgres => Color32::from_rgb(0x60, 0x8f, 0xd8),
        DbKind::MySql => Color32::from_rgb(0xf5, 0x9e, 0x0b),
    }
}

/// "icon  label" helper for buttons and menu items.
pub fn il(icon: &str, label: &str) -> String {
    format!("{icon}  {label}")
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_visuals_of(Theme::Dark, visuals(true));
    ctx.set_visuals_of(Theme::Light, visuals(false));
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(BUTTON_PADDING_X, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.window_margin = Margin::same(18);
        s.spacing.indent = 16.0;
        s.spacing.combo_width = 160.0;
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating = true;
        // Desktop-app feel: UI text shows the arrow, not an I-beam.
        // Error and result messages opt back in so they can be copied.
        s.interaction.selectable_labels = false;
    });
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Prefer the platform's UI fonts (macOS: SF Pro / SF Mono, Windows: Segoe UI /
    // Consolas) for a crisp, native look; egui's bundled fonts remain as fallback.
    let win_fonts =
        std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let candidates = [
        (
            "system-ui",
            FontFamily::Proportional,
            vec!["/System/Library/Fonts/SFNS.ttf".to_string(), format!("{win_fonts}\\segoeui.ttf")],
        ),
        (
            "system-mono",
            FontFamily::Monospace,
            vec!["/System/Library/Fonts/SFNSMono.ttf".to_string(), format!("{win_fonts}\\consola.ttf")],
        ),
    ];
    for (name, family, paths) in candidates {
        if let Some(bytes) = paths.iter().find_map(|p| std::fs::read(p).ok()) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            fonts.families.entry(family).or_default().insert(0, name.into());
        }
    }

    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    // Icons inside code/monospace text too.
    fonts.families.entry(FontFamily::Monospace).or_default().push("phosphor".into());
    ctx.set_fonts(fonts);
}

fn widget(bg: Color32, stroke: Color32, fg: Color32, radius: u8) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: bg,
        bg_stroke: Stroke::new(1.0, stroke),
        corner_radius: CornerRadius::same(radius),
        fg_stroke: Stroke::new(1.0, fg),
        expansion: 0.0,
    }
}

fn visuals(dark: bool) -> Visuals {
    let p = if dark { DARK } else { LIGHT };
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let (inactive, hovered, active) = if dark {
        (Color32::from_rgb(0x31, 0x31, 0x31), Color32::from_rgb(0x3c, 0x3c, 0x3c), Color32::from_rgb(0x45, 0x45, 0x45))
    } else {
        (Color32::from_rgb(0xec, 0xec, 0xec), Color32::from_rgb(0xe2, 0xe2, 0xe2), Color32::from_rgb(0xd6, 0xd6, 0xd6))
    };
    // Editor area.
    let app_bg = if dark { Color32::from_rgb(0x1f, 0x1f, 0x1f) } else { Color32::from_rgb(0xff, 0xff, 0xff) };

    v.panel_fill = app_bg;
    v.window_fill = if dark { Color32::from_rgb(0x20, 0x20, 0x20) } else { Color32::WHITE };
    v.extreme_bg_color = p.surface;
    // Inputs: darker than panels in dark mode, softly tinted in light mode.
    v.text_edit_bg_color = Some(if dark { Color32::from_rgb(0x31, 0x31, 0x31) } else { Color32::WHITE });
    v.faint_bg_color = if dark { Color32::from_rgb(0x23, 0x23, 0x23) } else { Color32::from_rgb(0xf7, 0xf7, 0xf7) };
    v.override_text_color = None;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(6);
    v.window_shadow =
        Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 40 }) };
    v.popup_shadow =
        Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(if dark { 90 } else { 30 }) };
    v.selection.bg_fill = if dark { Color32::from_rgb(0x1f, 0x4a, 0x31) } else { Color32::from_rgb(0xc6, 0xf6, 0xd5) };
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;

    // VS Code's controls are only slightly rounded.
    v.widgets.noninteractive = widget(app_bg, p.border, p.text, 4);
    // Light mode needs a hairline border so checkboxes/inputs read on white.
    let inactive_stroke = if dark { Color32::TRANSPARENT } else { Color32::from_rgb(0xce, 0xce, 0xce) };
    v.widgets.inactive = widget(inactive, inactive_stroke, p.text, 4);
    v.widgets.hovered = widget(hovered, Color32::TRANSPARENT, p.text, 4);
    v.widgets.active = widget(active, p.accent, p.text, 4);
    v.widgets.open = widget(hovered, Color32::TRANSPARENT, p.text, 4);
    v
}

// ---------------------------------------------------------------------------
// Small reusable widgets
// ---------------------------------------------------------------------------
