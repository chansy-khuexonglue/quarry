//! Runs generated DDL against real databases (SQLite always; Postgres/MySQL when configured).

mod common;

use common::{env_cfg, sqlite_cfg};
use quarry_core::ddl::{self, ColumnDef, DatabaseOptions, DesignColumn};
use quarry_core::*;

fn def(name: &str, ty: &str) -> ColumnDef {
    ColumnDef { name: name.into(), data_type: ty.into(), ..Default::default() }
}

fn table_lifecycle(cfg: &ConnectionConfig, db: &str, schema: Option<&str>) {
    let d = Dialect::from_kind(cfg.kind);
    let mut drv = connect(cfg).unwrap();
    let table = TableRef { database: db.into(), schema: schema.map(Into::into), name: "quarry_ddl".into() };
    let copy = TableRef { name: "quarry_ddl_copy".into(), ..table.clone() };
    let renamed = TableRef { name: "quarry_ddl_renamed".into(), ..table.clone() };
    for t in [&table, &copy, &renamed] {
        drv.execute(Some(db), &format!("DROP TABLE IF EXISTS {}", d.qualified(t))).unwrap();
    }

    // CREATE with auto-increment PK, NOT NULL and DEFAULT.
    let int_type = if d == Dialect::Postgres { "integer" } else { "INTEGER" };
    let mut id = def("id", int_type);
    id.primary_key = true;
    id.auto_increment = true;
    let mut name = def("name", "VARCHAR(50)");
    name.not_null = true;
    name.default = "'anon'".into();
    let sql = ddl::create_table(d, &table, &[id, name, def("note", "TEXT")]).unwrap();
    drv.execute(Some(db), &sql).unwrap_or_else(|e| panic!("{e}\n{sql}"));
    let q = d.qualified(&table);
    drv.execute(Some(db), &format!("INSERT INTO {q} (note) VALUES ('first')")).unwrap();
    let rows = first_rows(drv.as_mut(), Some(db), &format!("SELECT id, name FROM {q}")).unwrap();
    assert_eq!(rows, vec![vec![Some("1".to_string()), Some("anon".to_string())]], "auto id + default");

    // ALTER: rename `note` → `memo`, drop nothing, add `age`.
    let original = drv.columns(&table).unwrap();
    let mut cols: Vec<DesignColumn> = original
        .iter()
        .map(|c| DesignColumn { def: ColumnDef::from_info(c), original: Some(c.name.clone()) })
        .collect();
    cols[2].def.name = "memo".into();
    cols.push(DesignColumn { def: def("age", int_type), original: None });
    if d != Dialect::Sqlite {
        // Type / nullability changes (unsupported by SQLite).
        cols[2].def.data_type = if d == Dialect::Postgres { "varchar(200)".into() } else { "VARCHAR(200)".into() };
        cols[2].def.not_null = true;
    }
    let stmts = ddl::alter_table(d, &table, &original, &cols, &table.name).unwrap();
    drv.execute_transaction(Some(db), &stmts).unwrap_or_else(|e| panic!("{e}\n{stmts:#?}"));
    let after = drv.columns(&table).unwrap();
    let names: Vec<&str> = after.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["id", "name", "memo", "age"]);
    if d != Dialect::Sqlite {
        assert!(!after[2].nullable, "memo is NOT NULL now");
        assert!(after[2].data_type.to_lowercase().contains("200"), "{:?}", after[2]);
    }

    // Duplicate (with data), then rename the copy.
    let dup = ddl::duplicate_table(d, &table, &copy.name, true);
    drv.execute(Some(db), &dup).unwrap_or_else(|e| panic!("{e}\n{dup}"));
    drv.execute(Some(db), &ddl::rename_table(d, &copy, &renamed.name)).unwrap();
    let rows = first_rows(drv.as_mut(), Some(db), &format!("SELECT COUNT(*) FROM {}", d.qualified(&renamed))).unwrap();
    assert_eq!(cell_str(&rows[0], 0), "1");

    for t in [&table, &renamed] {
        drv.execute(Some(db), &format!("DROP TABLE {}", d.qualified(t))).unwrap();
    }
}

#[test]
fn sqlite_table_lifecycle() {
    let cfg = sqlite_cfg();
    table_lifecycle(&cfg, "main", None);
    let _ = std::fs::remove_file(&cfg.file_path);
}

#[test]
fn sqlite_rejects_type_change() {
    let cfg = sqlite_cfg();
    let mut drv = connect(&cfg).unwrap();
    drv.execute(None, "CREATE TABLE t (a TEXT)").unwrap();
    let table = TableRef { database: "main".into(), schema: None, name: "t".into() };
    let original = drv.columns(&table).unwrap();
    let mut cols = vec![DesignColumn { def: ColumnDef::from_info(&original[0]), original: Some("a".into()) }];
    cols[0].def.data_type = "INTEGER".into();
    let err = ddl::alter_table(Dialect::Sqlite, &table, &original, &cols, "t").unwrap_err();
    assert!(err.contains("SQLite"), "{err}");
    let _ = std::fs::remove_file(&cfg.file_path);
}

#[test]
fn postgres_lifecycle() {
    let Some(cfg) = env_cfg(DbKind::Postgres, "QUARRY_TEST_PG") else { return };
    let db = cfg.database.clone();
    table_lifecycle(&cfg, &db, Some("public"));

    let d = Dialect::Postgres;
    let mut drv = connect(&cfg).unwrap();
    // Schema with a table in it, then drop (CASCADE).
    let _ = drv.execute(Some(&db), &ddl::drop_schema(d, "quarry_schema"));
    drv.execute(Some(&db), &ddl::create_schema(d, "quarry_schema").unwrap()).unwrap();
    assert!(drv.schemas(&db).unwrap().contains(&"quarry_schema".to_string()));
    drv.execute(Some(&db), "CREATE TABLE quarry_schema.t (a int)").unwrap();
    drv.execute(Some(&db), &ddl::drop_schema(d, "quarry_schema")).unwrap();
    assert!(!drv.schemas(&db).unwrap().contains(&"quarry_schema".to_string()));

    // Database: create, open a connection to it, then drop (driver releases it).
    let _ = drv.drop_database("quarry_tmp_db", d);
    drv.execute(None, &ddl::create_database(d, "quarry_tmp_db", &DatabaseOptions::default()).unwrap()).unwrap();
    drv.execute(Some("quarry_tmp_db"), "CREATE TABLE t (a int)").unwrap();
    drv.drop_database("quarry_tmp_db", d).unwrap();
    assert!(!drv.databases().unwrap().contains(&"quarry_tmp_db".to_string()));
    assert!(drv.drop_database(&db, d).is_err(), "refuses to drop the connection's own database");
}

#[test]
fn mysql_lifecycle() {
    let Some(cfg) = env_cfg(DbKind::MySql, "QUARRY_TEST_MYSQL") else { return };
    let db = cfg.database.clone();
    table_lifecycle(&cfg, &db, None);

    let d = Dialect::MySql;
    let mut drv = connect(&cfg).unwrap();
    let _ = drv.drop_database("quarry_tmp_db", d);
    let opts =
        DatabaseOptions { charset: "utf8mb4".into(), collation: "utf8mb4_unicode_ci".into(), ..Default::default() };
    drv.execute(None, &ddl::create_database(d, "quarry_tmp_db", &opts).unwrap()).unwrap();
    assert!(drv.databases().unwrap().contains(&"quarry_tmp_db".to_string()));
    drv.drop_database("quarry_tmp_db", d).unwrap();
    assert!(!drv.databases().unwrap().contains(&"quarry_tmp_db".to_string()));
}
