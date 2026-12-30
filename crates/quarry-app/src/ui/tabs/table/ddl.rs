//! DDL view: CREATE statement with copy / open-in-query.

use super::TableTab;
use crate::state::{Action, Lazy, Slot};
use crate::ui::components::sql_editor::{editor_frame, sql_editor};
use crate::ui::theme::{self, ic};
use eframe::egui;
use quarry_core::Request;

impl TableTab {
    pub(super) fn ddl_ui(&mut self, ui: &mut egui::Ui, tab: u64, actions: &mut Vec<Action>) {
        if self.ddl.needs_load() {
            self.ddl = Lazy::Loading;
            actions.push(Action::Request {
                conn: self.conn,
                target: self.target(tab, Slot::Ddl),
                req: Request::Ddl { table: self.table.clone() },
            });
        }
        match &self.ddl {
            Lazy::Loaded(s) => {
                let s = s.clone();
                let mut text = s.clone();
                let mut refresh = false;
                ui.horizontal(|ui| {
                    if theme::tool_button(ui, ic::COPY, "Copy", true).clicked() {
                        ui.ctx().copy_text(s.clone());
                    }
                    if theme::tool_button(ui, ic::NOTE_PENCIL, "Open in Query", true).clicked() {
                        actions.push(Action::NewQuery {
                            conn: Some(self.conn),
                            db: self.database(),
                            sql: Some(s.clone()),
                        });
                    }
                    refresh = theme::tool_button(ui, ic::ARROWS_CLOCKWISE, "Refresh", true).clicked();
                });
                if refresh {
                    self.ddl = Lazy::NotLoaded;
                }
                let id = egui::Id::unique(("ddl_editor", tab));
                editor_frame(ui, id).show(ui, |ui| {
                    let height = ui.available_height();
                    egui::ScrollArea::both().id_salt(("ddl", tab)).auto_shrink([false, false]).show(ui, |ui| {
                        sql_editor(ui, id, &mut text, height, true, true);
                    });
                });
            }
            Lazy::Failed(e) => {
                theme::error_banner(ui, e);
            }
            _ => {
                ui.spinner();
            }
        }
    }
}
