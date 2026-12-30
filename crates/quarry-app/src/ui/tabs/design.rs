//! Table designer: create a new table or alter an existing one.
//!
//! The SQL comes from [`quarry_core::ddl`]: `CREATE TABLE` for new tables,
//! or the `ALTER TABLE` statements that turn the original columns into the
//! edited ones. A live preview shows exactly what Save will run.

use crate::state::{Action, Slot, Target};
use crate::ui::theme::{self, ic};
use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};
use egui_extras::{Column, TableBuilder};
use quarry_core::ddl::{self, ColumnDef, DesignColumn};
use quarry_core::{ColumnInfo, Dialect, Reply, Request, TableRef};

const ROW_HEIGHT: f32 = 30.0;

pub struct DesignTab {
    pub conn: u64,
    pub database: String,
    pub schema: Option<String>,
    dialect: Dialect,
    /// The table being altered and its columns as loaded; `None` for a new table.
    original: Option<(TableRef, Vec<ColumnInfo>)>,
    /// Existing table still loading its columns.
    loading: Option<TableRef>,
    name: String,
    columns: Vec<DesignColumn>,
    selected: Option<usize>,
    saving: bool,
    error: Option<String>,
    info: Option<String>,
    show_sql: bool,
    started: bool,
}

impl DesignTab {
    pub fn new(conn: u64, database: String, schema: Option<String>, table: Option<String>, dialect: Dialect) -> Self {
        let loading = table.as_ref().map(|name| TableRef {
            database: database.clone(),
            schema: schema.clone(),
            name: name.clone(),
        });
        let columns = if loading.is_some() {
            vec![]
        } else {
            // A new table starts with an auto-increment primary key.
            let int_type = match dialect {
                Dialect::MySql => "INT",
                Dialect::Postgres => "integer",
                Dialect::Sqlite => "INTEGER",
            };
            vec![DesignColumn {
                def: ColumnDef {
                    name: "id".into(),
                    data_type: int_type.into(),
                    not_null: true,
                    primary_key: true,
                    auto_increment: true,
                    default: String::new(),
                },
                original: None,
            }]
        };
        Self {
            conn,
            database,
            schema,
            dialect,
            original: None,
            name: table.unwrap_or_default(),
            loading,
            columns,
            selected: None,
            saving: false,
            error: None,
            info: None,
            show_sql: true,
            started: false,
        }
    }

    fn is_new(&self) -> bool {
        self.original.is_none() && self.loading.is_none()
    }

    /// The existing table this tab designs, if any.
    pub fn table(&self) -> Option<&TableRef> {
        self.original.as_ref().map(|(t, _)| t).or(self.loading.as_ref())
    }

    pub fn title(&self) -> String {
        match self.table() {
            Some(t) => format!("Design · {}", t.name),
            None if self.name.trim().is_empty() => "New Table".into(),
            None => format!("New Table · {}", self.name.trim()),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.saving || self.loading.is_some()
    }

    /// SQL that Save would run (empty = nothing to do).
    fn statements(&self) -> Result<Vec<String>, String> {
        match &self.original {
            None => {
                let table = TableRef {
                    database: self.database.clone(),
                    schema: self.schema.clone(),
                    name: self.name.trim().into(),
                };
                let defs: Vec<ColumnDef> = self.columns.iter().map(|c| c.def.clone()).collect();
                ddl::create_table(self.dialect, &table, &defs).map(|s| vec![s])
            }
            Some((table, original)) => ddl::alter_table(self.dialect, table, original, &self.columns, &self.name),
        }
    }

    pub fn has_unsaved(&self) -> bool {
        if self.loading.is_some() {
            return false;
        }
        match &self.original {
            None => true,
            Some(_) => self.statements().map(|s| !s.is_empty()).unwrap_or(true),
        }
    }

    fn request_columns(&mut self, tab: u64, actions: &mut Vec<Action>) {
        if let Some(table) = &self.loading {
            actions.push(Action::Request {
                conn: self.conn,
                target: Target::Tab { tab, slot: Slot::Columns },
                req: Request::Columns { table: table.clone() },
            });
        }
    }

    pub fn on_event(&mut self, slot: Slot, result: Result<Reply, String>, tab: u64, actions: &mut Vec<Action>) {
        match (slot, result) {
            (Slot::Columns, Ok(Reply::Columns(cols))) => {
                if let Some(table) = self.loading.take() {
                    self.name = table.name.clone();
                    self.columns = cols
                        .iter()
                        .map(|c| DesignColumn { def: ColumnDef::from_info(c), original: Some(c.name.clone()) })
                        .collect();
                    self.original = Some((table, cols));
                }
            }
            (Slot::Columns, Err(e)) => {
                self.loading = None;
                self.error = Some(e);
            }
            (Slot::Save, Ok(_)) => {
                self.saving = false;
                self.error = None;
                let created = self.is_new();
                let name = self.name.trim().to_string();
                self.info = Some(if created { format!("Table \"{name}\" created") } else { "Changes saved".into() });
                actions.push(Action::Status(format!("{}: saved", name)));
                actions.push(Action::RefreshNode {
                    conn: self.conn,
                    db: self.database.clone(),
                    schema: self.schema.clone(),
                });
                // Reload so the designer now edits the saved table.
                self.original = None;
                self.loading = Some(TableRef { database: self.database.clone(), schema: self.schema.clone(), name });
                self.request_columns(tab, actions);
            }
            (Slot::Save, Err(e)) => {
                self.saving = false;
                self.error = Some(format!("Save failed: {e}"));
            }
            _ => {}
        }
    }

    fn save(&mut self, tab: u64, actions: &mut Vec<Action>) {
        match self.statements() {
            Ok(stmts) if stmts.is_empty() => self.info = Some("No changes to save".into()),
            Ok(stmts) => {
                self.saving = true;
                self.error = None;
                self.info = None;
                actions.push(Action::Request {
                    conn: self.conn,
                    target: Target::Tab { tab, slot: Slot::Save },
                    req: Request::Transaction { database: Some(self.database.clone()), stmts },
                });
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Fills in a sample table and presses Create (demo/screenshot mode).
    pub fn demo_create(&mut self, tab: u64, name: &str, actions: &mut Vec<Action>) {
        self.name = name.to_string();
        let mut email = self.new_column();
        email.def.name = "email".into();
        email.def.not_null = true;
        let mut created = self.new_column();
        created.def.name = "created_at".into();
        created.def.data_type =
            if self.dialect == Dialect::Postgres { "timestamptz".into() } else { "TIMESTAMP".into() };
        created.def.default = "CURRENT_TIMESTAMP".into();
        self.columns.extend([email, created]);
        self.save(tab, actions);
    }

    fn new_column(&self) -> DesignColumn {
        let ty = match self.dialect {
            Dialect::MySql => "VARCHAR(255)",
            Dialect::Postgres => "varchar(255)",
            Dialect::Sqlite => "TEXT",
        };
        let n = self.columns.len() + 1;
        DesignColumn {
            def: ColumnDef { name: format!("column_{n}"), data_type: ty.into(), ..Default::default() },
            original: None,
        }
    }

    // ----- UI -----------------------------------------------------------------

    pub fn ui(&mut self, ui: &mut egui::Ui, tab: u64, actions: &mut Vec<Action>) {
        if !self.started {
            self.started = true;
            self.request_columns(tab, actions);
        }
        let p = theme::palette(ui);

        // Header
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic::PENCIL_RULER).size(18.0).color(p.accent));
            ui.label(RichText::new(if self.is_new() { "New Table" } else { "Design Table" }).size(16.0).strong());
            let mut path = vec![self.database.clone()];
            if let Some(s) = &self.schema {
                path.push(s.clone());
            }
            ui.label(RichText::new(path.join(" / ")).color(p.muted));
        });
        ui.add_space(8.0);

        if self.loading.is_some() && self.original.is_none() {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(16.0));
                ui.label(RichText::new("Loading columns…").color(p.muted));
            });
            return;
        }

        self.toolbar(ui, tab, actions);
        ui.add_space(8.0);

        // Table name
        ui.horizontal(|ui| {
            ui.label(RichText::new("Table name").color(p.muted));
            ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("new_table").desired_width(280.0));
        });
        ui.add_space(8.0);

        if let Some(e) = self.error.clone() {
            theme::error_banner(ui, &e);
            ui.add_space(6.0);
        }

        let statements = self.statements();
        let sql_text = match &statements {
            Ok(s) if s.is_empty() => "-- No changes".to_string(),
            Ok(s) => s
                .iter()
                .map(|x| if x.ends_with(';') { x.clone() } else { format!("{x};") })
                .collect::<Vec<_>>()
                .join("\n"),
            Err(e) => format!("-- {e}"),
        };
        if self.show_sql {
            egui::Panel::bottom(("design_sql", tab))
                .resizable(true)
                .default_size(150.0)
                .min_size(70.0)
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    theme::section_label(ui, "SQL preview");
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            egui::ScrollArea::both()
                                .id_salt(("design_sql_scroll", tab))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let mut text = sql_text.clone();
                                    crate::ui::components::sql_editor::sql_editor(
                                        ui,
                                        egui::Id::unique(("design_sql_view", tab)),
                                        &mut text,
                                        0.0,
                                        true,
                                        false,
                                    );
                                });
                        });
                });
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.columns_grid(ui, tab));
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, tab: u64, actions: &mut Vec<Action>) {
        let p = theme::palette(ui);
        let dirty = self.has_unsaved();
        let compact = ui.available_width() < 760.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let label = if self.is_new() { "Create Table" } else { "Save" };
            if theme::primary_button(ui, theme::il(ic::CHECK, label), dirty && !self.saving).clicked() {
                self.save(tab, actions);
            }
            if self.saving {
                ui.add(egui::Spinner::new().size(14.0));
            }
            ui.separator();
            if theme::tool_button_fit(ui, ic::PLUS, "Add Column", true, compact).clicked() {
                let col = self.new_column();
                self.columns.push(col);
                self.selected = Some(self.columns.len() - 1);
            }
            if theme::tool_button_fit(ui, ic::ARROW_ELBOW_DOWN_RIGHT, "Insert", self.selected.is_some(), compact)
                .clicked()
                && let Some(i) = self.selected
            {
                let col = self.new_column();
                self.columns.insert(i, col);
            }
            if theme::tool_button_fit(ui, ic::MINUS, "Delete", self.selected.is_some(), compact).clicked()
                && let Some(i) = self.selected
            {
                self.columns.remove(i);
                self.selected = if self.columns.is_empty() { None } else { Some(i.min(self.columns.len() - 1)) };
            }
            ui.separator();
            let can_up = self.selected.is_some_and(|i| i > 0);
            let can_down = self.selected.is_some_and(|i| i + 1 < self.columns.len());
            if theme::icon_button(ui, ic::ARROW_UP, "Move up", can_up).clicked()
                && let Some(i) = self.selected
            {
                self.columns.swap(i, i - 1);
                self.selected = Some(i - 1);
            }
            if theme::icon_button(ui, ic::ARROW_DOWN, "Move down", can_down).clicked()
                && let Some(i) = self.selected
            {
                self.columns.swap(i, i + 1);
                self.selected = Some(i + 1);
            }
            if let Some(info) = &self.info {
                ui.add_space(8.0);
                ui.label(RichText::new(theme::il(ic::CHECK_CIRCLE, info)).color(p.success));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.show_sql { "Hide SQL" } else { "Show SQL" };
                if theme::tool_button_fit(ui, ic::CODE, label, true, compact).clicked() {
                    self.show_sql = !self.show_sql;
                }
            });
        });
        if !self.is_new() && self.dialect == Dialect::Sqlite {
            ui.add_space(4.0);
            ui.label(
                RichText::new(theme::il(
                    ic::INFO,
                    "SQLite can add, rename and drop columns; other changes need the table recreated.",
                ))
                .small()
                .color(p.muted),
            );
        }
    }

    fn columns_grid(&mut self, ui: &mut egui::Ui, tab: u64) {
        let p = theme::palette(ui);
        let is_new = self.is_new();
        let types = ddl::common_types(self.dialect);
        let headers = ["#", "Name", "Type", "Not Null", "Key", "Auto Inc", "Default", ""];
        let mut remove = None;
        let mut select = None;
        TableBuilder::new(ui)
            .id_salt(("design_grid", tab))
            .striped(true)
            .resizable(true)
            .auto_shrink([false, false])
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(34.0))
            .column(Column::initial(190.0).at_least(90.0).clip(true))
            .column(Column::initial(200.0).at_least(110.0).clip(true))
            .column(Column::exact(72.0))
            .column(Column::exact(52.0))
            .column(Column::exact(72.0))
            .column(Column::remainder().at_least(120.0).clip(true))
            .column(Column::exact(32.0))
            .header(26.0, |mut header| {
                for h in headers {
                    header.col(|ui| {
                        ui.label(RichText::new(h).strong().color(p.muted));
                    });
                }
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, self.columns.len(), |mut row| {
                    let i = row.index();
                    row.set_selected(self.selected == Some(i));
                    let col = &mut self.columns[i];
                    let existing = col.original.is_some();
                    row.col(|ui| {
                        let marker = if existing {
                            RichText::new((i + 1).to_string()).weak()
                        } else {
                            RichText::new(ic::PLUS_CIRCLE).color(p.success)
                        };
                        let r = ui.add(egui::Label::new(marker).selectable(false).sense(egui::Sense::click()));
                        if r.clicked() {
                            select = Some(i);
                        }
                    });
                    row.col(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut col.def.name).desired_width(f32::INFINITY));
                        if r.gained_focus() {
                            select = Some(i);
                        }
                    });
                    row.col(|ui| {
                        let id = egui::Id::unique(("design_type", tab, i));
                        let r = theme::combo_input(ui, id, &mut col.def.data_type, types);
                        if r.gained_focus() {
                            select = Some(i);
                        }
                    });
                    row.col(|ui| {
                        ui.checkbox(&mut col.def.not_null, "");
                    });
                    row.col(|ui| {
                        let r = ui.add_enabled(is_new, egui::Checkbox::without_text(&mut col.def.primary_key));
                        if !is_new {
                            r.on_disabled_hover_text(
                                "Changing the primary key of an existing table isn't supported yet",
                            );
                        }
                    });
                    row.col(|ui| {
                        let r = ui.add_enabled(is_new, egui::Checkbox::without_text(&mut col.def.auto_increment));
                        if !is_new {
                            r.on_disabled_hover_text("Auto-increment can only be set when creating a table");
                        }
                    });
                    row.col(|ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut col.def.default)
                                .hint_text("none")
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY),
                        );
                        if r.gained_focus() {
                            select = Some(i);
                        }
                    });
                    row.col(|ui| {
                        if theme::icon_button(ui, ic::TRASH, "Delete column", true).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            });
        if let Some(i) = select {
            self.selected = Some(i);
        }
        if let Some(i) = remove {
            self.columns.remove(i);
            self.selected = None;
        }
        if self.columns.is_empty() {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No columns yet. Click Add Column to start.").color(p.muted));
            });
        }
    }
}
