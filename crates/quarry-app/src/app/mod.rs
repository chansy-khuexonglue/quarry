//! Main application window. The `DbApp` state is defined here; behaviour is
//! split across submodules:
//! - [`actions`]: applying UI intents (open tab, connect, …)
//! - [`layout`]: top bar, sidebar, tab strip, welcome screen, status bar
//! - [`dialogs`]: connection editor and confirmation modals
//! - [`dev`]: scripted demo / screenshot mode

mod actions;
mod chrome;
mod collections;
mod dev;
mod dialogs;
mod layout;

use crate::state::{Action, Confirm, Session};
use crate::ui::dialogs::connection::ConnDialog;
use crate::ui::tabs::{Tab, TabKind};
use crate::ui::theme;
use eframe::egui::{self, Key, KeyboardShortcut, Margin, Modifiers, Stroke};
use quarry_core::{AppConfig, FolderNode, QueryStore, SavedQuery};

pub struct DbApp {
    config: AppConfig,
    session: Session,
    tabs: Vec<Tab>,
    active: Option<u64>,
    next_tab_id: u64,
    query_counter: u64,
    filter: String,
    dialog: Option<ConnDialog>,
    object_dialog: Option<crate::ui::dialogs::object::ObjectDialog>,
    confirm: Option<Confirm>,
    confirm_delete_conn: Option<u64>,
    confirm_close_tab: Option<u64>,
    /// Saved-query collection on disk, and its current listing for the sidebar.
    query_store: Option<QueryStore>,
    query_list: Vec<FolderNode>,
    save_dialog: Option<crate::ui::dialogs::save_query::SaveQueryDialog>,
    name_dialog: Option<crate::ui::dialogs::name::NameDialog>,
    confirm_delete_query: Option<QueryDelete>,
    ai_dialog: Option<crate::ui::dialogs::ai_settings::AiSettingsDialog>,
    /// AI chat (secondary side bar), and a question to send to it next frame.
    ai: crate::ui::ai_panel::AiPanel,
    ai_request: Option<String>,
    /// Primary side bar (connections, collections) shown.
    sidebar_open: bool,
    /// Focus the side bar's table search next frame.
    focus_search: bool,
    /// Database last worked in per connection; new query tabs start there.
    last_db: std::collections::HashMap<u64, String>,
    /// Connection last worked in; new query tabs use it.
    last_conn: Option<u64>,
    /// Collection folder the sidebar should expand on the next frame.
    reveal_folder: Option<Vec<String>>,
    frame_count: u64,
    screenshot_requested: bool,
    logo: Option<egui::TextureHandle>,
    /// Hover and cursor while another app is active (macOS).
    background_hover: crate::platform::BackgroundHover,
}

/// A saved query, or a whole collection / folder, waiting for delete confirmation.
#[derive(Clone)]
enum QueryDelete {
    Query(SavedQuery),
    Folder(Vec<String>),
}

const NEW_QUERY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::T);
const CLOSE_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::W);
const NEW_CONN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
const TOGGLE_SIDEBAR: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::B);
const TOGGLE_CHAT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::I);
const SEARCH_TABLES: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::P);

impl DbApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = AppConfig::load();
        theme::install(&cc.egui_ctx);
        let dark = match std::env::var("QUARRY_THEME").as_deref() {
            Ok("light") => false,
            Ok("dark") => true,
            _ => config.dark_mode.unwrap_or(true),
        };
        cc.egui_ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        let mut session = Session::new(cc.egui_ctx.clone(), config.connections.clone());
        session.ai = config.ai.clone();
        let query_store = QueryStore::open();
        // Queries saved before collections existed move into a collection.
        if let Some(store) = &query_store
            && let Err(e) = store.migrate_root(collections::DEFAULT_COLLECTION)
        {
            eprintln!("Could not move saved queries into a collection: {e}");
        }
        let query_list = query_store.as_ref().map(QueryStore::list).unwrap_or_default();
        let mut app = Self {
            config,
            session,
            tabs: vec![],
            active: None,
            next_tab_id: 1,
            query_counter: 0,
            // `QUARRY_SEARCH` pre-fills the table search (demo/screenshot mode).
            filter: std::env::var("QUARRY_SEARCH").unwrap_or_default(),
            dialog: None,
            object_dialog: None,
            confirm: None,
            confirm_delete_conn: None,
            confirm_close_tab: None,
            query_store,
            query_list,
            save_dialog: None,
            name_dialog: None,
            confirm_delete_query: None,
            ai_dialog: None,
            ai: Default::default(),
            ai_request: None,
            sidebar_open: true,
            focus_search: false,
            reveal_folder: None,
            last_db: Default::default(),
            last_conn: None,
            frame_count: 0,
            screenshot_requested: false,
            logo: crate::assets::logo_texture(&cc.egui_ctx),
            background_hover: crate::platform::BackgroundHover::install(cc),
        };
        app.demo_setup(&cc.egui_ctx);
        app
    }
}

impl eframe::App for DbApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.probe_input(ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = theme::palette(ui);
        let mut actions: Vec<Action> = vec![];

        let events = self.session.poll();
        self.dispatch(events, &mut actions);

        let modal_open = self.dialog.is_some()
            || self.confirm.is_some()
            || self.object_dialog.is_some()
            || self.save_dialog.is_some()
            || self.name_dialog.is_some()
            || self.confirm_delete_query.is_some()
            || self.ai_dialog.is_some();
        if !modal_open {
            ctx.input_mut(|i| {
                if i.consume_shortcut(&NEW_QUERY) {
                    actions.push(Action::NewQuery { conn: None, db: None, sql: None });
                }
                if i.consume_shortcut(&NEW_CONN) {
                    actions.push(Action::NewConnection);
                }
                if i.consume_shortcut(&TOGGLE_SIDEBAR) {
                    self.sidebar_open = !self.sidebar_open;
                }
                if i.consume_shortcut(&TOGGLE_CHAT) {
                    actions.push(Action::ToggleAiChat);
                }
                if i.consume_shortcut(&SEARCH_TABLES) {
                    self.sidebar_open = true;
                    self.focus_search = true;
                }
            });
            if ctx.input_mut(|i| i.consume_shortcut(&CLOSE_TAB))
                && let Some(id) = self.active
            {
                self.close_tab(id, false);
            }
        }

        // Window background; the side bar, editor and chat sit on it as cards.
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.toolbar);
        let bar_frame = |m: Margin| egui::Frame::new().fill(p.toolbar).inner_margin(m);

        egui::Panel::top("title_bar")
            .show_separator_line(false)
            .exact_size(36.0)
            .frame(bar_frame(Margin::symmetric(10, 0)))
            .show(ui, |ui| self.title_bar(ui, &mut actions));
        egui::Panel::bottom("status_bar")
            .show_separator_line(false)
            .exact_size(chrome::STATUS_H)
            .frame(bar_frame(Margin::ZERO))
            .show(ui, |ui| self.status_bar(ui, &mut actions));
        egui::Panel::left("activity_bar")
            .show_separator_line(false)
            .resizable(false)
            .exact_size(chrome::ACTIVITY_W)
            .frame(bar_frame(Margin::ZERO))
            .show(ui, |ui| self.activity_bar(ui, &mut actions));
        if self.sidebar_open {
            egui::Panel::left("sidebar")
                .show_separator_line(false)
                .resizable(true)
                .default_size(256.0)
                .min_size(196.0)
                .frame(theme::card_frame(p.sidebar, p.border).inner_margin(Margin::symmetric(10, 4)))
                .show(ui, |ui| {
                    let active_saved =
                        self.tabs.iter().find(|t| Some(t.id) == self.active).and_then(|t| match &t.kind {
                            TabKind::Query(q) => q.saved.as_ref(),
                            _ => None,
                        });
                    let collections = crate::ui::sidebar::queries::CollectionsView {
                        collections: &self.query_list,
                        active: active_saved,
                        reveal: &mut self.reveal_folder,
                    };
                    crate::ui::sidebar::show(ui, &self.session, collections, &mut self.filter, &mut actions)
                });
            if std::mem::take(&mut self.focus_search) {
                ctx.memory_mut(|m| m.request_focus(crate::ui::sidebar::search_id()));
            }
        }
        if self.ai.open || self.ai_request.is_some() {
            egui::Panel::right("chat")
                .show_separator_line(false)
                .resizable(true)
                .default_size(386.0)
                .min_size(286.0)
                .max_size(726.0)
                .frame(theme::card_frame(p.sidebar, p.border).inner_margin(Margin::symmetric(12, 0)))
                .show(ui, |ui| self.chat_panel(ui, &mut actions));
        } else {
            self.ai.poll();
        }

        let central_fill = ui.visuals().panel_fill;
        // 1px inside the card border, so the tab strip doesn't cover it.
        let central = theme::card_frame(central_fill, p.border).inner_margin(Margin::same(1));
        egui::CentralPanel::default().frame(central).show(ui, |ui| {
            if self.tabs.is_empty() {
                self.welcome(ui, &mut actions);
                return;
            }
            // Tab strip across the card's top, following its rounded corners.
            let inner = theme::CARD_RADIUS - 1;
            let strip_frame = egui::Frame::new().fill(p.surface).corner_radius(egui::CornerRadius {
                nw: inner,
                ne: inner,
                sw: 0,
                se: 0,
            });
            let strip = strip_frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.tab_strip(ui);
            });
            // Hairline under the inactive part of the strip.
            let r = strip.response.rect;
            ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, p.border));
            let Some(active) = self.active else { return };
            let session = &self.session;
            egui::Frame::new().inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == active) {
                    let id = tab.id;
                    match &mut tab.kind {
                        TabKind::Query(q) => q.ui(ui, id, session, &mut actions),
                        TabKind::Table(t) => t.ui(ui, id, &mut actions),
                        TabKind::Design(d) => d.ui(ui, id, &mut actions),
                    }
                }
            });
        });

        self.remember_active_database();
        self.dialogs(&ctx, &mut actions);
        theme::apply_pointing_hand(&ctx);
        self.background_hover.update(&ctx);
        self.probe_report(&ctx);
        self.apply(actions);
        self.maybe_screenshot(&ctx);
    }
}
