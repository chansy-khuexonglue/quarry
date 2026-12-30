//! Dialog handling: connection editor and confirmation modals.

use super::DbApp;
use crate::state::Target;
use crate::state::{Action, ConnState};
use crate::ui::dialogs::confirm::{ModalKind, modal};
use crate::ui::dialogs::connection::DialogResult;
use crate::ui::dialogs::object::ObjectResult;
use crate::ui::tabs::TabKind;
use eframe::egui;
use quarry_core::Request;

impl DbApp {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if let Some(dialog) = &mut self.object_dialog {
            match dialog.show(ctx) {
                ObjectResult::None => {}
                ObjectResult::Cancel => self.object_dialog = None,
                ObjectResult::Submit(s) => {
                    self.object_dialog = None;
                    self.session.status = format!("{}…", s.what);
                    actions.push(Action::Request {
                        conn: s.conn,
                        target: Target::TreeAction { refresh: s.refresh, what: s.what },
                        req: Request::Execute { database: s.database, sql: s.sql },
                    });
                }
            }
        }

        self.collection_dialogs(ctx);

        if let Some(dialog) = &mut self.ai_dialog {
            use crate::ui::dialogs::ai_settings::AiSettingsResult;
            match dialog.show(ctx) {
                AiSettingsResult::None => {}
                AiSettingsResult::Cancel => self.ai_dialog = None,
                AiSettingsResult::Save(settings) => {
                    self.ai_dialog = None;
                    self.session.status = format!("AI assistant: {}", settings.model_label());
                    self.session.ai = settings.clone();
                    self.config.ai = settings;
                    self.save_config();
                }
            }
        }

        if let Some(dialog) = &mut self.dialog {
            match dialog.show(ctx) {
                DialogResult::None => {}
                DialogResult::Cancel => self.dialog = None,
                DialogResult::Save(cfg) => {
                    let is_new = dialog.is_new;
                    self.dialog = None;
                    self.session.status = format!("Saved connection \"{}\"", cfg.name);
                    if is_new {
                        self.session.conns.push(ConnState::new(cfg));
                    } else {
                        let id = cfg.id;
                        let events = self.session.disconnect(id);
                        self.dispatch(events, actions);
                        if let Some(c) = self.session.conn_mut(id) {
                            c.cfg = cfg;
                        }
                    }
                    self.save_config();
                }
            }
        }

        if let Some(c) = self.confirm.clone() {
            let mut decision = None;
            modal(
                ctx,
                "confirm_action",
                ModalKind::Danger,
                &c.title,
                &c.message,
                Some(&c.sql),
                "Execute",
                &mut decision,
            );
            match decision {
                Some(true) => {
                    actions.push(Action::Request {
                        conn: c.conn,
                        target: c.target.clone(),
                        req: c
                            .request
                            .clone()
                            .unwrap_or(Request::Execute { database: c.database.clone(), sql: c.sql.clone() }),
                    });
                    self.confirm = None;
                }
                Some(false) => self.confirm = None,
                None => {}
            }
        }

        if let Some(id) = self.confirm_delete_conn {
            let name = self.session.conn(id).map(|c| c.cfg.name.clone()).unwrap_or_default();
            let mut decision = None;
            modal(
                ctx,
                "confirm_delete_conn",
                ModalKind::Danger,
                "Delete Connection",
                &format!("Remove the saved connection \"{name}\"? The database itself is not affected."),
                None,
                "Delete",
                &mut decision,
            );
            match decision {
                Some(true) => {
                    let events = self.session.disconnect(id);
                    self.dispatch(events, actions);
                    self.session.conns.retain(|c| c.cfg.id != id);
                    let to_close: Vec<u64> = self
                        .tabs
                        .iter()
                        .filter(|t| matches!(&t.kind, TabKind::Table(tt) if tt.conn == id))
                        .map(|t| t.id)
                        .collect();
                    for t in to_close {
                        self.close_tab(t, true);
                    }
                    for t in &mut self.tabs {
                        if let TabKind::Query(q) = &mut t.kind
                            && q.conn == Some(id)
                        {
                            q.conn = None;
                        }
                    }
                    self.save_config();
                    self.confirm_delete_conn = None;
                }
                Some(false) => self.confirm_delete_conn = None,
                None => {}
            }
        }

        if let Some(id) = self.confirm_close_tab {
            let mut decision = None;
            modal(
                ctx,
                "confirm_close_tab",
                ModalKind::Warning,
                "Unsaved Changes",
                "This table has unsaved changes. Close it and discard them?",
                None,
                "Discard & Close",
                &mut decision,
            );
            match decision {
                Some(true) => {
                    self.confirm_close_tab = None;
                    self.close_tab(id, true);
                }
                Some(false) => self.confirm_close_tab = None,
                None => {}
            }
        }

        if let Some(err) = self.session.error_popup.clone() {
            let mut decision = None;
            modal(ctx, "error_popup", ModalKind::Error, "Something went wrong", &err, None, "OK", &mut decision);
            if decision.is_some() {
                self.session.error_popup = None;
            }
        }
    }
}
