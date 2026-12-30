use super::*;
use ::mysql::prelude::Queryable;
use ::mysql::{Conn, OptsBuilder, SslOpts, Value};

pub struct MySqlDriver {
    conn: Conn,
}

impl MySqlDriver {
    pub fn connect(cfg: &ConnectionConfig) -> Result<Self, String> {
        let db = cfg.database.trim();
        let mut opts = OptsBuilder::new()
            .ip_or_hostname(Some(cfg.host.clone()))
            .tcp_port(cfg.port)
            .user(Some(cfg.user.clone()))
            .pass(Some(cfg.password.clone()))
            .db_name(if db.is_empty() { None } else { Some(db.to_string()) })
            .tcp_connect_timeout(Some(std::time::Duration::from_secs(10)));
        if cfg.use_ssl {
            opts = opts.ssl_opts(SslOpts::default().with_danger_accept_invalid_certs(true));
        }
        let conn = Conn::new(opts).map_err(|e| match e {
            ::mysql::Error::DriverError(d) => d.to_string(),
            ::mysql::Error::IoError(io) => format!("Could not connect: {io}"),
            other => other.to_string(),
        })?;
        Ok(Self { conn })
    }

    fn use_db(&mut self, database: Option<&str>) -> Result<(), String> {
        if let Some(db) = database.filter(|d| !d.is_empty()) {
            self.conn.select_db(db).map_err(mysql_err)?;
        }
        Ok(())
    }
}

/// Error text as MySQL tools show it: `ERROR 1046 (3D000): No database selected`
/// (the driver's own `Display` wraps it as `MySqlError { … }`).
fn mysql_err(e: ::mysql::Error) -> String {
    match e {
        ::mysql::Error::MySqlError(e) => e.to_string(),
        ::mysql::Error::DriverError(d) => d.to_string(),
        other => other.to_string(),
    }
}

fn value_to_cell(v: Value) -> Cell {
    match v {
        Value::NULL => None,
        Value::Bytes(b) => Some(match String::from_utf8(b) {
            Ok(s) => s,
            Err(e) => format!("<BINARY {} bytes>", e.as_bytes().len()),
        }),
        Value::Int(i) => Some(i.to_string()),
        Value::UInt(u) => Some(u.to_string()),
        Value::Float(f) => Some(f.to_string()),
        Value::Double(f) => Some(f.to_string()),
        Value::Date(y, mo, d, h, mi, s, us) => Some(if us > 0 {
            format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}.{us:06}")
        } else {
            format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
        }),
        Value::Time(neg, days, h, mi, s, _us) => {
            let hours = days * 24 + h as u32;
            Some(format!("{}{hours:02}:{mi:02}:{s:02}", if neg { "-" } else { "" }))
        }
    }
}

impl Driver for MySqlDriver {
    fn databases(&mut self) -> Result<Vec<String>, String> {
        let rows = first_rows(self, None, "SHOW DATABASES")?;
        Ok(rows.iter().map(|r| cell_str(r, 0)).collect())
    }

    fn schemas(&mut self, _database: &str) -> Result<Vec<String>, String> {
        Ok(vec![])
    }

    fn tables(&mut self, database: &str, _schema: Option<&str>) -> Result<Vec<TableInfo>, String> {
        let sql = format!(
            "SELECT TABLE_NAME, TABLE_TYPE FROM information_schema.TABLES \
             WHERE TABLE_SCHEMA = {} ORDER BY TABLE_NAME",
            Dialect::MySql.quote_literal(database)
        );
        let rows = first_rows(self, None, &sql)?;
        Ok(rows
            .iter()
            .map(|r| TableInfo {
                name: cell_str(r, 0),
                kind: if cell_str(r, 1).contains("VIEW") { TableKind::View } else { TableKind::Table },
            })
            .collect())
    }

    fn columns(&mut self, table: &TableRef) -> Result<Vec<ColumnInfo>, String> {
        let d = Dialect::MySql;
        let sql = format!(
            "SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, COLUMN_KEY \
             FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} \
             ORDER BY ORDINAL_POSITION",
            d.quote_literal(&table.database),
            d.quote_literal(&table.name)
        );
        let rows = first_rows(self, None, &sql)?;
        Ok(rows
            .iter()
            .map(|r| ColumnInfo {
                name: cell_str(r, 0),
                data_type: cell_str(r, 1),
                nullable: cell_str(r, 2) == "YES",
                default: r.get(3).cloned().flatten(),
                primary_key: cell_str(r, 4) == "PRI",
            })
            .collect())
    }

    fn ddl(&mut self, table: &TableRef) -> Result<String, String> {
        let sql = format!("SHOW CREATE TABLE {}", Dialect::MySql.qualified(table));
        let rows = first_rows(self, None, &sql)?;
        Ok(rows.first().map(|r| format!("{};", cell_str(r, 1))).unwrap_or_default())
    }

    fn execute(&mut self, database: Option<&str>, sql: &str) -> Result<Vec<ResultSet>, String> {
        self.use_db(database)?;
        let mut out = Vec::new();
        let mut result = self.conn.query_iter(sql).map_err(mysql_err)?;
        while let Some(set) = result.iter() {
            let columns: Vec<String> = set.columns().as_ref().iter().map(|c| c.name_str().into_owned()).collect();
            let mut rs = ResultSet { columns, ..Default::default() };
            if rs.columns.is_empty() {
                rs.affected = Some(set.affected_rows());
            }
            for row in set {
                let row = row.map_err(mysql_err)?;
                if rs.rows.len() >= MAX_ROWS {
                    rs.truncated = true;
                    continue; // drain remaining rows
                }
                rs.rows.push(row.unwrap().into_iter().map(value_to_cell).collect());
            }
            out.push(rs);
        }
        Ok(out)
    }

    fn ping(&mut self) -> bool {
        self.conn.ping().is_ok()
    }

    fn execute_transaction(&mut self, database: Option<&str>, stmts: &[String]) -> Result<u64, String> {
        self.use_db(database)?;
        let mut tx = self.conn.start_transaction(::mysql::TxOpts::default()).map_err(mysql_err)?;
        let mut total = 0;
        for s in stmts {
            tx.query_drop(s).map_err(|e| format!("{}\n-- in: {s}", mysql_err(e)))?;
            total += tx.affected_rows();
        }
        tx.commit().map_err(mysql_err)?;
        Ok(total)
    }
}
