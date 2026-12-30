//! Autocomplete popup for the SQL editor.
//!
//! Suggestions come from [`quarry_core::completion`]; this module feeds it a
//! [`Catalog`] built from the session's object tree and column cache, asks
//! for anything missing, and draws/handles the popup.

use crate::state::{Action, ConnState, Lazy, Target};
use crate::ui::theme::{self, Palette, ic};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::{TextEditOutput, TextEditState};
use eframe::egui::{self, Color32, Key, Margin, Modifiers, RichText};
use quarry_core::completion::{Analysis, Catalog, QueryTable, SchemaTable, SuggestionKind, analyze, suggest};
use quarry_core::{DbKind, Request, Suggestion, TableInfo, TableRef};

const MAX_ITEMS: usize = 60;
const ROW_HEIGHT: f32 = 24.0;
const VISIBLE_ROWS: f32 = 9.0;
const POPUP_WIDTH: f32 = 380.0;

#[derive(Default)]
pub struct Completion {
    open: bool,
    /// Opened explicitly (Ctrl+Space): show suggestions even for an empty prefix.
    forced: bool,
    selected: usize,
    items: Vec<Suggestion>,
    /// Replacement range in characters: `replace_start..cursor`.
    replace_start: usize,
    cursor: usize,
    accept: Option<usize>,
    last_cursor: Option<usize>,
    scroll_to_selected: bool,
    popup_rect: Option<egui::Rect>,
}

fn char_to_byte(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map(|(b, _)| b).unwrap_or(s.len())
}

fn byte_to_char(s: &str, b: usize) -> usize {
    s[..b.min(s.len())].chars().count()
}

impl Completion {
    pub fn is_open(&self) -> bool {
        self.open && !self.items.is_empty()
    }

    /// Opens the popup as if Ctrl+Space was pressed.
    pub fn open_forced(&mut self) {
        self.open = true;
        self.forced = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.forced = false;
        self.items.clear();
        self.selected = 0;
        self.popup_rect = None;
    }

    /// Consumes navigation keys. Must run before the editor is drawn so the
    /// editor does not also receive them.
    pub fn handle_keys(&mut self, ui: &mut egui::Ui) {
        let active = self.is_open();
        let len = self.items.len().max(1);
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::CTRL, Key::Space) {
                self.open = true;
                self.forced = true;
            }
            if !active {
                return;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                self.selected = (self.selected + 1) % len;
                self.scroll_to_selected = true;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                self.selected = (self.selected + len - 1) % len;
                self.scroll_to_selected = true;
            }
            if i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab) {
                self.accept = Some(self.selected);
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                self.close();
            }
        });
    }

    /// Inserts an accepted suggestion into `text` and moves the editor cursor.
    pub fn apply_pending(&mut self, ctx: &egui::Context, editor_id: egui::Id, text: &mut String) {
        let Some(idx) = self.accept.take() else { return };
        let Some(item) = self.items.get(idx).cloned() else { return };
        let (start, end) = (char_to_byte(text, self.replace_start), char_to_byte(text, self.cursor));
        if start <= end && end <= text.len() {
            text.replace_range(start..end, &item.insert);
            let new_cursor = self.replace_start + item.insert.chars().count();
            let mut state = TextEditState::load(ctx, editor_id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(new_cursor))));
            state.store(ctx, editor_id);
            ctx.memory_mut(|m| m.request_focus(editor_id));
            self.last_cursor = Some(new_cursor);
        }
        self.close();
    }

    /// Re-evaluates suggestions after the editor has been drawn.
    pub fn update(
        &mut self,
        ui: &egui::Ui,
        out: &TextEditOutput,
        text: &str,
        conn: Option<&ConnState>,
        database: Option<&str>,
        actions: &mut Vec<Action>,
    ) {
        // Clicking the popup steals focus from the editor; keep it open meanwhile.
        let pointer_on_popup = self.popup_rect.zip(ui.ctx().pointer_latest_pos()).is_some_and(|(r, p)| r.contains(p));
        let cursor = match out.cursor_range {
            Some(r) if out.response.has_focus() && r.is_empty() => r.primary.index.0,
            _ => {
                if !pointer_on_popup {
                    self.close();
                    self.last_cursor = None;
                }
                return;
            }
        };

        let moved = self.last_cursor.is_some_and(|c| c != cursor);
        self.last_cursor = Some(cursor);
        if out.response.changed() {
            let prev = text[..char_to_byte(text, cursor)].chars().next_back();
            if prev.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                if !self.open {
                    self.selected = 0;
                }
                self.open = true;
            } else {
                self.close();
            }
        } else if moved {
            self.close();
        }
        if !self.open {
            return;
        }

        let Some(conn) = conn else {
            // No connection: keywords only.
            let analysis = analyze(text, char_to_byte(text, cursor));
            self.set_items(text, cursor, &analysis, &Catalog::default(), quarry_core::Dialect::Sqlite);
            return;
        };
        let analysis = analyze(text, char_to_byte(text, cursor));
        let catalog = build_catalog(conn, database, &analysis, actions);
        self.set_items(text, cursor, &analysis, &catalog, conn.dialect());
    }

    fn set_items(
        &mut self,
        text: &str,
        cursor: usize,
        analysis: &Analysis,
        catalog: &Catalog,
        dialect: quarry_core::Dialect,
    ) {
        let items = suggest(analysis, catalog, dialect, self.forced, MAX_ITEMS);
        if items != self.items {
            // Keep the highlighted entry when the list only grew (e.g. columns arrived).
            let keep = self.items.get(self.selected).and_then(|s| items.iter().position(|x| x == s));
            self.selected = keep.unwrap_or(0);
            self.items = items;
        }
        self.replace_start = byte_to_char(text, analysis.prefix_start);
        self.cursor = cursor;
        if self.items.is_empty() && !self.forced && analysis.qualifier.is_none() {
            self.open = false;
        }
    }

    /// Draws the popup under the text cursor.
    pub fn show_popup(&mut self, ui: &egui::Ui, out: &TextEditOutput, editor_id: egui::Id) {
        if !self.is_open() {
            self.popup_rect = None;
            return;
        }
        let p = theme::palette(ui);
        let cursor_rect = out.galley.pos_from_cursor(CCursor::new(self.cursor)).translate(out.galley_pos.to_vec2());
        // Hide when the cursor is scrolled out of the editor's view.
        if !ui.clip_rect().intersects(cursor_rect) {
            return;
        }
        let pos = cursor_rect.left_bottom() + egui::vec2(-4.0, 4.0);

        let resp = egui::Area::new(editor_id.with("completion"))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(pos)
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).inner_margin(Margin::same(4)).show(ui, |ui| {
                    ui.set_width(POPUP_WIDTH);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    egui::ScrollArea::vertical()
                        .max_height(VISIBLE_ROWS * (ROW_HEIGHT + 1.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (i, item) in self.items.iter().enumerate() {
                                let selected = i == self.selected;
                                let (icon, color) = kind_style(item.kind, &p);
                                let label = (
                                    RichText::new(icon).color(color),
                                    RichText::new(&item.label).monospace().color(p.text),
                                    egui::Atom::grow(),
                                    RichText::new(&item.detail).small().color(p.muted),
                                );
                                let r = ui.add(
                                    egui::Button::selectable(selected, label)
                                        .min_size(egui::vec2(ui.available_width(), ROW_HEIGHT)),
                                );
                                if selected && self.scroll_to_selected {
                                    r.scroll_to_me(None);
                                }
                                if r.hovered() && ui.input(|inp| inp.pointer.delta() != egui::Vec2::ZERO) {
                                    self.selected = i;
                                }
                                if r.clicked() {
                                    self.accept = Some(i);
                                }
                            }
                        });
                    ui.add_space(3.0);
                    ui.separator();
                    ui.label(
                        RichText::new("↑↓ navigate   ⏎ / Tab insert   Esc close   Ctrl+Space suggest")
                            .size(10.5)
                            .color(p.muted),
                    );
                });
            });
        self.scroll_to_selected = false;
        self.popup_rect = Some(resp.response.rect);
        if self.accept.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

fn kind_style(kind: SuggestionKind, p: &Palette) -> (&'static str, Color32) {
    match kind {
        SuggestionKind::Column => (ic::COLUMNS, p.warning),
        SuggestionKind::Table => (ic::TABLE, p.table_icon),
        SuggestionKind::View => (ic::EYE, p.view_icon),
        SuggestionKind::Function => (ic::FUNCTION, p.success),
        SuggestionKind::Keyword => (ic::TEXT_AA, p.accent),
    }
}

/// The database that queries in this tab run against.
pub(super) fn effective_db(conn: &ConnState, selected: Option<&str>) -> Option<String> {
    if let Some(db) = selected {
        return Some(db.to_string());
    }
    let configured = conn.cfg.database.trim();
    match conn.cfg.kind {
        DbKind::Sqlite => Some("main".into()),
        DbKind::Postgres => Some(if configured.is_empty() { "postgres".into() } else { configured.into() }),
        DbKind::MySql => (!configured.is_empty()).then(|| configured.to_string()),
    }
}

/// Builds the catalog from cached metadata, requesting whatever is missing.
fn build_catalog(conn: &ConnState, selected: Option<&str>, analysis: &Analysis, actions: &mut Vec<Action>) -> Catalog {
    let id = conn.cfg.id;
    let dialect = conn.dialect();
    let mut cat = Catalog { default_schema: dialect.has_schemas().then(|| "public".into()), ..Default::default() };
    let Some(db) = effective_db(conn, selected) else { return cat };

    let dbs = match &conn.databases {
        Lazy::Loaded(dbs) => dbs,
        Lazy::NotLoaded => {
            actions.push(Action::Request { conn: id, target: Target::Databases, req: Request::Databases });
            return cat;
        }
        _ => return cat,
    };
    let Some(node) = dbs.iter().find(|d| d.name == db) else { return cat };

    let mut add = |schema: Option<&str>, tables: &Lazy<Vec<TableInfo>>, cat: &mut Catalog| match tables {
        Lazy::Loaded(ts) => cat.tables.extend(ts.iter().map(|t| SchemaTable {
            schema: schema.map(str::to_string),
            name: t.name.clone(),
            kind: t.kind.clone(),
        })),
        Lazy::NotLoaded => actions.push(Action::Request {
            conn: id,
            target: Target::Tables { db: db.clone(), schema: schema.map(str::to_string) },
            req: Request::Tables { database: db.clone(), schema: schema.map(str::to_string) },
        }),
        _ => {}
    };
    if dialect.has_schemas() {
        match &node.schemas {
            Lazy::Loaded(schemas) => {
                for s in schemas {
                    add(Some(&s.name), &s.tables, &mut cat);
                }
            }
            Lazy::NotLoaded => actions.push(Action::Request {
                conn: id,
                target: Target::Schemas { db: db.clone() },
                req: Request::Schemas { database: db.clone() },
            }),
            _ => {}
        }
    } else {
        add(None, &node.tables, &mut cat);
    }

    // Columns for every table the statement references (and a bare `table.` qualifier).
    let mut wanted: Vec<QueryTable> = analysis.tables.clone();
    if let Some(q) = &analysis.qualifier {
        wanted.push(QueryTable { schema: None, name: q.clone(), alias: None });
    }
    for r in &wanted {
        let Some(t) = cat.find(r).cloned() else { continue };
        let table = TableRef { database: db.clone(), schema: t.schema.clone(), name: t.name.clone() };
        match conn.columns.get(&table) {
            Some(Lazy::Loaded(cols)) => {
                cat.columns.insert(t.key(), cols.clone());
            }
            Some(Lazy::Loading) | Some(Lazy::Failed(_)) => {}
            None | Some(Lazy::NotLoaded) => actions.push(Action::Request {
                conn: id,
                target: Target::Columns { table: table.clone() },
                req: Request::Columns { table },
            }),
        }
    }
    cat
}
