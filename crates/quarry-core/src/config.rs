//! Saved connection profiles, persisted as JSON in the user's config directory.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DbKind {
    Sqlite,
    Postgres,
    MySql,
}

impl DbKind {
    pub const ALL: [DbKind; 3] = [DbKind::MySql, DbKind::Postgres, DbKind::Sqlite];

    pub fn label(self) -> &'static str {
        match self {
            DbKind::Sqlite => "SQLite",
            DbKind::Postgres => "PostgreSQL",
            DbKind::MySql => "MySQL / MariaDB",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            DbKind::Sqlite => 0,
            DbKind::Postgres => 5432,
            DbKind::MySql => 3306,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConnectionConfig {
    pub id: u64,
    pub name: String,
    pub kind: DbKind,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    /// Default database (Postgres: database to connect to; MySQL: optional default schema).
    pub database: String,
    /// Path of the database file (SQLite only).
    pub file_path: String,
    pub use_ssl: bool,
}

impl ConnectionConfig {
    pub fn new(kind: DbKind) -> Self {
        Self {
            id: 0,
            name: String::new(),
            kind,
            host: "localhost".into(),
            port: kind.default_port(),
            user: match kind {
                DbKind::Postgres => "postgres".into(),
                DbKind::MySql => "root".into(),
                DbKind::Sqlite => String::new(),
            },
            password: String::new(),
            database: match kind {
                DbKind::Postgres => "postgres".into(),
                _ => String::new(),
            },
            file_path: String::new(),
            use_ssl: false,
        }
    }

    pub fn summary(&self) -> String {
        match self.kind {
            DbKind::Sqlite => self.file_path.clone(),
            _ => format!("{}@{}:{}", self.user, self.host, self.port),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct AppConfig {
    pub connections: Vec<ConnectionConfig>,
    #[serde(default)]
    pub dark_mode: Option<bool>,
    /// AI assistant (Claude) settings, including the API key.
    #[serde(default)]
    pub ai: crate::ai::AiSettings,
}

impl AppConfig {
    fn path() -> Option<PathBuf> {
        if let Ok(p) = std::env::var("QUARRY_CONFIG") {
            return Some(PathBuf::from(p));
        }
        dirs::config_dir().map(|d| d.join("quarry").join("connections.json"))
    }

    /// Settings location used before the app was renamed to Quarry.
    fn legacy_path() -> Option<PathBuf> {
        if std::env::var_os("QUARRY_CONFIG").is_some() {
            return None;
        }
        dirs::config_dir().map(|d| d.join("dbnav").join("connections.json"))
    }

    pub fn load() -> Self {
        let read = |p: PathBuf| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok());
        // Fall back to the pre-rename location so saved connections carry over;
        // the next save writes them to the new location.
        Self::path().and_then(read).or_else(|| Self::legacy_path().and_then(read)).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("no config directory available")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}
