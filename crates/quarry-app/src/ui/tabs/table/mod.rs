//! Table viewer tab: paged data grid with inline editing, plus structure and
//! DDL views. Submodules hold each view; pending edits are tracked by
//! [`quarry_core::ChangeSet`].

mod data;
mod ddl;
mod structure;

use crate::state::{Action, Lazy, Slot, TableMode, Target};
use crate::ui::theme::{self, ic};
use eframe::egui::{self, RichText};
use quarry_core::{Cell, ChangeSet, ColumnInfo, Dialect, Reply, Request, ResultSet, RowId, TableRef, pk_indices};

struct Editing {
    row: RowId,
    col: usize,
    buf: String,
    focus_set: bool,
}

enum CellEvent {
    StartEdit(RowId, usize),
    Commit(RowId, usize, Cell),
    Cancel,
    Select(RowId),
    SetNull(RowId, usize),
    SetDefault(usize, usize),
    ToggleDelete(RowId),
}

const PAGE_SIZES: [usize; 5] = [50, 100, 200, 500, 1000];

pub struct TableTab {
    pub conn: u64,
    pub table: TableRef,
    pub mode: TableMode,
    dialect: Dialect,
    columns: Lazy<Vec<ColumnInfo>>,
    ddl: Lazy<String>,
    data: Option<ResultSet>,
    loading: bool,
    error: Option<String>,
    info: Option<String>,
    total: Option<u64>,
    page: usize,
    page_size: usize,
    filter: String,
    applied_filter: String,
    sort: Option<(String, bool)>, // (column, ascending)
    last_sql: String,
    changes: ChangeSet,
    editing: Option<Editing>,
    selected: Option<RowId>,
    saving: bool,
    started: bool,
}

impl TableTab {
    pub fn new(conn: u64, table: TableRef, mode: TableMode, dialect: Dialect) -> Self {
        Self {
            conn,
            table,
            mode,
            dialect,
            columns: Lazy::NotLoaded,
            ddl: Lazy::NotLoaded,
            data: None,
            loading: false,
            error: None,
            info: None,
            total: None,
            page: 0,
            page_size: 100,
            filter: String::new(),
            applied_filter: String::new(),
            sort: None,
            last_sql: String::new(),
            changes: ChangeSet::default(),
            editing: None,
            selected: None,
            saving: false,
            started: false,
        }
    }

    pub fn title(&self) -> String {
        self.table.name.clone()
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.saving
    }

    pub fn pending_count(&self) -> usize {
        self.changes.len()
    }

    fn target(&self, tab: u64, slot: Slot) -> Target {
        Target::Tab { tab, slot }
    }

    fn database(&self) -> Option<String> {
        Some(self.table.database.clone())
    }

    fn where_sql(&self) -> String {
        let f = self.applied_filter.trim();
        if f.is_empty() { String::new() } else { format!(" WHERE {f}") }
    }

    fn load_data(&mut self, tab: u64, actions: &mut Vec<Action>) {
        let d = self.dialect;
        let mut sql = format!("SELECT * FROM {}{}", d.qualified(&self.table), self.where_sql());
        if let Some((col, asc)) = &self.sort {
            sql.push_str(&format!(" ORDER BY {} {}", d.quote_ident(col), if *asc { "ASC" } else { "DESC" }));
        }
        sql.push_str(&format!(" LIMIT {} OFFSET {}", self.page_size, self.page * self.page_size));
        self.last_sql = sql.clone();
        self.loading = true;
        self.error = None;
        actions.push(Action::Request {
            conn: self.conn,
            target: self.target(tab, Slot::Data),
            req: Request::Execute { database: self.database(), sql },
        });
        let count_sql = format!("SELECT COUNT(*) FROM {}{}", d.qualified(&self.table), self.where_sql());
        actions.push(Action::Request {
            conn: self.conn,
            target: self.target(tab, Slot::Count),
            req: Request::Execute { database: self.database(), sql: count_sql },
        });
    }

    fn load_columns(&mut self, tab: u64, actions: &mut Vec<Action>) {
        self.columns = Lazy::Loading;
        actions.push(Action::Request {
            conn: self.conn,
            target: self.target(tab, Slot::Columns),
            req: Request::Columns { table: self.table.clone() },
        });
    }

    fn discard(&mut self) {
        self.changes.clear();
        self.editing = None;
    }

    pub fn on_event(&mut self, slot: Slot, result: Result<Reply, String>, tab: u64, actions: &mut Vec<Action>) {
        match (slot, result) {
            (Slot::Data, Ok(Reply::Results(sets, elapsed))) => {
                self.loading = false;
                self.data = sets.into_iter().find(|r| r.has_rows()).or(Some(ResultSet::default()));
                self.info = Some(format!("Loaded in {:.3}s", elapsed.as_secs_f64()));
                self.selected = None;
            }
            (Slot::Count, Ok(Reply::Results(sets, _))) => {
                self.total = sets
                    .first()
                    .and_then(|r| r.rows.first())
                    .and_then(|row| row.first().cloned().flatten())
                    .and_then(|s| s.parse().ok());
            }
            (Slot::Columns, Ok(Reply::Columns(cols))) => self.columns = Lazy::Loaded(cols),
            (Slot::Columns, Err(e)) => self.columns = Lazy::Failed(e),
            (Slot::Ddl, Ok(Reply::Ddl(s))) => self.ddl = Lazy::Loaded(s),
            (Slot::Ddl, Err(e)) => self.ddl = Lazy::Failed(e),
            (Slot::Save, Ok(Reply::TransactionDone(n, t))) => {
                self.saving = false;
                self.discard();
                self.info = Some(format!("Saved: {n} row(s) affected in {:.3}s", t.as_secs_f64()));
                actions.push(Action::Status(format!("{}: changes saved", self.table.name)));
                self.load_data(tab, actions);
            }
            (Slot::Save, Err(e)) => {
                self.saving = false;
                self.error = Some(format!("Save failed (rolled back): {e}"));
            }
            (Slot::Data, Err(e)) => {
                self.loading = false;
                self.error = Some(e);
            }
            (Slot::Count, Err(_)) => self.total = None,
            _ => {}
        }
    }

    // ----- Editing helpers ---------------------------------------------------
    /// Opens the cell editor with `text` (demo/screenshot mode).
    pub fn demo_edit_cell(&mut self, row: usize, col: usize, text: &str) {
        if self.data.as_ref().is_some_and(|d| row < d.rows.len()) {
            self.apply_events(vec![CellEvent::StartEdit(RowId::Existing(row), col)]);
            if let Some(ed) = &mut self.editing {
                ed.buf = text.to_string();
            }
        }
    }

    /// Stages an edit, a deletion and a new row (demo/screenshot mode).
    pub fn demo_stage_edits(&mut self) {
        let Some(data) = &self.data else { return };
        if data.rows.len() < 3 {
            return;
        }
        let ncols = data.columns.len();
        self.set_value(RowId::Existing(1), 1, Some("Robert Chen".into()));
        self.set_value(RowId::Existing(3), 2, None);
        self.changes.toggle_delete(RowId::Existing(2));
        let new = self.changes.add_row(ncols);
        self.set_value(new, 1, Some("New Customer".into()));
        self.selected = Some(new);
    }

    // ----- Editing (delegates to quarry_core::ChangeSet) ----------------------

    fn column_infos(&self) -> &[ColumnInfo] {
        match &self.columns {
            Lazy::Loaded(c) => c,
            _ => &[],
        }
    }

    fn pk_indices(&self) -> Option<Vec<usize>> {
        pk_indices(self.column_infos(), self.data.as_ref()?)
    }

    fn can_edit_existing(&self) -> bool {
        self.pk_indices().is_some()
    }

    fn can_insert(&self) -> bool {
        matches!(self.columns, Lazy::Loaded(_)) && self.data.is_some()
    }

    pub fn build_statements(&self) -> Result<Vec<String>, String> {
        let data = self.data.as_ref().ok_or("no data loaded")?;
        self.changes.build_statements(self.dialect, &self.table, data, self.pk_indices().as_deref())
    }

    fn save(&mut self, tab: u64, actions: &mut Vec<Action>) {
        match self.build_statements() {
            Ok(stmts) if stmts.is_empty() => {}
            Ok(stmts) => {
                self.saving = true;
                self.error = None;
                actions.push(Action::Request {
                    conn: self.conn,
                    target: self.target(tab, Slot::Save),
                    req: Request::Transaction { database: self.database(), stmts },
                });
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn apply_events(&mut self, events: Vec<CellEvent>) {
        for ev in events {
            match ev {
                CellEvent::Select(r) => self.selected = Some(r),
                CellEvent::Cancel => self.editing = None,
                CellEvent::StartEdit(row, col) => {
                    let current = self.display_value(row, col).0.flatten();
                    self.editing = Some(Editing { row, col, buf: current.unwrap_or_default(), focus_set: false });
                    self.selected = Some(row);
                }
                CellEvent::Commit(row, col, value) => {
                    self.editing = None;
                    self.set_value(row, col, value);
                }
                CellEvent::SetNull(row, col) => self.set_value(row, col, None),
                CellEvent::SetDefault(i, col) => self.changes.set_default(i, col),
                CellEvent::ToggleDelete(row) => {
                    self.changes.toggle_delete(row);
                    if matches!(row, RowId::New(_)) {
                        self.selected = None;
                    }
                }
            }
        }
    }

    fn set_value(&mut self, row: RowId, col: usize, value: Cell) {
        if let Some(data) = &self.data {
            self.changes.set_value(data, row, col, value);
        }
    }

    /// (value, modified). Outer `None` means "column default" (new rows only).
    fn display_value(&self, row: RowId, col: usize) -> (Option<Cell>, bool) {
        match &self.data {
            Some(data) => self.changes.value(data, row, col),
            None => (None, false),
        }
    }

    // ----- UI -----------------------------------------------------------------

    pub fn ui(&mut self, ui: &mut egui::Ui, tab: u64, actions: &mut Vec<Action>) {
        if !self.started {
            self.started = true;
            self.load_columns(tab, actions);
            self.load_data(tab, actions);
        }
        let p = theme::palette(ui);

        ui.horizontal(|ui| {
            // Breadcrumb
            ui.label(RichText::new(ic::TABLE).size(18.0).color(p.table_icon));
            ui.label(RichText::new(&self.table.name).size(16.0).strong());
            let mut path = vec![self.table.database.clone()];
            if let Some(s) = &self.table.schema {
                path.push(s.clone());
            }
            ui.label(RichText::new(path.join(" / ")).color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::segmented(
                    ui,
                    &mut self.mode,
                    &[
                        (TableMode::Data, ic::ROWS, "Data"),
                        (TableMode::Structure, ic::LIST_BULLETS, "Structure"),
                        (TableMode::Ddl, ic::CODE, "DDL"),
                    ],
                );
            });
        });
        ui.add_space(8.0);

        match self.mode {
            TableMode::Data => self.data_ui(ui, tab, actions),
            TableMode::Structure => self.structure_ui(ui, tab, actions),
            TableMode::Ddl => self.ddl_ui(ui, tab, actions),
        }
    }
}
