//! Connection state and the lazily-loaded object tree (databases → schemas → tables).

use quarry_core::{ColumnInfo, ConnectionConfig, Dialect, TableInfo, TableRef, Worker};
use std::collections::HashMap;

pub enum Lazy<T> {
    NotLoaded,
    Loading,
    Loaded(T),
    Failed(String),
}

impl<T> Lazy<T> {
    pub fn needs_load(&self) -> bool {
        matches!(self, Lazy::NotLoaded)
    }
}

pub struct SchemaNode {
    pub name: String,
    pub tables: Lazy<Vec<TableInfo>>,
}

pub struct DbNode {
    pub name: String,
    pub schemas: Lazy<Vec<SchemaNode>>,
    pub tables: Lazy<Vec<TableInfo>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConnStatus {
    Disconnected,
    Connecting,
    Connected,
    Failed(String),
}

pub struct ConnState {
    pub cfg: ConnectionConfig,
    pub worker: Option<Worker>,
    pub status: ConnStatus,
    pub databases: Lazy<Vec<DbNode>>,
    /// Column metadata cache (used by autocompletion).
    pub columns: HashMap<TableRef, Lazy<Vec<ColumnInfo>>>,
}

impl ConnState {
    pub fn new(cfg: ConnectionConfig) -> Self {
        Self {
            cfg,
            worker: None,
            status: ConnStatus::Disconnected,
            databases: Lazy::NotLoaded,
            columns: HashMap::new(),
        }
    }

    pub fn dialect(&self) -> Dialect {
        Dialect::from_kind(self.cfg.kind)
    }

    pub fn database_names(&self) -> Vec<String> {
        match &self.databases {
            Lazy::Loaded(dbs) => dbs.iter().map(|d| d.name.clone()).collect(),
            _ => vec![],
        }
    }

    pub(crate) fn db_mut(&mut self, name: &str) -> Option<&mut DbNode> {
        match &mut self.databases {
            Lazy::Loaded(dbs) => dbs.iter_mut().find(|d| d.name == name),
            _ => None,
        }
    }

    /// The table list node for (db, schema), if it is in the tree.
    pub(crate) fn tables_node_mut(&mut self, db: &str, schema: Option<&str>) -> Option<&mut Lazy<Vec<TableInfo>>> {
        let node = self.db_mut(db)?;
        match schema {
            None => Some(&mut node.tables),
            Some(s) => match &mut node.schemas {
                Lazy::Loaded(schemas) => schemas.iter_mut().find(|x| x.name == s).map(|x| &mut x.tables),
                _ => None,
            },
        }
    }
}
