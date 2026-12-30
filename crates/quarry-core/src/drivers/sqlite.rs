use super::*;
use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::types::ValueRef;
use rusqlite::{Batch, Connection};

pub struct SqliteDriver {
    conn: Connection,
}

impl SqliteDriver {
    pub fn connect(cfg: &ConnectionConfig) -> Result<Self, String> {
        if cfg.file_path.trim().is_empty() {
            return Err("No database file selected".into());
        }
        let conn = Connection::open(cfg.file_path.trim()).map_err(|e| e.to_string())?;
        // Force the file to actually be read so a bad file fails at connect time.
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(())).map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }
}

fn value_to_cell(v: ValueRef<'_>) -> Cell {
    match v {
        ValueRef::Null => None,
        ValueRef::Integer(i) => Some(i.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
        ValueRef::Text(t) => Some(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Some(format!("<BLOB {} bytes>", b.len())),
    }
}

impl Driver for SqliteDriver {
    fn databases(&mut self) -> Result<Vec<String>, String> {
        let rows = first_rows(self, None, "PRAGMA database_list")?;
        Ok(rows.iter().map(|r| cell_str(r, 1)).filter(|n| n != "temp").collect())
    }

    fn schemas(&mut self, _database: &str) -> Result<Vec<String>, String> {
        Ok(vec![])
    }

    fn tables(&mut self, database: &str, _schema: Option<&str>) -> Result<Vec<TableInfo>, String> {
        let d = Dialect::Sqlite;
        let sql = format!(
            "SELECT name, type FROM {}.sqlite_master WHERE type IN ('table','view') \
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
            d.quote_ident(database)
        );
        let rows = first_rows(self, None, &sql)?;
        Ok(rows
            .iter()
            .map(|r| TableInfo {
                name: cell_str(r, 0),
                kind: if cell_str(r, 1) == "view" { TableKind::View } else { TableKind::Table },
            })
            .collect())
    }

    fn columns(&mut self, table: &TableRef) -> Result<Vec<ColumnInfo>, String> {
        let d = Dialect::Sqlite;
        let sql = format!("PRAGMA {}.table_info({})", d.quote_ident(&table.database), d.quote_ident(&table.name));
        let rows = first_rows(self, None, &sql)?;
        // cid, name, type, notnull, dflt_value, pk
        Ok(rows
            .iter()
            .map(|r| ColumnInfo {
                name: cell_str(r, 1),
                data_type: cell_str(r, 2),
                nullable: cell_str(r, 3) == "0",
                default: r.get(4).cloned().flatten(),
                primary_key: cell_str(r, 5) != "0",
            })
            .collect())
    }

    fn ddl(&mut self, table: &TableRef) -> Result<String, String> {
        let d = Dialect::Sqlite;
        let sql = format!(
            "SELECT sql FROM {}.sqlite_master WHERE tbl_name = {} AND sql IS NOT NULL \
             ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 0 ELSE 1 END",
            d.quote_ident(&table.database),
            d.quote_literal(&table.name)
        );
        let rows = first_rows(self, None, &sql)?;
        Ok(rows.iter().map(|r| format!("{};", cell_str(r, 0))).collect::<Vec<_>>().join("\n\n"))
    }

    fn execute(&mut self, _database: Option<&str>, sql: &str) -> Result<Vec<ResultSet>, String> {
        let mut out = Vec::new();
        let mut batch = Batch::new(&self.conn, sql);
        while let Some(mut stmt) = batch.next().map_err(|e| e.to_string())? {
            let ncols = stmt.column_count();
            if ncols > 0 {
                let columns: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
                let mut rs = ResultSet { columns, ..Default::default() };
                let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
                while let Some(row) = rows.next().map_err(|e| e.to_string())? {
                    if rs.rows.len() >= MAX_ROWS {
                        rs.truncated = true;
                        break;
                    }
                    let mut cells = Vec::with_capacity(ncols);
                    for i in 0..ncols {
                        cells.push(value_to_cell(row.get_ref(i).map_err(|e| e.to_string())?));
                    }
                    rs.rows.push(cells);
                }
                out.push(rs);
            } else {
                let n = stmt.execute([]).map_err(|e| e.to_string())?;
                out.push(ResultSet { affected: Some(n as u64), ..Default::default() });
            }
        }
        Ok(out)
    }

    fn execute_transaction(&mut self, _database: Option<&str>, stmts: &[String]) -> Result<u64, String> {
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        let mut total = 0u64;
        for s in stmts {
            total += tx.execute(s, []).map_err(|e| format!("{e}\n-- in: {s}"))? as u64;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(total)
    }
}
