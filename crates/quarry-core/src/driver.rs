//! The `Driver` trait every database backend implements, plus shared helpers.

use crate::config::{ConnectionConfig, DbKind};
use crate::dialect::Dialect;
use crate::drivers;
use crate::model::{Cell, ColumnInfo, ResultSet, TableInfo, TableRef};

pub trait Driver: Send {
    fn databases(&mut self) -> Result<Vec<String>, String>;
    fn schemas(&mut self, database: &str) -> Result<Vec<String>, String>;
    fn tables(&mut self, database: &str, schema: Option<&str>) -> Result<Vec<TableInfo>, String>;
    fn columns(&mut self, table: &TableRef) -> Result<Vec<ColumnInfo>, String>;
    fn ddl(&mut self, table: &TableRef) -> Result<String, String>;
    /// Execute one or more SQL statements in the context of `database`.
    fn execute(&mut self, database: Option<&str>, sql: &str) -> Result<Vec<ResultSet>, String>;
    /// Execute statements atomically (in a transaction).
    fn execute_transaction(&mut self, database: Option<&str>, stmts: &[String]) -> Result<u64, String>;
    /// Drops a whole database. Backends that hold per-database connections
    /// (PostgreSQL) override this to release them first.
    fn drop_database(&mut self, name: &str, dialect: Dialect) -> Result<(), String> {
        self.execute(None, &crate::ddl::drop_database(dialect, name)).map(|_| ())
    }
    /// Checks that the server connection is still alive (servers drop idle
    /// connections). `false` means the caller should reconnect.
    fn ping(&mut self) -> bool {
        true
    }
}

/// True if `error` means the connection to the server is gone (closed by the
/// server after being idle, network drop, server restart…), as opposed to an
/// error in the request itself.
pub fn is_connection_lost(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    [
        "broken pipe",
        "os error 32",
        "connection reset",
        "os error 54",
        "os error 104",
        "server has gone away",
        "lost connection",
        "connection closed",
        "connection was aborted",
        "codecerror",
        "unexpected eof",
        "unexpectedeof",
        "unexpected end of file",
    ]
    .iter()
    .any(|needle| e.contains(needle))
}

pub fn connect(cfg: &ConnectionConfig) -> Result<Box<dyn Driver>, String> {
    match cfg.kind {
        DbKind::Sqlite => Ok(Box::new(drivers::sqlite::SqliteDriver::connect(cfg)?)),
        DbKind::Postgres => Ok(Box::new(drivers::postgres::PostgresDriver::connect(cfg)?)),
        DbKind::MySql => Ok(Box::new(drivers::mysql::MySqlDriver::connect(cfg)?)),
    }
}

/// Test a connection synchronously (used by the connection dialog on a thread).
pub fn test_connection(cfg: &ConnectionConfig) -> Result<(), String> {
    let mut d = connect(cfg)?;
    d.execute(None, "SELECT 1").map(|_| ())
}

/// Helper: run a query and return the first result set's rows.
pub fn first_rows(d: &mut dyn Driver, database: Option<&str>, sql: &str) -> Result<Vec<Vec<Cell>>, String> {
    Ok(d.execute(database, sql)?.into_iter().find(|r| r.has_rows()).map(|r| r.rows).unwrap_or_default())
}

pub fn cell_str(row: &[Cell], i: usize) -> String {
    row.get(i).cloned().flatten().unwrap_or_default()
}

/// Build a simple CREATE TABLE statement from column metadata.
pub fn synth_ddl(dialect: Dialect, table: &TableRef, cols: &[ColumnInfo]) -> String {
    let mut lines: Vec<String> = cols
        .iter()
        .map(|c| {
            let mut s = format!("  {} {}", dialect.quote_ident(&c.name), c.data_type);
            if !c.nullable {
                s.push_str(" NOT NULL");
            }
            if let Some(d) = &c.default {
                s.push_str(&format!(" DEFAULT {d}"));
            }
            s
        })
        .collect();
    let pks: Vec<String> = cols.iter().filter(|c| c.primary_key).map(|c| dialect.quote_ident(&c.name)).collect();
    if !pks.is_empty() {
        lines.push(format!("  PRIMARY KEY ({})", pks.join(", ")));
    }
    format!("CREATE TABLE {} (\n{}\n);", dialect.qualified(table), lines.join(",\n"))
}
