//! Shared session state: open connections, the object tree and routing of
//! background worker replies back to whoever asked.

mod action;
mod tree;

pub use action::*;
pub use tree::*;

use eframe::egui;
use quarry_core::{ConnectionConfig, Notify, Reply, Request, Response, Worker};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

pub struct Session {
    pub conns: Vec<ConnState>,
    reply_tx: Sender<Response>,
    reply_rx: Receiver<Response>,
    notify: Notify,
    next_req: u64,
    pending: HashMap<u64, (u64, Target)>,
    pub status: String,
    pub error_popup: Option<String>,
    /// AI assistant settings (a copy of the saved ones).
    pub ai: quarry_core::AiSettings,
}

impl Session {
    pub fn new(ctx: egui::Context, configs: Vec<ConnectionConfig>) -> Self {
        let (reply_tx, reply_rx) = mpsc::channel();
        Self {
            conns: configs.into_iter().map(ConnState::new).collect(),
            reply_tx,
            reply_rx,
            notify: Arc::new(move || ctx.request_repaint()),
            next_req: 1, // 0 is reserved for the connect reply
            pending: HashMap::new(),
            status: "Ready".into(),
            error_popup: None,
            ai: Default::default(),
        }
    }

    /// Callback that wakes the UI thread (for background work).
    pub fn notifier(&self) -> Notify {
        self.notify.clone()
    }

    pub fn conn(&self, id: u64) -> Option<&ConnState> {
        self.conns.iter().find(|c| c.cfg.id == id)
    }

    pub fn conn_mut(&mut self, id: u64) -> Option<&mut ConnState> {
        self.conns.iter_mut().find(|c| c.cfg.id == id)
    }

    /// Sends a request, connecting first if needed. Tree targets are de-duplicated.
    pub fn request(&mut self, conn_id: u64, target: Target, req: Request) {
        let Some(conn) = self.conns.iter_mut().find(|c| c.cfg.id == conn_id) else { return };

        // Mark tree nodes as loading (and skip if already in flight).
        match &target {
            Target::Databases => {
                if matches!(conn.databases, Lazy::Loading) {
                    return;
                }
                conn.databases = Lazy::Loading;
            }
            Target::Schemas { db } => {
                let Some(node) = conn.db_mut(db) else { return };
                if matches!(node.schemas, Lazy::Loading) {
                    return;
                }
                node.schemas = Lazy::Loading;
            }
            Target::Tables { db, schema } => {
                let Some(node) = conn.tables_node_mut(db, schema.as_deref()) else { return };
                if matches!(node, Lazy::Loading) {
                    return;
                }
                *node = Lazy::Loading;
            }
            Target::Columns { table } => {
                let entry = conn.columns.entry(table.clone()).or_insert(Lazy::NotLoaded);
                if matches!(entry, Lazy::Loading) {
                    return;
                }
                *entry = Lazy::Loading;
            }
            _ => {}
        }

        if conn.worker.is_none() {
            conn.status = ConnStatus::Connecting;
            conn.worker = Some(Worker::spawn(conn.cfg.clone(), self.reply_tx.clone(), self.notify.clone()));
        }
        let id = self.next_req;
        self.next_req += 1;
        self.pending.insert(id, (conn_id, target));
        conn.worker.as_ref().unwrap().send(id, req);
    }

    /// Closes a connection; outstanding tab requests receive an error.
    pub fn disconnect(&mut self, conn_id: u64) -> Vec<TabEvent> {
        if let Some(c) = self.conn_mut(conn_id) {
            c.worker = None;
            c.status = ConnStatus::Disconnected;
            c.databases = Lazy::NotLoaded;
            c.columns.clear();
        }
        self.fail_pending(conn_id, "Connection closed")
    }

    fn fail_pending(&mut self, conn_id: u64, msg: &str) -> Vec<TabEvent> {
        let ids: Vec<u64> = self.pending.iter().filter(|(_, (c, _))| *c == conn_id).map(|(k, _)| *k).collect();
        let mut events = vec![];
        for id in ids {
            if let Some((_, Target::Tab { tab, slot })) = self.pending.remove(&id) {
                events.push(TabEvent { tab, slot, result: Err(msg.to_string()) });
            }
        }
        events
    }

    /// Drains worker replies; tree replies are applied here, tab replies returned.
    pub fn poll(&mut self) -> Vec<TabEvent> {
        let mut events = vec![];
        while let Ok(resp) = self.reply_rx.try_recv() {
            if resp.req_id == 0 {
                // Connect result
                match resp.result {
                    Ok(_) => {
                        if let Some(c) = self.conn_mut(resp.conn_id) {
                            c.status = ConnStatus::Connected;
                            self.status = format!("Connected to {}", c.cfg.name);
                        }
                    }
                    Err(e) => {
                        if let Some(c) = self.conn_mut(resp.conn_id) {
                            c.status = ConnStatus::Failed(e.clone());
                            c.worker = None;
                            c.databases = Lazy::Failed(e.clone());
                            c.columns.clear();
                            self.status = format!("Connection to {} failed", c.cfg.name);
                        }
                        events.extend(self.fail_pending(resp.conn_id, &format!("Connection failed: {e}")));
                    }
                }
                continue;
            }
            let Some((conn_id, target)) = self.pending.remove(&resp.req_id) else { continue };
            match target {
                Target::Tab { tab, slot } => events.push(TabEvent { tab, slot, result: resp.result }),
                other => self.apply_tree_reply(conn_id, other, resp.result),
            }
        }
        events
    }

    fn apply_tree_reply(&mut self, conn_id: u64, target: Target, result: Result<Reply, String>) {
        let Some(conn) = self.conns.iter_mut().find(|c| c.cfg.id == conn_id) else { return };
        match (target, result) {
            (Target::Databases, Ok(Reply::Databases(names))) => {
                conn.databases = Lazy::Loaded(
                    names
                        .into_iter()
                        .map(|name| DbNode { name, schemas: Lazy::NotLoaded, tables: Lazy::NotLoaded })
                        .collect(),
                );
            }
            (Target::Databases, Err(e)) => conn.databases = Lazy::Failed(e),
            (Target::Schemas { db }, res) => {
                if let Some(node) = conn.db_mut(&db) {
                    node.schemas = match res {
                        Ok(Reply::Schemas(s)) => Lazy::Loaded(
                            s.into_iter().map(|name| SchemaNode { name, tables: Lazy::NotLoaded }).collect(),
                        ),
                        Ok(_) => Lazy::Failed("unexpected reply".into()),
                        Err(e) => Lazy::Failed(e),
                    };
                }
            }
            (Target::Tables { db, schema }, res) => {
                if let Some(node) = conn.tables_node_mut(&db, schema.as_deref()) {
                    *node = match res {
                        Ok(Reply::Tables(t)) => Lazy::Loaded(t),
                        Ok(_) => Lazy::Failed("unexpected reply".into()),
                        Err(e) => Lazy::Failed(e),
                    };
                }
            }
            (Target::TreeAction { refresh, what }, res) => match res {
                Ok(_) => {
                    self.status = format!("{what}: done");
                    match refresh {
                        Refresh::Databases => conn.databases = Lazy::NotLoaded,
                        Refresh::Schemas { db } => {
                            if let Some(node) = conn.db_mut(&db) {
                                node.schemas = Lazy::NotLoaded;
                            }
                        }
                        Refresh::Tables { db, schema } => {
                            if let Some(node) = conn.tables_node_mut(&db, schema.as_deref()) {
                                *node = Lazy::NotLoaded;
                            }
                            // Column metadata may be stale too (autocomplete cache).
                            conn.columns.retain(|t, _| t.database != db || t.schema != schema);
                        }
                    }
                }
                Err(e) => {
                    self.status = format!("{what}: failed");
                    self.error_popup = Some(e);
                }
            },
            (Target::Columns { table }, res) => {
                let value = match res {
                    Ok(Reply::Columns(cols)) => Lazy::Loaded(cols),
                    Ok(_) => Lazy::Failed("unexpected reply".into()),
                    Err(e) => Lazy::Failed(e),
                };
                conn.columns.insert(table, value);
            }
            (_, Ok(_)) => {}
            (_, Err(e)) => self.status = e,
        }
    }

    /// Marks a tree node for reload.
    pub fn refresh_node(&mut self, conn_id: u64, db: &str, schema: Option<&str>) {
        let Some(conn) = self.conn_mut(conn_id) else { return };
        let has_schemas = conn.dialect().has_schemas();
        if let Some(node) = conn.db_mut(db)
            && has_schemas
            && schema.is_none()
        {
            node.schemas = Lazy::NotLoaded;
        }
        if let Some(node) = conn.tables_node_mut(db, schema) {
            *node = Lazy::NotLoaded;
        }
        // Drop cached column metadata (autocomplete) for that database/schema.
        conn.columns.retain(|t, _| t.database != db || (schema.is_some() && t.schema.as_deref() != schema));
    }
}
