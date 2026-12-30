//! SQL query editor tab with multi-result output.

use crate::state::{Action, Lazy, Session, Slot, Target};
use crate::ui::components::grid::{self, GridSpec};
use crate::ui::components::sql_editor::{editor_frame, sql_editor};
use crate::ui::theme::MenuExt;
use crate::ui::theme::{self, ic};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, RichText, Stroke};
use quarry_core::{MAX_ROWS, Reply, Request, ResultSet, SavedQuery};
use std::time::Duration;

pub struct QueryTab {
    pub conn: Option<u64>,
    pub database: Option<String>,
    pub sql: String,
    pub file: Option<std::path::PathBuf>,
    /// Set once the query is saved to (or opened from) the query collection.
    pub saved: Option<SavedQuery>,
    /// SQL as last saved to / opened from the collection (for the modified dot).
    pub clean_sql: Option<String>,
    /// SQL of the last run, and the connection's dialect and name, to explain
    /// errors from running a query on the wrong kind of database.
    last_run_sql: String,
    run_on: Option<(quarry_core::Dialect, String)>,
    results: Vec<ResultSet>,
    /// Index into result sets that have rows; `usize::MAX` = Messages pane.
    active_result: usize,
    messages: Vec<(bool, String)>, // (is_error, text)
    running: bool,
    elapsed: Option<Duration>,
    selection: Option<(usize, usize)>,
    selected_row: Option<usize>,
    number: u64,
    editor_height: f32,
    completion: completion::Completion,
    /// Error the user asked the AI to fix (from the Messages pane).
    fix_request: Option<String>,
}

mod completion;

const RUN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter);
/// ⌘/ (Ctrl+/ elsewhere) toggles `--` comments, as in most code editors.
const TOGGLE_COMMENT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Slash);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SAVE_AS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);

impl QueryTab {
    pub fn new(conn: Option<u64>, database: Option<String>, sql: Option<String>, number: u64) -> Self {
        Self {
            conn,
            database,
            sql: sql.unwrap_or_default(),
            file: None,
            saved: None,
            clean_sql: None,
            last_run_sql: String::new(),
            run_on: None,
            results: vec![],
            active_result: usize::MAX,
            messages: vec![],
            running: false,
            elapsed: None,
            selection: None,
            selected_row: None,
            number,
            editor_height: 240.0,
            completion: Default::default(),
            fix_request: None,
        }
    }

    pub fn title(&self, session: &Session) -> String {
        if let Some(q) = &self.saved {
            return q.name.clone();
        }
        if let Some(name) = self.file.as_ref().and_then(|f| f.file_name()) {
            return name.to_string_lossy().into_owned();
        }
        match self.conn.and_then(|c| session.conn(c)) {
            Some(c) => format!("Query {} · {}", self.number, c.cfg.name),
            None => format!("Query {}", self.number),
        }
    }

    /// Links the tab to a saved query whose stored SQL is `sql`.
    pub fn mark_saved(&mut self, saved: SavedQuery, sql: String) {
        self.saved = Some(saved);
        self.clean_sql = Some(sql);
        self.file = None;
    }

    /// The tab belongs to a collection and has edits that are not saved yet.
    pub fn is_modified(&self) -> bool {
        self.saved.is_some() && self.clean_sql.as_deref() != Some(self.sql.as_str())
    }

    /// Sequence number used for the default "Query N" name.
    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn is_busy(&self) -> bool {
        self.running
    }

    /// Connection, database the tab's queries run in, and the editor SQL
    /// (what the AI assistant works with).
    pub fn ai_context<'a>(
        &'a self,
        session: &'a Session,
    ) -> (Option<&'a crate::state::ConnState>, Option<String>, &'a str) {
        let conn = self.conn.and_then(|c| session.conn(c));
        let database = conn.and_then(|c| completion::effective_db(c, self.database.as_deref()));
        (conn, database, &self.sql)
    }

    /// Replaces the editor's SQL.
    pub fn replace_sql(&mut self, sql: String) {
        self.sql = sql;
        self.selection = None;
        self.completion.close();
    }

    /// Replaces the editor's SQL and runs it.
    pub fn run_sql(&mut self, sql: String, tab_id: u64, actions: &mut Vec<Action>) {
        self.replace_sql(sql);
        if !self.running {
            self.run_now(tab_id, actions);
        }
    }

    /// Inserts `text` at the editor's cursor (or the end), on its own lines.
    pub fn insert_at_cursor(&mut self, ctx: &egui::Context, tab_id: u64, text: &str) {
        let editor_id = egui::Id::unique(("sql_editor", tab_id));
        use egui::text::{CCursor, CCursorRange};
        let mut state = egui::text_edit::TextEditState::load(ctx, editor_id).unwrap_or_default();
        let len = self.sql.chars().count();
        let (a, b) = match state.cursor.char_range() {
            Some(r) => {
                let (x, y) = (r.primary.index.0.min(len), r.secondary.index.0.min(len));
                (x.min(y), x.max(y))
            }
            None => (len, len),
        };
        let start = self.sql.char_indices().nth(a).map(|(i, _)| i).unwrap_or(self.sql.len());
        let end = self.sql.char_indices().nth(b).map(|(i, _)| i).unwrap_or(self.sql.len());
        let before = &self.sql[..start];
        let mut insert = String::new();
        if !before.is_empty() && !before.ends_with('\n') {
            insert.push('\n');
        }
        insert.push_str(text.trim_end());
        if !self.sql[end..].starts_with('\n') {
            insert.push('\n');
        }
        self.sql.replace_range(start..end, &insert);
        let cursor = a + insert.chars().count();
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
        state.store(ctx, editor_id);
        ctx.memory_mut(|m| m.request_focus(editor_id));
    }

    pub fn on_event(&mut self, slot: Slot, result: Result<Reply, String>) {
        if slot != Slot::Query {
            return;
        }
        self.running = false;
        self.messages.clear();
        self.selected_row = None;
        match result {
            Ok(Reply::Results(sets, elapsed)) => {
                self.elapsed = Some(elapsed);
                for (i, rs) in sets.iter().enumerate() {
                    let msg = match (rs.has_rows(), rs.affected) {
                        (true, _) => format!(
                            "[{}] {} row(s) returned{}",
                            i + 1,
                            rs.rows.len(),
                            if rs.truncated { format!(" (truncated to {MAX_ROWS})") } else { String::new() }
                        ),
                        (false, Some(n)) => format!("[{}] OK, {n} row(s) affected", i + 1),
                        (false, None) => format!("[{}] OK", i + 1),
                    };
                    self.messages.push((false, msg));
                }
                if sets.is_empty() {
                    self.messages.push((false, "Query executed, no statements returned results.".into()));
                }
                self.messages.push((false, format!("Time: {:.3}s", elapsed.as_secs_f64())));
                self.results = sets.into_iter().filter(|r| r.has_rows()).collect();
                self.active_result = if self.results.is_empty() { usize::MAX } else { 0 };
            }
            Ok(_) => {}
            Err(e) => {
                self.results.clear();
                let no_database = e.contains("ERROR 1046");
                self.messages.push((true, e));
                if let Some((dialect, name)) = &self.run_on
                    && let Some((other, evidence)) = quarry_core::foreign_syntax(&self.last_run_sql, *dialect)
                {
                    self.messages.push((
                        true,
                        format!(
                            "This looks like {o} SQL ({evidence}), but this tab runs on \"{name}\" ({d}). \
                             Pick a {o} connection in the toolbar's connection menu.",
                            o = other.label(),
                            d = dialect.label(),
                        ),
                    ));
                }
                if no_database {
                    self.messages.push((
                        true,
                        "Pick a database in the toolbar's database menu (next to the connection), \
                         or write tables as database.table."
                            .into(),
                    ));
                }
                self.active_result = usize::MAX;
            }
        }
    }

    /// Places the cursor at `char_pos` and opens autocomplete (demo/screenshot mode).
    pub fn demo_complete_at(&mut self, ctx: &egui::Context, tab_id: u64, char_pos: usize) {
        use egui::text::{CCursor, CCursorRange};
        let id = egui::Id::unique(("sql_editor", tab_id));
        let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(char_pos))));
        state.store(ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
        self.completion.open_forced();
    }

    /// Comments / uncomments the cursor's line or the selected lines, keeping
    /// the selection on the same text.
    fn toggle_comment(&mut self, ctx: &egui::Context, editor_id: egui::Id) {
        use egui::text::{CCursor, CCursorRange};
        let mut state = egui::text_edit::TextEditState::load(ctx, editor_id).unwrap_or_default();
        let end = self.sql.chars().count();
        let (a, b) = state.cursor.char_range().map(|r| (r.secondary.index.0, r.primary.index.0)).unwrap_or((end, end));
        let edited = quarry_core::editing::toggle_line_comment(&self.sql, a, b);
        self.sql = edited.text;
        // Keep the selection's direction: `primary` is the end that moves.
        let (anchor, head) = if a <= b { (edited.start, edited.end) } else { (edited.end, edited.start) };
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(anchor), CCursor::new(head))));
        state.store(ctx, editor_id);
        self.completion.close();
    }

    /// Runs the editor content (or selection) immediately.
    pub fn run_now(&mut self, tab_id: u64, actions: &mut Vec<Action>) {
        let Some(conn) = self.conn else {
            self.messages = vec![(true, "Select a connection first.".into())];
            self.active_result = usize::MAX;
            return;
        };
        let sql = match self.selection {
            Some((a, b)) if b > a => self.sql.chars().skip(a).take(b - a).collect::<String>(),
            _ => self.sql.clone(),
        };
        if sql.trim().is_empty() {
            return;
        }
        self.running = true;
        self.last_run_sql = sql.clone();
        actions.push(Action::Request {
            conn,
            target: Target::Tab { tab: tab_id, slot: Slot::Query },
            req: Request::Execute { database: self.database.clone(), sql },
        });
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, tab_id: u64, session: &Session, actions: &mut Vec<Action>) {
        // Shortcuts must be consumed before the editor sees Enter.
        let run_pressed = ui.input_mut(|i| i.consume_shortcut(&RUN) || i.consume_key(Modifiers::NONE, Key::F5));
        if run_pressed && !self.running {
            self.run_now(tab_id, actions);
        }
        // Check Save As first: ⌘S would also match ⌘⇧S.
        if ui.input_mut(|i| i.consume_shortcut(&SAVE_AS)) {
            actions.push(Action::SaveQuery { tab: tab_id, save_as: true });
        } else if ui.input_mut(|i| i.consume_shortcut(&SAVE)) {
            actions.push(Action::SaveQuery { tab: tab_id, save_as: false });
        }
        // Autocomplete: navigation keys first, then insert an accepted suggestion.
        let editor_id = egui::Id::unique(("sql_editor", tab_id));
        if ui.memory(|m| m.has_focus(editor_id)) && ui.input_mut(|i| i.consume_shortcut(&TOGGLE_COMMENT)) {
            self.toggle_comment(ui.ctx(), editor_id);
        }
        if let Some(error) = self.fix_request.take() {
            actions.push(Action::AiFix(error));
        }
        self.completion.handle_keys(ui);
        self.completion.apply_pending(ui.ctx(), editor_id, &mut self.sql);
        let conn = self.conn.and_then(|c| session.conn(c));
        let database = self.database.clone();
        if self.run_on.as_ref().map(|(_, n)| n.as_str()) != conn.map(|c| c.cfg.name.as_str())
            || self.run_on.as_ref().map(|(d, _)| *d) != conn.map(|c| c.dialect())
        {
            self.run_on = conn.map(|c| (c.dialect(), c.cfg.name.clone()));
        }

        self.toolbar(ui, tab_id, session, actions);
        ui.add_space(8.0);

        let p = theme::palette(ui);
        // Editor with a draggable splitter below it.
        let max_h = (ui.available_height() - 140.0).max(80.0);
        self.editor_height = self.editor_height.clamp(80.0, max_h);
        editor_frame(ui, editor_id).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("qscroll", tab_id))
                .auto_shrink([false, false])
                .min_scrolled_height(self.editor_height)
                .max_height(self.editor_height)
                .show(ui, |ui| {
                    let out = sql_editor(ui, editor_id, &mut self.sql, self.editor_height, true, true);
                    self.selection = out.cursor_range.and_then(|r| {
                        let range = r.as_sorted_char_range();
                        (range.end.0 > range.start.0).then_some((range.start.0, range.end.0))
                    });
                    self.completion.update(ui, &out, &self.sql, conn, database.as_deref(), actions);
                    self.completion.show_popup(ui, &out, editor_id);
                });
        });
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::drag());
        let resp = resp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
        if resp.dragged() {
            self.editor_height += resp.drag_delta().y;
        }
        let handle_color = if resp.hovered() || resp.dragged() { p.accent } else { p.border };
        ui.painter().line_segment(
            [egui::pos2(rect.center().x - 18.0, rect.center().y), egui::pos2(rect.center().x + 18.0, rect.center().y)],
            Stroke::new(3.0, handle_color),
        );
        self.results_ui(ui, tab_id);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, tab_id: u64, session: &Session, actions: &mut Vec<Action>) {
        let p = theme::palette(ui);
        // Leave room for Run (≈90) and the four icon buttons (≈145) on the right.
        let combo_w = ((ui.available_width() - 265.0) / 2.0).clamp(96.0, 200.0);
        ui.horizontal(|ui| {
            // Run button first: the primary action.
            let run_label = if self.selection.is_some() { "Run Selection" } else { "Run" };
            let run = theme::primary_button(ui, theme::il(ic::PLAY, run_label), !self.running && self.conn.is_some())
                .on_hover_text(format!("{} or F5 · runs the selection if text is selected", theme::key("Enter")));
            if run.clicked() {
                self.run_now(tab_id, actions);
            }
            if self.running {
                ui.add(egui::Spinner::new().size(14.0));
            }
            ui.add_space(6.0);

            // Connection + database pickers
            let conn_text = match self.conn.and_then(|c| session.conn(c)) {
                Some(c) => RichText::new(theme::il(theme::kind_icon(c.cfg.kind), &c.cfg.name)),
                None => RichText::new(theme::il(ic::PLUGS, "Select connection")).color(p.muted),
            };
            let prev_conn = self.conn;
            theme::combo(("qconn", tab_id)).selected_text(conn_text).truncate().width(combo_w).show_ui(ui, |ui| {
                crate::ui::theme::prepare_menu(ui);
                for c in &session.conns {
                    let label = (
                        RichText::new(theme::kind_icon(c.cfg.kind)).color(theme::kind_color(c.cfg.kind)),
                        RichText::new(&c.cfg.name),
                    );
                    if ui.add(egui::Button::selectable(self.conn == Some(c.cfg.id), label)).clicked() {
                        self.conn = Some(c.cfg.id);
                    }
                }
            });
            if self.conn != prev_conn {
                self.database = None;
            }

            if let Some(conn) = self.conn.and_then(|c| session.conn(c)) {
                if conn.databases.needs_load() {
                    actions.push(Action::Request {
                        conn: conn.cfg.id,
                        target: Target::Databases,
                        req: Request::Databases,
                    });
                }
                // MySQL without a default database: unqualified tables cannot
                // resolve until one is picked, so say so instead of "default".
                let none_selected = self.database.is_none() && conn.cfg.database.is_empty();
                let label = match &self.database {
                    Some(d) => RichText::new(theme::il(ic::DATABASE, d)),
                    None if none_selected && conn.cfg.kind == quarry_core::DbKind::MySql => {
                        RichText::new(theme::il(ic::DATABASE, "Select database")).color(p.warning)
                    }
                    None if conn.cfg.database.is_empty() => RichText::new(theme::il(ic::DATABASE, "default")),
                    None => RichText::new(theme::il(ic::DATABASE, &conn.cfg.database)),
                };
                theme::combo(("qdb", tab_id)).selected_text(label).truncate().width(combo_w).show_ui(ui, |ui| {
                    crate::ui::theme::prepare_menu(ui);
                    if matches!(conn.databases, Lazy::Loading) {
                        ui.add(egui::Spinner::new().size(12.0));
                    }
                    for d in conn.database_names() {
                        ui.selectable_value(&mut self.database, Some(d.clone()), d);
                    }
                });
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, ic::EXPORT, "Export as .sql file", true).clicked() {
                    self.save_file(actions);
                }
                let save_tip = match &self.saved {
                    Some(q) => format!("Save to {} ({})", q.breadcrumb(), theme::key("S")),
                    None => format!("Save to a collection ({})", theme::key("S")),
                };
                let save = theme::icon_button(ui, ic::FLOPPY_DISK, &save_tip, true);
                if save.clicked() {
                    actions.push(Action::SaveQuery { tab: tab_id, save_as: false });
                }
                save.quarry_menu(|ui| {
                    if theme::menu_item(ui, ic::FLOPPY_DISK, "Save") {
                        actions.push(Action::SaveQuery { tab: tab_id, save_as: false });
                        ui.close();
                    }
                    if theme::menu_item(ui, ic::FOLDER_SIMPLE_PLUS, "Save As…") {
                        actions.push(Action::SaveQuery { tab: tab_id, save_as: true });
                        ui.close();
                    }
                });
                if theme::icon_button(ui, ic::FOLDER_OPEN, "Open .sql file", true).clicked() {
                    self.open_file(actions);
                }
                if theme::icon_button(ui, ic::BROOM, "Clear editor", true).clicked() {
                    self.sql.clear();
                }
            });
        });
    }

    fn open_file(&mut self, actions: &mut Vec<Action>) {
        if let Some(path) = rfd::FileDialog::new().add_filter("SQL", &["sql", "txt"]).pick_file() {
            match std::fs::read_to_string(&path) {
                Ok(s) => {
                    self.sql = s;
                    self.file = Some(path);
                    self.saved = None;
                    self.clean_sql = None;
                }
                Err(e) => actions.push(Action::Status(format!("Open failed: {e}"))),
            }
        }
    }

    fn save_file(&mut self, actions: &mut Vec<Action>) {
        let name = self
            .file
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("query{}.sql", self.number));
        if let Some(path) = rfd::FileDialog::new().add_filter("SQL", &["sql"]).set_file_name(name).save_file() {
            match std::fs::write(&path, &self.sql) {
                Ok(_) => {
                    actions.push(Action::Status(format!("Saved {}", path.display())));
                    self.file = Some(path);
                }
                Err(e) => actions.push(Action::Status(format!("Save failed: {e}"))),
            }
        }
    }

    fn results_ui(&mut self, ui: &mut egui::Ui, tab_id: u64) {
        let p = theme::palette(ui);
        let narrow = ui.available_width() < 620.0;
        ui.horizontal(|ui| {
            // Result tabs as a segmented control.
            let mut options: Vec<(usize, &str, String)> =
                (0..self.results.len()).map(|i| (i, ic::TABLE, format!("Result {}", i + 1))).collect();
            let has_err = self.messages.iter().any(|(e, _)| *e);
            options.push((usize::MAX, if has_err { ic::WARNING_CIRCLE } else { ic::CHAT_TEXT }, "Messages".into()));
            let opts: Vec<(usize, &str, &str)> = options.iter().map(|(v, i, l)| (*v, *i, l.as_str())).collect();
            theme::segmented(ui, &mut self.active_result, &opts);

            if let Some(rs) = self.results.get(self.active_result) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::tool_button_fit(ui, ic::DOWNLOAD_SIMPLE, "Export CSV", true, narrow).clicked()
                        && let Some(res) = grid::export_csv("result", &rs.columns, &rs.rows)
                    {
                        let (err, msg) = match res {
                            Ok(m) => (false, m),
                            Err(e) => (true, e),
                        };
                        self.messages.push((err, msg));
                    }
                    if let Some(t) = self.elapsed.filter(|_| !narrow) {
                        theme::badge(ui, &format!("{} {:.3}s", ic::TIMER, t.as_secs_f64()), p.muted);
                    }
                    let mut info = format!("{} rows", rs.rows.len());
                    if rs.truncated {
                        info.push_str(&format!(" · limited to {MAX_ROWS}"));
                    }
                    theme::badge(ui, &info, p.accent);
                });
            }
        });
        ui.add_space(6.0);

        if self.running {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.add(egui::Spinner::new().size(22.0));
                ui.label(RichText::new("Executing…").color(p.muted));
            });
            return;
        }

        match self.results.get(self.active_result) {
            Some(rs) => {
                let selected = self.selected_row;
                let out = grid::grid(
                    ui,
                    GridSpec {
                        id_salt: egui::Id::unique(("qgrid", tab_id, self.active_result)),
                        columns: &rs.columns,
                        nrows: rs.rows.len(),
                        header_suffix: &|_| String::new(),
                        row_marker: &|r| RichText::new((r + 1).to_string()).weak(),
                        row_selected: &|r| selected == Some(r),
                        clickable: true,
                        sortable: false,
                    },
                    |ui, r, c| {
                        let row = &rs.rows[r];
                        let resp = grid::value_label(ui, &row[c], false);
                        if let Some(v) = &row[c]
                            && (v.len() > 40 || v.contains('\n'))
                        {
                            resp.clone().on_hover_text(v.chars().take(2000).collect::<String>());
                        }
                        resp.quarry_menu(|ui| grid::copy_menu(ui, &row[c], row, &rs.columns));
                    },
                );
                if let Some(r) = out.row_clicked {
                    self.selected_row = Some(r);
                }
            }
            None => {
                egui::ScrollArea::vertical().id_salt(("qmsg", tab_id)).auto_shrink([false, false]).show(ui, |ui| {
                    if self.messages.is_empty() {
                        ui.add_space(30.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(ic::LIGHTNING).size(30.0).color(p.muted));
                            ui.label(
                                RichText::new(format!("Write a query and press Run  ({})", theme::key("Enter")))
                                    .color(p.muted),
                            );
                        });
                    }
                    let first_error = self.messages.iter().position(|(e, _)| *e);
                    for (i, (is_err, m)) in self.messages.iter().enumerate() {
                        if *is_err {
                            theme::error_banner(ui, m);
                            if Some(i) == first_error {
                                let fix = egui::Button::new((
                                    RichText::new(ic::SPARKLE).color(p.accent),
                                    RichText::new("Fix with AI"),
                                ));
                                if ui.add(fix).on_hover_text("Ask the AI assistant what went wrong").clicked() {
                                    self.fix_request = Some(m.clone());
                                }
                                ui.add_space(4.0);
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(ic::CHECK).color(p.success));
                                ui.add(egui::Label::new(RichText::new(m).monospace()).selectable(true));
                            });
                        }
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Pos2, RawInput, Rect};

    /// ⌘/ (Ctrl+/) in the focused editor comments the cursor line; again uncomments it.
    #[test]
    fn cmd_slash_toggles_comment_on_cursor_line() {
        let ctx = egui::Context::default();
        let session = Session::new(ctx.clone(), vec![]);
        let mut tab = QueryTab::new(None, None, Some("SELECT 1;\nSELECT 2;".into()), 1);
        let tab_id = 7;
        let editor_id = egui::Id::unique(("sql_editor", tab_id));
        let slash = Event::Key {
            key: Key::Slash,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        let frame = |events: Vec<Event>, tab: &mut QueryTab| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut actions = vec![];
            let mut out = ctx.run_ui(input, |ui| tab.ui(ui, tab_id, &session, &mut actions));
            out.textures_delta.clear();
        };

        frame(vec![], &mut tab);
        // Focus the editor with the cursor on line 2.
        let mut state = egui::text_edit::TextEditState::load(&ctx, editor_id).unwrap_or_default();
        let at = egui::text::CCursor::new(12);
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(at)));
        state.store(&ctx, editor_id);
        ctx.memory_mut(|m| m.request_focus(editor_id));
        frame(vec![], &mut tab);

        frame(vec![slash.clone()], &mut tab);
        assert_eq!(tab.sql, "SELECT 1;\n-- SELECT 2;");
        frame(vec![slash], &mut tab);
        assert_eq!(tab.sql, "SELECT 1;\nSELECT 2;");
    }
}
