//! Left sidebar: connections → databases → (schemas) → tables / views.

use crate::state::{Action, Confirm, ConnState, ConnStatus, DbNode, Lazy, Refresh, Session, TableMode, Target};
use crate::ui::dialogs::object::ObjectKind;
use crate::ui::theme::MenuExt;
use crate::ui::theme::{self, Palette, ic};
use eframe::egui::{self, RichText};
use quarry_core::ddl;
use quarry_core::{DbKind, Dialect, Request, TableInfo, TableKind, TableRef};

pub fn show(ui: &mut egui::Ui, session: &Session, filter: &str, actions: &mut Vec<Action>) {
    let p = theme::palette(ui);
    if session.conns.is_empty() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(ic::PLUGS).size(34.0).color(p.muted));
            ui.add_space(6.0);
            ui.label(RichText::new("No connections yet").color(p.muted));
            ui.add_space(8.0);
            if theme::primary_button(ui, theme::il(ic::PLUS, "New Connection"), true).clicked() {
                actions.push(Action::NewConnection);
            }
        });
        return;
    }
    let filter = filter.trim().to_lowercase();
    for conn in &session.conns {
        // While searching: open connections show only if they contain matches
        // (or are still loading); unopened ones stay so they can be expanded
        // to connect; failed ones are hidden.
        if !filter.is_empty() {
            let visible = match (&conn.status, count_conn(conn, &filter)) {
                (ConnStatus::Failed(_), _) => false,
                (_, Some(n)) => n > 0,
                (_, None) => true,
            };
            if !visible {
                continue;
            }
        }
        connection_node(ui, &p, conn, &filter, actions);
        ui.add_space(2.0);
    }
}

/// Shown under the tree when a search has no results.
pub fn no_results(ui: &mut egui::Ui, filter: &str, pending: bool, any_open: bool) {
    let p = theme::palette(ui);
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        if !any_open {
            ui.label(RichText::new(ic::PLUGS).size(26.0).color(p.muted));
            ui.label(RichText::new("Expand a connection to search its tables").color(p.muted));
        } else if pending {
            ui.add(egui::Spinner::new().size(16.0));
            ui.label(RichText::new("Searching…").color(p.muted));
        } else {
            ui.label(RichText::new(ic::MAGNIFYING_GLASS).size(26.0).color(p.muted));
            ui.label(RichText::new(format!("No tables match \"{}\"", filter.trim())).color(p.muted));
            ui.label(RichText::new("in open connections").small().color(p.muted));
        }
    });
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// Summary of a table search across the loaded object tree.
#[derive(Default)]
pub struct SearchInfo {
    pub matches: usize,
    /// First match in tree order (opened with Enter).
    pub first: Option<(u64, TableRef)>,
    /// Some table lists are still loading, so more results may appear.
    pub pending: bool,
}

/// Every whitespace-separated word of the (lower-cased) filter must appear in
/// the name, in any order: `cust ord` matches `customer_orders`.
fn is_match(name: &str, filter: &str) -> bool {
    let lower = name.to_lowercase();
    filter.split_whitespace().all(|word| lower.contains(word))
}

/// System databases that are never searched (they only add noise).
fn searchable_db(dialect: Dialect, name: &str) -> bool {
    !(dialect == Dialect::MySql && matches!(name, "information_schema" | "mysql" | "performance_schema" | "sys"))
}

/// Upper bound on databases searched per connection (each Postgres database
/// needs its own connection).
const MAX_SEARCH_DATABASES: usize = 25;

/// Matches in one table list; `None` when it is not loaded yet.
fn count_tables(tables: &Lazy<Vec<TableInfo>>, filter: &str) -> Option<usize> {
    match tables {
        Lazy::Loaded(t) => Some(t.iter().filter(|t| is_match(&t.name, filter)).count()),
        _ => None,
    }
}

/// Adds up known counts; `None` only if nothing is known yet.
fn sum_known(counts: impl Iterator<Item = Option<usize>>) -> Option<usize> {
    counts.fold(None, |acc, c| match (acc, c) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    })
}

fn count_db(db: &DbNode, has_schemas: bool, filter: &str) -> Option<usize> {
    if has_schemas {
        match &db.schemas {
            Lazy::Loaded(schemas) => sum_known(schemas.iter().map(|s| count_tables(&s.tables, filter))),
            _ => None,
        }
    } else {
        count_tables(&db.tables, filter)
    }
}

fn count_conn(conn: &ConnState, filter: &str) -> Option<usize> {
    let has_schemas = conn.dialect().has_schemas();
    match &conn.databases {
        Lazy::Loaded(dbs) => sum_known(dbs.iter().map(|d| count_db(d, has_schemas, filter))),
        _ => None,
    }
}

/// Counts matches, finds the first one, and (while searching) asks connected
/// databases for any table lists that aren't loaded yet so they can be searched.
pub fn search(session: &Session, filter: &str, actions: &mut Vec<Action>) -> SearchInfo {
    let filter = filter.trim().to_lowercase();
    let mut info = SearchInfo::default();
    if filter.is_empty() {
        return info;
    }
    let visit = |conn_id: u64,
                 db: &str,
                 schema: Option<&str>,
                 tables: &Lazy<Vec<TableInfo>>,
                 info: &mut SearchInfo,
                 actions: &mut Vec<Action>| {
        match tables {
            Lazy::Loaded(list) => {
                // Same order as the tree: tables first, then views.
                for kind in [TableKind::Table, TableKind::View] {
                    for t in list.iter().filter(|t| t.kind == kind && is_match(&t.name, &filter)) {
                        info.matches += 1;
                        if info.first.is_none() {
                            let table =
                                TableRef { database: db.into(), schema: schema.map(Into::into), name: t.name.clone() };
                            info.first = Some((conn_id, table));
                        }
                    }
                }
            }
            Lazy::Loading => info.pending = true,
            Lazy::NotLoaded => {
                info.pending = true;
                actions.push(Action::Request {
                    conn: conn_id,
                    target: Target::Tables { db: db.into(), schema: schema.map(Into::into) },
                    req: Request::Tables { database: db.into(), schema: schema.map(Into::into) },
                });
            }
            Lazy::Failed(_) => {}
        }
    };
    for conn in &session.conns {
        let id = conn.cfg.id;
        let dialect = conn.dialect();
        match &conn.databases {
            // Not connected yet: connect so its tables can be searched.
            Lazy::NotLoaded if !matches!(conn.status, ConnStatus::Failed(_)) => {
                info.pending = true;
                actions.push(Action::Request { conn: id, target: Target::Databases, req: Request::Databases });
            }
            Lazy::Loading => info.pending = true,
            Lazy::Loaded(dbs) => {
                for db in dbs.iter().filter(|d| searchable_db(dialect, &d.name)).take(MAX_SEARCH_DATABASES) {
                    if !dialect.has_schemas() {
                        visit(id, &db.name, None, &db.tables, &mut info, actions);
                        continue;
                    }
                    match &db.schemas {
                        Lazy::Loaded(schemas) => {
                            for s in schemas {
                                visit(id, &db.name, Some(&s.name), &s.tables, &mut info, actions);
                            }
                        }
                        Lazy::NotLoaded => {
                            info.pending = true;
                            actions.push(Action::Request {
                                conn: id,
                                target: Target::Schemas { db: db.name.clone() },
                                req: Request::Schemas { database: db.name.clone() },
                            });
                        }
                        Lazy::Loading => info.pending = true,
                        Lazy::Failed(_) => {}
                    }
                }
            }
            _ => {}
        }
    }
    info
}

/// The table name with every matching word highlighted.
fn highlighted(ui: &egui::Ui, name: &str, filter: &str, p: &Palette) -> egui::WidgetText {
    let lower = name.to_lowercase();
    // Byte offsets are only valid if lower-casing kept the byte length.
    if filter.trim().is_empty() || lower.len() != name.len() {
        return RichText::new(name).into();
    }
    // Ranges of each word's first occurrence, merged where they overlap.
    let mut ranges: Vec<(usize, usize)> =
        filter.split_whitespace().filter_map(|w| lower.find(w).map(|start| (start, start + w.len()))).collect();
    ranges.sort();
    let mut merged: Vec<(usize, usize)> = vec![];
    for (a, b) in ranges {
        match merged.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    let font = egui::TextStyle::Body.resolve(ui.style());
    let plain = egui::TextFormat::simple(font.clone(), ui.visuals().text_color());
    let hit =
        egui::TextFormat { background: p.accent.gamma_multiply(0.18), ..egui::TextFormat::simple(font, p.accent) };
    let mut job = egui::text::LayoutJob::default();
    let mut pos = 0;
    for (a, b) in merged {
        job.append(&name[pos..a], 0.0, plain.clone());
        job.append(&name[a..b], 0.0, hit.clone());
        pos = b;
    }
    job.append(&name[pos..], 0.0, plain);
    job.into()
}

fn icon(icon: &str, color: egui::Color32) -> RichText {
    RichText::new(icon).color(color).size(15.0)
}

fn loading_row(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0));
        ui.label(RichText::new(text).color(p.muted).small());
    });
}

/// A failed load: a readable message, the raw error underneath, and a Retry
/// button (plus an optional extra action). Returns which button was clicked.
fn error_block(ui: &mut egui::Ui, p: &Palette, e: &str, headline: &str, extra: Option<(&str, &str)>) -> (bool, bool) {
    let headline = if quarry_core::is_connection_lost(e) { "Lost the connection to the server" } else { headline };
    let mut clicked = (false, false);
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(ic::WARNING_CIRCLE).color(p.danger));
        ui.label(RichText::new(headline).color(p.danger));
    });
    ui.add(egui::Label::new(RichText::new(e.trim()).small().color(p.muted)).wrap().selectable(true));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        clicked.0 = ui.button(theme::il(ic::ARROWS_CLOCKWISE, "Retry")).clicked();
        if let Some((icon, label)) = extra {
            clicked.1 = ui.button(theme::il(icon, label)).clicked();
        }
    });
    ui.add_space(4.0);
    clicked
}

fn connection_node(ui: &mut egui::Ui, p: &Palette, conn: &ConnState, filter: &str, actions: &mut Vec<Action>) {
    let id = conn.cfg.id;
    let (dot_color, filled) = match &conn.status {
        ConnStatus::Connected => (p.success, true),
        ConnStatus::Connecting => (p.warning, true),
        ConnStatus::Failed(_) => (p.danger, true),
        ConnStatus::Disconnected => (p.muted, false),
    };
    let row_right = ui.max_rect().right();
    let kind_color = if conn.worker.is_some() { theme::kind_color(conn.cfg.kind) } else { p.muted };

    let resp =
        theme::collapsing((icon(theme::kind_icon(conn.cfg.kind), kind_color), RichText::new(&conn.cfg.name).strong()))
            .id_salt(("conn", id))
            .default_open(crate::dev::is_demo())
            .open(force_open(count_conn(conn, filter), filter))
            .show(ui, |ui| match &conn.databases {
                Lazy::NotLoaded => {
                    actions.push(Action::Request { conn: id, target: Target::Databases, req: Request::Databases });
                    loading_row(ui, p, "Connecting…");
                }
                Lazy::Loading => {
                    loading_row(ui, p, if conn.status == ConnStatus::Connecting { "Connecting…" } else { "Loading…" });
                }
                Lazy::Failed(e) => {
                    let (retry, edit) = error_block(ui, p, e, "Could not connect", Some((ic::PENCIL_SIMPLE, "Edit…")));
                    if retry {
                        actions.push(Action::RefreshConnection(id));
                    }
                    if edit {
                        actions.push(Action::EditConnection(id));
                    }
                }
                Lazy::Loaded(dbs) => {
                    for db in dbs {
                        if filter.is_empty()
                            || count_db(db, conn.dialect().has_schemas(), filter).is_some_and(|n| n > 0)
                        {
                            database_node(ui, p, conn, db, filter, actions);
                        }
                    }
                }
            });

    // Status dot at the right edge of the header row.
    let hr = resp.header_response.rect;
    let c = egui::pos2(row_right - 8.0, hr.center().y);
    if filled {
        ui.painter().circle_filled(c, 3.5, dot_color);
    } else {
        ui.painter().circle_stroke(c, 3.0, egui::Stroke::new(1.2, dot_color));
    }

    let tip = match &conn.status {
        ConnStatus::Failed(e) => format!("{}\n\n{e}", conn.cfg.summary()),
        _ => format!("{} · {}", conn.cfg.kind.label(), conn.cfg.summary()),
    };
    resp.header_response.on_hover_text(tip).quarry_menu(|ui| {
        if conn.cfg.kind != DbKind::Sqlite && theme::menu_item(ui, ic::DATABASE, "New Database") {
            actions.push(Action::ObjectDialog(ObjectKind::NewDatabase { conn: id, dialect: conn.dialect() }));
            ui.close();
        }
        if theme::menu_item(ui, ic::NOTE_PENCIL, "New Query") {
            actions.push(Action::NewQuery { conn: Some(id), db: None, sql: None });
            ui.close();
        }
        if theme::menu_item(ui, ic::ARROWS_CLOCKWISE, "Refresh") {
            actions.push(Action::RefreshConnection(id));
            ui.close();
        }
        ui.separator();
        if theme::menu_item(ui, ic::PENCIL_SIMPLE, "Edit Connection") {
            actions.push(Action::EditConnection(id));
            ui.close();
        }
        if theme::menu_item(ui, ic::COPY, "Duplicate Connection") {
            actions.push(Action::DuplicateConnection(id));
            ui.close();
        }
        if conn.worker.is_some() && theme::menu_item(ui, ic::PLUGS, "Close Connection") {
            actions.push(Action::Disconnect(id));
            ui.close();
        }
        ui.separator();
        if theme::menu_item(ui, ic::TRASH, "Delete Connection") {
            actions.push(Action::DeleteConnection(id));
            ui.close();
        }
    });
}

fn database_node(
    ui: &mut egui::Ui,
    p: &Palette,
    conn: &ConnState,
    db: &DbNode,
    filter: &str,
    actions: &mut Vec<Action>,
) {
    let id = conn.cfg.id;
    let dialect = conn.dialect();
    let resp = theme::collapsing((icon(ic::DATABASE, p.muted), RichText::new(&db.name)))
        .id_salt(("db", id, &db.name))
        .default_open(crate::dev::is_demo())
        .open(force_open(count_db(db, dialect.has_schemas(), filter), filter))
        .show(ui, |ui| {
            if dialect.has_schemas() {
                match &db.schemas {
                    Lazy::NotLoaded => {
                        actions.push(Action::Request {
                            conn: id,
                            target: Target::Schemas { db: db.name.clone() },
                            req: Request::Schemas { database: db.name.clone() },
                        });
                        loading_row(ui, p, "Loading…");
                    }
                    Lazy::Loading => loading_row(ui, p, "Loading…"),
                    Lazy::Failed(e) => {
                        if error_block(ui, p, e, "Could not load", None).0 {
                            actions.push(Action::RefreshNode { conn: id, db: db.name.clone(), schema: None });
                        }
                    }
                    Lazy::Loaded(schemas) => {
                        for s in schemas {
                            let count = count_tables(&s.tables, filter);
                            if !filter.is_empty() && !count.is_some_and(|n| n > 0) {
                                continue;
                            }
                            let r = theme::collapsing((icon(ic::FOLDER_SIMPLE, p.folder_icon), RichText::new(&s.name)))
                                .id_salt(("schema", id, &db.name, &s.name))
                                .default_open(s.name == "public")
                                .open(force_open(count, filter))
                                .show(ui, |ui| {
                                    table_list(ui, p, conn, &db.name, Some(&s.name), &s.tables, filter, actions);
                                });
                            r.header_response.quarry_menu(|ui| node_menu(ui, conn, &db.name, Some(&s.name), actions));
                        }
                    }
                }
            } else {
                table_list(ui, p, conn, &db.name, None, &db.tables, filter, actions);
            }
        });
    resp.header_response.quarry_menu(|ui| node_menu(ui, conn, &db.name, None, actions));
}

/// Context menu for a database node (`schema == None`) or a schema node.
fn node_menu(ui: &mut egui::Ui, conn: &ConnState, db: &str, schema: Option<&str>, actions: &mut Vec<Action>) {
    let p = theme::palette(ui);
    let id = conn.cfg.id;
    let dialect = conn.dialect();
    // New tables/views in a Postgres database node go to `public`.
    let target_schema = schema.map(str::to_string).or_else(|| dialect.has_schemas().then(|| "public".to_string()));
    if theme::menu_item(ui, ic::TABLE, "New Table") {
        actions.push(Action::OpenDesigner { conn: id, db: db.to_string(), schema: target_schema.clone(), table: None });
        ui.close();
    }
    if theme::menu_item(ui, ic::EYE, "New View") {
        let sql = ddl::view_template(dialect, db, target_schema.as_deref());
        actions.push(Action::NewQuery { conn: Some(id), db: Some(db.to_string()), sql: Some(sql) });
        ui.close();
    }
    if schema.is_none() && dialect.has_schemas() && theme::menu_item(ui, ic::FOLDER_SIMPLE_PLUS, "New Schema") {
        actions.push(Action::ObjectDialog(ObjectKind::NewSchema { conn: id, db: db.to_string() }));
        ui.close();
    }
    if theme::menu_item(ui, ic::NOTE_PENCIL, "New Query") {
        actions.push(Action::NewQuery { conn: Some(id), db: Some(db.to_string()), sql: None });
        ui.close();
    }
    if theme::menu_item(ui, ic::ARROWS_CLOCKWISE, "Refresh") {
        actions.push(Action::RefreshNode { conn: id, db: db.to_string(), schema: schema.map(str::to_string) });
        ui.close();
    }
    let drop = match (schema, dialect) {
        (Some(s), _) => Some((
            "Drop Schema",
            Confirm {
                title: "Drop Schema".into(),
                message: format!("Permanently drop schema \"{s}\" and EVERYTHING in it (tables, views, data)?"),
                conn: id,
                database: Some(db.to_string()),
                sql: ddl::drop_schema(dialect, s),
                target: Target::TreeAction {
                    refresh: Refresh::Schemas { db: db.to_string() },
                    what: format!("Drop schema {s}"),
                },
                request: None,
            },
        )),
        (None, Dialect::MySql | Dialect::Postgres) => Some((
            "Drop Database",
            Confirm {
                title: "Drop Database".into(),
                message: format!("Permanently drop database \"{db}\" and ALL of its data? This cannot be undone."),
                conn: id,
                database: None,
                sql: ddl::drop_database(dialect, db),
                target: Target::TreeAction { refresh: Refresh::Databases, what: format!("Drop database {db}") },
                request: Some(Request::DropDatabase { name: db.to_string(), dialect }),
            },
        )),
        _ => None,
    };
    if let Some((label, confirm)) = drop {
        ui.separator();
        let text = RichText::new(theme::il(ic::TRASH, label)).color(p.danger);
        if ui.add(egui::Button::new(text).frame_when_inactive(false)).clicked() {
            actions.push(Action::Confirm(confirm));
            ui.close();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn table_list(
    ui: &mut egui::Ui,
    p: &Palette,
    conn: &ConnState,
    db: &str,
    schema: Option<&str>,
    tables: &Lazy<Vec<TableInfo>>,
    filter: &str,
    actions: &mut Vec<Action>,
) {
    let id = conn.cfg.id;
    let tables = match tables {
        Lazy::NotLoaded => {
            actions.push(Action::Request {
                conn: id,
                target: Target::Tables { db: db.to_string(), schema: schema.map(str::to_string) },
                req: Request::Tables { database: db.to_string(), schema: schema.map(str::to_string) },
            });
            loading_row(ui, p, "Loading…");
            return;
        }
        Lazy::Loading => {
            loading_row(ui, p, "Loading…");
            return;
        }
        Lazy::Failed(e) => {
            if error_block(ui, p, e, "Could not load", None).0 {
                actions.push(Action::RefreshNode { conn: id, db: db.to_string(), schema: schema.map(str::to_string) });
            }
            return;
        }
        Lazy::Loaded(t) => t,
    };

    for (kind, label, group_icon) in [(TableKind::Table, "Tables", ic::TABLE), (TableKind::View, "Views", ic::EYE)] {
        let items: Vec<&TableInfo> = tables
            .iter()
            .filter(|t| t.kind == kind && (filter.is_empty() || t.name.to_lowercase().contains(filter)))
            .collect();
        // Hide empty Views groups, and any empty group while searching.
        if items.is_empty() && (kind == TableKind::View || !filter.is_empty()) {
            continue;
        }
        let color = if kind == TableKind::Table { p.table_icon } else { p.view_icon };
        let group = theme::collapsing((
            icon(ic::FOLDER, color.gamma_multiply(0.8)),
            RichText::new(label),
            RichText::new(items.len().to_string()).small().color(p.muted),
        ))
        .id_salt(("group", id, db, schema, label))
        .default_open(kind == TableKind::Table)
        .open((!filter.is_empty()).then_some(true))
        .show(ui, |ui| {
            if items.is_empty() {
                ui.label(
                    RichText::new(if filter.is_empty() { "No items" } else { "No matches" }).small().color(p.muted),
                );
            }
            for t in items {
                table_item(ui, p, conn, db, schema, t, group_icon, color, filter, actions);
            }
        });
        group.header_response.quarry_menu(|ui| {
            let (what, icon_name) =
                if kind == TableKind::Table { ("New Table", ic::TABLE) } else { ("New View", ic::EYE) };
            if theme::menu_item(ui, icon_name, what) {
                actions.push(if kind == TableKind::Table {
                    Action::OpenDesigner {
                        conn: id,
                        db: db.to_string(),
                        schema: schema.map(str::to_string),
                        table: None,
                    }
                } else {
                    let sql = ddl::view_template(conn.dialect(), db, schema);
                    Action::NewQuery { conn: Some(id), db: Some(db.to_string()), sql: Some(sql) }
                });
                ui.close();
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn table_item(
    ui: &mut egui::Ui,
    p: &Palette,
    conn: &ConnState,
    db: &str,
    schema: Option<&str>,
    t: &TableInfo,
    item_icon: &str,
    color: egui::Color32,
    filter: &str,
    actions: &mut Vec<Action>,
) {
    let id = conn.cfg.id;
    let dialect = conn.dialect();
    let table = TableRef { database: db.to_string(), schema: schema.map(str::to_string), name: t.name.clone() };
    let r = ui
        .add(
            egui::Button::selectable(false, (icon(item_icon, color), highlighted(ui, &t.name, filter, p)))
                .frame_when_inactive(false)
                .min_size(egui::vec2(ui.available_width(), 24.0)),
        )
        .on_hover_text("Double-click to open");
    if r.double_clicked() {
        actions.push(Action::OpenTable { conn: id, table: table.clone(), mode: TableMode::Data });
    }
    r.quarry_menu(|ui| {
        if theme::menu_item(ui, ic::TABLE, "Open Table") {
            actions.push(Action::OpenTable { conn: id, table: table.clone(), mode: TableMode::Data });
            ui.close();
        }
        if theme::menu_item(ui, ic::WRENCH, "Structure") {
            actions.push(Action::OpenTable { conn: id, table: table.clone(), mode: TableMode::Structure });
            ui.close();
        }
        if theme::menu_item(ui, ic::CODE, "DDL") {
            actions.push(Action::OpenTable { conn: id, table: table.clone(), mode: TableMode::Ddl });
            ui.close();
        }
        ui.separator();
        if theme::menu_item(ui, ic::NOTE_PENCIL, "New Query") {
            let sql = format!("SELECT * FROM {} LIMIT 100;", dialect.qualified(&table));
            actions.push(Action::NewQuery { conn: Some(id), db: Some(db.to_string()), sql: Some(sql) });
            ui.close();
        }
        if t.kind == TableKind::Table {
            ui.separator();
            if theme::menu_item(ui, ic::PENCIL_RULER, "Design Table") {
                actions.push(Action::OpenDesigner {
                    conn: id,
                    db: db.to_string(),
                    schema: schema.map(str::to_string),
                    table: Some(t.name.clone()),
                });
                ui.close();
            }
            if theme::menu_item(ui, ic::TEXT_T, "Rename") {
                actions.push(Action::ObjectDialog(ObjectKind::RenameTable { conn: id, table: table.clone(), dialect }));
                ui.close();
            }
            if theme::menu_item(ui, ic::COPY_SIMPLE, "Duplicate") {
                actions.push(Action::ObjectDialog(ObjectKind::DuplicateTable {
                    conn: id,
                    table: table.clone(),
                    dialect,
                }));
                ui.close();
            }
        }
        if theme::menu_item(ui, ic::COPY, "Copy Name") {
            ui.ctx().copy_text(t.name.clone());
            ui.close();
        }
        ui.separator();
        let q = dialect.qualified(&table);
        let target = |what: String| Target::TreeAction {
            refresh: Refresh::Tables { db: db.to_string(), schema: schema.map(str::to_string) },
            what,
        };
        if t.kind == TableKind::Table && theme::menu_item(ui, ic::BROOM, "Empty Table") {
            let sql = match dialect {
                Dialect::Sqlite => format!("DELETE FROM {q}"),
                _ => format!("TRUNCATE TABLE {q}"),
            };
            actions.push(Action::Confirm(Confirm {
                title: "Empty Table".into(),
                message: format!("Delete ALL rows from \"{}\"? This cannot be undone.", t.name),
                conn: id,
                database: Some(db.to_string()),
                sql,
                target: target(format!("Empty {}", t.name)),
                request: None,
            }));
            ui.close();
        }
        let (what, kw) = if t.kind == TableKind::View { ("View", "VIEW") } else { ("Table", "TABLE") };
        let drop_label = RichText::new(theme::il(ic::TRASH, &format!("Drop {what}"))).color(p.danger);
        if ui.add(egui::Button::new(drop_label).frame_when_inactive(false)).clicked() {
            actions.push(Action::Confirm(Confirm {
                title: format!("Drop {what}"),
                message: format!("Permanently drop {} \"{}\"? This cannot be undone.", what.to_lowercase(), t.name),
                conn: id,
                database: Some(db.to_string()),
                sql: format!("DROP {kw} {q}"),
                target: target(format!("Drop {}", t.name)),
                request: None,
            }));
            ui.close();
        }
    });
}

/// While searching, branches with matches are forced open; others keep their state.
fn force_open(count: Option<usize>, filter: &str) -> Option<bool> {
    (!filter.is_empty() && count.is_some_and(|n| n > 0)).then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_rules() {
        assert!(is_match("customer_orders", "ord"));
        assert!(is_match("customer_orders", "cust ord"), "words in any order");
        assert!(is_match("Customer_Orders", "ord cust"));
        assert!(!is_match("customers", "cust ord"), "every word must match");
        assert!(is_match("anything", ""));
        assert!(!searchable_db(Dialect::MySql, "information_schema"));
        assert!(searchable_db(Dialect::MySql, "shop"));
        assert!(searchable_db(Dialect::Postgres, "postgres"));
    }

    #[test]
    fn counts_and_unknowns() {
        let t = |n: &str| TableInfo { name: n.into(), kind: TableKind::Table };
        let loaded = Lazy::Loaded(vec![t("orders"), t("users")]);
        assert_eq!(count_tables(&loaded, "ord"), Some(1));
        assert_eq!(count_tables(&Lazy::NotLoaded, "ord"), None);
        assert_eq!(sum_known([None, Some(2), None, Some(1)].into_iter()), Some(3));
        assert_eq!(sum_known([None, None].into_iter()), None);
    }
}
