//! Scripted demo & screenshot mode for docs and visual checks.
//! `QUARRY_DEMO=table|query|complete|structure|ddl|edit|dialog|savequery|collections|ai|ai-setup|aisettings|welcome` opens content at startup,
//! `QUARRY_SIZE=800x500` sets the window size,
//! `QUARRY_SCREENSHOT=out.png` captures the window and exits,
//! `QUARRY_PROBE="name@x,y;…"` hovers each point and prints the cursor shown there.

use super::DbApp;
use crate::state::{Action, TableMode};
use crate::ui::tabs::{Tab, TabKind};
use eframe::egui;

impl DbApp {
    /// Optional scripted startup (`QUARRY_DEMO=table|query|dialog`).
    pub(super) fn demo_setup(&mut self, ctx: &egui::Context) {
        let Ok(demo) = std::env::var("QUARRY_DEMO") else { return };
        let Some(conn) = self.session.conns.first().map(|c| c.cfg.id) else { return };
        let mut actions = vec![];
        match demo.as_str() {
            "structure" | "ddl" | "edit" | "celledit" => {
                let table = quarry_core::TableRef { database: "main".into(), schema: None, name: "customers".into() };
                let mode = match demo.as_str() {
                    "structure" => TableMode::Structure,
                    "ddl" => TableMode::Ddl,
                    _ => TableMode::Data,
                };
                actions.push(Action::OpenTable { conn, table, mode });
            }
            "table" => {
                let table = quarry_core::TableRef { database: "main".into(), schema: None, name: "customers".into() };
                actions.push(Action::NewQuery { conn: Some(conn), db: None, sql: Some("SELECT 1;".into()) });
                actions.push(Action::OpenTable { conn, table, mode: TableMode::Data });
            }
            "query" => actions.push(Action::NewQuery {
                conn: Some(conn),
                // `QUARRY_DEMO_DB` / `QUARRY_DEMO_SQL_FILE` run your own query.
                db: std::env::var("QUARRY_DEMO_DB").ok(),
                sql: std::env::var("QUARRY_DEMO_SQL_FILE").ok().and_then(|f| std::fs::read_to_string(f).ok()).or(Some(
                    "-- Top customers by revenue\nSELECT c.name, c.country, COUNT(o.id) AS orders,\n       ROUND(SUM(o.total), 2) AS revenue\nFROM customers c\nJOIN orders o ON o.customer_id = c.id\nGROUP BY c.id\nORDER BY revenue DESC\nLIMIT 20;"
                        .into(),
                )),
            }),
            "dialog" => actions.push(Action::NewConnection),
            "aisettings" => actions.push(Action::OpenAiSettings),
            "ai" | "ai-setup" => {
                if demo == "ai" {
                    self.session.ai.api_key = "demo".into();
                } else {
                    self.session.ai.api_key.clear();
                }
                actions.push(Action::NewQuery {
                    conn: Some(conn),
                    db: None,
                    sql: Some("SELECT c.name, SUM(o.total) AS revenue\nFROM customers c\nJOIN orders o ON o.customer_id = c.id\nGROUP BY c.name;".into()),
                });
            }
            "savequery" => {
                let tab = self.next_tab_id;
                actions.push(Action::NewQuery { conn: Some(conn), db: None, sql: Some("SELECT 1;".into()) });
                actions.push(Action::SaveQuery { tab, save_as: true });
            }
            "collections" => {
                // Opens the most nested saved query and expands its folders.
                let first = self.query_list.iter().filter_map(first_query).max_by_key(|q| q.folder.len());
                if let Some(q) = first {
                    self.reveal_folder = Some(q.folder.clone());
                    actions.push(Action::OpenSavedQuery(q));
                }
            }
            "design-new" | "design" | "design-create" => {
                let (db, schema) = self.demo_db_schema(conn);
                let table = (demo == "design").then(|| std::env::var("QUARRY_DEMO_TABLE").unwrap_or("customers".into()));
                actions.push(Action::OpenDesigner { conn, db, schema, table });
            }
            "newdb" => {
                let dialect = self.session.conn(conn).map(|c| c.dialect()).unwrap_or(quarry_core::Dialect::MySql);
                actions.push(Action::ObjectDialog(crate::ui::dialogs::object::ObjectKind::NewDatabase { conn, dialect }));
            }
            "complete" => actions.push(Action::NewQuery {
                conn: Some(conn),
                db: None,
                sql: Some("SELECT c.na, o.total\nFROM customers c\nJOIN orders o ON o.customer_id = c.id;".into()),
            }),
            _ => {}
        }
        self.apply(actions);
        if demo == "query"
            && let Some(Tab { kind: TabKind::Query(q), id }) = self.tabs.last_mut()
        {
            let mut acts = vec![];
            q.run_now(*id, &mut acts);
            self.apply(acts);
        }
        if demo == "ai" || demo == "ai-setup" {
            self.ai.show_and_focus();
            if demo == "ai" {
                self.ai.demo_conversation();
            }
        }
        if demo == "complete"
            && let Some(Tab { kind: TabKind::Query(q), id }) = self.tabs.last_mut()
        {
            // Cursor right after `c.na`, with the suggestion popup open.
            q.demo_complete_at(ctx, *id, "SELECT c.na".len());
        }
    }

    /// Database/schema the demo works in: `main` for SQLite, the configured
    /// database + `public` for Postgres, the configured database for MySQL.
    fn demo_db_schema(&self, conn: u64) -> (String, Option<String>) {
        let Some(c) = self.session.conn(conn) else { return ("main".into(), None) };
        match c.cfg.kind {
            quarry_core::DbKind::Sqlite => ("main".into(), None),
            quarry_core::DbKind::Postgres => (c.cfg.database.clone(), Some("public".into())),
            quarry_core::DbKind::MySql => (c.cfg.database.clone(), None),
        }
    }

    /// `QUARRY_PROBE="name@x,y;…"` (demo mode) moves the pointer to each point
    /// in turn and prints the cursor shown there: checks hover cursors.
    pub(super) fn probe_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(point) = probe_point(self.frame_count) else { return };
        raw.events.push(egui::Event::PointerMoved(point.1));
        ctx.request_repaint();
    }

    pub(super) fn probe_report(&mut self, ctx: &egui::Context) {
        if std::env::var("QUARRY_PROBE").is_err() {
            return;
        }
        ctx.request_repaint();
        if std::env::var("QUARRY_SCREENSHOT").is_err() {
            self.frame_count += 1;
        }
        let Some((name, pos)) = probe_point(self.frame_count) else { return };
        // Report on the last frame at each point, once hover has settled.
        if self.frame_count % PROBE_FRAMES == PROBE_FRAMES - 1 {
            eprintln!("probe {name} {pos:?} -> {:?}", ctx.output(|o| o.cursor_icon));
        }
    }

    /// `QUARRY_SCREENSHOT=path.png` captures the app window after startup and exits.
    pub(super) fn maybe_screenshot(&mut self, ctx: &egui::Context) {
        let Ok(path) = std::env::var("QUARRY_SCREENSHOT") else { return };
        self.frame_count += 1;
        ctx.request_repaint();
        // Open the inline cell editor with a long value.
        if self.frame_count == 40
            && std::env::var("QUARRY_DEMO").as_deref() == Ok("celledit")
            && let Some(Tab { kind: TabKind::Table(t), .. }) = self.tabs.last_mut()
        {
            t.demo_edit_cell(1, 2, "8f3c1d2e-4b5a-4c6d-939d-82b259ff25ff@example.com");
        }
        // Create a table through the designer, end to end.
        if self.frame_count == 30
            && std::env::var("QUARRY_DEMO").as_deref() == Ok("design-create")
            && let Some(Tab { kind: TabKind::Design(d), id }) = self.tabs.last_mut()
        {
            let mut acts = vec![];
            d.demo_create(*id, "quarry_created", &mut acts);
            self.apply(acts);
        }
        // Stage some pending edits once the table data has loaded.
        if self.frame_count == 40
            && std::env::var("QUARRY_DEMO").as_deref() == Ok("edit")
            && let Some(Tab { kind: TabKind::Table(t), .. }) = self.tabs.last_mut()
        {
            t.demo_stage_edits();
        }
        // Re-trigger the scripted autocomplete once the editor has focus.
        if self.frame_count == 40
            && std::env::var("QUARRY_DEMO").as_deref() == Ok("complete")
            && let Some(Tab { kind: TabKind::Query(q), id }) = self.tabs.last_mut()
        {
            q.demo_complete_at(ctx, *id, "SELECT c.na".len());
        }
        if self.frame_count == 90 && !self.screenshot_requested {
            self.screenshot_requested = true;
            let ctx2 = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                if let Err(e) = crate::dev::save_png(&path, &img) {
                    eprintln!("screenshot failed: {e}");
                }
                ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
            })));
        }
    }
}

/// Most deeply nested query in a collection (shows off the folder tree).
fn first_query(node: &quarry_core::FolderNode) -> Option<quarry_core::SavedQuery> {
    node.folders.iter().filter_map(first_query).chain(node.queries.first().cloned()).max_by_key(|q| q.folder.len())
}

/// Frames spent at each probe point.
const PROBE_FRAMES: u64 = 8;
/// Probing starts after the demo content has loaded.
const PROBE_START: u64 = 30;

fn probe_point(frame: u64) -> Option<(String, egui::Pos2)> {
    let spec = std::env::var("QUARRY_PROBE").ok()?;
    let index = frame.checked_sub(PROBE_START)? / PROBE_FRAMES;
    let item = spec.split(';').nth(index as usize)?;
    let (name, xy) = item.split_once('@')?;
    let (x, y) = xy.split_once(',')?;
    Some((name.to_string(), egui::pos2(x.trim().parse().ok()?, y.trim().parse().ok()?)))
}
