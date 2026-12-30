//! Minimal SQL syntax highlighter producing an egui `LayoutJob`.

use eframe::egui::{self, Color32, FontId, TextFormat, text::LayoutJob};

/// Keywords come from the completion engine so both stay in sync.
use quarry_core::completion::KEYWORDS;

const FUNCTIONS_AND_TYPES: &[&str] = &[
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "COALESCE",
    "NULLIF",
    "CAST",
    "NOW",
    "LOWER",
    "UPPER",
    "LENGTH",
    "SUBSTRING",
    "CONCAT",
    "ROUND",
    "INT",
    "INTEGER",
    "BIGINT",
    "SMALLINT",
    "SERIAL",
    "BIGSERIAL",
    "TEXT",
    "VARCHAR",
    "CHAR",
    "BOOLEAN",
    "BOOL",
    "DATE",
    "TIME",
    "TIMESTAMP",
    "TIMESTAMPTZ",
    "NUMERIC",
    "DECIMAL",
    "REAL",
    "FLOAT",
    "DOUBLE",
    "BLOB",
    "JSON",
    "JSONB",
    "UUID",
    "BYTEA",
    "TINYINT",
    "MEDIUMINT",
    "DATETIME",
    "ENUM",
];

struct Palette {
    normal: Color32,
    keyword: Color32,
    function: Color32,
    string: Color32,
    number: Color32,
    comment: Color32,
    ident: Color32,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            normal: Color32::from_rgb(0xd4, 0xd4, 0xd4),
            keyword: Color32::from_rgb(0x56, 0x9c, 0xd6),
            function: Color32::from_rgb(0xdc, 0xdc, 0xaa),
            string: Color32::from_rgb(0xce, 0x91, 0x78),
            number: Color32::from_rgb(0xb5, 0xce, 0xa8),
            comment: Color32::from_rgb(0x6a, 0x99, 0x55),
            ident: Color32::from_rgb(0x9c, 0xdc, 0xfe),
        }
    } else {
        Palette {
            normal: Color32::from_rgb(0x20, 0x20, 0x20),
            keyword: Color32::from_rgb(0x00, 0x00, 0xc0),
            function: Color32::from_rgb(0x79, 0x5e, 0x26),
            string: Color32::from_rgb(0xa3, 0x15, 0x15),
            number: Color32::from_rgb(0x09, 0x86, 0x58),
            comment: Color32::from_rgb(0x00, 0x80, 0x00),
            ident: Color32::from_rgb(0x00, 0x10, 0x80),
        }
    }
}

pub fn highlight(style: &egui::Style, code: &str) -> LayoutJob {
    let p = palette(style.visuals.dark_mode);
    let font = FontId::monospace(EDITOR_FONT_SIZE);
    let mut job = LayoutJob::default();
    let mut push = |text: &str, color: Color32| {
        job.append(text, 0.0, TextFormat::simple(font.clone(), color));
    };

    let bytes = code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &code[i..];
        let c = bytes[i];
        // Line comment
        if rest.starts_with("--") || c == b'#' {
            let end = rest.find('\n').unwrap_or(rest.len());
            push(&rest[..end], p.comment);
            i += end;
        // Block comment
        } else if let Some(body) = rest.strip_prefix("/*") {
            let end = body.find("*/").map(|e| e + 4).unwrap_or(rest.len());
            push(&rest[..end], p.comment);
            i += end;
        // Quoted: strings / identifiers
        } else if c == b'\'' || c == b'"' || c == b'`' {
            let mut j = 1;
            let rb = rest.as_bytes();
            while j < rb.len() {
                if rb[j] == c {
                    if j + 1 < rb.len() && rb[j + 1] == c {
                        j += 2; // escaped quote
                        continue;
                    }
                    j += 1;
                    break;
                }
                j += 1;
            }
            push(&rest[..j], if c == b'\'' { p.string } else { p.ident });
            i += j;
        } else if c.is_ascii_digit() {
            let end = rest.find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.')).unwrap_or(rest.len());
            push(&rest[..end], p.number);
            i += end;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let end = rest.find(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '$')).unwrap_or(rest.len());
            let word = &rest[..end];
            let upper = word.to_ascii_uppercase();
            let color = if KEYWORDS.contains(&upper.as_str()) {
                p.keyword
            } else if FUNCTIONS_AND_TYPES.contains(&upper.as_str()) {
                p.function
            } else {
                p.normal
            };
            push(word, color);
            i += end;
        } else {
            // Any other char (respect UTF-8 boundaries).
            let ch_len = rest.chars().next().map(|ch| ch.len_utf8()).unwrap_or(1);
            push(&rest[..ch_len], p.normal);
            i += ch_len;
        }
    }
    job
}

const EDITOR_FONT_SIZE: f32 = 13.5;
/// Space between the line numbers and the code, and before the numbers.
const GUTTER_PAD_RIGHT: f32 = 14.0;
const GUTTER_PAD_LEFT: f32 = 4.0;

/// A frameless SQL code editor that fills the available width and at least
/// `min_height`, so the surrounding panel *is* the editor box (click anywhere
/// in it to type). Wrap it in a frame that shows focus (see [`editor_frame`]).
///
/// With `line_numbers`, a VS Code-style gutter shows the line numbers (only on
/// the first row of a wrapped line), and the cursor's line is highlighted.
pub fn sql_editor(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &mut String,
    min_height: f32,
    interactive: bool,
    line_numbers: bool,
) -> egui::text_edit::TextEditOutput {
    if !line_numbers {
        return text_edit(ui, id, text, min_height, interactive);
    }
    let font = FontId::monospace(EDITOR_FONT_SIZE);
    let line_count = text.matches('\n').count() + 1;
    let digits = line_count.to_string().len().max(2);
    let digit_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    let gutter_w = GUTTER_PAD_LEFT + digits as f32 * digit_w + GUTTER_PAD_RIGHT;

    // Reserve a slot behind the text for the current-line highlight; it is
    // filled in once the text layout (and so the line position) is known.
    let highlight_slot = ui.painter().add(egui::Shape::Noop);
    let row = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (gutter, gutter_resp) =
            ui.allocate_exact_size(egui::vec2(gutter_w, min_height.max(1.0)), egui::Sense::click());
        if gutter_resp.clicked() && interactive {
            ui.memory_mut(|m| m.request_focus(id));
        }
        (gutter, text_edit(ui, id, text, min_height, interactive))
    });
    let (gutter, out) = row.inner;
    let full_width = egui::Rangef::new(gutter.left(), row.response.rect.right());

    let p = crate::ui::theme::palette(ui);
    let dark = ui.visuals().dark_mode;
    let focused = ui.memory(|m| m.has_focus(id));
    let cursor_line = out
        .cursor_range
        .or_else(|| out.state.cursor.char_range())
        .map(|r| text.chars().take(r.primary.index.0).filter(|&c| c == '\n').count());

    let painter = ui.painter();
    let mut line = 0;
    let mut line_start = true;
    let mut current: Option<egui::Rect> = None;
    for placed in &out.galley.rows {
        let rect = placed.rect().translate(out.galley_pos.to_vec2());
        let is_current = cursor_line == Some(line);
        if is_current {
            current = Some(current.map_or(rect, |r| r.union(rect)));
        }
        if line_start {
            let color = if is_current && focused { p.text } else { p.muted.gamma_multiply(0.75) };
            painter.text(
                egui::pos2(gutter.right() - GUTTER_PAD_RIGHT, rect.top()),
                egui::Align2::RIGHT_TOP,
                (line + 1).to_string(),
                font.clone(),
                color,
            );
        }
        line_start = placed.ends_with_newline;
        if placed.ends_with_newline {
            line += 1;
        }
    }
    if let Some(r) = current.filter(|_| focused) {
        let fill = if dark { Color32::from_white_alpha(9) } else { Color32::from_black_alpha(9) };
        let rect = egui::Rect::from_x_y_ranges(full_width, r.y_range());
        painter.set(highlight_slot, egui::Shape::rect_filled(rect, 0.0, fill));
    }
    out
}

fn text_edit(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &mut String,
    min_height: f32,
    interactive: bool,
) -> egui::text_edit::TextEditOutput {
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
        let mut job = highlight(ui.style(), buf.as_str());
        job.wrap.max_width = wrap_width;
        ui.ctx().fonts_mut(|f| f.layout_job(job))
    };
    egui::TextEdit::multiline(text)
        .id(id)
        .code_editor()
        .frame(egui::Frame::NONE)
        .desired_rows(1)
        .desired_width(f32::INFINITY)
        .min_size(egui::vec2(ui.available_width(), min_height))
        .interactive(interactive)
        .layouter(&mut layouter)
        .show(ui)
}

/// The rounded panel around a code editor; its border turns accent-coloured
/// while the editor `id` has keyboard focus.
pub fn editor_frame(ui: &egui::Ui, id: egui::Id) -> egui::Frame {
    let p = crate::ui::theme::palette(ui);
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    egui::Frame::new()
        .fill(p.surface)
        .stroke(egui::Stroke::new(if focused { 1.5 } else { 1.0 }, if focused { p.accent } else { p.border }))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 10))
}
