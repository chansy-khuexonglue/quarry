//! VS Code–style window chrome: title bar (menus, search box, layout
//! toggles), activity bar, status bar, and the AI chat side bar.

use super::DbApp;
use super::layout::menu_row;
use crate::state::Action;
use crate::ui::ai_panel::{AiOutput, AskContext};
use crate::ui::tabs::TabKind;
use crate::ui::theme::{self, ic};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke};

/// Width of the activity bar (the icon strip at the far left).
pub(super) const ACTIVITY_W: f32 = 46.0;

impl DbApp {
    pub(super) fn title_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let p = theme::palette(ui);
        let bar = ui.max_rect();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            match &self.logo {
                Some(logo) => {
                    ui.add(egui::Image::new((logo.id(), egui::vec2(18.0, 18.0))));
                }
                None => {
                    ui.label(RichText::new(ic::DATABASE).size(16.0).color(p.accent));
                }
            }
            ui.add_space(6.0);
            theme::menu_button(ui, "File", |ui| {
                if menu_row(ui, ic::PLUGS_CONNECTED, "New Connection", &theme::key("N")) {
                    actions.push(Action::NewConnection);
                    ui.close();
                }
                if menu_row(ui, ic::NOTE_PENCIL, "New Query", &theme::key("T")) {
                    actions.push(Action::NewQuery { conn: None, db: None, sql: None });
                    ui.close();
                }
                ui.separator();
                if menu_row(ui, ic::SPARKLE, "AI Settings…", "") {
                    actions.push(Action::OpenAiSettings);
                    ui.close();
                }
                ui.separator();
                if menu_row(ui, ic::X, "Close Tab", &theme::key("W")) {
                    if let Some(id) = self.active {
                        self.close_tab(id, false);
                    }
                    ui.close();
                }
                ui.separator();
                if menu_row(ui, ic::SIGN_OUT, "Quit", theme::quit_key()) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            theme::menu_button(ui, "View", |ui| {
                if menu_row(ui, ic::SIDEBAR_SIMPLE, "Toggle Side Bar", &theme::key("B")) {
                    self.sidebar_open = !self.sidebar_open;
                    ui.close();
                }
                if menu_row(ui, ic::SPARKLE, "Toggle Chat", &theme::key("I")) {
                    actions.push(Action::ToggleAiChat);
                    ui.close();
                }
                ui.separator();
                let dark = ui.visuals().dark_mode;
                let (icon, label) = if dark { (ic::SUN, "Light Theme") } else { (ic::MOON, "Dark Theme") };
                if menu_row(ui, icon, label, "") {
                    self.toggle_theme(ui.ctx());
                    ui.close();
                }
            });
            theme::menu_button(ui, "Help", |ui| {
                ui.set_min_width(260.0);
                ui.label(RichText::new("Keyboard shortcuts").strong());
                ui.add_space(4.0);
                for (k, d) in [
                    (format!("{} / F5", theme::key("Enter")), "Run query"),
                    ("Ctrl+Space".to_string(), "Autocomplete"),
                    (theme::key("I"), "Ask AI"),
                    (theme::key("B"), "Toggle side bar"),
                    (theme::key("P"), "Search tables"),
                    (theme::key("T"), "New query"),
                    (theme::key("N"), "New connection"),
                    (theme::key("W"), "Close tab"),
                    ("Double-click".to_string(), "Edit a cell"),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(k).monospace().color(p.accent));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(d).color(p.muted));
                        });
                    });
                }
            });

            // Layout toggles on the right, like VS Code's title bar.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dark = ui.visuals().dark_mode;
                if theme::icon_button(ui, if dark { ic::SUN } else { ic::MOON }, "Toggle theme", true).clicked() {
                    self.toggle_theme(ui.ctx());
                }
                if toggle_icon(ui, &p, ic::SPARKLE, &format!("Toggle Chat ({})", theme::key("I")), self.ai.open) {
                    actions.push(Action::ToggleAiChat);
                }
                let tip = format!("Toggle Side Bar ({})", theme::key("B"));
                if toggle_icon(ui, &p, ic::SIDEBAR_SIMPLE, &tip, self.sidebar_open) {
                    self.sidebar_open = !self.sidebar_open;
                }
            });
        });

        // Command center: a search box centred in the title bar.
        let w = (bar.width() * 0.34).clamp(200.0, 420.0);
        let rect = egui::Rect::from_center_size(bar.center(), egui::vec2(w, 24.0));
        let resp = ui.interact(rect, egui::Id::unique("command_center"), egui::Sense::click());
        // Card-coloured in light mode, so it stands out from the window background.
        let fill = match (resp.hovered(), ui.visuals().dark_mode) {
            (true, _) => ui.visuals().widgets.hovered.bg_fill,
            (false, true) => ui.visuals().widgets.inactive.bg_fill,
            (false, false) => p.sidebar,
        };
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("{}  Search tables  {}", ic::MAGNIFYING_GLASS, theme::key("P")),
            egui::FontId::proportional(12.5),
            p.muted,
        );
        if resp.on_hover_text("Search tables in the side bar").clicked() {
            self.sidebar_open = true;
            self.focus_search = true;
        }
    }

    /// The icon strip at the far left: Explorer, Search and Chat.
    pub(super) fn activity_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let p = theme::palette(ui);
        ui.add_space(4.0);
        let explorer = format!("Explorer ({})", theme::key("B"));
        if activity_item(ui, &p, ic::DATABASE, &explorer, self.sidebar_open) {
            self.sidebar_open = !self.sidebar_open;
        }
        if activity_item(ui, &p, ic::MAGNIFYING_GLASS, &format!("Search Tables ({})", theme::key("P")), false) {
            self.sidebar_open = true;
            self.focus_search = true;
        }
        if activity_item(ui, &p, ic::SPARKLE, &format!("Chat ({})", theme::key("I")), self.ai.open) {
            actions.push(Action::ToggleAiChat);
        }
        if activity_item(ui, &p, ic::NOTE_PENCIL, &format!("New Query ({})", theme::key("T")), false) {
            actions.push(Action::NewQuery { conn: None, db: None, sql: None });
        }
    }

    pub(super) fn status_bar(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let p = theme::palette(ui);
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal(|ui| {
            // Connection indicator: an accent block at the far left (VS Code's "remote" item).
            let open = self.session.conns.iter().filter(|c| c.worker.is_some()).count();
            let text = theme::il(ic::PLUGS_CONNECTED, &format!("{open} connected"));
            status_item(ui, &text, contrast(p.accent), Some(p.accent), Item::Info("Open connections"));
            status_item(ui, &self.session.status, p.muted, None, Item::Label);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let model = self.session.ai.model_label().split(" · ").next().unwrap_or("").to_string();
                if status_item(ui, &theme::il(ic::SPARKLE, &model), p.muted, None, Item::Button("Open the chat"))
                    .clicked()
                {
                    actions.push(Action::OpenAiChat);
                }
                if let Some(TabKind::Query(q)) = self.tabs.iter().find(|t| Some(t.id) == self.active).map(|t| &t.kind) {
                    let (conn, db, _) = q.ai_context(&self.session);
                    if let Some(c) = conn {
                        let label = match db {
                            Some(db) => format!("{} · {db}", c.cfg.name),
                            None => c.cfg.name.clone(),
                        };
                        let icon = theme::kind_icon(c.cfg.kind);
                        let tip = Item::Info("Connection and database of this tab");
                        status_item(ui, &theme::il(icon, &label), p.muted, None, tip);
                        status_item(ui, c.cfg.kind.label(), p.muted, None, Item::Label);
                    }
                }
            });
        });
    }

    /// The AI chat in the secondary side bar. It works with the active query
    /// tab (its connection, database and SQL); replies' SQL goes into that tab.
    pub(super) fn chat_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let active = self.tabs.iter().find(|t| Some(t.id) == self.active);
        let (conn, database, sql, source) = match active.map(|t| &t.kind) {
            Some(TabKind::Query(q)) => {
                let (conn, db, sql) = q.ai_context(&self.session);
                (conn, db, sql, q.title(&self.session))
            }
            _ => {
                let conn = self.last_conn.or_else(|| self.default_conn()).and_then(|c| self.session.conn(c));
                let db = conn.and_then(|c| self.last_db.get(&c.cfg.id).cloned());
                (conn, db, "", String::new())
            }
        };
        let source = source.split(" · ").next().unwrap_or("").to_string();
        let ctx = AskContext {
            conn,
            database,
            editor_sql: sql,
            source,
            settings: &self.session.ai,
            notify: self.session.notifier(),
        };
        if let Some(request) = self.ai_request.take() {
            self.ai.show_and_focus();
            self.ai.send(&request, &ctx);
        }
        if !self.ai.open {
            self.ai.poll();
            return;
        }
        let outputs = self.ai.ui(ui, &ctx);
        for o in outputs {
            match o {
                AiOutput::OpenSettings => actions.push(Action::OpenAiSettings),
                AiOutput::SetModel(model) => {
                    self.session.ai.model = model;
                    self.config.ai = self.session.ai.clone();
                    self.session.status = format!("AI model: {}", self.session.ai.model_label());
                    self.save_config();
                }
                AiOutput::Replace(sql) => self.with_query_tab(|q, _, _| q.replace_sql(sql)),
                AiOutput::Insert(sql) => {
                    let ctx = ui.ctx().clone();
                    self.with_query_tab(|q, id, _| q.insert_at_cursor(&ctx, id, &sql));
                }
                AiOutput::Run(sql) => self.with_query_tab(|q, id, acts| q.run_sql(sql, id, acts)),
            }
        }
    }

    /// Calls `f` on the active query tab, opening a new one when there is none.
    fn with_query_tab(&mut self, f: impl FnOnce(&mut crate::ui::tabs::query::QueryTab, u64, &mut Vec<Action>)) {
        let is_query = self.tabs.iter().any(|t| Some(t.id) == self.active && matches!(t.kind, TabKind::Query(_)));
        if !is_query {
            self.apply(vec![Action::NewQuery { conn: None, db: None, sql: None }]);
        }
        let mut acts = vec![];
        if let Some(tab) = self.tabs.iter_mut().find(|t| Some(t.id) == self.active)
            && let TabKind::Query(q) = &mut tab.kind
        {
            f(q, tab.id, &mut acts);
        }
        self.apply(acts);
    }
}

/// Height of the status bar.
pub(super) const STATUS_H: f32 = 26.0;

/// How a status-bar item reacts to the pointer.
#[derive(PartialEq)]
enum Item {
    /// Plain text.
    Label,
    /// Shows a tooltip, but clicking does nothing (arrow cursor).
    Info(&'static str),
    /// A button: tooltip, hover highlight and pointing hand.
    Button(&'static str),
}

/// One status-bar item: text centred in the bar's full height, with
/// padding, an optional background and, for buttons, a hover highlight.
fn status_item(ui: &mut egui::Ui, text: &str, color: Color32, bg: Option<Color32>, kind: Item) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(12.5), color);
    let size = egui::vec2(galley.size().x + 20.0, STATUS_H);
    let sense = if matches!(kind, Item::Button(_)) { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = resp.hovered() && matches!(kind, Item::Button(_));
    let fill = match bg {
        Some(bg) if hovered => bg.gamma_multiply(0.85),
        Some(bg) => bg,
        None if hovered => ui.visuals().widgets.hovered.bg_fill,
        None => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    match kind {
        Item::Label => resp,
        Item::Info(tip) | Item::Button(tip) => resp.on_hover_text(tip),
    }
}

/// Dark or light text, whichever reads on `bg`.
fn contrast(bg: Color32) -> Color32 {
    let l = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if l > 150.0 { Color32::from_rgb(0x10, 0x1a, 0x13) } else { Color32::WHITE }
}

/// A title-bar toggle: highlighted while its part of the layout is shown.
fn toggle_icon(ui: &mut egui::Ui, p: &theme::Palette, icon: &str, tip: &str, on: bool) -> bool {
    let color = if on { p.text } else { p.muted };
    theme::icon_button_rich(ui, RichText::new(icon).size(15.0).color(color), tip, true).clicked()
}

/// An activity-bar item: a large icon with an accent bar on the left while active.
fn activity_item(ui: &mut egui::Ui, p: &theme::Palette, icon: &str, tip: &str, active: bool) -> bool {
    // Square, as wide as the activity bar.
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ACTIVITY_W, ACTIVITY_W), egui::Sense::click());
    let resp = resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if active || resp.hovered() { p.text } else { p.muted };
    if active {
        let bar = egui::Rect::from_min_size(rect.min, egui::vec2(2.0, rect.height()));
        ui.painter().rect_filled(bar, CornerRadius::ZERO, p.accent);
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(22.0), color);
    resp.clicked()
}
