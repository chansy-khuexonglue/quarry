//! UI intents (`Action`) and reply routing (`Target`, `Slot`).

use quarry_core::{Reply, Request, SavedQuery, TableRef};

/// Where a reply should be delivered.
#[derive(Clone, Debug)]
pub enum Target {
    Databases,
    Schemas {
        db: String,
    },
    Tables {
        db: String,
        schema: Option<String>,
    },
    /// Column metadata for the autocompletion cache.
    Columns {
        table: TableRef,
    },
    /// A tree context-menu action (drop/truncate). Refreshes the table list on success.
    /// A tree/DDL operation (create, drop, rename…). On success the given part
    /// of the object tree reloads; on failure the error is shown in a popup.
    TreeAction {
        refresh: Refresh,
        what: String,
    },
    Tab {
        tab: u64,
        slot: Slot,
    },
}

/// Which part of the object tree to reload after a DDL operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refresh {
    Databases,
    Schemas { db: String },
    Tables { db: String, schema: Option<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Query,
    Data,
    Count,
    Columns,
    Ddl,
    Save,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableMode {
    Data,
    Structure,
    Ddl,
}

/// UI intents collected during rendering and applied afterwards.
pub enum Action {
    Request {
        conn: u64,
        target: Target,
        req: Request,
    },
    OpenTable {
        conn: u64,
        table: TableRef,
        mode: TableMode,
    },
    NewQuery {
        conn: Option<u64>,
        db: Option<String>,
        sql: Option<String>,
    },
    NewConnection,
    EditConnection(u64),
    DuplicateConnection(u64),
    DeleteConnection(u64),
    Disconnect(u64),
    RefreshConnection(u64),
    RefreshNode {
        conn: u64,
        db: String,
        schema: Option<String>,
    },
    Confirm(Confirm),
    Status(String),
    /// Open the table designer: `table: None` creates a new table.
    OpenDesigner {
        conn: u64,
        db: String,
        schema: Option<String>,
        table: Option<String>,
    },
    /// New database / schema, rename / duplicate table dialogs.
    ObjectDialog(crate::ui::dialogs::object::ObjectKind),
    /// Save a query tab to a collection. Asks for a name and location the
    /// first time (or always with `save_as`), then overwrites in place.
    SaveQuery {
        tab: u64,
        save_as: bool,
    },
    OpenSavedQuery(SavedQuery),
    NewCollection,
    /// New folder inside this collection / folder path.
    NewQueryFolder(Vec<String>),
    /// New empty query in this collection / folder, opened in a tab.
    NewQueryIn(Vec<String>),
    RenameQueryFolder(Vec<String>),
    RenameSavedQuery(SavedQuery),
    DuplicateSavedQuery(SavedQuery),
    DeleteSavedQuery(SavedQuery),
    DeleteQueryFolder(Vec<String>),
    /// API key / model settings for the AI assistant.
    OpenAiSettings,
    /// Show the AI chat (secondary side bar).
    OpenAiChat,
    ToggleAiChat,
    /// Ask the AI chat about a failed query (from "Fix with AI").
    AiFix(String),
}

#[derive(Clone)]
pub struct Confirm {
    pub title: String,
    pub message: String,
    pub conn: u64,
    pub database: Option<String>,
    pub sql: String,
    pub target: Target,
    /// Sent instead of executing `sql` (which is then only shown), e.g. DropDatabase.
    pub request: Option<Request>,
}

pub struct TabEvent {
    pub tab: u64,
    pub slot: Slot,
    pub result: Result<Reply, String>,
}
