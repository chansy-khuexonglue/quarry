//! Virtualized, resizable data grid used for query results and table data.

use eframe::egui::{self, Color32, RichText, Sense};
use egui_extras::{Column, TableBuilder};
use quarry_core::Cell;

pub const ROW_HEIGHT: f32 = 22.0;

#[derive(Default)]
pub struct GridOutput {
    pub header_clicked: Option<usize>,
    pub row_clicked: Option<usize>,
}

pub struct GridSpec<'a> {
    pub id_salt: egui::Id,
    pub columns: &'a [String],
    pub nrows: usize,
    /// Optional suffix per column header (e.g. sort arrow / key icon).
    pub header_suffix: &'a dyn Fn(usize) -> String,
    /// Text shown in the row-number gutter.
    pub row_marker: &'a dyn Fn(usize) -> RichText,
    pub row_selected: &'a dyn Fn(usize) -> bool,
    /// Rows select on click (pointing-hand cursor).
    pub clickable: bool,
    /// Headers sort on click.
    pub sortable: bool,
}

pub fn grid(ui: &mut egui::Ui, spec: GridSpec<'_>, mut cell: impl FnMut(&mut egui::Ui, usize, usize)) -> GridOutput {
    let mut out = GridOutput::default();
    egui::ScrollArea::horizontal().id_salt(spec.id_salt.with("hscroll")).auto_shrink([false, false]).show(ui, |ui| {
        let mut table = TableBuilder::new(ui)
            .id_salt(spec.id_salt)
            .striped(true)
            .resizable(true)
            // Whole cells click, not just their text, so a row selects anywhere.
            .sense(if spec.clickable { Sense::click() } else { Sense::hover() })
            .auto_shrink([false, false])
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(52.0));
        for _ in spec.columns {
            table = table.column(Column::initial(150.0).at_least(40.0).clip(true).resizable(true));
        }
        table
            .header(ROW_HEIGHT + 2.0, |mut header| {
                let (_, marker) = header.col(|ui| {
                    ui.label(RichText::new("#").weak());
                });
                crate::ui::theme::keep_arrow(&marker);
                for (i, name) in spec.columns.iter().enumerate() {
                    let mut label_clicked = false;
                    let (_, cell) = header.col(|ui| {
                        let text = format!("{name}{}", (spec.header_suffix)(i));
                        let r = ui.add(
                            egui::Label::new(RichText::new(text).strong())
                                .truncate()
                                .selectable(false)
                                .sense(if spec.sortable { Sense::click() } else { Sense::hover() }),
                        );
                        label_clicked = r.clicked();
                    });
                    if !spec.sortable {
                        crate::ui::theme::keep_arrow(&cell);
                    } else if label_clicked || cell.clicked() {
                        out.header_clicked = Some(i);
                    }
                }
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, spec.nrows, |mut row| {
                    let r = row.index();
                    row.set_selected((spec.row_selected)(r));
                    row.col(|ui| {
                        ui.label((spec.row_marker)(r));
                    });
                    for c in 0..spec.columns.len() {
                        row.col(|ui| cell(ui, r, c));
                    }
                    // A click anywhere in the row selects it, also on a cell's own label.
                    let resp = row.response();
                    if resp.contains_pointer() && resp.ctx.input(|i| i.pointer.primary_clicked()) {
                        out.row_clicked = Some(r);
                    }
                });
            });
    });
    out
}

/// Renders a read-only cell value. Returns the label response (clickable).
pub fn value_label(ui: &mut egui::Ui, value: &Cell, modified: bool) -> egui::Response {
    let text = match value {
        None => RichText::new("NULL").italics().weak(),
        Some(v) => {
            let first_line = v.lines().next().unwrap_or("");
            let shown = if first_line.len() < v.len() { format!("{first_line}…") } else { v.clone() };
            RichText::new(shown)
        }
    };
    let text = if modified { text.color(Color32::from_rgb(0xff, 0xa5, 0x00)) } else { text };
    ui.add(egui::Label::new(text).truncate().selectable(false).sense(Sense::click()))
}

/// Context-menu items shared by all grids for copying values.
pub fn copy_menu(ui: &mut egui::Ui, value: &Cell, row: &[Cell], columns: &[String]) {
    if crate::ui::theme::menu_item(ui, crate::ui::theme::ic::COPY, "Copy Value") {
        ui.ctx().copy_text(value.clone().unwrap_or_else(|| "NULL".into()));
        ui.close();
    }
    if crate::ui::theme::menu_item(ui, crate::ui::theme::ic::ROWS, "Copy Row (TSV)") {
        let line: Vec<String> = row.iter().map(|c| c.clone().unwrap_or_else(|| "NULL".into())).collect();
        ui.ctx().copy_text(line.join("\t"));
        ui.close();
    }
    if crate::ui::theme::menu_item(ui, crate::ui::theme::ic::BRACKETS_CURLY, "Copy Row as JSON") {
        let obj: serde_json::Map<String, serde_json::Value> = columns
            .iter()
            .zip(row)
            .map(|(k, v)| (k.clone(), v.clone().map(serde_json::Value::String).unwrap_or(serde_json::Value::Null)))
            .collect();
        ui.ctx().copy_text(serde_json::to_string_pretty(&obj).unwrap_or_default());
        ui.close();
    }
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// Prompts for a file and writes the rows as CSV. Returns a status message.
pub fn export_csv(default_name: &str, columns: &[String], rows: &[Vec<Cell>]) -> Option<Result<String, String>> {
    let path =
        rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name(format!("{default_name}.csv")).save_file()?;
    let mut out = String::new();
    out.push_str(&columns.iter().map(|c| csv_escape(c)).collect::<Vec<_>>().join(","));
    out.push('\n');
    for row in rows {
        let line: Vec<String> = row.iter().map(|c| c.as_deref().map(csv_escape).unwrap_or_default()).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    Some(
        std::fs::write(&path, out)
            .map(|_| format!("Exported {} rows to {}", rows.len(), path.display()))
            .map_err(|e| e.to_string()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2, RawInput, Rect};

    /// Clicking past the end of a cell's text still selects the row.
    #[test]
    fn click_anywhere_in_a_row_selects_it() {
        let ctx = egui::Context::default();
        let columns = vec!["name".to_string()];
        let blank = std::cell::Cell::new(Pos2::ZERO);
        let mut clicked = None;
        let pointer = |pressed| Event::PointerButton {
            pos: blank.get(),
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        // Lay out, hover, press, release.
        for i in 0..4 {
            let events = match i {
                1 => vec![Event::PointerMoved(blank.get())],
                2 => vec![pointer(true)],
                3 => vec![pointer(false)],
                _ => vec![],
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let spec = GridSpec {
                    id_salt: egui::Id::unique("g"),
                    columns: &columns,
                    nrows: 3,
                    header_suffix: &|_| String::new(),
                    row_marker: &|r| (r + 1).to_string().into(),
                    row_selected: &|_| false,
                    clickable: true,
                    sortable: false,
                };
                let o = grid(ui, spec, |ui, r, _| {
                    value_label(ui, &Some("Ada".into()), false);
                    if r == 1 {
                        let cell = ui.max_rect();
                        blank.set(Pos2::new(cell.right() - 40.0, cell.center().y));
                    }
                });
                if o.row_clicked.is_some() {
                    clicked = o.row_clicked;
                }
            });
            out.textures_delta.clear();
        }
        assert_eq!(clicked, Some(1));
    }
}
