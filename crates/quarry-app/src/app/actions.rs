//! Applying UI intents collected during a frame.

use super::DbApp;
use crate::state::{Action, ConnState, ConnStatus, Lazy, TabEvent};
use crate::ui::dialogs::connection::ConnDialog;
use crate::ui::dialogs::object::ObjectDialog;
use crate::ui::tabs::design::DesignTab;
use crate::ui::tabs::query::QueryTab;
use crate::ui::tabs::table::TableTab;
use crate::ui::tabs::{Tab, TabKind};
use quarry_core::{ConnectionConfig, DbKind};

impl DbApp {
    pub(super) fn save_config(&mut self) {
        self.config.connections = self.session.conns.iter().map(|c| c.cfg.clone()).collect();
        if let Err(e) = self.config.save() {
            self.session.status = format!("Could not save settings: {e}");
        }
    }

    /// Remembers the database chosen in the active query tab.
    pub(super) fn remember_active_database(&mut self) {
        let active = self.tabs.iter().find(|t| Some(t.id) == self.active);
        let Some(TabKind::Query(q)) = active.map(|t| &t.kind) else { return };
        if let Some(conn) = q.conn {
            self.last_conn = Some(conn);
            if let Some(db) = &q.database
                && self.last_db.get(&conn) != Some(db)
            {
                self.last_db.insert(conn, db.clone());
            }
        }
    }

    pub(super) fn add_tab(&mut self, kind: TabKind) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab { id, kind });
        self.active = Some(id);
    }

    pub(super) fn close_tab(&mut self, id: u64, force: bool) {
        if let Some(tab) = self.tabs.iter().find(|t| t.id == id)
            && tab.has_unsaved()
            && !force
        {
            self.confirm_close_tab = Some(id);
            return;
        }
        let idx = self.tabs.iter().position(|t| t.id == id);
        self.tabs.retain(|t| t.id != id);
        if self.active == Some(id) {
            self.active = idx.and_then(|i| self.tabs.get(i.min(self.tabs.len().saturating_sub(1)))).map(|t| t.id);
        }
    }

    pub(super) fn dispatch(&mut self, events: Vec<TabEvent>, actions: &mut Vec<Action>) {
        for ev in events {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == ev.tab) {
                match &mut tab.kind {
                    TabKind::Query(q) => q.on_event(ev.slot, ev.result),
                    TabKind::Table(t) => t.on_event(ev.slot, ev.result, ev.tab, actions),
                    TabKind::Design(d) => d.on_event(ev.slot, ev.result, ev.tab, actions),
                }
            }
        }
    }

    pub(super) fn default_conn(&self) -> Option<u64> {
        self.session.conns.iter().find(|c| c.worker.is_some()).or(self.session.conns.first()).map(|c| c.cfg.id)
    }

    pub(super) fn apply(&mut self, actions: Vec<Action>) {
        let mut queue = actions;
        while !queue.is_empty() {
            let mut follow_up = vec![];
            for action in queue {
                self.apply_one(action, &mut follow_up);
            }
            queue = follow_up;
        }
    }

    pub(super) fn apply_one(&mut self, action: Action, follow_up: &mut Vec<Action>) {
        match action {
            Action::Request { conn, target, req } => self.session.request(conn, target, req),
            Action::OpenTable { conn, table, mode } => {
                self.last_db.insert(conn, table.database.clone());
                self.last_conn = Some(conn);
                if let Some(tab) = self
                    .tabs
                    .iter_mut()
                    .find(|t| matches!(&t.kind, TabKind::Table(tt) if tt.conn == conn && tt.table == table))
                {
                    if let TabKind::Table(tt) = &mut tab.kind {
                        tt.mode = mode;
                    }
                    self.active = Some(tab.id);
                } else if let Some(c) = self.session.conn(conn) {
                    let dialect = c.dialect();
                    self.add_tab(TabKind::Table(TableTab::new(conn, table, mode, dialect)));
                }
            }
            Action::NewQuery { conn, db, sql } => {
                self.query_counter += 1;
                // The connection last worked in, else the first connected one.
                let last = self.last_conn.filter(|c| self.session.conn(*c).is_some());
                let conn = conn.or(last).or_else(|| self.default_conn());
                // Start in the database last worked in on that connection.
                let db = db.or_else(|| conn.and_then(|c| self.last_db.get(&c).cloned()));
                self.add_tab(TabKind::Query(QueryTab::new(conn, db, sql, self.query_counter)));
            }
            Action::NewConnection => {
                let mut cfg = ConnectionConfig::new(DbKind::MySql);
                cfg.id = self.session.conns.iter().map(|c| c.cfg.id).max().unwrap_or(0) + 1;
                self.dialog = Some(ConnDialog::new(cfg, true));
            }
            Action::EditConnection(id) => {
                if let Some(c) = self.session.conn(id) {
                    self.dialog = Some(ConnDialog::new(c.cfg.clone(), false));
                }
            }
            Action::DuplicateConnection(id) => {
                if let Some(c) = self.session.conn(id) {
                    let mut cfg = c.cfg.clone();
                    cfg.id = self.session.conns.iter().map(|c| c.cfg.id).max().unwrap_or(0) + 1;
                    cfg.name = format!("{} (copy)", cfg.name);
                    self.session.conns.push(ConnState::new(cfg));
                    self.save_config();
                }
            }
            Action::DeleteConnection(id) => self.confirm_delete_conn = Some(id),
            Action::Disconnect(id) => {
                let events = self.session.disconnect(id);
                self.dispatch(events, follow_up);
                self.session.status = "Disconnected".into();
            }
            Action::RefreshConnection(id) => {
                if let Some(c) = self.session.conn_mut(id) {
                    if c.worker.is_none() {
                        c.status = ConnStatus::Disconnected;
                    }
                    c.databases = Lazy::NotLoaded;
                    c.columns.clear();
                }
            }
            Action::RefreshNode { conn, db, schema } => self.session.refresh_node(conn, &db, schema.as_deref()),
            Action::Confirm(c) => self.confirm = Some(c),
            Action::Status(s) => self.session.status = s,
            Action::OpenAiChat => self.ai.show_and_focus(),
            Action::ToggleAiChat => self.ai.toggle(),
            Action::AiFix(error) => {
                self.ai_request =
                    Some(format!("Running this query failed with:\n{error}\n\nWhat is wrong, and how do I fix it?"));
            }
            Action::OpenAiSettings => {
                if self.ai_dialog.is_none() {
                    let dialog = crate::ui::dialogs::ai_settings::AiSettingsDialog::new(self.session.ai.clone());
                    self.ai_dialog = Some(dialog);
                }
            }
            Action::OpenDesigner { conn, db, schema, table } => {
                self.last_db.insert(conn, db.clone());
                self.last_conn = Some(conn);
                // Re-use an open designer for the same existing table.
                let existing = table.as_ref().and_then(|name| {
                    self.tabs.iter().find(|t| {
                        matches!(&t.kind, TabKind::Design(d) if d.conn == conn
                            && d.table().is_some_and(|r| r.database == db && r.schema == schema && &r.name == name))
                    })
                });
                if let Some(tab) = existing {
                    self.active = Some(tab.id);
                } else if let Some(c) = self.session.conn(conn) {
                    let dialect = c.dialect();
                    self.add_tab(TabKind::Design(DesignTab::new(conn, db, schema, table, dialect)));
                }
            }
            Action::ObjectDialog(kind) => self.object_dialog = Some(ObjectDialog::new(kind)),
            Action::SaveQuery { .. }
            | Action::OpenSavedQuery(_)
            | Action::NewCollection
            | Action::NewQueryFolder(_)
            | Action::NewQueryIn(_)
            | Action::RenameQueryFolder(_)
            | Action::RenameSavedQuery(_)
            | Action::DuplicateSavedQuery(_)
            | Action::DeleteSavedQuery(_)
            | Action::DeleteQueryFolder(_) => self.apply_collection(action),
        }
    }
}
