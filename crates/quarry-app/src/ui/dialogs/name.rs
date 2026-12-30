//! Small "enter a name" dialog for the query collections: new collection,
//! new folder, and renaming a collection, folder or query.

use crate::ui::theme::{self, ic};
use eframe::egui::{self, Key, RichText};
use quarry_core::{QueryStore, SavedQuery};

#[derive(Clone, Debug)]
pub enum NamePurpose {
    NewCollection,
    NewFolder { parent: Vec<String> },
    RenameFolder { path: Vec<String> },
    RenameQuery { query: SavedQuery },
}

pub enum NameResult {
    None,
    Cancel,
    Submit(String),
}

pub struct NameDialog {
    pub purpose: NamePurpose,
    name: String,
    original: String,
    /// Names already used next to the item (compared case-insensitively).
    taken: Vec<String>,
    focus_set: bool,
}

impl NameDialog {
    pub fn new(purpose: NamePurpose, taken: Vec<String>) -> Self {
        let original = match &purpose {
            NamePurpose::RenameFolder { path } => path.last().cloned().unwrap_or_default(),
            NamePurpose::RenameQuery { query } => query.name.clone(),
            _ => String::new(),
        };
        Self { purpose, name: original.clone(), original, taken, focus_set: false }
    }

    fn what(&self) -> &'static str {
        match &self.purpose {
            NamePurpose::NewCollection => "collection",
            NamePurpose::RenameFolder { path } if path.len() == 1 => "collection",
            NamePurpose::RenameQuery { .. } => "query",
            _ => "folder",
        }
    }

    fn validate(&self) -> Result<(), String> {
        let what = self.what();
        QueryStore::validate_name(&self.name, what)?;
        let name = self.name.trim();
        let changed_name = !name.eq_ignore_ascii_case(&self.original);
        if changed_name && self.taken.iter().any(|t| t.eq_ignore_ascii_case(name)) {
            return Err(format!("A {what} named \"{name}\" already exists here"));
        }
        if !self.original.is_empty() && name == self.original {
            return Err("Enter a different name".into());
        }
        Ok(())
    }

    pub fn show(&mut self, ctx: &egui::Context) -> NameResult {
        let mut result = NameResult::None;
        let (icon, title, subtitle, button) = match &self.purpose {
            NamePurpose::NewCollection => {
                (ic::STACK, "New Collection".to_string(), "A collection groups related queries".to_string(), "Create")
            }
            NamePurpose::NewFolder { parent } => {
                (ic::FOLDER_SIMPLE_PLUS, "New Folder".into(), format!("In {}", parent.join(" / ")), "Create")
            }
            NamePurpose::RenameFolder { path } => {
                let what = if path.len() == 1 { "Collection" } else { "Folder" };
                (ic::PENCIL_SIMPLE, format!("Rename {what}"), path.join(" / "), "Rename")
            }
            NamePurpose::RenameQuery { query } => {
                (ic::PENCIL_SIMPLE, "Rename Query".into(), query.breadcrumb(), "Rename")
            }
        };
        let check = self.validate();
        let modal = egui::Modal::new(egui::Id::unique("collection_name_dialog")).frame(theme::dialog_frame(ctx)).show(
            ctx,
            |ui| {
                let p = theme::palette(ui);
                ui.set_width(400.0);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon).size(22.0).color(p.accent));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).size(18.0).strong());
                        ui.label(RichText::new(subtitle).small().color(p.muted));
                    });
                });
                ui.add_space(14.0);
                let hint = format!("{} name", capitalize(self.what()));
                let r = ui.add(egui::TextEdit::singleline(&mut self.name).hint_text(hint).desired_width(f32::INFINITY));
                if !self.focus_set {
                    r.request_focus();
                    self.focus_set = true;
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.add_space(6.0);
                let hint = match &check {
                    Err(e) if !self.name.trim().is_empty() => e.as_str(),
                    _ => " ",
                };
                ui.label(RichText::new(hint).small().color(p.muted));
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::dialog_buttons(ui);
                    let ok = theme::primary_button(ui, button, check.is_ok());
                    if (ok.clicked() || enter) && self.validate().is_ok() {
                        result = NameResult::Submit(self.name.trim().to_string());
                    }
                    if ui.button("Cancel").clicked() {
                        result = NameResult::Cancel;
                    }
                });
            },
        );
        if modal.should_close() && matches!(result, NameResult::None) {
            result = NameResult::Cancel;
        }
        result
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
