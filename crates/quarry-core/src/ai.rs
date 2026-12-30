//! AI assistant backed by Claude (Anthropic Messages API, raw HTTP + SSE
//! streaming: there is no official Rust SDK).
//!
//! What is sent: the user's messages, the SQL in the editor when they send
//! it, the SQL dialect / database name, and a schema outline (table and column
//! names and types). Row data is never sent.

use crate::config::ConnectionConfig;
use crate::dialect::Dialect;
use crate::driver::{Driver, connect};
use crate::model::TableRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

pub const API_URL: &str = "https://api.anthropic.com/v1/messages";

/// Messages endpoint: `ANTHROPIC_BASE_URL` (a gateway or proxy) overrides the default.
fn messages_url() -> String {
    match std::env::var("ANTHROPIC_BASE_URL") {
        Ok(base) if !base.trim().is_empty() => format!("{}/v1/messages", base.trim().trim_end_matches('/')),
        _ => API_URL.to_string(),
    }
}
pub const API_VERSION: &str = "2026-10-21";
/// Beta header for server-side fallbacks (`fallbacks: "default"`): when a
/// safety classifier declines a request, the API retries it on the model
/// Anthropic recommends for that category instead of returning a refusal.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
/// Models offered in the settings: (id, label).
pub const MODELS: &[(&str, &str)] = &[
    ("claude-opus-5-5", "Claude Opus 5.5"),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5 · faster"),
    ("claude-haiku-5-5", "Claude Haiku 5.5 · fastest"),
    ("claude-fable-5-2", "Claude Fable 5.2 · most capable"),
];
/// Effort levels offered in the settings (how much the model thinks).
pub const EFFORTS: &[&str] = &["low", "medium", "high"];

/// Limits for the schema outline sent with each conversation.
const MAX_TABLES: usize = 150;
const MAX_OUTLINE_CHARS: usize = 60_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    /// Anthropic API key; empty = use the `ANTHROPIC_API_KEY` environment variable.
    pub api_key: String,
    pub model: String,
    pub effort: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self { api_key: String::new(), model: DEFAULT_MODEL.into(), effort: "medium".into() }
    }
}

impl AiSettings {
    /// The key to use: the saved one, else `ANTHROPIC_API_KEY`.
    pub fn resolved_key(&self) -> Option<String> {
        let saved = self.api_key.trim();
        if !saved.is_empty() {
            return Some(saved.to_string());
        }
        std::env::var("ANTHROPIC_API_KEY").ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
    }

    pub fn model_label(&self) -> &str {
        MODELS.iter().find(|(id, _)| *id == self.model).map(|(_, l)| *l).unwrap_or(&self.model)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

/// Database the conversation is about.
#[derive(Clone, Debug)]
pub struct DbContext {
    pub dialect: Dialect,
    pub database: Option<String>,
    /// Output of [`schema_outline`].
    pub schema: String,
}

fn dialect_name(d: Dialect) -> &'static str {
    match d {
        Dialect::MySql => "MySQL",
        Dialect::Postgres => "PostgreSQL",
        Dialect::Sqlite => "SQLite",
    }
}

/// System prompt: stable for a tab's conversation, so it is prompt-cached.
pub fn system_prompt(ctx: &DbContext) -> String {
    let dialect = dialect_name(ctx.dialect);
    let db = match &ctx.database {
        Some(d) => format!(", database \"{d}\""),
        None => String::new(),
    };
    format!(
        "You are the SQL assistant built into Quarry, a desktop database manager. The user is connected to \
         {dialect}{db}. You help them write, explain, fix and optimize SQL.\n\
         \n\
         Write SQL for {dialect} only, using the tables and columns in the schema below. If a request needs a \
         table or column that is not in the schema, say so rather than inventing one; if the schema outline \
         says tables were left out, you may use tables the user names.\n\
         \n\
         Put every statement the user might run in a ```sql fenced code block: Quarry shows Replace, Insert \
         and Run buttons on those blocks. Quarry never runs SQL by itself; the user clicks Run. For statements \
         that change data or structure (INSERT, UPDATE, DELETE, ALTER, DROP, TRUNCATE…), say in one line what \
         they will change, and prefer a WHERE clause the user can check first.\n\
         \n\
         The chat panel is narrow and shows plain text: keep explanations short, use short paragraphs or \"- \" \
         bullets, and no headings, tables or bold. Reply in the language the user writes in.\n\
         \n\
         When the user's message includes <editor> SQL, that is what is in their query editor right now; \
         \"this query\" refers to it.\n\
         \n\
         <schema>\n{}\n</schema>",
        ctx.schema.trim_end()
    )
}

/// Request body for a streamed Messages API call.
pub fn request_body(settings: &AiSettings, ctx: &DbContext, history: &[ChatMessage]) -> Value {
    let messages: Vec<Value> = history
        .iter()
        .map(|m| {
            let role = match m.role {
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            json!({ "role": role, "content": m.content })
        })
        .collect();
    let mut body = json!({
        "model": settings.model,
        "max_tokens": 64000,
        "stream": true,
        // Caches the system prompt + schema and the conversation so far.
        "cache_control": { "type": "ephemeral" },
        "system": [{ "type": "text", "text": system_prompt(ctx) }],
        "messages": messages,
        "output_config": { "effort": settings.effort },
    });
    if uses_fallbacks(&settings.model) {
        body["fallbacks"] = json!("default");
    }
    body
}

/// Server-side fallbacks exist for these models (not for Haiku).
fn uses_fallbacks(model: &str) -> bool {
    ["claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5", "claude-fable-5-2", "claude-fable-5-1"].contains(&model)
}

/// Builds the user message: the request, plus the editor SQL when given.
pub fn user_message(request: &str, editor_sql: Option<&str>) -> String {
    match editor_sql.map(str::trim).filter(|s| !s.is_empty()) {
        Some(sql) => format!("<editor>\n{sql}\n</editor>\n\n{}", request.trim()),
        None => request.trim().to_string(),
    }
}

// ---------------------------------------------------------------------------
// Schema outline
// ---------------------------------------------------------------------------

/// A compact text listing of the tables (and views) in `database` with their
/// columns, e.g. `orders(id int PK, customer_id int, total decimal(10,2) NULL)`.
pub fn schema_outline(d: &mut dyn Driver, dialect: Dialect, database: Option<&str>) -> Result<String, String> {
    let database = match (dialect, database) {
        (Dialect::Sqlite, _) => "main".to_string(),
        (_, Some(db)) => db.to_string(),
        (Dialect::MySql, None) => {
            let dbs = d.databases()?;
            return Ok(format!(
                "No database is selected in this tab, so unqualified table names will fail.\n\
                 Databases on the server: {}",
                dbs.join(", ")
            ));
        }
        (Dialect::Postgres, None) => "postgres".to_string(),
    };

    let mut tables: Vec<(TableRef, bool)> = vec![];
    let schemas: Vec<Option<String>> = if dialect.has_schemas() {
        d.schemas(&database)?
            .into_iter()
            .filter(|s| !s.starts_with("pg_") && s != "information_schema")
            .map(Some)
            .collect()
    } else {
        vec![None]
    };
    for schema in schemas {
        for t in d.tables(&database, schema.as_deref())? {
            let view = t.kind == crate::model::TableKind::View;
            tables.push((TableRef { database: database.clone(), schema: schema.clone(), name: t.name }, view));
        }
    }

    let mut out = format!("Database: {database}\n");
    if tables.is_empty() {
        out.push_str("(no tables)\n");
        return Ok(out);
    }
    let total = tables.len();
    let mut listed = 0;
    for (t, view) in &tables {
        if listed >= MAX_TABLES || out.len() >= MAX_OUTLINE_CHARS {
            break;
        }
        let name = match &t.schema {
            Some(s) if s != "public" => format!("{s}.{}", t.name),
            _ => t.name.clone(),
        };
        let cols = match d.columns(t) {
            Ok(cols) => cols
                .iter()
                .map(|c| {
                    let mut s = format!("{} {}", c.name, c.data_type);
                    if c.primary_key {
                        s.push_str(" PK");
                    } else if c.nullable {
                        s.push_str(" NULL");
                    }
                    s
                })
                .collect::<Vec<_>>()
                .join(", "),
            Err(_) => "…".into(),
        };
        let kind = if *view { " view" } else { "" };
        out.push_str(&format!("{name}{kind}({cols})\n"));
        listed += 1;
    }
    if listed < total {
        out.push_str(&format!("({} more tables not listed)\n", total - listed));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Streaming
// ---------------------------------------------------------------------------

/// One parsed server-sent event of interest.
#[derive(Debug, PartialEq)]
pub enum StreamEvent {
    Text(String),
    /// `message_delta` carrying the stop reason.
    Stop(String),
    Error(String),
}

/// Incremental SSE parser for the Messages API stream.
#[derive(Default)]
pub struct SseParser {
    data: String,
}

impl SseParser {
    /// Feeds one line (without the newline). Returns an event when a blank
    /// line completes one that matters.
    pub fn feed_line(&mut self, line: &str) -> Option<StreamEvent> {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            let data = std::mem::take(&mut self.data);
            return parse_event(&data);
        }
        if let Some(rest) = line.strip_prefix("data:") {
            if !self.data.is_empty() {
                self.data.push('\n');
            }
            self.data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        }
        // `event:` names repeat the JSON `type`; comments (`:`) are keep-alives.
        None
    }
}

fn parse_event(data: &str) -> Option<StreamEvent> {
    if data.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(data).ok()?;
    match v["type"].as_str()? {
        "content_block_delta" if v["delta"]["type"] == "text_delta" => {
            Some(StreamEvent::Text(v["delta"]["text"].as_str()?.to_string()))
        }
        "message_delta" => v["delta"]["stop_reason"].as_str().map(|s| StreamEvent::Stop(s.to_string())),
        "error" => Some(StreamEvent::Error(error_text(&v))),
        _ => None,
    }
}

fn error_text(v: &Value) -> String {
    let kind = v["error"]["type"].as_str().unwrap_or("error");
    let msg = v["error"]["message"].as_str().unwrap_or("unknown error");
    match kind {
        "overloaded_error" => "Claude is overloaded right now. Try again in a moment.".into(),
        "rate_limit_error" => format!("Rate limited by the Claude API: {msg}"),
        _ => format!("Claude API error ({kind}): {msg}"),
    }
}

/// A readable message for a non-200 response.
pub fn http_error_message(status: u16, body: &str) -> String {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let detail = parsed.as_ref().and_then(|v| v["error"]["message"].as_str()).unwrap_or("").to_string();
    match status {
        401 => "The API key was rejected (401). Check it in AI Settings.".into(),
        403 => format!("This API key is not allowed to use this model (403). {detail}"),
        404 => format!("Model not found (404). Pick another model in AI Settings. {detail}"),
        429 => format!("Rate limited by the Claude API (429). Wait a moment and try again. {detail}"),
        529 => "Claude is overloaded right now (529). Try again in a moment.".into(),
        _ => match &parsed {
            Some(v) if v["error"].is_object() => error_text(v),
            _ => format!("Claude API error {status}: {}", body.chars().take(300).collect::<String>()),
        },
    }
}

/// Sends a streamed request and calls `on_text` with each piece of text.
/// Returns the stop reason. Stops early (returning `"cancelled"`) once
/// `cancel` is set.
pub fn stream_message(
    settings: &AiSettings,
    body: &Value,
    cancel: &AtomicBool,
    mut on_text: impl FnMut(&str),
) -> Result<String, String> {
    let key = settings.resolved_key().ok_or("No API key: add one in AI Settings.")?;
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        // The system's trust store (Keychain on macOS), so proxies with
        // company certificates keep working.
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        // Time to the first streamed byte (a declined attempt plus its fallback can take a while).
        .timeout_recv_response(Some(Duration::from_secs(180)))
        .build()
        .into();
    let mut req = agent
        .post(messages_url())
        .header("x-api-key", &key)
        .header("anthropic-version", API_VERSION)
        .header("content-type", "application/json");
    if body.get("fallbacks").is_some() {
        req = req.header("anthropic-beta", FALLBACK_BETA);
    }
    let resp = req.send(body.to_string()).map_err(|e| format!("Could not reach the Claude API: {e}"))?;
    let status = resp.status().as_u16();
    let mut body = resp.into_body();
    if status != 200 {
        let text = body.with_config().limit(64 * 1024).read_to_string().unwrap_or_default();
        return Err(http_error_message(status, &text));
    }

    let reader = BufReader::new(body.into_reader());
    let mut parser = SseParser::default();
    let mut stop = String::from("end_turn");
    for line in reader.lines() {
        if cancel.load(Ordering::Relaxed) {
            return Ok("cancelled".into());
        }
        let line = line.map_err(|e| format!("The connection to the Claude API dropped: {e}"))?;
        match parser.feed_line(&line) {
            Some(StreamEvent::Text(t)) => on_text(&t),
            Some(StreamEvent::Stop(s)) => stop = s,
            Some(StreamEvent::Error(e)) => return Err(e),
            None => {}
        }
    }
    Ok(stop)
}

// ---------------------------------------------------------------------------
// Background chat
// ---------------------------------------------------------------------------

/// Progress of a background chat request.
#[derive(Debug)]
pub enum AiEvent {
    Status(String),
    /// The schema outline, so the caller can reuse it for the next message.
    Schema(String),
    Text(String),
    /// Finished; carries the stop reason (`end_turn`, `max_tokens`, `refusal`, `cancelled`…).
    Done(String),
    Error(String),
}

/// A chat request running on its own thread.
pub struct AiJob {
    pub events: Receiver<AiEvent>,
    cancel: Arc<AtomicBool>,
}

impl AiJob {
    /// A job fed by `events` only (demo / tests).
    pub fn idle(events: Receiver<AiEvent>) -> Self {
        Self { events, cancel: Arc::new(AtomicBool::new(false)) }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// What a chat request needs.
pub struct ChatRequest {
    pub settings: AiSettings,
    pub connection: ConnectionConfig,
    pub database: Option<String>,
    /// Reused schema outline; read from the database (on a separate connection) when `None`.
    pub schema: Option<String>,
    pub history: Vec<ChatMessage>,
}

/// Runs a chat turn on a background thread. `notify` is called after each event.
pub fn spawn_chat(req: ChatRequest, notify: Arc<dyn Fn() + Send + Sync>) -> AiJob {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::Builder::new()
        .name("ai-chat".into())
        .spawn(move || {
            let send = |e: AiEvent| {
                let _ = tx.send(e);
                notify();
            };
            let dialect = Dialect::from_kind(req.connection.kind);
            let schema = match req.schema {
                Some(s) => s,
                None => {
                    send(AiEvent::Status("Reading the schema…".into()));
                    let outline = connect(&req.connection)
                        .and_then(|mut d| schema_outline(d.as_mut(), dialect, req.database.as_deref()));
                    match outline {
                        Ok(s) => {
                            send(AiEvent::Schema(s.clone()));
                            s
                        }
                        Err(e) => {
                            send(AiEvent::Error(format!("Could not read the schema: {e}")));
                            return;
                        }
                    }
                }
            };
            if flag.load(Ordering::Relaxed) {
                send(AiEvent::Done("cancelled".into()));
                return;
            }
            send(AiEvent::Status("Thinking…".into()));
            let ctx = DbContext { dialect, database: req.database.clone(), schema };
            let body = request_body(&req.settings, &ctx, &req.history);
            match stream_message(&req.settings, &body, &flag, |t| send(AiEvent::Text(t.to_string()))) {
                Ok(stop) => send(AiEvent::Done(stop)),
                Err(e) => send(AiEvent::Error(e)),
            }
        })
        .expect("failed to spawn AI thread");
    AiJob { events: rx, cancel }
}

// ---------------------------------------------------------------------------
// Reading replies
// ---------------------------------------------------------------------------

/// Part of an assistant reply: prose, or a fenced code block.
#[derive(Debug, PartialEq)]
pub enum Segment {
    Text(String),
    /// `complete` is false while the closing fence has not arrived yet (streaming).
    Code {
        lang: String,
        code: String,
        complete: bool,
    },
}

/// Splits a (possibly still streaming) reply into prose and ``` code blocks.
pub fn segments(text: &str) -> Vec<Segment> {
    let mut out = vec![];
    let mut prose = String::new();
    let mut code: Option<(String, String)> = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        match &mut code {
            None if trimmed.starts_with("```") => {
                if !prose.trim().is_empty() {
                    out.push(Segment::Text(prose.trim_matches('\n').to_string()));
                }
                prose.clear();
                code = Some((trimmed.trim_start_matches('`').trim().to_lowercase(), String::new()));
            }
            None => prose.push_str(line),
            Some(_) if trimmed == "```" => {
                let (lang, body) = code.take().unwrap_or_default();
                out.push(Segment::Code { lang, code: body.trim_end().to_string(), complete: true });
            }
            Some((_, body)) => body.push_str(line),
        }
    }
    if let Some((lang, body)) = code {
        out.push(Segment::Code { lang, code: body.trim_end().to_string(), complete: false });
    } else if !prose.trim().is_empty() {
        out.push(Segment::Text(prose.trim_matches('\n').to_string()));
    }
    out
}

/// True when every statement in `sql` only reads data (safe for a one-click Run).
pub fn is_read_only(sql: &str) -> bool {
    let code = strip_comments(sql);
    let statements: Vec<&str> = code.split(';').map(str::trim).filter(|s| !s.is_empty()).collect();
    !statements.is_empty()
        && statements.iter().all(|s| {
            let upper = s.to_ascii_uppercase();
            let first = upper.split_whitespace().next().unwrap_or("");
            let reads = ["SELECT", "WITH", "SHOW", "EXPLAIN", "DESCRIBE", "DESC", "VALUES", "TABLE"].contains(&first);
            // A CTE can wrap a write: WITH x AS (...) DELETE ...
            let writes =
                ["INSERT ", "UPDATE ", "DELETE ", "DROP ", "ALTER ", "TRUNCATE ", "CREATE ", "REPLACE ", "GRANT "]
                    .iter()
                    .any(|w| upper.contains(w));
            reads && !(first == "WITH" && writes) && !upper.contains(" INTO ")
        })
}

fn strip_comments(sql: &str) -> String {
    sql.lines().map(|l| l.split("--").next().unwrap_or("")).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_stream() {
        let stream = "event: message_start\n\
            data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\"}}\n\
            \n\
            event: content_block_delta\n\
            data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\
            \n\
            : keep-alive\n\
            event: content_block_delta\r\n\
            data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"lo\"}}\r\n\
            \r\n\
            event: content_block_delta\n\
            data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"\"}}\n\
            \n\
            event: message_delta\n\
            data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\
            \n\
            event: error\n\
            data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\
            \n";
        let mut p = SseParser::default();
        let events: Vec<_> = stream.lines().filter_map(|l| p.feed_line(l)).collect();
        assert_eq!(
            events,
            vec![
                StreamEvent::Text("Hel".into()),
                StreamEvent::Text("lo".into()),
                StreamEvent::Stop("end_turn".into()),
                StreamEvent::Error("Claude is overloaded right now. Try again in a moment.".into()),
            ]
        );
    }

    #[test]
    fn http_errors_are_readable() {
        let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"max_tokens: too large"}}"#;
        assert_eq!(http_error_message(400, body), "Claude API error (invalid_request_error): max_tokens: too large");
        assert!(http_error_message(401, "").contains("API key was rejected"));
        assert!(http_error_message(502, "<html>bad gateway</html>").contains("502"));
    }

    #[test]
    fn request_has_schema_history_and_fallbacks() {
        let ctx =
            DbContext { dialect: Dialect::MySql, database: Some("shop".into()), schema: "orders(id int PK)".into() };
        let history = vec![ChatMessage { role: Role::User, content: "count orders".into() }];
        let body = request_body(&AiSettings::default(), &ctx, &history);
        assert_eq!(body["model"], DEFAULT_MODEL);
        assert_eq!(body["stream"], true);
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["output_config"]["effort"], "medium");
        assert!(body.get("thinking").is_none() && body.get("temperature").is_none());
        let system = body["system"][0]["text"].as_str().unwrap();
        assert!(system.contains("MySQL") && system.contains("\"shop\"") && system.contains("orders(id int PK)"));
        assert_eq!(body["messages"][0], json!({"role": "user", "content": "count orders"}));

        let haiku = AiSettings { model: "claude-haiku-5-5".into(), ..Default::default() };
        assert!(request_body(&haiku, &ctx, &history).get("fallbacks").is_none());
    }

    #[test]
    fn user_message_includes_editor_sql() {
        assert_eq!(user_message(" explain ", Some("SELECT 1;\n")), "<editor>\nSELECT 1;\n</editor>\n\nexplain");
        assert_eq!(user_message("hi", Some("  ")), "hi");
    }

    #[test]
    fn splits_prose_and_code() {
        let text = "Here you go:\n\n```sql\nSELECT *\nFROM t;\n```\nThat lists all rows.\n```sql\nDELETE";
        assert_eq!(
            segments(text),
            vec![
                Segment::Text("Here you go:".into()),
                Segment::Code { lang: "sql".into(), code: "SELECT *\nFROM t;".into(), complete: true },
                Segment::Text("That lists all rows.".into()),
                Segment::Code { lang: "sql".into(), code: "DELETE".into(), complete: false },
            ]
        );
    }

    #[test]
    fn read_only_detection() {
        assert!(is_read_only("SELECT 1; select * from t"));
        assert!(is_read_only("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(is_read_only("-- top customers\nSELECT name FROM c"));
        assert!(!is_read_only("SELECT 1; DELETE FROM t"));
        assert!(!is_read_only("WITH x AS (SELECT 1) DELETE FROM t"));
        assert!(!is_read_only("SELECT * INTO backup FROM t"));
        assert!(!is_read_only("UPDATE t SET a = 1"));
        assert!(!is_read_only("  "));
    }

    /// Whole path against a local mock of the Messages API: schema read,
    /// request headers and body, streamed reply.
    #[test]
    fn chat_streams_from_a_mock_server() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = vec![];
            let mut buf = [0u8; 8192];
            // Read headers, then the body by Content-Length.
            loop {
                let n = sock.read(&mut buf).unwrap();
                req.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&req);
                if let Some(end) = text.find("\r\n\r\n") {
                    let len: usize = text
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_string())
                        })
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    if req.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let sse = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{}}\n\n\
                event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"```sql\\nSELECT \"}}\n\n\
                event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"1;\\n```\"}}\n\n\
                event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n\
                event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                sse.len()
            );
            sock.write_all(head.as_bytes()).unwrap();
            sock.write_all(sse.as_bytes()).unwrap();
            String::from_utf8_lossy(&req).into_owned()
        });

        let dir = std::env::temp_dir().join(format!("quarry-ai-mock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = ConnectionConfig::new(crate::DbKind::Sqlite);
        cfg.file_path = dir.join("mock.db").to_string_lossy().into();
        connect(&cfg).unwrap().execute(None, "CREATE TABLE IF NOT EXISTS items (id INTEGER PRIMARY KEY)").unwrap();

        // SAFETY: only this test reads ANTHROPIC_BASE_URL.
        unsafe { std::env::set_var("ANTHROPIC_BASE_URL", format!("http://{addr}/")) };
        let settings = AiSettings { api_key: "test-key".into(), ..Default::default() };
        let job = spawn_chat(
            ChatRequest {
                settings,
                connection: cfg,
                database: None,
                schema: None,
                history: vec![ChatMessage { role: Role::User, content: "one".into() }],
            },
            Arc::new(|| {}),
        );
        let mut text = String::new();
        let mut schema = None;
        let stop = loop {
            match job.events.recv_timeout(Duration::from_secs(10)).expect("no reply from the mock") {
                AiEvent::Text(t) => text.push_str(&t),
                AiEvent::Schema(s) => schema = Some(s),
                AiEvent::Done(s) => break s,
                AiEvent::Error(e) => panic!("{e}"),
                AiEvent::Status(_) => {}
            }
        };
        unsafe { std::env::remove_var("ANTHROPIC_BASE_URL") };
        assert_eq!(stop, "end_turn");
        assert_eq!(text, "```sql\nSELECT 1;\n```");
        assert!(schema.unwrap().contains("items(id INTEGER PK)"));

        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/messages "), "{request}");
        let lower = request.to_ascii_lowercase();
        assert!(lower.contains("x-api-key: test-key"));
        assert!(lower.contains(&format!("anthropic-version: {API_VERSION}")));
        assert!(lower.contains(&format!("anthropic-beta: {FALLBACK_BETA}")));
        let body: Value = serde_json::from_str(&request[request.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert!(body["system"][0]["text"].as_str().unwrap().contains("items(id INTEGER PK)"));
        assert_eq!(body["messages"][0]["content"], "one");
    }

    /// Real HTTPS round trip with an invalid key (free: rejected with 401).
    /// Run with `cargo test -p quarry-core -- --ignored tls_reaches_the_api`.
    #[test]
    #[ignore = "network"]
    fn tls_reaches_the_api() {
        let settings = AiSettings { api_key: "invalid".into(), ..Default::default() };
        let ctx = DbContext { dialect: Dialect::Sqlite, database: None, schema: String::new() };
        let history = [ChatMessage { role: Role::User, content: "hi".into() }];
        let err = stream_message(&settings, &request_body(&settings, &ctx, &history), &AtomicBool::new(false), |_| {})
            .unwrap_err();
        assert!(err.contains("API key was rejected"), "{err}");
    }

    #[test]
    fn sqlite_outline_lists_tables_and_columns() {
        let dir = std::env::temp_dir().join(format!("quarry-ai-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("outline.db");
        let _ = std::fs::remove_file(&path);
        let mut cfg = ConnectionConfig::new(crate::DbKind::Sqlite);
        cfg.file_path = path.to_string_lossy().into();
        let mut d = connect(&cfg).unwrap();
        d.execute(
            None,
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, email TEXT);
             CREATE VIEW names AS SELECT name FROM customers;",
        )
        .unwrap();
        let outline = schema_outline(d.as_mut(), Dialect::Sqlite, None).unwrap();
        assert!(outline.contains("customers(id INTEGER PK, name TEXT, email TEXT NULL)"), "{outline}");
        assert!(outline.contains("names view(name"), "{outline}");
        let _ = std::fs::remove_file(&path);
    }
}
