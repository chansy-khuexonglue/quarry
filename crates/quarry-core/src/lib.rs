//! # quarry-core
//!
//! UI-independent engine for Quarry: connection settings, the [`Driver`]
//! abstraction with SQLite / PostgreSQL / MySQL backends, a background
//! [`Worker`] per connection, and the [`ChangeSet`] that turns grid edits into SQL.
//!
//! Any front-end (the egui desktop app, a CLI, a TUI…) can build on this crate.

pub mod ai;
pub mod changes;
pub mod completion;
pub mod config;
pub mod ddl;
pub mod dialect;
pub mod driver;
pub mod drivers;
pub mod editing;
pub mod model;
pub mod queries;
pub mod worker;

pub use ai::AiSettings;
pub use changes::{ChangeSet, RowId, pk_indices};
pub use completion::{Suggestion, SuggestionKind};
pub use config::{AppConfig, ConnectionConfig, DbKind};
pub use dialect::{Dialect, foreign_syntax};
pub use driver::{Driver, cell_str, connect, first_rows, is_connection_lost, synth_ddl, test_connection};
pub use model::{Cell, ColumnInfo, MAX_ROWS, ResultSet, TableInfo, TableKind, TableRef};
pub use queries::{FolderNode, QueryStore, SavedQuery, find_folder};
pub use worker::{Notify, Reply, Request, Response, Worker};
