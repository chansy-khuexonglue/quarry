//! New / edit connection dialog with "Test Connection".

use crate::ui::theme::{self, ic};
use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};
use quarry_core::{ConnectionConfig, DbKind};
use std::sync::{Arc, Mutex};

pub struct ConnDialog {
    pub cfg: ConnectionConfig,
    pub is_new: bool,
    test_result: Arc<Mutex<Option<Result<(), String>>>>,
    testing: bool,
    message: Option<(bool, String)>, // (ok, text)
}

pub enum DialogResult {
    None,
    Save(ConnectionConfig),
    Cancel,
}

const FIELD_W: f32 = 390.0;

impl ConnDialog {
    pub fn new(cfg: ConnectionConfig, is_new: bool) -> Self {
        Self { cfg, is_new, test_result: Arc::new(Mutex::new(None)), testing: false, message: None }
    }

    fn switch_kind(&mut self, kind: DbKind) {
        let old = ConnectionConfig::new(self.cfg.kind);
        let fresh = ConnectionConfig::new(kind);
        if self.cfg.port == old.port || self.cfg.port == 0 {
            self.cfg.port = fresh.port;
        }
        if self.cfg.user.is_empty() || self.cfg.user == old.user {
            self.cfg.user = fresh.user;
        }
        if self.cfg.database.is_empty() || self.cfg.database == old.database {
            self.cfg.database = fresh.database;
        }
        self.cfg.kind = kind;
        self.message = None;
    }

    pub fn show(&mut self, ctx: &egui::Context) -> DialogResult {
        let mut result = DialogResult::None;
        let modal = egui::Modal::new(egui::Id::unique("conn_dialog")).frame(theme::dialog_frame(ctx)).show(ctx, |ui| {
            ui.set_width(500.0);
            // Labels and captions stay on one line; messages below opt into wrapping.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let p = theme::palette(ui);

            // Header
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if self.is_new { ic::PLUGS_CONNECTED } else { ic::PENCIL_SIMPLE })
                        .size(22.0)
                        .color(p.accent),
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(if self.is_new { "New Connection" } else { "Edit Connection" })
                            .size(18.0)
                            .strong(),
                    );
                    ui.label(RichText::new("Connect to a MySQL, PostgreSQL or SQLite database").small().color(p.muted));
                });
            });
            ui.add_space(12.0);

            // Database type cards
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let w = (ui.available_width() - 20.0) / 3.0;
                for kind in DbKind::ALL {
                    let selected = self.cfg.kind == kind;
                    let color = theme::kind_color(kind);
                    let frame = egui::Frame::new()
                        .fill(if selected { color.gamma_multiply(0.14) } else { ui.visuals().widgets.inactive.bg_fill })
                        .stroke(Stroke::new(if selected { 1.5 } else { 1.0 }, if selected { color } else { p.border }))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 10));
                    let r = frame
                        .show(ui, |ui| {
                            ui.set_width(w - 16.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(theme::kind_icon(kind)).size(24.0).color(color));
                                ui.label(RichText::new(kind.label()).strong().color(if selected {
                                    p.text
                                } else {
                                    p.muted
                                }));
                            });
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.clicked() && !selected {
                        self.switch_kind(kind);
                    }
                }
            });
            ui.add_space(14.0);

            egui::Grid::new("conn_form").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                let label = |ui: &mut egui::Ui, s: &str| {
                    ui.label(RichText::new(s).color(p.muted));
                };
                label(ui, "Name");
                ui.add(egui::TextEdit::singleline(&mut self.cfg.name).hint_text("My database").desired_width(FIELD_W));
                ui.end_row();

                if self.cfg.kind == DbKind::Sqlite {
                    label(ui, "File");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.cfg.file_path)
                                .hint_text("/path/to/database.db")
                                .desired_width(FIELD_W - 82.0),
                        );
                        if theme::icon_button(ui, ic::FOLDER_OPEN, "Browse for an existing file", true).clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("SQLite", &["db", "sqlite", "sqlite3", "db3"])
                                .add_filter("All files", &["*"])
                                .pick_file()
                        {
                            self.cfg.file_path = path.display().to_string();
                        }
                        if theme::icon_button(ui, ic::FILE_PLUS, "Create a new database file", true).clicked()
                            && let Some(path) = rfd::FileDialog::new().set_file_name("database.db").save_file()
                        {
                            self.cfg.file_path = path.display().to_string();
                        }
                    });
                    ui.end_row();
                } else {
                    label(ui, "Host");
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.cfg.host).desired_width(FIELD_W - 90.0));
                        ui.label(RichText::new(":").color(p.muted));
                        ui.add_sized([70.0, 24.0], egui::DragValue::new(&mut self.cfg.port).range(1..=65535));
                    });
                    ui.end_row();
                    label(ui, "User");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.user).desired_width(FIELD_W));
                    ui.end_row();
                    label(ui, "Password");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.password).password(true).desired_width(FIELD_W));
                    ui.end_row();
                    label(ui, "Database");
                    let hint = if self.cfg.kind == DbKind::Postgres { "postgres" } else { "optional" };
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.database).hint_text(hint).desired_width(FIELD_W));
                    ui.end_row();
                    label(ui, "Security");
                    ui.checkbox(&mut self.cfg.use_ssl, "Use SSL / TLS");
                    ui.end_row();
                }
            });

            // Test result
            if let Some(res) = self.test_result.lock().unwrap().take() {
                self.testing = false;
                self.message = Some(match res {
                    Ok(()) => (true, "Connection successful".into()),
                    Err(e) => (false, e),
                });
            }
            if let Some((ok, msg)) = &self.message {
                ui.add_space(10.0);
                if *ok {
                    egui::Frame::new()
                        .fill(p.success.gamma_multiply(0.12))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(theme::il(ic::CHECK_CIRCLE, msg)).color(p.success));
                        });
                } else {
                    theme::error_banner(ui, msg);
                }
            }

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                theme::dialog_buttons(ui);
                if ui
                    .add_enabled(!self.testing, egui::Button::new(theme::il(ic::LIGHTNING, "Test Connection")))
                    .clicked()
                {
                    self.testing = true;
                    self.message = None;
                    let cfg = self.cfg.clone();
                    let slot = self.test_result.clone();
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let r = quarry_core::test_connection(&cfg);
                        *slot.lock().unwrap() = Some(r);
                        ctx.request_repaint();
                    });
                }
                if self.testing {
                    ui.add(egui::Spinner::new().size(14.0));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::primary_button(ui, "Save", true).clicked() {
                        if self.cfg.name.trim().is_empty() {
                            self.cfg.name = match self.cfg.kind {
                                DbKind::Sqlite => std::path::Path::new(&self.cfg.file_path)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "SQLite".into()),
                                _ => format!("{}@{}", self.cfg.user, self.cfg.host),
                            };
                        }
                        if self.cfg.kind == DbKind::Sqlite && self.cfg.file_path.trim().is_empty() {
                            self.message = Some((false, "Please choose a database file".into()));
                        } else {
                            result = DialogResult::Save(self.cfg.clone());
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        result = DialogResult::Cancel;
                    }
                });
            });
        });
        if modal.should_close() && matches!(result, DialogResult::None) {
            result = DialogResult::Cancel;
        }
        result
    }
}
