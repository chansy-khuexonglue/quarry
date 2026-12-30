//! Window chrome: top bar, sidebar, tab strip, welcome screen and status bar.

use super::DbApp;
use crate::state::{Action, TableMode};
use crate::ui::tabs::TabKind;
use crate::ui::theme::MenuExt;
use crate::ui::theme::{self, ic};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};

impl DbApp {
    pub(super) fn toggle_theme(&mut self, ctx: &egui::Context) {
        let dark = ctx.global_style().visuals.dark_mode;
        ctx.set_theme(if dark { egui::Theme::Light } else { egui::Theme::Dark });
        self.config.dark_mode = Some(!dark);
        self.save_config();
    }

    pub(super) fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let p = theme::palette(ui);
        let active_fill = ui.visuals().panel_fill;
        let prev_active_key = egui::Id::unique("tab_strip_prev_active");
        let prev_active: Option<u64> = ui.data(|d| d.get_temp::<Option<u64>>(prev_active_key)).flatten();
        let mut cmd = None;
        let count = self.tabs.len();
        egui::ScrollArea::horizontal()
            .id_salt("tab_strip")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (index, tab) in self.tabs.iter().enumerate() {
                        let active = self.active == Some(tab.id);
                        let (icon, icon_color, title) = match &tab.kind {
                            TabKind::Query(q) => (ic::FILE_SQL, p.accent, q.title(&self.session)),
                            TabKind::Table(t) => (
                                match t.mode {
                                    TableMode::Data => ic::TABLE,
                                    TableMode::Structure => ic::WRENCH,
                                    TableMode::Ddl => ic::CODE,
                                },
                                p.table_icon,
                                t.title(),
                            ),
                            TabKind::Design(d) => (ic::PENCIL_RULER, p.warning, d.title()),
                        };
                        let spec = TabSpec {
                            active,
                            icon,
                            icon_color,
                            title: &title,
                            dirty: tab.has_unsaved() || matches!(&tab.kind, TabKind::Query(q) if q.is_modified()),
                            busy: tab.is_busy(),
                            active_fill,
                            first: index == 0,
                        };
                        let (resp, close_clicked) = tab_widget(ui, &p, &spec);
                        if active && prev_active != Some(tab.id) {
                            resp.scroll_to_me(None);
                        }
                        if close_clicked || resp.middle_clicked() {
                            cmd = Some(TabCmd::Close(tab.id));
                        } else if resp.clicked() {
                            cmd = Some(TabCmd::Activate(tab.id));
                        }
                        resp.quarry_menu(|ui| {
                            if theme::menu_item(ui, ic::X, "Close") {
                                cmd = Some(TabCmd::Close(tab.id));
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    count > 1,
                                    egui::Button::new(theme::il(ic::X_SQUARE, "Close Others"))
                                        .frame_when_inactive(false),
                                )
                                .clicked()
                            {
                                cmd = Some(TabCmd::CloseOthers(tab.id));
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    index + 1 < count,
                                    egui::Button::new(theme::il(ic::ARROW_LINE_RIGHT, "Close to the Right"))
                                        .frame_when_inactive(false),
                                )
                                .clicked()
                            {
                                cmd = Some(TabCmd::CloseRight(tab.id));
                                ui.close();
                            }
                            ui.separator();
                            if theme::menu_item(ui, ic::BROOM, "Close All") {
                                cmd = Some(TabCmd::CloseAll);
                                ui.close();
                            }
                        });
                    }
                });
            });
        ui.data_mut(|d| d.insert_temp(prev_active_key, self.active));

        match cmd {
            Some(TabCmd::Activate(id)) => self.active = Some(id),
            Some(TabCmd::Close(id)) => self.close_tab(id, false),
            Some(TabCmd::CloseOthers(id)) => {
                let ids = self.tabs.iter().map(|t| t.id).filter(|t| *t != id).collect();
                self.close_many(ids);
                self.active = Some(id);
            }
            Some(TabCmd::CloseRight(id)) => {
                let ids = self.tabs.iter().map(|t| t.id).skip_while(|t| *t != id).skip(1).collect();
                self.close_many(ids);
            }
            Some(TabCmd::CloseAll) => {
                let ids = self.tabs.iter().map(|t| t.id).collect();
                self.close_many(ids);
            }
            None => {}
        }
    }

    /// Closes several tabs; tabs with unsaved changes are kept open.
    fn close_many(&mut self, ids: Vec<u64>) {
        let mut kept = 0;
        for id in ids {
            if self.tabs.iter().any(|t| t.id == id && t.has_unsaved()) {
                kept += 1;
            } else {
                self.close_tab(id, true);
            }
        }
        if kept > 0 {
            self.session.status = format!("Kept {kept} tab(s) with unsaved changes open");
        }
    }

    pub(super) fn welcome(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let p = theme::palette(ui);
        let top_space = (ui.available_height() * 0.18).max(20.0);
        egui::ScrollArea::vertical().id_salt("welcome").auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(top_space);
                // Logo
                if let Some(logo) = &self.logo {
                    ui.add(egui::Image::new((logo.id(), egui::vec2(96.0, 96.0))));
                } else {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(72.0, 72.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::same(20), p.accent.gamma_multiply(0.15));
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        ic::DATABASE,
                        egui::FontId::proportional(38.0),
                        p.accent,
                    );
                }
                ui.add_space(14.0);
                ui.label(RichText::new("Welcome to Quarry").size(26.0).strong());
                ui.add_space(2.0);
                ui.label(RichText::new("Manage MySQL, PostgreSQL and SQLite databases in one place").color(p.muted));
                ui.add_space(28.0);

                let card_w = 210.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(card_w * 2.0 + 16.0, 110.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        if action_card(
                            ui,
                            card_w,
                            ic::PLUGS_CONNECTED,
                            "New Connection",
                            "Connect to a database server or file",
                            p.accent,
                        ) {
                            actions.push(Action::NewConnection);
                        }
                        if action_card(ui, card_w, ic::NOTE_PENCIL, "New Query", "Open a SQL editor tab", p.success) {
                            actions.push(Action::NewQuery { conn: None, db: None, sql: None });
                        }
                    },
                );

                if !self.session.conns.is_empty() {
                    ui.add_space(28.0);
                    theme::section_label(ui, "Saved connections");
                    ui.add_space(6.0);
                    for c in self.session.conns.iter().take(6) {
                        let r = ui.add(
                            egui::Button::new((
                                RichText::new(theme::kind_icon(c.cfg.kind)).color(theme::kind_color(c.cfg.kind)),
                                RichText::new(&c.cfg.name).strong(),
                                RichText::new(c.cfg.summary()).small().color(p.muted),
                            ))
                            .frame_when_inactive(false)
                            .min_size(egui::vec2(card_w * 2.0 + 16.0, 30.0)),
                        );
                        if r.on_hover_text("Open a query on this connection").clicked() {
                            actions.push(Action::NewQuery { conn: Some(c.cfg.id), db: None, sql: None });
                        }
                    }
                }
                ui.add_space(24.0);
                ui.label(
                    RichText::new("Tip: expand a connection in the sidebar and double-click a table to browse it.")
                        .small()
                        .color(p.muted),
                );
            });
        });
    }
}

pub(super) fn menu_row(ui: &mut egui::Ui, icon: &str, label: &str, shortcut: &str) -> bool {
    let p = theme::palette(ui);
    ui.add(
        egui::Button::new(theme::il(icon, label))
            .shortcut_text(RichText::new(shortcut).color(p.muted))
            .frame_when_inactive(false)
            .min_size(egui::vec2(220.0, 0.0)),
    )
    .clicked()
}

fn action_card(ui: &mut egui::Ui, width: f32, icon: &str, title: &str, desc: &str, color: Color32) -> bool {
    let p = theme::palette(ui);
    let resp = egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(width - 32.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(icon).size(24.0).color(color));
                ui.add_space(4.0);
                ui.label(RichText::new(title).strong().size(15.0));
                ui.label(RichText::new(desc).small().color(p.muted));
            });
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_stroke(resp.rect, CornerRadius::same(12), Stroke::new(1.5, color), egui::StrokeKind::Inside);
    }
    resp.clicked()
}

enum TabCmd {
    Activate(u64),
    Close(u64),
    CloseOthers(u64),
    CloseRight(u64),
    CloseAll,
}

struct TabSpec<'a> {
    active: bool,
    icon: &'a str,
    icon_color: Color32,
    title: &'a str,
    dirty: bool,
    busy: bool,
    active_fill: Color32,
    /// Leftmost tab: rounds its top-left corner with the editor card's.
    first: bool,
}

/// A VS Code–style tab: the whole tab is clickable, and the close target shows
/// × on hover/active (● for unsaved changes, a spinner while busy).
/// Returns the tab response and whether the close button was clicked.
fn tab_widget(ui: &mut egui::Ui, p: &theme::Palette, spec: &TabSpec<'_>) -> (egui::Response, bool) {
    const HEIGHT: f32 = 35.0;
    const PAD: f32 = 12.0;
    const GAP: f32 = 7.0;
    const CLOSE: f32 = 20.0;
    const MAX_TITLE_CHARS: usize = 36;

    let full_title = spec.title;
    let title: String = if full_title.chars().count() > MAX_TITLE_CHARS {
        format!("{}…", full_title.chars().take(MAX_TITLE_CHARS - 1).collect::<String>())
    } else {
        full_title.to_string()
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text_color = if spec.active { p.text } else { p.muted };
    let icon_color = if spec.active { spec.icon_color } else { p.muted };
    let icon_g = ui.painter().layout_no_wrap(spec.icon.to_string(), font.clone(), icon_color);
    let title_g = ui.painter().layout_no_wrap(title.clone(), font, text_color);
    let width = PAD + icon_g.size().x + GAP + title_g.size().x + GAP + CLOSE + 6.0;

    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, HEIGHT), egui::Sense::click());
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 6.0 - CLOSE / 2.0, rect.center().y),
        egui::vec2(CLOSE, CLOSE),
    );
    // Registered after the tab body, so it wins clicks inside its area.
    let close_resp = ui
        .interact(close_rect, resp.id.with("close"), egui::Sense::click())
        .on_hover_text(format!("Close ({})", theme::key("W")));
    let hovered = resp.hovered() || close_resp.hovered();
    let resp = if title.len() != full_title.len() { resp.on_hover_text(full_title) } else { resp };

    let painter = ui.painter();
    let bg = if spec.active {
        spec.active_fill
    } else if hovered {
        ui.visuals().widgets.hovered.weak_bg_fill.gamma_multiply(0.6)
    } else {
        Color32::TRANSPARENT
    };
    // Flat tabs separated by hairlines; the active one has an accent top edge
    // and the editor's background, so it joins the editor below.
    let corner = if spec.first { theme::CARD_RADIUS - 1 } else { 0 };
    painter.rect_filled(rect, CornerRadius { nw: corner, ..CornerRadius::ZERO }, bg);
    painter.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0, p.border));
    if spec.active {
        // Starts after the rounded corner of the first tab.
        let left = rect.left() + f32::from(corner);
        painter.line_segment(
            [egui::pos2(left, rect.top() + 1.0), egui::pos2(rect.right(), rect.top() + 1.0)],
            Stroke::new(2.0, p.accent),
        );
    } else {
        painter.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, p.border));
    }
    let cy = rect.center().y;
    let icon_w = icon_g.size().x;
    painter.galley(egui::pos2(rect.left() + PAD, cy - icon_g.size().y / 2.0), icon_g, icon_color);
    painter.galley(egui::pos2(rect.left() + PAD + icon_w + GAP, cy - title_g.size().y / 2.0), title_g, text_color);

    // Close target: × on hover/active, otherwise ● (unsaved) or a spinner (busy).
    if close_resp.hovered() {
        painter.rect_filled(close_rect, CornerRadius::same(4), ui.visuals().widgets.hovered.bg_fill);
    }
    if spec.busy && !hovered {
        egui::Spinner::new().size(11.0).paint_at(ui, close_rect.shrink(4.0));
    } else if spec.dirty && !hovered {
        ui.painter().circle_filled(close_rect.center(), 4.0, p.warning);
    } else if spec.active || hovered {
        let c = close_rect.center();
        let r = 4.0;
        let color = if close_resp.hovered() { p.text } else { p.muted };
        let stroke = Stroke::new(1.4, color);
        ui.painter().line_segment([c + egui::vec2(-r, -r), c + egui::vec2(r, r)], stroke);
        ui.painter().line_segment([c + egui::vec2(-r, r), c + egui::vec2(r, -r)], stroke);
    }
    (resp, close_resp.clicked() || close_resp.middle_clicked())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    /// Renders one tab, clicks at `pick(tab_rect)` with `button`, and returns
    /// (body clicked, body middle-clicked, close clicked).
    fn click_tab(pick: impl Fn(Rect) -> Pos2, button: PointerButton) -> (bool, bool, bool) {
        let ctx = egui::Context::default();
        let input = |events: Vec<Event>| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 200.0))),
            events,
            ..Default::default()
        };
        let spec = |ui: &egui::Ui| TabSpec {
            active: true,
            icon: ic::TABLE,
            icon_color: Color32::WHITE,
            title: "customers",
            dirty: false,
            busy: false,
            active_fill: ui.visuals().panel_fill,
            first: true,
        };
        let run = |events: Vec<Event>| {
            let mut result = (false, false, false);
            let mut rect = Rect::NOTHING;
            let mut out = ctx.run_ui(input(events), |ui| {
                let p = theme::palette(ui);
                let (resp, close) = tab_widget(ui, &p, &spec(ui));
                rect = resp.rect;
                result = (resp.clicked(), resp.middle_clicked(), close);
            });
            out.textures_delta.clear();
            (result, rect)
        };
        let (_, rect) = run(vec![]);
        let pos = pick(rect);
        let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
        run(vec![Event::PointerMoved(pos)]);
        run(vec![press(true)]);
        run(vec![press(false)]).0
    }

    #[test]
    fn clicking_close_closes_without_activating() {
        let (body, _, close) = click_tab(|r| egui::pos2(r.right() - 16.0, r.center().y), PointerButton::Primary);
        assert!(close, "× should close the tab");
        assert!(!body, "× must not also activate the tab");
    }

    #[test]
    fn clicking_body_activates() {
        let (body, _, close) = click_tab(|r| egui::pos2(r.left() + 20.0, r.center().y), PointerButton::Primary);
        assert!(body && !close);
    }

    #[test]
    fn middle_click_anywhere_closes() {
        let (_, middle, _) = click_tab(|r| egui::pos2(r.left() + 20.0, r.center().y), PointerButton::Middle);
        assert!(middle);
    }
}
