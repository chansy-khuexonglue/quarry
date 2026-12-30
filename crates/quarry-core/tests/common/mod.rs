//! Shared helpers for integration tests.
//!
//! Postgres/MySQL tests run only when these env vars are set
//! (format `host:port:user:password:database`):
//! `QUARRY_TEST_PG`, `QUARRY_TEST_MYSQL`.
#![allow(dead_code)]

use quarry_core::{ConnectionConfig, DbKind};

/// Builds a config from env vars: QUARRY_TEST_<KIND>=host:port:user:password:database
pub fn env_cfg(kind: DbKind, var: &str) -> Option<ConnectionConfig> {
    let v = std::env::var(var).ok()?;
    let p: Vec<&str> = v.splitn(5, ':').collect();
    let mut cfg = ConnectionConfig::new(kind);
    cfg.host = p[0].into();
    cfg.port = p[1].parse().ok()?;
    cfg.user = p[2].into();
    cfg.password = p[3].into();
    cfg.database = p[4].into();
    Some(cfg)
}

pub fn sqlite_cfg() -> ConnectionConfig {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("quarry_test_{}_{n}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut cfg = ConnectionConfig::new(DbKind::Sqlite);
    cfg.file_path = path.display().to_string();
    cfg
}
