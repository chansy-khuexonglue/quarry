use super::*;
use ::postgres::{Client, NoTls, SimpleQueryMessage};
use std::collections::HashMap;

/// PostgreSQL connections are bound to a single database, so we keep one
/// client per database and open them lazily as the user browses.
pub struct PostgresDriver {
    cfg: ConnectionConfig,
    clients: HashMap<String, Client>,
}

fn pg_err(e: ::postgres::Error) -> String {
    match e.as_db_error() {
        Some(db) => {
            let mut s = format!("{}: {}", db.severity(), db.message());
            if let Some(d) = db.detail() {
                s.push_str(&format!("\nDETAIL: {d}"));
            }
            if let Some(h) = db.hint() {
                s.push_str(&format!("\nHINT: {h}"));
            }
            s
        }
        None => e.to_string(),
    }
}

impl PostgresDriver {
    pub fn connect(cfg: &ConnectionConfig) -> Result<Self, String> {
        let mut d = Self { cfg: cfg.clone(), clients: HashMap::new() };
        let default_db = d.default_db();
        d.client(&default_db)?;
        Ok(d)
    }

    fn default_db(&self) -> String {
        if self.cfg.database.trim().is_empty() { "postgres".into() } else { self.cfg.database.trim().to_string() }
    }

    fn client(&mut self, database: &str) -> Result<&mut Client, String> {
        if !self.clients.contains_key(database) {
            let mut c = ::postgres::Config::new();
            c.host(&self.cfg.host)
                .port(self.cfg.port)
                .user(&self.cfg.user)
                .password(&self.cfg.password)
                .dbname(database)
                .application_name("quarry")
                .connect_timeout(std::time::Duration::from_secs(10));
            let client = if self.cfg.use_ssl {
                let tls = native_tls::TlsConnector::builder()
                    .danger_accept_invalid_certs(true)
                    .build()
                    .map_err(|e| e.to_string())?;
                c.connect(postgres_native_tls::MakeTlsConnector::new(tls))
            } else {
                c.connect(NoTls)
            }
            .map_err(pg_err)?;
            self.clients.insert(database.to_string(), client);
        }
        Ok(self.clients.get_mut(database).unwrap())
    }

    fn client_for(&mut self, database: Option<&str>) -> Result<&mut Client, String> {
        let db = database.map(str::to_string).unwrap_or_else(|| self.default_db());
        self.client(&db)
    }
}

fn collect(msgs: Vec<SimpleQueryMessage>) -> Vec<ResultSet> {
    let mut out = Vec::new();
    let mut cur = ResultSet::default();
    for msg in msgs {
        match msg {
            SimpleQueryMessage::RowDescription(cols) => {
                cur.columns = cols.iter().map(|c| c.name().to_string()).collect();
            }
            SimpleQueryMessage::Row(row) => {
                if cur.columns.is_empty() {
                    cur.columns = row.columns().iter().map(|c| c.name().to_string()).collect();
                }
                if cur.rows.len() >= MAX_ROWS {
                    cur.truncated = true;
                    continue;
                }
                cur.rows.push((0..row.len()).map(|i| row.get(i).map(str::to_string)).collect());
            }
            SimpleQueryMessage::CommandComplete(n) => {
                if cur.columns.is_empty() {
                    cur.affected = Some(n);
                }
                out.push(std::mem::take(&mut cur));
            }
            _ => {}
        }
    }
    out
}

impl Driver for PostgresDriver {
    fn databases(&mut self) -> Result<Vec<String>, String> {
        let rows = first_rows(
            self,
            None,
            "SELECT datname FROM pg_database WHERE NOT datistemplate AND datallowconn ORDER BY 1",
        )?;
        Ok(rows.iter().map(|r| cell_str(r, 0)).collect())
    }

    fn schemas(&mut self, database: &str) -> Result<Vec<String>, String> {
        let rows = first_rows(
            self,
            Some(database),
            "SELECT nspname FROM pg_namespace WHERE nspname NOT LIKE 'pg\\_%' \
             AND nspname <> 'information_schema' ORDER BY nspname = 'public' DESC, nspname",
        )?;
        Ok(rows.iter().map(|r| cell_str(r, 0)).collect())
    }

    fn tables(&mut self, database: &str, schema: Option<&str>) -> Result<Vec<TableInfo>, String> {
        let d = Dialect::Postgres;
        let sql = format!(
            "SELECT c.relname, c.relkind FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = {} AND c.relkind IN ('r','p','v','m','f') ORDER BY c.relname",
            d.quote_literal(schema.unwrap_or("public"))
        );
        let rows = first_rows(self, Some(database), &sql)?;
        Ok(rows
            .iter()
            .map(|r| TableInfo {
                name: cell_str(r, 0),
                kind: if matches!(cell_str(r, 1).as_str(), "v" | "m") { TableKind::View } else { TableKind::Table },
            })
            .collect())
    }

    fn columns(&mut self, table: &TableRef) -> Result<Vec<ColumnInfo>, String> {
        let d = Dialect::Postgres;
        let qualified = d.qualified(table);
        let sql = format!(
            "SELECT a.attname, format_type(a.atttypid, a.atttypmod), NOT a.attnotnull, \
                    pg_get_expr(ad.adbin, ad.adrelid), \
                    COALESCE(a.attnum = ANY(i.indkey), false) \
             FROM pg_attribute a \
             LEFT JOIN pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum \
             LEFT JOIN pg_index i ON i.indrelid = a.attrelid AND i.indisprimary \
             WHERE a.attrelid = {}::regclass AND a.attnum > 0 AND NOT a.attisdropped \
             ORDER BY a.attnum",
            d.quote_literal(&qualified)
        );
        let rows = first_rows(self, Some(&table.database), &sql)?;
        Ok(rows
            .iter()
            .map(|r| ColumnInfo {
                name: cell_str(r, 0),
                data_type: cell_str(r, 1),
                nullable: cell_str(r, 2) == "t",
                default: r.get(3).cloned().flatten(),
                primary_key: cell_str(r, 4) == "t",
            })
            .collect())
    }

    fn ddl(&mut self, table: &TableRef) -> Result<String, String> {
        let d = Dialect::Postgres;
        // Views have a real definition available.
        let view_sql = format!(
            "SELECT pg_get_viewdef({}::regclass, true) WHERE (SELECT relkind FROM pg_class \
             WHERE oid = {}::regclass) IN ('v','m')",
            d.quote_literal(&d.qualified(table)),
            d.quote_literal(&d.qualified(table))
        );
        if let Some(row) = first_rows(self, Some(&table.database), &view_sql)?.first() {
            return Ok(format!("CREATE VIEW {} AS\n{}", d.qualified(table), cell_str(row, 0)));
        }
        let cols = self.columns(table)?;
        let mut ddl = synth_ddl(d, table, &cols);
        let idx_sql = format!(
            "SELECT pg_get_indexdef(indexrelid) || ';' FROM pg_index \
             WHERE indrelid = {}::regclass AND NOT indisprimary",
            d.quote_literal(&d.qualified(table))
        );
        for r in first_rows(self, Some(&table.database), &idx_sql)? {
            ddl.push('\n');
            ddl.push_str(&cell_str(&r, 0));
        }
        Ok(ddl)
    }

    fn execute(&mut self, database: Option<&str>, sql: &str) -> Result<Vec<ResultSet>, String> {
        let client = self.client_for(database)?;
        Ok(collect(client.simple_query(sql).map_err(pg_err)?))
    }

    fn execute_transaction(&mut self, database: Option<&str>, stmts: &[String]) -> Result<u64, String> {
        let client = self.client_for(database)?;
        let mut tx = client.transaction().map_err(pg_err)?;
        let mut total = 0;
        for s in stmts {
            let msgs = tx.simple_query(s).map_err(|e| format!("{}\n-- in: {s}", pg_err(e)))?;
            total += collect(msgs).iter().filter_map(|r| r.affected).sum::<u64>();
        }
        tx.commit().map_err(pg_err)?;
        Ok(total)
    }

    /// Drops clients whose connection died; they reopen on next use.
    fn ping(&mut self) -> bool {
        self.clients.retain(|_, c| !c.is_closed() && c.is_valid(std::time::Duration::from_secs(5)).is_ok());
        true
    }

    fn drop_database(&mut self, name: &str, dialect: Dialect) -> Result<(), String> {
        if name == self.default_db() {
            return Err(format!(
                "\"{name}\" is this connection's default database. Edit the connection to use another database, then drop it."
            ));
        }
        // Postgres refuses to drop a database with open connections: release ours.
        self.clients.remove(name);
        let client = self.client_for(None)?;
        client.batch_execute(&crate::ddl::drop_database(dialect, name)).map_err(pg_err)
    }
}
