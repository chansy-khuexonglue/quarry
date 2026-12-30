//! Postman-style "Save Query" dialog: a name, plus a browser to pick the
//! collection / folder to save into. Collections and folders can be created
//! from inside the browser.

use crate::ui::theme::{self, ic};
use eframe::egui::{self, CornerRadius, Key, Margin, RichText, Stroke};
use quarry_core::{FolderNode, QueryStore, find_folder};

pub enum SaveResult {
    None,
    Cancel,
    Submit { folder: Vec<String>, name: String },
}

pub struct SaveQueryDialog {
    pub tab: u64,
    name: String,
    /// Folder being browsed; empty = the list of collections.
    location: Vec<String>,
    tree: Vec<FolderNode>,
    store: QueryStore,
    /// Inline "new collection / folder" field while it is open.
    creating: Option<String>,
    error: Option<String>,
    focus_name: bool,
    focus_create: bool,
}

impl SaveQueryDialog {
    pub fn new(tab: u64, name: String, location: Vec<String>, store: QueryStore) -> Self {
        let tree = store.list();
        let mut d = Self {
            tab,
            name,
            location,
            tree,
            store,
            creating: None,
            error: None,
            focus_name: true,
            focus_create: false,
        };
        d.fix_location();
        // With a single collection and nowhere chosen yet, start inside it.
        if d.location.is_empty() && d.tree.len() == 1 {
            d.location = d.tree[0].path.clone();
        }
        d
    }

    /// Trims the location to the deepest part that still exists.
    fn fix_location(&mut self) {
        while !self.location.is_empty() && find_folder(&self.tree, &self.location).is_none() {
            self.location.pop();
        }
    }

    fn reload(&mut self) {
        self.tree = self.store.list();
        self.fix_location();
    }

    fn validate(&self) -> Result<(), String> {
        QueryStore::validate_name(&self.name, "query")?;
        if self.location.is_empty() {
            return Err("Choose a collection to save to".into());
        }
        Ok(())
    }

    fn create(&mut self) {
        let Some(name) = self.creating.clone() else { return };
        let mut path = self.location.clone();
        path.push(name.trim().to_string());
        match self.store.create_folder(&path) {
            Ok(()) => {
                self.creating = None;
                self.error = None;
                self.reload();
                self.location = path;
                self.focus_name = true;
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> SaveResult {
        let mut result = SaveResult::None;
        let check = self.validate();
        let modal =
            egui::Modal::new(egui::Id::unique("save_query_dialog")).frame(theme::dialog_frame(ctx)).show(ctx, |ui| {
                let p = theme::palette(ui);
                ui.set_width(460.0);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ic::FLOPPY_DISK).size(22.0).color(p.accent));
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Save Query").size(18.0).strong());
                        ui.label(RichText::new("Save to a collection or folder").small().color(p.muted));
                    });
                });
                ui.add_space(14.0);

                ui.label(RichText::new("Query name").color(p.muted));
                let r = ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY));
                if self.focus_name {
                    r.request_focus();
                    self.focus_name = false;
                }
                let mut enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.add_space(12.0);

                // Breadcrumb: Collections › Shop › Reports
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new("Save to").color(p.muted));
                    let mut go_to = None;
                    let crumb = |ui: &mut egui::Ui, text: &str, current: bool| {
                        let t =
                            if current { RichText::new(text).strong() } else { RichText::new(text).color(p.accent) };
                        ui.add_enabled(!current, egui::Button::new(t).frame_when_inactive(false)).clicked()
                    };
                    if crumb(ui, "Collections", self.location.is_empty()) {
                        go_to = Some(0);
                    }
                    for (i, part) in self.location.iter().enumerate() {
                        ui.label(RichText::new(ic::CARET_RIGHT).small().color(p.muted));
                        if crumb(ui, part, i + 1 == self.location.len()) {
                            go_to = Some(i + 1);
                        }
                    }
                    if let Some(n) = go_to {
                        self.location.truncate(n);
                        self.creating = None;
                        self.error = None;
                    }
                });
                ui.add_space(4.0);

                // Contents of the current location.
                let mut open = None;
                let mut pick_name = None;
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(6, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical().max_height(200.0).min_scrolled_height(200.0).show(ui, |ui| {
                            ui.set_min_height(200.0);
                            let (folders, queries): (Vec<&FolderNode>, Vec<_>) = if self.location.is_empty() {
                                (self.tree.iter().collect(), vec![])
                            } else {
                                match find_folder(&self.tree, &self.location) {
                                    Some(n) => (n.folders.iter().collect(), n.queries.iter().collect()),
                                    None => (vec![], vec![]),
                                }
                            };
                            let row_w = ui.available_width();
                            for f in &folders {
                                let icon = if f.path.len() == 1 { ic::STACK } else { ic::FOLDER };
                                let r = ui.add(
                                    egui::Button::selectable(
                                        false,
                                        (
                                            RichText::new(icon).color(p.folder_icon),
                                            RichText::new(&f.name),
                                            RichText::new(f.total_queries().to_string()).small().color(p.muted),
                                        ),
                                    )
                                    .frame_when_inactive(false)
                                    .min_size(egui::vec2(row_w, 26.0))
                                    .right_text(RichText::new(ic::CARET_RIGHT).color(p.muted)),
                                );
                                if r.clicked() {
                                    open = Some(f.path.clone());
                                }
                            }
                            for q in &queries {
                                let r = ui
                                    .add(
                                        egui::Button::selectable(
                                            q.name.eq_ignore_ascii_case(self.name.trim()),
                                            (sql_badge(&p), RichText::new(&q.name).color(p.muted)),
                                        )
                                        .frame_when_inactive(false)
                                        .min_size(egui::vec2(row_w, 24.0)),
                                    )
                                    .on_hover_text("Use this name (replaces the query)");
                                if r.clicked() {
                                    pick_name = Some(q.name.clone());
                                }
                            }
                            if folders.is_empty() && queries.is_empty() {
                                ui.add_space(50.0);
                                ui.vertical_centered(|ui| {
                                    let text = if self.location.is_empty() {
                                        "No collections yet. Create one to save your query."
                                    } else {
                                        "This folder is empty."
                                    };
                                    ui.label(RichText::new(text).color(p.muted));
                                });
                            }
                        });
                    });
                if let Some(path) = open {
                    self.location = path;
                    self.creating = None;
                    self.error = None;
                }
                if let Some(n) = pick_name {
                    self.name = n;
                }

                // New collection / folder, inline.
                ui.add_space(6.0);
                let what = if self.location.is_empty() { "Collection" } else { "Folder" };
                let mut cancel_create = false;
                let mut do_create = false;
                if let Some(new_name) = &mut self.creating {
                    ui.horizontal(|ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(new_name)
                                .hint_text(format!("{what} name"))
                                .desired_width(ui.available_width() - 110.0),
                        );
                        if self.focus_create {
                            r.request_focus();
                            self.focus_create = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            do_create = true;
                            enter = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                            cancel_create = true;
                        }
                        if theme::primary_button(ui, "Create", !new_name.trim().is_empty()).clicked() {
                            do_create = true;
                        }
                        if theme::icon_button(ui, ic::X, "Cancel", true).clicked() {
                            cancel_create = true;
                        }
                    });
                } else if ui
                    .add(
                        egui::Button::new(RichText::new(theme::il(ic::PLUS, &format!("New {what}"))).color(p.accent))
                            .frame_when_inactive(false),
                    )
                    .clicked()
                {
                    self.creating = Some(String::new());
                    self.focus_create = true;
                    self.error = None;
                }
                if do_create {
                    self.create();
                }
                if cancel_create {
                    self.creating = None;
                    self.error = None;
                }

                ui.add_space(6.0);
                let note = match (&self.error, &check) {
                    (Some(e), _) => Some((e.clone(), p.danger)),
                    (None, Err(e)) if !self.name.trim().is_empty() => Some((e.clone(), p.muted)),
                    (None, Ok(())) if self.store.exists(&self.location, &self.name) => Some((
                        theme::il(ic::WARNING, "A query with this name exists here and will be replaced"),
                        p.warning,
                    )),
                    _ => None,
                };
                if let Some((text, color)) = note {
                    ui.label(RichText::new(text).small().color(color));
                }

                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::dialog_buttons(ui);
                    let label = match self.location.last() {
                        Some(f) => format!("Save to {f}"),
                        None => "Save".into(),
                    };
                    let ok = theme::primary_button(ui, label, check.is_ok());
                    if (ok.clicked() || enter) && self.validate().is_ok() {
                        result =
                            SaveResult::Submit { folder: self.location.clone(), name: self.name.trim().to_string() };
                    }
                    if ui.button("Cancel").clicked() {
                        result = SaveResult::Cancel;
                    }
                });
            });
        if modal.should_close() && matches!(result, SaveResult::None) {
            result = SaveResult::Cancel;
        }
        result
    }
}

/// Small "SQL" tag shown in front of saved queries, like Postman's method badge.
pub fn sql_badge(p: &theme::Palette) -> RichText {
    RichText::new("SQL").monospace().small().strong().color(p.accent)
}
