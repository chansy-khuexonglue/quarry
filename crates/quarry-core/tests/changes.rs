//! ChangeSet → SQL round trips against every backend.

mod common;

use common::{env_cfg, sqlite_cfg};
use quarry_core::*;

fn edit_roundtrip(cfg: &ConnectionConfig, db: &str, schema: Option<&str>) {
    let dialect = Dialect::from_kind(cfg.kind);
    let mut d = connect(cfg).unwrap();
    let table = TableRef { database: db.into(), schema: schema.map(Into::into), name: "quarry_edit".into() };
    let q = dialect.qualified(&table);
    d.execute(Some(db), &format!("DROP TABLE IF EXISTS {q}")).unwrap();
    d.execute(Some(db), &format!("CREATE TABLE {q} (id INT PRIMARY KEY, name VARCHAR(50), qty INT DEFAULT 7)"))
        .unwrap();
    d.execute(Some(db), &format!("INSERT INTO {q} VALUES (1, 'a', 1), (2, 'b', 2), (3, 'c', 3)")).unwrap();

    let columns = d.columns(&table).unwrap();
    let data = d
        .execute(Some(db), &format!("SELECT * FROM {q} ORDER BY id"))
        .unwrap()
        .into_iter()
        .find(|r| r.has_rows())
        .unwrap();
    let pk = pk_indices(&columns, &data).expect("has primary key");

    let mut cs = ChangeSet::default();
    // Edit a name (tricky quoting), NULL a qty, delete a row, insert a row using the default qty.
    cs.set_value(&data, RowId::Existing(0), 1, Some("O'Brien \\ x".into()));
    cs.set_value(&data, RowId::Existing(1), 2, None);
    cs.toggle_delete(RowId::Existing(2));
    let new = cs.add_row(data.columns.len());
    cs.set_value(&data, new, 0, Some("9".into()));
    cs.set_value(&data, new, 1, Some("new".into()));
    // Editing a value back to the original must not produce a change.
    cs.set_value(&data, RowId::Existing(1), 1, Some("x".into()));
    cs.set_value(&data, RowId::Existing(1), 1, Some("b".into()));
    assert_eq!(cs.len(), 4);

    let stmts = cs.build_statements(dialect, &table, &data, Some(&pk)).unwrap();
    d.execute_transaction(Some(db), &stmts).unwrap();
    let rows = first_rows(d.as_mut(), Some(db), &format!("SELECT id, name, qty FROM {q} ORDER BY id")).unwrap();
    let s = |v: &str| Some(v.to_string());
    assert_eq!(
        rows,
        vec![vec![s("1"), s("O'Brien \\ x"), s("1")], vec![s("2"), s("b"), None], vec![s("9"), s("new"), s("7")],]
    );
    d.execute(Some(db), &format!("DROP TABLE {q}")).unwrap();
}

#[test]
fn sqlite_edit() {
    let cfg = sqlite_cfg();
    edit_roundtrip(&cfg, "main", None);
    let _ = std::fs::remove_file(&cfg.file_path);
}

#[test]
fn postgres_edit() {
    let Some(cfg) = env_cfg(DbKind::Postgres, "QUARRY_TEST_PG") else { return };
    edit_roundtrip(&cfg, &cfg.database.clone(), Some("public"));
}

#[test]
fn mysql_edit() {
    let Some(cfg) = env_cfg(DbKind::MySql, "QUARRY_TEST_MYSQL") else { return };
    edit_roundtrip(&cfg, &cfg.database.clone(), None);
}

#[test]
fn no_primary_key_rejects_updates() {
    let table = TableRef { database: "main".into(), schema: None, name: "t".into() };
    let columns = vec![ColumnInfo {
        name: "a".into(),
        data_type: "TEXT".into(),
        nullable: true,
        default: None,
        primary_key: false,
    }];
    let data = ResultSet { columns: vec!["a".into()], rows: vec![vec![Some("x".into())]], ..Default::default() };
    assert!(pk_indices(&columns, &data).is_none());
    let mut cs = ChangeSet::default();
    cs.set_value(&data, RowId::Existing(0), 0, Some("y".into()));
    assert!(cs.build_statements(Dialect::Sqlite, &table, &data, None).is_err());
}

#[test]
fn empty_insert_uses_dialect_default_syntax() {
    let table = TableRef { database: "db".into(), schema: None, name: "t".into() };
    let data = ResultSet { columns: vec!["a".into()], ..Default::default() };
    let mut cs = ChangeSet::default();
    cs.add_row(1);
    assert_eq!(
        cs.build_statements(Dialect::MySql, &table, &data, None).unwrap(),
        vec!["INSERT INTO `db`.`t` () VALUES ()"]
    );
    assert_eq!(
        cs.build_statements(Dialect::Sqlite, &table, &data, None).unwrap(),
        vec!["INSERT INTO \"t\" DEFAULT VALUES"]
    );
}
