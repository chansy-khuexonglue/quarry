//! Data view: toolbar, filter bar, editable grid and pagination.

use super::{CellEvent, PAGE_SIZES, RowId, TableTab};
use crate::state::{Action, Lazy};
use crate::ui::components::cell_editor::{CellEdit, cell_editor};
use crate::ui::components::grid::{self, GridSpec};
use crate::ui::theme::MenuExt;
use crate::ui::theme::{self, ic};
use eframe::egui::{self, CornerRadius, Key, Margin, RichText, Stroke};
use quarry_core::Cell;

impl TableTab {
    pub(super) fn data_toolbar(&mut self, ui: &mut egui::Ui, tab: u64, actions: &mut Vec<Action>) {
        let p = theme::palette(ui);
        let pending = self.pending_count();
        // Labels collapse to icons (with tooltips) when the panel is narrow.
        let compact = ui.available_width() < if pending > 0 { 860.0 } else { 540.0 };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let busy = self.is_busy();
            if theme::tool_button_fit(ui, ic::ARROWS_CLOCKWISE, "Refresh", !busy && pending == 0, compact).clicked() {
                self.load_data(tab, actions);
            }
            ui.separator();
            if theme::tool_button_fit(ui, ic::PLUS, "Add Row", self.can_insert() && !busy, compact).clicked() {
                let n = self.data.as_ref().map(|d| d.columns.len()).unwrap_or(0);
                self.changes.new_rows.push(vec![None; n]);
                self.selected = Some(RowId::New(self.changes.new_rows.len() - 1));
            }
            let can_delete = match self.selected {
                Some(RowId::Existing(_)) => self.can_edit_existing(),
                Some(RowId::New(_)) => true,
                None => false,
            };
            if theme::tool_button_fit(ui, ic::MINUS, "Delete Row", can_delete && !busy, compact).clicked()
                && let Some(r) = self.selected
            {
                self.apply_events(vec![CellEvent::ToggleDelete(r)]);
            }
            if pending > 0 {
                ui.separator();
                if theme::primary_button(
                    ui,
                    if compact {
                        theme::il(ic::CHECK, &pending.to_string())
                    } else {
                        theme::il(ic::CHECK, &format!("Save {pending}"))
                    },
                    !busy,
                )
                .on_hover_text("Apply all pending changes in a single transaction")
                .clicked()
                {
                    self.save(tab, actions);
                }
                if theme::tool_button_fit(ui, ic::ARROW_COUNTER_CLOCKWISE, "Discard", !busy, compact).clicked() {
                    self.discard();
                }
                if theme::tool_button_fit(ui, ic::EYE, "Preview SQL", true, compact).clicked() {
                    match self.build_statements() {
                        Ok(stmts) => actions.push(Action::NewQuery {
                            conn: Some(self.conn),
                            db: self.database(),
                            sql: Some(stmts.iter().map(|s| format!("{s};")).collect::<Vec<_>>().join("\n")),
                        }),
                        Err(e) => self.error = Some(e),
                    }
                }
            }
            if busy {
                ui.add(egui::Spinner::new().size(14.0));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(data) = &self.data
                    && theme::tool_button_fit(ui, ic::DOWNLOAD_SIMPLE, "Export CSV", true, compact).clicked()
                    && let Some(res) = grid::export_csv(&self.table.name, &data.columns, &data.rows)
                {
                    match res {
                        Ok(m) => self.info = Some(m),
                        Err(e) => self.error = Some(e),
                    }
                }
            });
        });
        ui.add_space(6.0);

        // Filter bar
        egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, if self.applied_filter.is_empty() { p.border } else { p.accent }))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ic::FUNNEL).color(if self.applied_filter.is_empty() {
                        p.muted
                    } else {
                        p.accent
                    }));
                    ui.label(RichText::new("WHERE").monospace().color(p.accent).strong());
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .hint_text("id > 10 AND name LIKE 'a%'   (press Enter)")
                            .font(egui::TextStyle::Monospace)
                            .frame(egui::Frame::NONE)
                            .margin(Margin::symmetric(0, 4))
                            .align(egui::Align2::LEFT_CENTER)
                            .desired_width(ui.available_width() - 60.0),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if enter && !self.is_busy() && pending == 0 {
                        self.applied_filter = self.filter.clone();
                        self.page = 0;
                        self.load_data(tab, actions);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.applied_filter.is_empty()
                            && theme::icon_button(ui, ic::X_CIRCLE, "Clear filter", pending == 0).clicked()
                        {
                            self.filter.clear();
                            self.applied_filter.clear();
                            self.page = 0;
                            self.load_data(tab, actions);
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }

    pub(super) fn data_ui(&mut self, ui: &mut egui::Ui, tab: u64, actions: &mut Vec<Action>) {
        self.data_toolbar(ui, tab, actions);

        if let Some(e) = self.error.clone() {
            theme::error_banner(ui, &e);
            ui.add_space(6.0);
        }

        // Bottom status / pagination bar
        egui::Panel::bottom(("tbl_status", tab)).frame(egui::Frame::NONE).show_separator_line(false).show(ui, |ui| {
            ui.add_space(6.0);
            self.pagination_ui(ui, tab, actions);
        });

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let Some(data) = &self.data else {
                if self.loading {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| {
                        ui.add(egui::Spinner::new().size(22.0));
                        ui.label(RichText::new("Loading…").weak());
                    });
                }
                return;
            };
            let columns = data.columns.clone();
            let n_existing = data.rows.len();
            let nrows = n_existing + self.changes.new_rows.len();
            let pk_names: Vec<String> =
                self.column_infos().iter().filter(|c| c.primary_key).map(|c| c.name.clone()).collect();
            let sort = self.sort.clone();
            let can_edit_existing = self.can_edit_existing();
            let selected = self.selected;
            let deleted = &self.changes.deleted;
            let to_rowid = |r: usize| if r < n_existing { RowId::Existing(r) } else { RowId::New(r - n_existing) };

            let suffixes: Vec<String> = columns
                .iter()
                .map(|c| {
                    let mut s = String::new();
                    if pk_names.contains(c) {
                        s.push_str(&format!(" {}", ic::KEY));
                    }
                    if let Some((sc, asc)) = &sort
                        && sc == c
                    {
                        s.push_str(&format!(" {}", if *asc { ic::SORT_ASCENDING } else { ic::SORT_DESCENDING }));
                    }
                    s
                })
                .collect();

            let mut editing = self.editing.take();
            let mut events: Vec<CellEvent> = vec![];
            let this = &*self;

            let out = grid::grid(
                ui,
                GridSpec {
                    id_salt: egui::Id::unique(("tgrid", tab)),
                    columns: &columns,
                    nrows,
                    header_suffix: &|i| suffixes[i].clone(),
                    row_marker: &|r| match to_rowid(r) {
                        RowId::Existing(i) if deleted.contains(&i) => {
                            RichText::new(ic::TRASH).color(theme::DARK.danger)
                        }
                        RowId::Existing(i) => RichText::new((this.page * this.page_size + i + 1).to_string()).weak(),
                        RowId::New(_) => RichText::new(ic::PLUS_CIRCLE).color(theme::DARK.success),
                    },
                    row_selected: &|r| selected == Some(to_rowid(r)),
                    clickable: true,
                    sortable: true,
                },
                |ui, r, c| {
                    let rid = to_rowid(r);
                    let editable = match rid {
                        RowId::Existing(i) => can_edit_existing && !deleted.contains(&i),
                        RowId::New(_) => true,
                    };

                    // Active editor?
                    if let Some(ed) = editing.as_mut().filter(|e| e.row == rid && e.col == c) {
                        let id = egui::Id::unique(("cell_editor", tab));
                        match cell_editor(ui, id, &mut ed.buf, !ed.focus_set) {
                            CellEdit::Editing => {}
                            CellEdit::Commit => events.push(CellEvent::Commit(rid, c, Some(ed.buf.clone()))),
                            CellEdit::Cancel => events.push(CellEvent::Cancel),
                        }
                        ed.focus_set = true;
                        return;
                    }

                    let (value, modified) = this.display_value(rid, c);
                    let resp = match &value {
                        None => ui.add(
                            egui::Label::new(RichText::new("(default)").italics().weak())
                                .selectable(false)
                                .sense(egui::Sense::click()),
                        ),
                        Some(v) => {
                            let is_deleted = matches!(rid, RowId::Existing(i) if deleted.contains(&i));
                            if is_deleted {
                                let text = v.clone().unwrap_or_else(|| "NULL".into());
                                ui.add(
                                    egui::Label::new(RichText::new(text).strikethrough().weak())
                                        .truncate()
                                        .selectable(false)
                                        .sense(egui::Sense::click()),
                                )
                            } else {
                                grid::value_label(ui, v, modified)
                            }
                        }
                    };
                    let is_binary =
                        matches!(&value, Some(Some(v)) if v.starts_with("<BLOB ") || v.starts_with("<BINARY "));
                    if resp.clicked() {
                        events.push(CellEvent::Select(rid));
                    }
                    if resp.double_clicked() && editable && !is_binary {
                        events.push(CellEvent::StartEdit(rid, c));
                    }
                    if let Some(Some(v)) = &value
                        && (v.len() > 40 || v.contains('\n'))
                    {
                        resp.clone().on_hover_text(v.chars().take(2000).collect::<String>());
                    }
                    resp.quarry_menu(|ui| {
                        let row_vals: Vec<Cell> =
                            (0..columns.len()).map(|ci| this.display_value(rid, ci).0.flatten()).collect();
                        grid::copy_menu(ui, &value.clone().flatten(), &row_vals, &columns);
                        if editable && !is_binary {
                            ui.separator();
                            if theme::menu_item(ui, ic::PENCIL_SIMPLE, "Edit") {
                                events.push(CellEvent::StartEdit(rid, c));
                                ui.close();
                            }
                            if theme::menu_item(ui, ic::PROHIBIT, "Set NULL") {
                                events.push(CellEvent::SetNull(rid, c));
                                ui.close();
                            }
                            if let RowId::New(i) = rid
                                && theme::menu_item(ui, ic::ARROW_COUNTER_CLOCKWISE, "Use Default")
                            {
                                events.push(CellEvent::SetDefault(i, c));
                                ui.close();
                            }
                        }
                        let can_delete = matches!(rid, RowId::New(_)) || can_edit_existing;
                        if can_delete {
                            ui.separator();
                            let (icon, label) = match rid {
                                RowId::Existing(i) if deleted.contains(&i) => {
                                    (ic::ARROW_COUNTER_CLOCKWISE, "Undo Delete")
                                }
                                _ => (ic::TRASH, "Delete Row"),
                            };
                            if theme::menu_item(ui, icon, label) {
                                events.push(CellEvent::ToggleDelete(rid));
                                ui.close();
                            }
                        }
                    });
                },
            );

            let header_clicked = out.header_clicked;
            if let Some(r) = out.row_clicked {
                events.push(CellEvent::Select(to_rowid(r)));
            }
            self.editing = editing;
            self.apply_events(events);

            if let Some(ci) = header_clicked
                && self.pending_count() == 0
                && !self.is_busy()
            {
                let col = columns[ci].clone();
                self.sort = match &self.sort {
                    Some((c, true)) if *c == col => Some((col, false)),
                    Some((c, false)) if *c == col => None,
                    _ => Some((col, true)),
                };
                self.page = 0;
                self.load_data(tab, actions);
            }
        });
    }

    pub(super) fn pagination_ui(&mut self, ui: &mut egui::Ui, tab: u64, actions: &mut Vec<Action>) {
        let pending = self.pending_count();
        let can_nav = !self.is_busy() && pending == 0;
        let total_pages = self.total.map(|t| ((t as usize).div_ceil(self.page_size)).max(1));
        let rows_here = self.data.as_ref().map(|d| d.rows.len()).unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            let mut go = None;
            if theme::icon_button_framed(ui, ic::CARET_DOUBLE_LEFT, "First page", can_nav && self.page > 0).clicked() {
                go = Some(0);
            }
            if theme::icon_button_framed(ui, ic::CARET_LEFT, "Previous page", can_nav && self.page > 0).clicked() {
                go = Some(self.page - 1);
            }
            ui.label(match total_pages {
                Some(tp) => format!("Page {} of {tp}", self.page + 1),
                None => format!("Page {}", self.page + 1),
            });
            let has_next = match total_pages {
                Some(tp) => self.page + 1 < tp,
                None => rows_here == self.page_size,
            };
            if theme::icon_button_framed(ui, ic::CARET_RIGHT, "Next page", can_nav && has_next).clicked() {
                go = Some(self.page + 1);
            }
            if theme::icon_button_framed(
                ui,
                ic::CARET_DOUBLE_RIGHT,
                "Last page",
                can_nav && has_next && total_pages.is_some(),
            )
            .clicked()
            {
                go = total_pages.map(|tp| tp - 1);
            }
            let prev_size = self.page_size;
            theme::combo(("pgsize", tab)).selected_text(format!("{} / page", self.page_size)).width(90.0).show_ui(
                ui,
                |ui| {
                    crate::ui::theme::prepare_menu(ui);
                    for s in PAGE_SIZES {
                        ui.selectable_value(&mut self.page_size, s, s.to_string());
                    }
                },
            );
            if prev_size != self.page_size {
                if pending == 0 {
                    go = Some(0);
                } else {
                    self.page_size = prev_size;
                }
            }
            if let Some(p) = go {
                self.page = p;
                self.load_data(tab, actions);
            }

            ui.separator();
            let mut status = format!("{rows_here} rows");
            if let Some(t) = self.total {
                status.push_str(&format!(" of {t}"));
            }
            // Status pieces never wrap internally; the row itself wraps between them.
            let p = theme::palette(ui);
            ui.add(egui::Label::new(status).extend());
            if pending > 0 {
                ui.add(egui::Label::new(RichText::new(format!("{pending} pending")).color(p.warning)).extend())
                    .on_hover_text("Unsaved changes: Save or Discard before paging or sorting");
            }
            if !self.can_edit_existing() && self.data.is_some() && matches!(self.columns, Lazy::Loaded(_)) {
                ui.add(egui::Label::new(RichText::new(theme::il(ic::LOCK_SIMPLE, "Read-only")).weak()).extend())
                    .on_hover_text("Rows can only be edited or deleted when the table has a primary key.");
            }
            // Informational only: skip it rather than wrap onto another line.
            if let Some(i) = self.info.as_ref().filter(|_| ui.available_width() > 160.0) {
                ui.add(egui::Label::new(RichText::new(i).weak()).truncate());
            }
        });
        if !self.last_sql.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.last_sql).monospace().small().weak()).truncate());
        }
    }
}
