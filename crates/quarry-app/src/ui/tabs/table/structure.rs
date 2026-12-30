//! Structure view: column list with types, nullability, defaults and keys.

use super::TableTab;
use crate::state::{Action, Lazy};
use crate::ui::components::grid::{self, GridSpec};
use crate::ui::theme::{self, ic};
use eframe::egui::{self, RichText};

impl TableTab {
    pub(super) fn structure_ui(&mut self, ui: &mut egui::Ui, tab: u64, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            if theme::tool_button(ui, ic::ARROWS_CLOCKWISE, "Refresh", true).clicked() {
                self.load_columns(tab, actions);
            }
            if theme::tool_button(ui, ic::PENCIL_RULER, "Design Table", true).clicked() {
                actions.push(Action::OpenDesigner {
                    conn: self.conn,
                    db: self.table.database.clone(),
                    schema: self.table.schema.clone(),
                    table: Some(self.table.name.clone()),
                });
            }
        });
        let cols = match &self.columns {
            Lazy::NotLoaded => {
                self.load_columns(tab, actions);
                return;
            }
            Lazy::Loading => {
                ui.spinner();
                return;
            }
            Lazy::Failed(e) => {
                theme::error_banner(ui, e);
                return;
            }
            Lazy::Loaded(c) => c,
        };
        let headers: Vec<String> =
            ["Name", "Type", "Nullable", "Default", "Key"].iter().map(|s| s.to_string()).collect();
        grid::grid(
            ui,
            GridSpec {
                id_salt: egui::Id::unique(("sgrid", tab)),
                columns: &headers,
                nrows: cols.len(),
                header_suffix: &|_| String::new(),
                row_marker: &|r| RichText::new((r + 1).to_string()).weak(),
                row_selected: &|_| false,
                clickable: false,
                sortable: false,
            },
            |ui, r, c| {
                let col = &cols[r];
                match c {
                    0 => {
                        ui.label(RichText::new(&col.name).strong());
                    }
                    1 => {
                        ui.label(RichText::new(&col.data_type).monospace());
                    }
                    2 => {
                        ui.label(if col.nullable { "YES" } else { "NO" });
                    }
                    3 => {
                        ui.label(match &col.default {
                            None => RichText::new("NULL").italics().weak(),
                            Some(v) => RichText::new(v),
                        });
                    }
                    _ => {
                        if col.primary_key {
                            ui.label(RichText::new(theme::il(ic::KEY, "PRIMARY")).color(theme::DARK.warning));
                        }
                    }
                }
            },
        );
    }
}
