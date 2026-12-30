//! End-to-end driver tests (SQLite always; Postgres/MySQL when configured).

mod common;

use common::{env_cfg, sqlite_cfg};
use quarry_core::*;

/// Shared scenario run against every backend.
fn exercise(cfg: &ConnectionConfig, db: &str, schema: Option<&str>) {
    let dialect = Dialect::from_kind(cfg.kind);
    let mut d = connect(cfg).expect("connect");
    let t = TableRef { database: db.into(), schema: schema.map(Into::into), name: "quarry_people".into() };
    let q = dialect.qualified(&t);
    let id_type = match cfg.kind {
        DbKind::MySql => "INT AUTO_INCREMENT PRIMARY KEY",
        DbKind::Postgres => "SERIAL PRIMARY KEY",
        DbKind::Sqlite => "INTEGER PRIMARY KEY",
    };
    d.execute(Some(db), &format!("DROP TABLE IF EXISTS {q}")).unwrap();
    // Multi-statement batch: DDL + inserts + select
    let res = d
        .execute(
            Some(db),
            &format!(
                "CREATE TABLE {q} (id {id_type}, name VARCHAR(50) NOT NULL, note VARCHAR(100) DEFAULT 'x');\
                 INSERT INTO {q} (name, note) VALUES ('alice', NULL), ('bob''s', 'it''s');\
                 SELECT id, name, note FROM {q} ORDER BY id;"
            ),
        )
        .expect("batch");
    let sel = res.iter().find(|r| r.has_rows()).expect("select result");
    assert_eq!(sel.columns, vec!["id", "name", "note"]);
    assert_eq!(sel.rows.len(), 2);
    assert_eq!(sel.rows[0][2], None, "NULL preserved");
    assert_eq!(sel.rows[1][1].as_deref(), Some("bob's"));
    assert!(res.iter().any(|r| r.affected == Some(2)), "insert affected count: {res:?}");

    // Metadata
    assert!(!d.databases().unwrap().is_empty());
    let tables = d.tables(db, schema).unwrap();
    assert!(tables.iter().any(|x| x.name == "quarry_people" && x.kind == TableKind::Table));
    let cols = d.columns(&t).unwrap();
    assert_eq!(cols.len(), 3);
    assert!(cols[0].primary_key && !cols[1].primary_key);
    assert!(!cols[1].nullable && cols[2].nullable);
    let ddl = d.ddl(&t).unwrap();
    assert!(ddl.to_uppercase().contains("CREATE TABLE"), "ddl: {ddl}");

    // Transaction commit
    let n = d
        .execute_transaction(
            Some(db),
            &[
                format!("UPDATE {q} SET note = {} WHERE id = '1'", dialect.quote_literal("back\\slash 'q'")),
                format!("DELETE FROM {q} WHERE id = '2'"),
            ],
        )
        .expect("tx");
    assert_eq!(n, 2);
    let rows = first_rows(d.as_mut(), Some(db), &format!("SELECT note FROM {q}")).unwrap();
    assert_eq!(rows, vec![vec![Some("back\\slash 'q'".to_string())]]);

    // Transaction rollback on error
    let err =
        d.execute_transaction(Some(db), &[format!("DELETE FROM {q}"), format!("INSERT INTO {q} (nope) VALUES (1)")]);
    assert!(err.is_err());
    let rows = first_rows(d.as_mut(), Some(db), &format!("SELECT COUNT(*) FROM {q}")).unwrap();
    assert_eq!(cell_str(&rows[0], 0), "1", "rolled back");

    // Error surfaces as Err, not panic
    assert!(d.execute(Some(db), "SELECT * FROM table_that_does_not_exist").is_err());
    d.execute(Some(db), &format!("DROP TABLE {q}")).unwrap();
}

#[test]
fn sqlite_scenario() {
    let cfg = sqlite_cfg();
    exercise(&cfg, "main", None);
    let _ = std::fs::remove_file(&cfg.file_path);
}

#[test]
fn postgres_scenario() {
    let Some(cfg) = env_cfg(DbKind::Postgres, "QUARRY_TEST_PG") else { return };
    exercise(&cfg, &cfg.database.clone(), Some("public"));
}

#[test]
fn mysql_scenario() {
    let Some(cfg) = env_cfg(DbKind::MySql, "QUARRY_TEST_MYSQL") else { return };
    exercise(&cfg, &cfg.database.clone(), None);
}

#[test]
fn quoting() {
    assert_eq!(Dialect::MySql.quote_ident("a`b"), "`a``b`");
    assert_eq!(Dialect::Postgres.quote_ident("a\"b"), "\"a\"\"b\"");
    assert_eq!(Dialect::MySql.quote_literal("a\\'b"), "'a\\\\''b'");
    assert_eq!(Dialect::Sqlite.quote_literal("it's"), "'it''s'");
    assert_eq!(Dialect::Postgres.literal_or_null(&None), "NULL");
}

/// A real-world MySQL 8 report: recursive CTE, `@@session` variables,
/// `CONVERT_TZ`, boolean sums and a trailing `-- comment` inside the query.
#[test]
fn mysql_recursive_cte_report() {
    let Some(cfg) = env_cfg(DbKind::MySql, "QUARRY_TEST_MYSQL") else { return };
    let db = cfg.database.clone();
    let mut d = connect(&cfg).expect("connect");
    d.execute(
        Some(&db),
        "DROP TABLE IF EXISTS tickets; DROP TABLE IF EXISTS attractions;
         CREATE TABLE attractions (id VARCHAR(32) PRIMARY KEY, name_eng VARCHAR(100), name_lao VARCHAR(100),
                                   deleted_at DATETIME NULL);
         CREATE TABLE tickets (id INT AUTO_INCREMENT PRIMARY KEY, attraction_id VARCHAR(32), final_price DECIMAL(12,2),
                               status VARCHAR(20), is_foreigner TINYINT NULL, created_at DATETIME);
         INSERT INTO attractions VALUES ('laomuseum','Lao National Museum','ພິພິທະພັນ',NULL),
                                        ('jars1','Plain of Jars 1','ທົ່ງໄຫຫີນ',NULL);
         INSERT INTO tickets (attraction_id, final_price, status, is_foreigner, created_at) VALUES
           ('laomuseum', 10000, 'purchase', 0, '2026-12-02 03:00:00'),
           ('laomuseum', 50000, 'USE ', 1, '2026-12-02 04:00:00'),
           ('jars1', 20000, 'cancel', NULL, '2026-12-03 05:00:00');",
    )
    .expect("setup");
    let sql = include_str!("sql/mysql_ticket_report.sql");
    let res = d.execute(Some(&db), sql).expect("report query");
    let rs = res.iter().find(|r| !r.columns.is_empty()).expect("a result set");
    assert_eq!(rs.columns.len(), 12);
    assert_eq!(rs.rows.len(), 28 * 2, "28 days x 2 attractions");
    assert!(rs.rows.iter().all(|r| r.len() == 12));
    d.execute(Some(&db), "DROP TABLE tickets; DROP TABLE attractions;").unwrap();
}

/// The server drops an idle connection (MySQL `wait_timeout`): the worker
/// reconnects instead of failing with "Broken pipe" / "server has gone away".
#[test]
fn mysql_worker_survives_dropped_connection() {
    let Some(cfg) = env_cfg(DbKind::MySql, "QUARRY_TEST_MYSQL") else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = Worker::spawn(cfg.clone(), tx, std::sync::Arc::new(|| {}));
    let recv = || rx.recv_timeout(std::time::Duration::from_secs(20)).expect("reply").result;
    assert!(matches!(recv(), Ok(Reply::Connected)));
    // Make the server close this session after 1 s of inactivity.
    worker.send(1, Request::Execute { database: None, sql: "SET SESSION wait_timeout = 1".into() });
    assert!(recv().is_ok());
    std::thread::sleep(std::time::Duration::from_secs(3));

    // Metadata lookups recover transparently.
    worker.send(2, Request::Databases);
    let dbs = recv();
    assert!(matches!(&dbs, Ok(Reply::Databases(d)) if d.contains(&cfg.database)), "{dbs:?}");

    // Same for a query (dropped again first); it either ran on a reconnected
    // session or reports that it should be run again — never a raw codec error.
    worker.send(3, Request::Execute { database: None, sql: "SET SESSION wait_timeout = 1".into() });
    assert!(recv().is_ok());
    std::thread::sleep(std::time::Duration::from_secs(3));
    worker.send(4, Request::Execute { database: Some(cfg.database.clone()), sql: "SELECT 42".into() });
    match recv() {
        Ok(Reply::Results(sets, _)) => assert_eq!(sets[0].rows[0][0].as_deref(), Some("42")),
        Err(e) => assert!(e.contains("run it again"), "{e}"),
        other => panic!("{other:?}"),
    }
    worker.send(5, Request::Execute { database: Some(cfg.database.clone()), sql: "SELECT 7".into() });
    assert!(matches!(recv(), Ok(Reply::Results(..))), "works on the new connection");
}
