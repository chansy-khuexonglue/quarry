//! Sidebar "Collections" section, Postman-style: collections → nested
//! folders → saved queries. Each row has a `⋯` menu (also on right-click).

use crate::state::Action;
use crate::ui::dialogs::save_query::sql_badge;
use crate::ui::theme::MenuExt;
use crate::ui::theme::{self, Palette, ic};
use eframe::egui::{self, AtomExt, RichText, collapsing_header::CollapsingState};
use quarry_core::{FolderNode, SavedQuery};

/// What the section needs from the app.
pub struct CollectionsView<'a> {
    pub collections: &'a [FolderNode],
    /// Saved query of the active tab, highlighted in the tree.
    pub active: Option<&'a SavedQuery>,
    /// Folder to expand once (after a save or "Add Query"), then cleared.
    pub reveal: &'a mut Option<Vec<String>>,
}

/// Collapsing-state id of a collection / folder row.
fn folder_id(path: &[String]) -> egui::Id {
    egui::Id::unique(("query_collection", path))
}

pub fn show(ui: &mut egui::Ui, view: CollectionsView<'_>, actions: &mut Vec<Action>) {
    let p = theme::palette(ui);
    if let Some(path) = view.reveal.take() {
        for n in 1..=path.len() {
            let mut s = CollapsingState::load_with_default_open(ui.ctx(), folder_id(&path[..n]), false);
            s.set_open(true);
            s.store(ui.ctx());
        }
    }

    ui.add_space(12.0);
    ui.horizontal(|ui| {
        theme::section_label(ui, "Collections");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::icon_button(ui, ic::PLUS, "New collection", true).clicked() {
                actions.push(Action::NewCollection);
            }
        });
    });
    ui.add_space(2.0);

    if view.collections.is_empty() {
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(ic::STACK).size(26.0).color(p.muted));
            ui.label(RichText::new("Group your saved queries in collections").small().color(p.muted));
            ui.add_space(6.0);
            if ui.button(theme::il(ic::PLUS, "Create Collection")).clicked() {
                actions.push(Action::NewCollection);
            }
        });
        return;
    }
    for c in view.collections {
        folder_row(ui, &p, c, view.active, actions);
    }
}

fn folder_row(
    ui: &mut egui::Ui,
    p: &Palette,
    node: &FolderNode,
    active: Option<&SavedQuery>,
    actions: &mut Vec<Action>,
) {
    let id = folder_id(&node.path);
    let is_collection = node.path.len() == 1;
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let header = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        state.show_toggle_button(ui, theme::chevron_icon);
        ui.add_space(2.0);
        let icon = match (is_collection, state.is_open()) {
            (true, _) => ic::STACK,
            (false, true) => ic::FOLDER_OPEN,
            (false, false) => ic::FOLDER,
        };
        let name = if is_collection { RichText::new(&node.name).strong() } else { RichText::new(&node.name) };
        let r = row_button(
            ui,
            egui::Button::selectable(
                false,
                (
                    RichText::new(icon).color(p.folder_icon).size(15.0),
                    name.atom_shrink(true),
                    RichText::new(node.total_queries().to_string()).small().color(p.muted),
                ),
            ),
        );
        if r.clicked() {
            state.toggle(ui);
        }
        r.quarry_menu(|ui| folder_menu(ui, node, actions));
        more_button(ui, p, id, |ui| folder_menu(ui, node, actions));
    });
    state.show_body_indented(&header.response, ui, |ui| {
        for f in &node.folders {
            folder_row(ui, p, f, active, actions);
        }
        for q in &node.queries {
            query_row(ui, p, q, active == Some(q), actions);
        }
        if node.folders.is_empty() && node.queries.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Empty.").small().color(p.muted));
                let add = egui::Button::new(RichText::new("Add a query").small().color(p.accent)).frame(false);
                if ui.add(add).clicked() {
                    actions.push(Action::NewQueryIn(node.path.clone()));
                }
            });
        }
    });
}

fn query_row(ui: &mut egui::Ui, p: &Palette, q: &SavedQuery, selected: bool, actions: &mut Vec<Action>) {
    let id = egui::Id::unique(("saved_query_row", &q.folder, &q.name));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let r = row_button(
            ui,
            egui::Button::selectable(selected, (sql_badge(p), RichText::new(&q.name).atom_shrink(true))),
        )
        .on_hover_text(q.breadcrumb());
        if r.clicked() {
            actions.push(Action::OpenSavedQuery(q.clone()));
        }
        r.quarry_menu(|ui| query_menu(ui, q, actions));
        more_button(ui, p, id, |ui| query_menu(ui, q, actions));
    });
}

/// Width reserved at the end of each row for the `⋯` button.
const MORE_W: f32 = 24.0;
const ROW_H: f32 = 24.0;

/// The row's main (left-aligned) button, filling the width up to the `⋯` button.
/// Sized exactly so the row never grows wider than the sidebar.
fn row_button(ui: &mut egui::Ui, button: egui::Button<'_>) -> egui::Response {
    let w = (ui.available_width() - MORE_W).max(40.0);
    let layout = egui::Layout::top_down(egui::Align::Min);
    ui.allocate_ui_with_layout(egui::vec2(w, ROW_H), layout, |ui| {
        // Long names are cut off with "…" instead of widening the row.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        ui.add(button.frame_when_inactive(false).min_size(egui::vec2(w, ROW_H)))
    })
    .inner
}

/// `⋯` button at the end of a row: visible while the row is hovered or its menu is open.
fn more_button(ui: &mut egui::Ui, p: &Palette, id: egui::Id, content: impl FnOnce(&mut egui::Ui)) {
    let open_key = id.with("more_open");
    let was_open = ui.data(|d| d.get_temp::<bool>(open_key)).unwrap_or(false);
    let row = ui.min_rect().with_max_x(ui.min_rect().right() + MORE_W);
    let show = was_open || ui.rect_contains_pointer(row);
    let color = if show { p.muted } else { egui::Color32::TRANSPARENT };
    let button = egui::Button::new(RichText::new(ic::DOTS_THREE).size(14.0).color(color)).frame_when_inactive(false);
    let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
    let menu = ui
        .allocate_ui_with_layout(egui::vec2(MORE_W, ROW_H), layout, |ui| {
            // Small padding so the button fits in MORE_W: anything wider
            // would make the resizable sidebar grow a little every frame.
            ui.spacing_mut().button_padding = egui::vec2(2.0, 2.0);
            egui::containers::menu::MenuButton::from_button(button)
                .ui(ui, |ui| {
                    theme::prepare_menu(ui);
                    content(ui)
                })
                .1
        })
        .inner;
    ui.data_mut(|d| d.insert_temp(open_key, menu.is_some()));
}

fn folder_menu(ui: &mut egui::Ui, node: &FolderNode, actions: &mut Vec<Action>) {
    let what = if node.path.len() == 1 { "Collection" } else { "Folder" };
    let mut item = |ui: &mut egui::Ui, icon: &str, label: &str, action: Action| {
        if theme::menu_item(ui, icon, label) {
            actions.push(action);
            ui.close();
        }
    };
    item(ui, ic::NOTE_PENCIL, "Add Query", Action::NewQueryIn(node.path.clone()));
    item(ui, ic::FOLDER_SIMPLE_PLUS, "Add Folder", Action::NewQueryFolder(node.path.clone()));
    ui.separator();
    item(ui, ic::PENCIL_SIMPLE, "Rename", Action::RenameQueryFolder(node.path.clone()));
    item(ui, ic::TRASH, &format!("Delete {what}"), Action::DeleteQueryFolder(node.path.clone()));
}

fn query_menu(ui: &mut egui::Ui, q: &SavedQuery, actions: &mut Vec<Action>) {
    let mut item = |ui: &mut egui::Ui, icon: &str, label: &str, action: Action| {
        if theme::menu_item(ui, icon, label) {
            actions.push(action);
            ui.close();
        }
    };
    item(ui, ic::FILE_SQL, "Open", Action::OpenSavedQuery(q.clone()));
    item(ui, ic::PENCIL_SIMPLE, "Rename", Action::RenameSavedQuery(q.clone()));
    item(ui, ic::COPY_SIMPLE, "Duplicate", Action::DuplicateSavedQuery(q.clone()));
    ui.separator();
    item(ui, ic::TRASH, "Delete", Action::DeleteSavedQuery(q.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, RawInput, Rect};

    fn node(path: &[&str], folders: Vec<FolderNode>, queries: &[&str]) -> FolderNode {
        let path: Vec<String> = path.iter().map(|s| s.to_string()).collect();
        FolderNode {
            name: path.last().cloned().unwrap_or_default(),
            queries: queries.iter().map(|q| SavedQuery { folder: path.clone(), name: q.to_string() }).collect(),
            path,
            folders,
        }
    }

    /// Rows must fit the sidebar exactly: a row even a few pixels too wide makes
    /// the resizable panel grow every frame until it fills the window.
    #[test]
    fn rows_never_exceed_the_available_width() {
        let collections = vec![node(
            &["Shop"],
            vec![node(&["Shop", "Reports"], vec![node(&["Shop", "Reports", "Monthly"], vec![], &["revenue"])], &[])],
            &["all orders with a fairly long name"],
        )];
        let ctx = egui::Context::default();
        let mut reveal = Some(vec!["Shop".to_string(), "Reports".into(), "Monthly".into()]);
        let width = 240.0;
        for _ in 0..5 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 600.0))),
                ..Default::default()
            };
            let mut actions = vec![];
            let mut used = 0.0;
            let mut out = ctx.run_ui(input, |ui| {
                let view = CollectionsView { collections: &collections, active: None, reveal: &mut reveal };
                show(ui, view, &mut actions);
                used = ui.min_rect().width();
            });
            out.textures_delta.clear();
            assert!(used <= width + 0.5, "content is {used}px wide in a {width}px panel");
        }
        assert!(reveal.is_none(), "reveal is consumed");
        let open = CollapsingState::load(&ctx, folder_id(&["Shop".into(), "Reports".into()])).map(|s| s.is_open());
        assert_eq!(open, Some(true), "revealed folders are expanded");
    }
}
