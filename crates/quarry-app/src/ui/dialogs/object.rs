//! Small dialogs for database objects: new database / schema, rename and
//! duplicate table. Each shows a live SQL preview of what will run.

use crate::state::Refresh;
use crate::ui::theme::{self, ic};
use eframe::egui::{self, CornerRadius, Key, Margin, RichText, Stroke};
use quarry_core::ddl::{self, DatabaseOptions};
use quarry_core::{Dialect, TableRef};

#[derive(Clone, Debug)]
pub enum ObjectKind {
    NewDatabase { conn: u64, dialect: Dialect },
    NewSchema { conn: u64, db: String },
    RenameTable { conn: u64, table: TableRef, dialect: Dialect },
    DuplicateTable { conn: u64, table: TableRef, dialect: Dialect },
}

/// What to execute when the dialog is confirmed.
pub struct Submit {
    pub conn: u64,
    pub database: Option<String>,
    pub sql: String,
    pub refresh: Refresh,
    pub what: String,
}

pub enum ObjectResult {
    None,
    Cancel,
    Submit(Submit),
}

pub struct ObjectDialog {
    kind: ObjectKind,
    name: String,
    opts: DatabaseOptions,
    with_data: bool,
    focus_set: bool,
}

const MYSQL_CHARSETS: [&str; 4] = ["utf8mb4", "utf8mb3", "latin1", "ascii"];

impl ObjectDialog {
    pub fn new(kind: ObjectKind) -> Self {
        let name = match &kind {
            ObjectKind::RenameTable { table, .. } => table.name.clone(),
            ObjectKind::DuplicateTable { table, .. } => format!("{}_copy", table.name),
            _ => String::new(),
        };
        let opts = match &kind {
            ObjectKind::NewDatabase { dialect: Dialect::MySql, .. } => DatabaseOptions {
                charset: "utf8mb4".into(),
                collation: "utf8mb4_unicode_ci".into(),
                ..Default::default()
            },
            _ => DatabaseOptions::default(),
        };
        Self { kind, name, opts, with_data: true, focus_set: false }
    }

    fn texts(&self) -> (&'static str, &'static str, String, &'static str) {
        // (icon, title, subtitle, button)
        match &self.kind {
            ObjectKind::NewDatabase { .. } => {
                (ic::DATABASE, "New Database", "Create an empty database".into(), "Create")
            }
            ObjectKind::NewSchema { db, .. } => {
                (ic::FOLDER_SIMPLE_PLUS, "New Schema", format!("In database {db}"), "Create")
            }
            ObjectKind::RenameTable { table, .. } => {
                (ic::TEXT_T, "Rename Table", format!("Rename \"{}\"", table.name), "Rename")
            }
            ObjectKind::DuplicateTable { table, .. } => {
                (ic::COPY_SIMPLE, "Duplicate Table", format!("Copy \"{}\" to a new table", table.name), "Duplicate")
            }
        }
    }

    fn submit(&self) -> Result<Submit, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Enter a name".into());
        }
        Ok(match &self.kind {
            ObjectKind::NewDatabase { conn, dialect } => Submit {
                conn: *conn,
                database: None,
                sql: ddl::create_database(*dialect, name, &self.opts)?,
                refresh: Refresh::Databases,
                what: format!("Create database {name}"),
            },
            ObjectKind::NewSchema { conn, db } => Submit {
                conn: *conn,
                database: Some(db.clone()),
                sql: ddl::create_schema(Dialect::Postgres, name)?,
                refresh: Refresh::Schemas { db: db.clone() },
                what: format!("Create schema {name}"),
            },
            ObjectKind::RenameTable { conn, table, dialect } => {
                if name == table.name {
                    return Err("Enter a different name".into());
                }
                Submit {
                    conn: *conn,
                    database: Some(table.database.clone()),
                    sql: ddl::rename_table(*dialect, table, name),
                    refresh: Refresh::Tables { db: table.database.clone(), schema: table.schema.clone() },
                    what: format!("Rename {} → {name}", table.name),
                }
            }
            ObjectKind::DuplicateTable { conn, table, dialect } => Submit {
                conn: *conn,
                database: Some(table.database.clone()),
                sql: ddl::duplicate_table(*dialect, table, name, self.with_data),
                refresh: Refresh::Tables { db: table.database.clone(), schema: table.schema.clone() },
                what: format!("Duplicate {} → {name}", table.name),
            },
        })
    }

    pub fn show(&mut self, ctx: &egui::Context) -> ObjectResult {
        let mut result = ObjectResult::None;
        let (icon, title, subtitle, button) = self.texts();
        let preview = self.submit();
        let modal =
            egui::Modal::new(egui::Id::unique("object_dialog")).frame(theme::dialog_frame(ctx)).show(ctx, |ui| {
                let p = theme::palette(ui);
                ui.set_width(460.0);
                // Labels and captions stay on one line; the SQL preview wraps explicitly.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon).size(22.0).color(p.accent));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).size(18.0).strong());
                        ui.label(RichText::new(subtitle).small().color(p.muted));
                    });
                });
                ui.add_space(14.0);

                let mut enter = false;
                egui::Grid::new("object_form").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                    ui.label(RichText::new("Name").color(p.muted));
                    let r = ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(320.0));
                    if !self.focus_set {
                        r.request_focus();
                        self.focus_set = true;
                    }
                    enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.end_row();

                    match &self.kind {
                        ObjectKind::NewDatabase { dialect: Dialect::MySql, .. } => {
                            ui.label(RichText::new("Character set").color(p.muted));
                            theme::combo("db_charset").selected_text(self.opts.charset.clone()).width(160.0).show_ui(
                                ui,
                                |ui| {
                                    crate::ui::theme::prepare_menu(ui);
                                    for cs in MYSQL_CHARSETS {
                                        ui.selectable_value(&mut self.opts.charset, cs.to_string(), cs);
                                    }
                                },
                            );
                            ui.end_row();
                            ui.label(RichText::new("Collation").color(p.muted));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.opts.collation)
                                    .hint_text("server default")
                                    .desired_width(320.0),
                            );
                            ui.end_row();
                        }
                        ObjectKind::NewDatabase { dialect: Dialect::Postgres, .. } => {
                            ui.label(RichText::new("Owner").color(p.muted));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.opts.owner)
                                    .hint_text("current user")
                                    .desired_width(320.0),
                            );
                            ui.end_row();
                        }
                        ObjectKind::DuplicateTable { .. } => {
                            ui.label(RichText::new("Copy").color(p.muted));
                            ui.checkbox(&mut self.with_data, "Structure and data");
                            ui.end_row();
                        }
                        _ => {}
                    }
                });

                // SQL preview
                ui.add_space(12.0);
                theme::section_label(ui, "SQL preview");
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match &preview {
                            Ok(s) => {
                                ui.add(egui::Label::new(RichText::new(&s.sql).monospace()).wrap().selectable(true))
                            }
                            Err(e) => ui.label(RichText::new(e).color(p.muted)),
                        };
                    });

                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::dialog_buttons(ui);
                    let ok = theme::primary_button(ui, button, preview.is_ok());
                    if (ok.clicked() || enter)
                        && let Ok(s) = self.submit()
                    {
                        result = ObjectResult::Submit(s);
                    }
                    if ui.button("Cancel").clicked() {
                        result = ObjectResult::Cancel;
                    }
                });
            });
        if modal.should_close() && matches!(result, ObjectResult::None) {
            result = ObjectResult::Cancel;
        }
        result
    }
}
