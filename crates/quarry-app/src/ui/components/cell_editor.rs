//! In-place editor for a data-grid cell.
//!
//! Drawn as a floating overlay pinned to the cell: exactly the cell's height
//! and at least its width, growing wider (up to a limit) for long values so
//! the text is not clipped by the column. Multi-line values get a taller
//! multi-line editor.
//!
//! Keys: Enter (or ⌘/Ctrl+Enter for multi-line) commits, Esc cancels,
//! clicking elsewhere commits.

use crate::ui::theme;
use eframe::egui::{self, CornerRadius, Key, KeyboardShortcut, Margin, Modifiers, Stroke};

const MAX_WIDTH: f32 = 560.0;
const H_PAD: f32 = 7.0;

pub enum CellEdit {
    Editing,
    Commit,
    Cancel,
}

/// Shows the editor inside the current grid cell. Call every frame while editing;
/// pass `first_frame = true` once to focus it and select all text.
pub fn cell_editor(ui: &mut egui::Ui, id: egui::Id, buf: &mut String, first_frame: bool) -> CellEdit {
    let p = theme::palette(ui);
    let cell = ui.max_rect();
    // Keep the cell occupied underneath the overlay.
    ui.allocate_rect(cell, egui::Sense::hover());

    let multiline = buf.contains('\n');
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text_w = buf
        .lines()
        .map(|l| ui.ctx().fonts_mut(|f| f.layout_no_wrap(l.to_owned(), font.clone(), p.text).size().x))
        .fold(0.0_f32, f32::max);
    let width = cell.width().max((text_w + 2.0 * H_PAD + 12.0).min(MAX_WIDTH));
    // Match the row: the cell rect is inset by the grid's cell margin, so grow
    // a little and centre on the cell. Total height = content + 2 × stroke.
    const STROKE: f32 = 1.5;
    let line_h = ui.ctx().fonts_mut(|f| f.row_height(&font));
    let height = (cell.height() + 2.0).max(line_h + 2.0 * STROKE + 2.0);
    let pos = egui::pos2(cell.left() - 2.0, cell.center().y - height / 2.0);

    if first_frame {
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::select_all_str(buf)));
        state.store(ui.ctx(), id);
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }

    // Keys handled before the text field sees them.
    let commit_shortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter);
    let (cancel, commit_key) = ui.input_mut(|i| {
        (i.consume_key(Modifiers::NONE, Key::Escape), multiline && i.consume_shortcut(&commit_shortcut))
    });

    let fill = ui.visuals().text_edit_bg_color.unwrap_or(ui.visuals().extreme_bg_color);
    let inner = egui::Area::new(id.with("overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .fade_in(false)
        .constrain(true)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(fill)
                .stroke(Stroke::new(STROKE, p.accent))
                .corner_radius(CornerRadius::same(3))
                .inner_margin(Margin::symmetric(H_PAD as i8, 0))
                .shadow(ui.visuals().popup_shadow)
                .show(ui, |ui| {
                    // The theme's minimum widget height would make the field taller than the row.
                    ui.spacing_mut().interact_size.y = height - 2.0 * STROKE;
                    let edit = if multiline {
                        let rows = buf.lines().count().clamp(2, 8);
                        egui::TextEdit::multiline(buf).desired_rows(rows)
                    } else {
                        egui::TextEdit::singleline(buf)
                    };
                    ui.add(
                        edit.id(id)
                            .frame(egui::Frame::NONE)
                            .margin(Margin::ZERO)
                            .desired_width(width + 4.0 - 2.0 * H_PAD - 2.0 * STROKE)
                            .min_size(egui::vec2(0.0, height - 2.0 * STROKE))
                            .align(egui::Align2::LEFT_CENTER),
                    )
                })
                .inner
        });
    let response = inner.inner;

    if cancel {
        CellEdit::Cancel
    } else if commit_key || (!first_frame && response.lost_focus()) {
        CellEdit::Commit
    } else {
        CellEdit::Editing
    }
}
