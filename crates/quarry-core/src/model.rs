//! Core data types shared by drivers and front-ends.

/// Maximum number of rows kept in memory for a single result set.
pub const MAX_ROWS: usize = 50_000;

pub type Cell = Option<String>; // None == SQL NULL

#[derive(Clone, Debug, Default)]
pub struct ResultSet {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// Rows affected, for statements that don't return rows.
    pub affected: Option<u64>,
    pub truncated: bool,
}

impl ResultSet {
    pub fn has_rows(&self) -> bool {
        !self.columns.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableKind {
    Table,
    View,
}

#[derive(Clone, Debug)]
pub struct TableInfo {
    pub name: String,
    pub kind: TableKind,
}

#[derive(Clone, Debug)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub primary_key: bool,
}

/// Fully-qualified reference to a table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TableRef {
    pub database: String,
    pub schema: Option<String>,
    pub name: String,
}
