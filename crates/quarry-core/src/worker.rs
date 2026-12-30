//! Background worker: one thread per open connection, so callers never block
//! on network or disk I/O. Requests go in over a channel; replies come back
//! tagged with the caller's request id.

use crate::config::ConnectionConfig;
use crate::driver::{Driver, connect, is_connection_lost};
use crate::model::{ColumnInfo, ResultSet, TableInfo, TableRef};
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

/// Callback invoked whenever a reply is ready.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug)]
pub enum Request {
    Databases,
    Schemas { database: String },
    Tables { database: String, schema: Option<String> },
    Columns { table: TableRef },
    Ddl { table: TableRef },
    Execute { database: Option<String>, sql: String },
    Transaction { database: Option<String>, stmts: Vec<String> },
    DropDatabase { name: String, dialect: crate::Dialect },
}

#[derive(Debug)]
pub enum Reply {
    Connected,
    Databases(Vec<String>),
    Schemas(Vec<String>),
    Tables(Vec<TableInfo>),
    Columns(Vec<ColumnInfo>),
    Ddl(String),
    Results(Vec<ResultSet>, Duration),
    TransactionDone(u64, Duration),
}

pub struct Response {
    pub conn_id: u64,
    pub req_id: u64,
    pub result: Result<Reply, String>,
}

/// Handle to a background thread that owns one database connection.
pub struct Worker {
    tx: Sender<(u64, Request)>,
}

impl Worker {
    /// Spawns a worker. It replies with `Reply::Connected` (req_id 0) or an error.
    /// `notify` is called after every reply (e.g. to wake the UI thread).
    pub fn spawn(cfg: ConnectionConfig, replies: Sender<Response>, notify: Notify) -> Worker {
        let (tx, rx) = mpsc::channel::<(u64, Request)>();
        std::thread::Builder::new()
            .name(format!("db-worker-{}", cfg.id))
            .spawn(move || {
                let conn_id = cfg.id;
                let send = |req_id: u64, result: Result<Reply, String>| {
                    let _ = replies.send(Response { conn_id, req_id, result });
                    notify();
                };
                serve(&cfg, connect, rx, send, IDLE_PING);
            })
            .expect("failed to spawn worker thread");
        Worker { tx }
    }

    pub fn send(&self, req_id: u64, req: Request) {
        let _ = self.tx.send((req_id, req));
    }
}

/// After this long without requests, the connection is pinged (and reopened
/// if the server dropped it) before the next request is sent.
const IDLE_PING: Duration = Duration::from_secs(20);

type Connector = fn(&ConnectionConfig) -> Result<Box<dyn Driver>, String>;

/// The worker loop: connects, then answers requests until the channel closes.
/// Reconnects transparently when the server dropped the connection.
fn serve(
    cfg: &ConnectionConfig,
    connector: Connector,
    rx: mpsc::Receiver<(u64, Request)>,
    send: impl Fn(u64, Result<Reply, String>),
    idle_ping: Duration,
) {
    let mut driver = match connector(cfg) {
        Ok(d) => {
            send(0, Ok(Reply::Connected));
            d
        }
        Err(e) => {
            send(0, Err(e));
            return;
        }
    };
    let mut last_used = Instant::now();
    // Loop ends when the Worker (sender) is dropped.
    while let Ok((req_id, req)) = rx.recv() {
        // Servers close idle connections (MySQL `wait_timeout`): check first,
        // so the request is sent on a live connection.
        if last_used.elapsed() >= idle_ping
            && !driver.ping()
            && let Ok(d) = connector(cfg)
        {
            driver = d;
        }
        let mut result = handle(driver.as_mut(), req.clone());
        if let Err(e) = &result
            && is_connection_lost(e)
        {
            let lost = e.clone();
            result = match connector(cfg) {
                Ok(d) => {
                    driver = d;
                    if req.is_read_only() {
                        handle(driver.as_mut(), req)
                    } else {
                        // It may have run partly, so it is not repeated automatically.
                        Err(format!(
                            "The connection to the server was lost ({}). Quarry reconnected: run it again.",
                            lost.trim()
                        ))
                    }
                }
                Err(e2) => Err(format!(
                    "The connection to the server was lost ({}) and reconnecting failed: {e2}",
                    lost.trim()
                )),
            };
        }
        last_used = Instant::now();
        send(req_id, result);
    }
}

impl Request {
    /// Metadata lookups that are safe to repeat after a reconnect.
    fn is_read_only(&self) -> bool {
        matches!(
            self,
            Request::Databases
                | Request::Schemas { .. }
                | Request::Tables { .. }
                | Request::Columns { .. }
                | Request::Ddl { .. }
        )
    }
}

fn handle(d: &mut dyn Driver, req: Request) -> Result<Reply, String> {
    Ok(match req {
        Request::Databases => Reply::Databases(d.databases()?),
        Request::Schemas { database } => Reply::Schemas(d.schemas(&database)?),
        Request::Tables { database, schema } => Reply::Tables(d.tables(&database, schema.as_deref())?),
        Request::Columns { table } => Reply::Columns(d.columns(&table)?),
        Request::Ddl { table } => Reply::Ddl(d.ddl(&table)?),
        Request::Execute { database, sql } => {
            let start = Instant::now();
            let res = d.execute(database.as_deref(), &sql)?;
            Reply::Results(res, start.elapsed())
        }
        Request::Transaction { database, stmts } => {
            let start = Instant::now();
            let n = d.execute_transaction(database.as_deref(), &stmts)?;
            Reply::TransactionDone(n, start.elapsed())
        }
        Request::DropDatabase { name, dialect } => {
            let start = Instant::now();
            d.drop_database(&name, dialect)?;
            Reply::TransactionDone(0, start.elapsed())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ResultSet;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Fake driver: its first connection drops after one request; later ones work.
    static CONNECTS: AtomicUsize = AtomicUsize::new(0);
    struct Flaky {
        generation: usize,
        calls: usize,
    }
    impl Driver for Flaky {
        fn databases(&mut self) -> Result<Vec<String>, String> {
            self.calls += 1;
            if self.generation == 1 && self.calls > 1 {
                return Err("CodecError { IO error: `Broken pipe (os error 32)' }".into());
            }
            Ok(vec![format!("db{}", self.generation)])
        }
        fn schemas(&mut self, _: &str) -> Result<Vec<String>, String> {
            Ok(vec![])
        }
        fn tables(&mut self, _: &str, _: Option<&str>) -> Result<Vec<TableInfo>, String> {
            Ok(vec![])
        }
        fn columns(&mut self, _: &TableRef) -> Result<Vec<ColumnInfo>, String> {
            Ok(vec![])
        }
        fn ddl(&mut self, _: &TableRef) -> Result<String, String> {
            Ok(String::new())
        }
        fn execute(&mut self, _: Option<&str>, _: &str) -> Result<Vec<ResultSet>, String> {
            self.calls += 1;
            if self.generation == 1 && self.calls > 1 {
                return Err("Broken pipe (os error 32)".into());
            }
            Ok(vec![])
        }
        fn execute_transaction(&mut self, _: Option<&str>, _: &[String]) -> Result<u64, String> {
            Ok(0)
        }
    }
    fn flaky_connect(_: &ConnectionConfig) -> Result<Box<dyn Driver>, String> {
        let generation = CONNECTS.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(Box::new(Flaky { generation, calls: 0 }))
    }

    fn run(requests: Vec<Request>) -> Vec<Result<Reply, String>> {
        let (tx, rx) = mpsc::channel();
        for (i, r) in requests.into_iter().enumerate() {
            tx.send((i as u64 + 1, r)).unwrap();
        }
        drop(tx);
        let out = std::cell::RefCell::new(vec![]);
        serve(
            &ConnectionConfig::new(crate::DbKind::Sqlite),
            flaky_connect,
            rx,
            |_, r| out.borrow_mut().push(r),
            Duration::MAX,
        );
        out.into_inner()
    }

    #[test]
    fn reconnects_after_the_server_drops_the_connection() {
        CONNECTS.store(0, Ordering::SeqCst);
        // Metadata request on a dead connection: reconnect and retry transparently.
        let out = run(vec![Request::Databases, Request::Databases]);
        assert!(matches!(out[0], Ok(Reply::Connected)));
        assert!(matches!(&out[1], Ok(Reply::Databases(d)) if d == &["db1"]));
        assert!(matches!(&out[2], Ok(Reply::Databases(d)) if d == &["db2"]), "retried on the new connection");

        // A query is not re-run (it may have partly executed): clear message, next run works.
        CONNECTS.store(0, Ordering::SeqCst);
        let exec = || Request::Execute { database: None, sql: "UPDATE t SET x = 1".into() };
        let out = run(vec![exec(), exec(), exec()]);
        assert!(out[1].is_ok());
        let msg = out[2].as_ref().unwrap_err();
        assert!(msg.contains("connection to the server was lost") && msg.contains("run it again"), "{msg}");
        assert!(out[3].is_ok(), "the next run uses the new connection");
    }

    #[test]
    fn connection_lost_errors() {
        for e in [
            "CodecError { IO error: `Broken pipe (os error 32)' }",
            "ERROR 2006 (HY000): MySQL server has gone away",
            "Connection reset by peer (os error 54)",
            "connection closed",
        ] {
            assert!(is_connection_lost(e), "{e}");
        }
        for e in ["ERROR 1046 (3D000): No database selected", "ERROR: syntax error at or near \"1\""] {
            assert!(!is_connection_lost(e), "{e}");
        }
    }
}
