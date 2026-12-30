//! Left sidebar: header, table search box and the connection tree.

pub mod queries;
mod tree;

use crate::state::{Action, Session, TableMode};
use crate::ui::theme::{self, ic};
use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

/// Id of the table search box (focused by ⌘P).
pub fn search_id() -> egui::Id {
    egui::Id::unique("sidebar_table_search")
}

pub fn show(
    ui: &mut egui::Ui,
    session: &Session,
    collections: queries::CollectionsView<'_>,
    filter: &mut String,
    actions: &mut Vec<Action>,
) {
    let p = theme::palette(ui);
    let mut enter_pressed = false;
    let search_id = search_id();
    // View title, like VS Code's "EXPLORER".
    ui.horizontal(|ui| {
        ui.set_height(30.0);
        ui.label(RichText::new("EXPLORER").size(11.0).strong().color(p.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if theme::icon_button(ui, ic::NOTE_PENCIL, &format!("New Query ({})", theme::key("T")), true).clicked() {
                actions.push(Action::NewQuery { conn: None, db: None, sql: None });
            }
            let tip = format!("New Connection ({})", theme::key("N"));
            if theme::icon_button(ui, ic::PLUGS_CONNECTED, &tip, true).clicked() {
                actions.push(Action::NewConnection);
            }
        });
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        theme::section_label(ui, "Connections");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::icon_button(ui, ic::PLUS, "New connection", true).clicked() {
                actions.push(Action::NewConnection);
            }
        });
    });
    ui.add_space(2.0);
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::MAGNIFYING_GLASS).color(p.muted));
                // Lay out right-to-left: the clear button takes its space first and
                // the field fills exactly what is left, so the row can never be
                // wider than the sidebar (which would make the panel grow).
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut clear = false;
                    if !filter.is_empty() {
                        clear = theme::clear_button(ui, "Clear (Esc)").clicked();
                    }
                    let search = ui.add(
                        egui::TextEdit::singleline(filter)
                            // Fixed id: the clear button appearing must not change
                            // the field's identity (that would drop keyboard focus).
                            .id(search_id)
                            .hint_text(format!("Search tables  {}", theme::key("P")))
                            .frame(egui::Frame::NONE)
                            .margin(Margin::symmetric(0, 4))
                            .align(egui::Align2::LEFT_CENTER)
                            .desired_width(ui.available_width()),
                    );
                    let keys = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                    if clear || (search.lost_focus() && keys.1) {
                        filter.clear();
                    }
                    enter_pressed = search.lost_focus() && keys.0;
                });
            });
        });

    let info = tree::search(session, filter, actions);
    if !filter.trim().is_empty() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let text = match info.matches {
                0 => String::new(),
                1 => "1 match".to_string(),
                n => format!("{n} matches"),
            };
            ui.label(RichText::new(text).small().color(p.muted));
            if info.pending && info.matches > 0 {
                ui.add(egui::Spinner::new().size(10.0));
            }
            if info.first.is_some() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("⏎ open first").small().color(p.muted));
                });
            }
        });
    }
    if enter_pressed && let Some((conn, table)) = info.first.clone() {
        actions.push(Action::OpenTable { conn, table, mode: TableMode::Data });
    }

    ui.add_space(8.0);
    egui::ScrollArea::vertical().id_salt("tree_scroll").auto_shrink([false, false]).show(ui, |ui| {
        tree::show(ui, session, filter, actions);
        if !filter.trim().is_empty() && info.matches == 0 {
            let any_open = session.conns.iter().any(|c| c.worker.is_some());
            tree::no_results(ui, filter, info.pending, any_open);
        }
        // The search box filters tables only, so the collection hides while searching.
        if filter.trim().is_empty() {
            queries::show(ui, collections, actions);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Pos2, RawInput, Rect};

    /// Typing several characters keeps focus even though the clear button
    /// appears after the first one (regression: focus was lost after 1 char).
    #[test]
    fn typing_keeps_focus() {
        let ctx = egui::Context::default();
        let session = Session::new(ctx.clone(), vec![]);
        let mut filter = String::new();
        let input = |events: Vec<Event>| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(300.0, 600.0))),
            events,
            ..Default::default()
        };
        for (i, events) in [
            vec![],
            vec![],
            vec![Event::Text("o".into())],
            vec![Event::Text("r".into())],
            vec![Event::Text("d".into())],
        ]
        .into_iter()
        .enumerate()
        {
            // What ⌘P does (the app handles the shortcut).
            if i == 1 {
                ctx.memory_mut(|m| m.request_focus(search_id()));
            }
            let mut actions = vec![];
            let mut out = ctx.run_ui(input(events), |ui| {
                let mut reveal = None;
                let view = queries::CollectionsView { collections: &[], active: None, reveal: &mut reveal };
                show(ui, &session, view, &mut filter, &mut actions)
            });
            out.textures_delta.clear();
        }
        assert_eq!(filter, "ord");
    }
}
