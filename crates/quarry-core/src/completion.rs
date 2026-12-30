//! Context-aware SQL autocompletion.
//!
//! [`analyze`] inspects the text around the cursor (current word, `alias.`
//! qualifier, tables referenced by the statement, whether a table name is
//! expected). [`suggest`] then ranks keywords, functions, tables and columns
//! from a [`Catalog`]. Everything here is pure, so any front-end can use it.

use crate::dialect::Dialect;
use crate::model::{ColumnInfo, TableKind};
use std::collections::HashMap;

/// SQL keywords offered as completions (and used by syntax highlighting).
pub const KEYWORDS: &[&str] = &[
    "ADD",
    "ALL",
    "ALTER",
    "AND",
    "ANY",
    "AS",
    "ASC",
    "AUTO_INCREMENT",
    "BEGIN",
    "BETWEEN",
    "BY",
    "CASCADE",
    "CASE",
    "CHECK",
    "COLUMN",
    "COMMIT",
    "CONSTRAINT",
    "CREATE",
    "CROSS",
    "DATABASE",
    "DEFAULT",
    "DELETE",
    "DESC",
    "DESCRIBE",
    "DISTINCT",
    "DROP",
    "ELSE",
    "END",
    "EXCEPT",
    "EXISTS",
    "EXPLAIN",
    "FALSE",
    "FOREIGN",
    "FROM",
    "FULL",
    "GRANT",
    "GROUP",
    "HAVING",
    "IF",
    "ILIKE",
    "IN",
    "INDEX",
    "INNER",
    "INSERT",
    "INTERSECT",
    "INTO",
    "IS",
    "JOIN",
    "KEY",
    "LEFT",
    "LIKE",
    "LIMIT",
    "NOT",
    "NULL",
    "OFFSET",
    "ON",
    "OR",
    "ORDER",
    "OUTER",
    "OVER",
    "PARTITION",
    "PRAGMA",
    "PRIMARY",
    "RECURSIVE",
    "REFERENCES",
    "RENAME",
    "REPLACE",
    "RETURNING",
    "REVOKE",
    "RIGHT",
    "ROLLBACK",
    "SCHEMA",
    "SELECT",
    "SET",
    "SHOW",
    "TABLE",
    "THEN",
    "TO",
    "TRANSACTION",
    "TRUE",
    "TRUNCATE",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "USE",
    "USING",
    "VALUES",
    "VIEW",
    "WHEN",
    "WHERE",
    "WINDOW",
    "WITH",
    "ANALYZE",
    "VACUUM",
    "TRIGGER",
    "PROCEDURE",
    "FUNCTION",
    "RETURNS",
    "DECLARE",
    "SEQUENCE",
    "EXTENSION",
];

/// Multi-word phrases offered alongside single keywords.
pub const PHRASES: &[&str] = &[
    "GROUP BY",
    "ORDER BY",
    "LEFT JOIN",
    "RIGHT JOIN",
    "INNER JOIN",
    "CROSS JOIN",
    "INSERT INTO",
    "DELETE FROM",
    "IS NULL",
    "IS NOT NULL",
    "NOT NULL",
    "PRIMARY KEY",
    "UNION ALL",
    "CREATE TABLE",
    "ALTER TABLE",
    "DROP TABLE",
];

/// Common functions and type names.
pub const FUNCTIONS: &[&str] = &[
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "COALESCE",
    "NULLIF",
    "CAST",
    "NOW",
    "LOWER",
    "UPPER",
    "LENGTH",
    "SUBSTRING",
    "CONCAT",
    "ROUND",
    "ABS",
    "TRIM",
    "REPLACE",
    "DATE",
    "EXTRACT",
    "CURRENT_DATE",
    "CURRENT_TIMESTAMP",
    "ROW_NUMBER",
    "RANK",
    "STRING_AGG",
    "GROUP_CONCAT",
    "JSON_EXTRACT",
];

/// Keywords after which a table name is expected.
const TABLE_KEYWORDS: &[&str] = &["FROM", "JOIN", "INTO", "UPDATE", "TABLE", "DESCRIBE", "TRUNCATE"];

// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

/// A table or view known to the completion engine.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaTable {
    pub schema: Option<String>,
    pub name: String,
    pub kind: TableKind,
}

impl SchemaTable {
    /// Lower-cased lookup key used for the column map.
    pub fn key(&self) -> String {
        match &self.schema {
            Some(s) => format!("{}.{}", s.to_lowercase(), self.name.to_lowercase()),
            None => self.name.to_lowercase(),
        }
    }
}

/// Everything the engine knows about the current database.
#[derive(Default, Debug, Clone)]
pub struct Catalog {
    pub tables: Vec<SchemaTable>,
    /// Columns keyed by [`SchemaTable::key`].
    pub columns: HashMap<String, Vec<ColumnInfo>>,
    /// The schema that unqualified names resolve to (e.g. `public`).
    pub default_schema: Option<String>,
}

impl Catalog {
    /// Finds the catalog table a query reference points to.
    pub fn find(&self, r: &QueryTable) -> Option<&SchemaTable> {
        let name = r.name.to_lowercase();
        let schema = r.schema.as_ref().map(|s| s.to_lowercase());
        let matches = |t: &&SchemaTable| t.name.to_lowercase() == name;
        match schema {
            Some(s) => self
                .tables
                .iter()
                .filter(matches)
                .find(|t| t.schema.as_deref().map(str::to_lowercase) == Some(s.clone())),
            None => {
                let default = self.default_schema.as_ref().map(|s| s.to_lowercase());
                let mut candidates = self.tables.iter().filter(matches);
                let first = candidates.next()?;
                if first.schema.as_deref().map(str::to_lowercase) == default {
                    return Some(first);
                }
                candidates.find(|t| t.schema.as_deref().map(str::to_lowercase) == default).or(Some(first))
            }
        }
    }

    fn columns_of(&self, t: &SchemaTable) -> Option<&[ColumnInfo]> {
        self.columns.get(&t.key()).map(Vec::as_slice)
    }
}

// ---------------------------------------------------------------------------
// Analysis
// ---------------------------------------------------------------------------

/// A table referenced in the statement, e.g. `FROM sales.orders AS o`.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryTable {
    pub schema: Option<String>,
    pub name: String,
    pub alias: Option<String>,
}

/// What is around the cursor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    /// The partial word being typed.
    pub prefix: String,
    /// Byte offset where `prefix` starts (the replacement range is `prefix_start..cursor`).
    pub prefix_start: usize,
    /// `x` in `x.col|`.
    pub qualifier: Option<String>,
    /// The cursor follows FROM / JOIN / INTO / UPDATE …
    pub expects_table: bool,
    /// The cursor is inside a string literal or comment.
    pub in_literal: bool,
    /// Tables referenced by the statement containing the cursor.
    pub tables: Vec<QueryTable>,
    /// Common table expressions (`WITH name AS (…)`) of the statement.
    pub ctes: Vec<Cte>,
    /// The cursor is where a new name is being written (`… AS |`, `WITH |`)
    /// or on a `@variable`: nothing useful can be suggested there.
    pub naming: bool,
}

/// A `WITH name [(cols)] AS (SELECT …)` table of the statement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cte {
    pub name: String,
    /// Output column names: the explicit list, or the aliases / column names
    /// of the first `SELECT`'s select list.
    pub columns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    Quoted(String),
    Punct(char),
    Other,
}

struct Token {
    tok: Tok,
    start: usize,
    end: usize,
    /// String literal or comment that is not closed before the end of input.
    unterminated: bool,
    literal: bool,
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn tokenize(sql: &str) -> Vec<Token> {
    let bytes = sql.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < sql.len() {
        let rest = &sql[i..];
        let c = rest.chars().next().unwrap();
        let start = i;
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        if rest.starts_with("--") || c == '#' {
            let end = rest.find('\n').map(|e| i + e).unwrap_or(sql.len());
            out.push(Token { tok: Tok::Other, start, end, unterminated: end == sql.len(), literal: true });
            i = end;
        } else if let Some(body) = rest.strip_prefix("/*") {
            let (end, unterminated) = match body.find("*/") {
                Some(e) => (i + e + 4, false),
                None => (sql.len(), true),
            };
            out.push(Token { tok: Tok::Other, start, end, unterminated, literal: true });
            i = end;
        } else if c == '\'' || c == '"' || c == '`' {
            let q = bytes[i];
            let mut j = i + 1;
            let mut closed = false;
            while j < bytes.len() {
                if bytes[j] == q {
                    if j + 1 < bytes.len() && bytes[j + 1] == q {
                        j += 2;
                        continue;
                    }
                    j += 1;
                    closed = true;
                    break;
                }
                j += 1;
            }
            let inner_end = if closed { j - 1 } else { j };
            let inner = sql[i + 1..inner_end].to_string();
            let tok = if c == '\'' { Tok::Other } else { Tok::Quoted(inner) };
            out.push(Token { tok, start, end: j, unterminated: !closed, literal: c == '\'' });
            i = j;
        } else if is_ident_char(c) {
            let end = rest.find(|ch: char| !is_ident_char(ch)).map(|e| i + e).unwrap_or(sql.len());
            out.push(Token {
                tok: Tok::Word(sql[i..end].to_string()),
                start,
                end,
                unterminated: false,
                literal: false,
            });
            i = end;
        } else {
            out.push(Token { tok: Tok::Punct(c), start, end: i + c.len_utf8(), unterminated: false, literal: false });
            i += c.len_utf8();
        }
    }
    out
}

fn is_keyword(word: &str) -> bool {
    let up = word.to_ascii_uppercase();
    KEYWORDS.contains(&up.as_str())
}

fn ident_text(t: &Tok) -> Option<&str> {
    match t {
        Tok::Word(w) => Some(w),
        Tok::Quoted(q) => Some(q),
        _ => None,
    }
}

/// Parses `FROM a [AS] x, b y JOIN c ON …` style references.
fn referenced_tables(tokens: &[&Token]) -> Vec<QueryTable> {
    let mut out = vec![];
    let mut i = 0;
    while i < tokens.len() {
        let kw = match &tokens[i].tok {
            Tok::Word(w) => w.to_ascii_uppercase(),
            _ => {
                i += 1;
                continue;
            }
        };
        if !matches!(kw.as_str(), "FROM" | "JOIN" | "UPDATE" | "INTO") {
            i += 1;
            continue;
        }
        i += 1;
        // name or schema.name, repeated for comma-separated FROM lists
        while let Some(first) = tokens.get(i).and_then(|t| ident_text(&t.tok)) {
            if matches!(tokens[i].tok, Tok::Word(ref w) if is_keyword(w)) {
                break;
            }
            let mut schema = None;
            let mut name = first.to_string();
            i += 1;
            if matches!(tokens.get(i).map(|t| &t.tok), Some(Tok::Punct('.')))
                && let Some(second) = tokens.get(i + 1).and_then(|t| ident_text(&t.tok))
            {
                schema = Some(name);
                name = second.to_string();
                i += 2;
            }
            // optional alias
            let mut alias = None;
            if let Some(Tok::Word(w)) = tokens.get(i).map(|t| &t.tok) {
                if w.eq_ignore_ascii_case("AS") {
                    alias = tokens.get(i + 1).and_then(|t| ident_text(&t.tok)).map(str::to_string);
                    i += 2;
                } else if !is_keyword(w) {
                    alias = Some(w.clone());
                    i += 1;
                }
            } else if let Some(Tok::Quoted(q)) = tokens.get(i).map(|t| &t.tok) {
                alias = Some(q.clone());
                i += 1;
            }
            out.push(QueryTable { schema, name, alias });
            if kw == "FROM" && matches!(tokens.get(i).map(|t| &t.tok), Some(Tok::Punct(','))) {
                i += 1;
                continue;
            }
            break;
        }
    }
    out
}

/// Index of the `)` matching the `(` at `open` (or the end of `tokens`).
fn matching_paren(tokens: &[&Token], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate().skip(open) {
        match t.tok {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    tokens.len()
}

fn word_is(t: Option<&&Token>, kw: &str) -> bool {
    matches!(t.map(|t| &t.tok), Some(Tok::Word(w)) if w.eq_ignore_ascii_case(kw))
}

/// Output column names of the first `SELECT … FROM` in `body` (at paren depth 0).
fn select_list_columns(body: &[&Token]) -> Vec<String> {
    let Some(select) = body.iter().position(|t| matches!(&t.tok, Tok::Word(w) if w.eq_ignore_ascii_case("SELECT")))
    else {
        return vec![];
    };
    let mut items: Vec<Vec<&Token>> = vec![vec![]];
    let mut depth = 0usize;
    for t in &body[select + 1..] {
        match &t.tok {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => depth = depth.saturating_sub(1),
            Tok::Punct(',') if depth == 0 => {
                items.push(vec![]);
                continue;
            }
            Tok::Word(w)
                if depth == 0
                    && ["FROM", "UNION", "WHERE", "GROUP", "ORDER", "LIMIT", "INTO"]
                        .iter()
                        .any(|k| w.eq_ignore_ascii_case(k)) =>
            {
                break;
            }
            _ => {}
        }
        if let Some(item) = items.last_mut() {
            item.push(*t);
        }
    }
    items
        .iter()
        .filter_map(|item| {
            let item: Vec<&Token> =
                item.iter().copied().skip_while(|t| word_is(Some(t), "DISTINCT") || word_is(Some(t), "ALL")).collect();
            let last = ident_text(&item.last()?.tok)?;
            let prev = item.len().checked_sub(2).map(|i| &item[i].tok);
            match prev {
                // single column, `t.col`, `expr AS alias`, `expr alias`
                None | Some(Tok::Punct('.')) => Some(last.to_string()),
                Some(Tok::Word(w)) if w.eq_ignore_ascii_case("AS") || !is_keyword(w) => Some(last.to_string()),
                Some(Tok::Punct(')')) | Some(Tok::Quoted(_)) | Some(Tok::Other) => Some(last.to_string()),
                _ => None,
            }
        })
        .collect()
}

/// Parses the `WITH [RECURSIVE] a AS (…), b (x, y) AS (…)` prefix of a statement.
fn parse_ctes(stmt: &[&Token]) -> Vec<Cte> {
    let mut out = vec![];
    if !word_is(stmt.first(), "WITH") {
        return out;
    }
    let mut i = 1;
    if word_is(stmt.get(i), "RECURSIVE") {
        i += 1;
    }
    while let Some(name) = stmt.get(i).and_then(|t| ident_text(&t.tok)) {
        let name = name.to_string();
        i += 1;
        let mut explicit = None;
        if matches!(stmt.get(i).map(|t| &t.tok), Some(Tok::Punct('('))) {
            let close = matching_paren(stmt, i);
            explicit = Some(
                stmt[i + 1..close.min(stmt.len())]
                    .iter()
                    .filter_map(|t| ident_text(&t.tok))
                    .map(str::to_string)
                    .collect(),
            );
            i = close + 1;
        }
        if !word_is(stmt.get(i), "AS") {
            break;
        }
        i += 1;
        if word_is(stmt.get(i), "NOT") {
            i += 1;
        }
        if word_is(stmt.get(i), "MATERIALIZED") {
            i += 1;
        }
        if !matches!(stmt.get(i).map(|t| &t.tok), Some(Tok::Punct('('))) {
            break;
        }
        let close = matching_paren(stmt, i);
        let columns = explicit.unwrap_or_else(|| select_list_columns(&stmt[i + 1..close.min(stmt.len())]));
        out.push(Cte { name, columns });
        i = close + 1;
        if !matches!(stmt.get(i).map(|t| &t.tok), Some(Tok::Punct(','))) {
            break;
        }
        i += 1;
    }
    out
}

/// True if the `AS` at `idx` introduces a type (`CAST(x AS INT)`) rather than a new name.
fn as_introduces_type(stmt: &[&Token], idx: usize) -> bool {
    let mut depth = 0i32;
    for j in (0..idx).rev() {
        match stmt[j].tok {
            Tok::Punct(')') => depth += 1,
            Tok::Punct('(') if depth == 0 => {
                return j > 0 && ["CAST", "CONVERT", "TRY_CAST"].iter().any(|k| word_is(stmt.get(j - 1), k));
            }
            Tok::Punct('(') => depth -= 1,
            _ => {}
        }
    }
    false
}

/// Analyzes `sql` with the cursor at byte offset `cursor`.
pub fn analyze(sql: &str, cursor: usize) -> Analysis {
    let cursor = cursor.min(sql.len());
    let tokens = tokenize(sql);
    let mut a = Analysis { prefix_start: cursor, ..Default::default() };

    // Inside a string / comment?
    a.in_literal =
        tokens.iter().any(|t| t.literal && t.start < cursor && (cursor < t.end || (t.unterminated && cursor == t.end)));
    if a.in_literal {
        return a;
    }

    // Current word prefix.
    let before = &sql[..cursor];
    let start =
        before.char_indices().rev().take_while(|(_, c)| is_ident_char(*c)).last().map(|(i, _)| i).unwrap_or(cursor);
    a.prefix_start = start;
    a.prefix = sql[start..cursor].to_string();

    // Qualifier: `ident.` or `"ident".` right before the prefix.
    if sql[..start].ends_with('.') {
        let dot = start - 1;
        if let Some(t) = tokens.iter().rev().find(|t| t.end == dot) {
            a.qualifier = ident_text(&t.tok).map(str::to_string);
        }
    }

    // Statement bounds (split on `;` tokens).
    let stmt_start =
        tokens.iter().filter(|t| t.tok == Tok::Punct(';') && t.end <= start).map(|t| t.end).next_back().unwrap_or(0);
    let stmt_end =
        tokens.iter().find(|t| t.tok == Tok::Punct(';') && t.start >= cursor).map(|t| t.start).unwrap_or(sql.len());
    let stmt: Vec<&Token> =
        tokens.iter().filter(|t| t.start >= stmt_start && t.end <= stmt_end && !t.literal).collect();

    // Is a table expected? Look at the previous significant token.
    let prev_idx = stmt.iter().rposition(|t| t.end <= start);
    let prev = prev_idx.map(|i| stmt[i]);
    if a.qualifier.is_none() {
        a.expects_table = matches!(prev.map(|t| &t.tok), Some(Tok::Word(w)) if TABLE_KEYWORDS.contains(&w.to_ascii_uppercase().as_str()));
        // A new name is being written: `expr AS |`, `WITH |`, `WITH RECURSIVE |`.
        a.naming = match prev.map(|t| &t.tok) {
            Some(Tok::Word(w)) if w.eq_ignore_ascii_case("AS") => {
                !prev_idx.is_some_and(|i| as_introduces_type(&stmt, i))
            }
            Some(Tok::Word(w)) => w.eq_ignore_ascii_case("WITH") || w.eq_ignore_ascii_case("RECURSIVE"),
            _ => false,
        };
    }
    // `@var`, `@@session.time_zone`: variables, not identifiers.
    let before_word = if a.qualifier.is_some() {
        tokens.iter().rev().find(|t| t.end + 1 == start).map(|t| t.start).unwrap_or(start)
    } else {
        start
    };
    if sql[..before_word].ends_with('@') {
        a.naming = true;
    }
    a.ctes = parse_ctes(&stmt);

    // Referenced tables, ignoring the word being typed.
    let without_prefix: Vec<&Token> =
        stmt.into_iter().filter(|t| !(t.start == start && t.end == cursor && !a.prefix.is_empty())).collect();
    a.tables = referenced_tables(&without_prefix);
    a
}

// ---------------------------------------------------------------------------
// Suggestions
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SuggestionKind {
    Column,
    Table,
    View,
    Function,
    Keyword,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    /// Text shown in the list.
    pub label: String,
    /// Text inserted in place of the prefix.
    pub insert: String,
    pub kind: SuggestionKind,
    /// Secondary info (column type, owning table, schema…).
    pub detail: String,
}

/// Quote an identifier only when it needs it.
pub fn quote_if_needed(dialect: Dialect, ident: &str) -> String {
    let simple = ident.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && ident.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '$');
    let simple = simple
        || (dialect != Dialect::Postgres
            && ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !ident.starts_with(|c: char| c.is_ascii_digit()));
    if simple && !is_keyword(ident) { ident.to_string() } else { dialect.quote_ident(ident) }
}

/// 0 = prefix match, 1 = substring match, None = no match.
fn score(candidate: &str, prefix: &str) -> Option<u8> {
    if prefix.is_empty() {
        return Some(0);
    }
    let c = candidate.to_lowercase();
    let p = prefix.to_lowercase();
    if c.starts_with(&p) {
        Some(0)
    } else if p.len() >= 2 && c.contains(&p) {
        Some(1)
    } else {
        None
    }
}

/// Produces ranked suggestions. With an empty prefix, only `forced` requests
/// (e.g. Ctrl+Space) or `alias.` contexts return anything.
pub fn suggest(a: &Analysis, catalog: &Catalog, dialect: Dialect, forced: bool, limit: usize) -> Vec<Suggestion> {
    if a.in_literal || a.naming || (a.prefix.is_empty() && a.qualifier.is_none() && !forced) {
        return vec![];
    }
    let cte_named = |name: &str| a.ctes.iter().find(|c| c.name.eq_ignore_ascii_case(name));
    let mut out: Vec<(u8, Suggestion)> = vec![];
    let push = |out: &mut Vec<(u8, Suggestion)>, label: &str, insert: String, kind, detail: String| {
        if let Some(s) = score(label, &a.prefix)
            && !label.eq_ignore_ascii_case(&a.prefix)
        {
            out.push((s, Suggestion { label: label.to_string(), insert, kind, detail }));
        }
    };
    let table_suggestion = |t: &SchemaTable| -> (String, SuggestionKind, String) {
        let kind = if t.kind == TableKind::View { SuggestionKind::View } else { SuggestionKind::Table };
        let qualified = match &t.schema {
            Some(s) if Some(s) != catalog.default_schema.as_ref() => {
                format!("{}.{}", quote_if_needed(dialect, s), quote_if_needed(dialect, &t.name))
            }
            _ => quote_if_needed(dialect, &t.name),
        };
        let detail = match (&t.schema, kind) {
            (Some(s), SuggestionKind::View) => format!("view · {s}"),
            (Some(s), _) => format!("table · {s}"),
            (None, SuggestionKind::View) => "view".into(),
            (None, _) => "table".into(),
        };
        (qualified, kind, detail)
    };

    if let Some(q) = &a.qualifier {
        // alias.column / table.column
        let target = a
            .tables
            .iter()
            .find(|t| t.alias.as_deref().is_some_and(|al| al.eq_ignore_ascii_case(q)))
            .or_else(|| a.tables.iter().find(|t| t.name.eq_ignore_ascii_case(q)))
            .cloned()
            .unwrap_or(QueryTable { schema: None, name: q.clone(), alias: None });
        if let Some(cte) = target.schema.is_none().then(|| cte_named(&target.name)).flatten() {
            for c in &cte.columns {
                push(&mut out, c, quote_if_needed(dialect, c), SuggestionKind::Column, format!("{} · cte", cte.name));
            }
        } else if let Some(t) = catalog.find(&target) {
            for c in catalog.columns_of(t).unwrap_or(&[]) {
                push(&mut out, &c.name, quote_if_needed(dialect, &c.name), SuggestionKind::Column, c.data_type.clone());
            }
        } else {
            // schema.table
            for t in catalog.tables.iter().filter(|t| t.schema.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(q))) {
                let kind = if t.kind == TableKind::View { SuggestionKind::View } else { SuggestionKind::Table };
                push(&mut out, &t.name, quote_if_needed(dialect, &t.name), kind, String::new());
            }
        }
    } else {
        // Columns of tables referenced in this statement.
        if !a.expects_table {
            let multiple = a.tables.len() > 1;
            for r in &a.tables {
                if let Some(cte) = r.schema.is_none().then(|| cte_named(&r.name)).flatten() {
                    for c in &cte.columns {
                        let detail = format!("{} · cte", r.alias.as_deref().unwrap_or(&cte.name));
                        push(&mut out, c, quote_if_needed(dialect, c), SuggestionKind::Column, detail);
                    }
                    continue;
                }
                let Some(t) = catalog.find(r) else { continue };
                for c in catalog.columns_of(t).unwrap_or(&[]) {
                    let detail = if multiple {
                        format!("{} · {}", r.alias.as_deref().unwrap_or(&t.name), c.data_type)
                    } else {
                        c.data_type.clone()
                    };
                    push(&mut out, &c.name, quote_if_needed(dialect, &c.name), SuggestionKind::Column, detail);
                }
            }
        }
        // CTEs, then tables & views
        for cte in &a.ctes {
            push(&mut out, &cte.name, quote_if_needed(dialect, &cte.name), SuggestionKind::Table, "cte".into());
        }
        for t in &catalog.tables {
            let (insert, kind, detail) = table_suggestion(t);
            push(&mut out, &t.name, insert, kind, detail);
        }
        if !a.expects_table {
            let lower = !a.prefix.is_empty() && a.prefix.chars().all(|c| !c.is_ascii_uppercase());
            let case = |s: &str| if lower { s.to_lowercase() } else { s.to_string() };
            for f in FUNCTIONS {
                push(&mut out, f, format!("{}(", case(f)), SuggestionKind::Function, "function".into());
            }
            for k in KEYWORDS.iter().chain(PHRASES) {
                push(&mut out, k, case(k), SuggestionKind::Keyword, "keyword".into());
            }
        }
    }

    // Rank: match quality, then kind (tables first when a table is expected), then length.
    out.sort_by(|(sa, a_), (sb, b_)| {
        let kind_rank = |s: &Suggestion| match (a.expects_table, s.kind) {
            (true, SuggestionKind::Table | SuggestionKind::View) => 0,
            _ => s.kind as u8 + 1,
        };
        sa.cmp(sb)
            .then(kind_rank(a_).cmp(&kind_rank(b_)))
            .then(a_.label.len().cmp(&b_.label.len()))
            .then(a_.label.cmp(&b_.label))
    });
    // De-duplicate identical labels of the same kind (same column in several tables).
    let mut seen = std::collections::HashSet::new();
    out.into_iter().map(|(_, s)| s).filter(|s| seen.insert((s.label.to_lowercase(), s.kind))).take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(name: &str, ty: &str) -> ColumnInfo {
        ColumnInfo { name: name.into(), data_type: ty.into(), nullable: true, default: None, primary_key: false }
    }

    fn catalog() -> Catalog {
        let t = |name: &str| SchemaTable { schema: None, name: name.into(), kind: TableKind::Table };
        let mut c = Catalog { tables: vec![t("customers"), t("orders"), t("products")], ..Default::default() };
        c.tables.push(SchemaTable { schema: None, name: "big_orders".into(), kind: TableKind::View });
        c.columns.insert("customers".into(), vec![col("id", "INTEGER"), col("name", "TEXT"), col("country", "TEXT")]);
        c.columns
            .insert("orders".into(), vec![col("id", "INTEGER"), col("customer_id", "INTEGER"), col("total", "REAL")]);
        c
    }

    fn at(sql: &str) -> (String, usize) {
        let pos = sql.find('|').expect("cursor marker");
        (sql.replace('|', ""), pos)
    }

    fn labels(sql: &str, forced: bool) -> Vec<String> {
        let (s, pos) = at(sql);
        suggest(&analyze(&s, pos), &catalog(), Dialect::Sqlite, forced, 50).into_iter().map(|x| x.label).collect()
    }

    #[test]
    fn keyword_prefix() {
        let l = labels("sel|", false);
        assert_eq!(l[0], "SELECT");
        let (s, pos) = at("sel|");
        let first = &suggest(&analyze(&s, pos), &catalog(), Dialect::Sqlite, false, 5)[0];
        assert_eq!(first.insert, "select", "matches the user's lower case");
    }

    #[test]
    fn tables_after_from() {
        let l = labels("SELECT * FROM c|", false);
        assert_eq!(l[0], "customers");
        let l = labels("SELECT * FROM |", true);
        assert!(l.iter().take(4).all(|x| ["customers", "orders", "products", "big_orders"].contains(&x.as_str())));
    }

    #[test]
    fn alias_columns() {
        let l = labels("SELECT o.| FROM orders o JOIN customers c ON c.id = o.customer_id", false);
        assert_eq!(l, vec!["id", "total", "customer_id"]);
        let l = labels("SELECT c.na| FROM orders o JOIN customers AS c ON c.id = o.customer_id", false);
        assert_eq!(l, vec!["name"]);
    }

    #[test]
    fn columns_of_referenced_tables_even_after_cursor() {
        let l = labels("SELECT tot| FROM orders", false);
        assert_eq!(l[0], "total");
        let l = labels("SELECT * FROM customers WHERE coun|", false);
        assert_eq!(l[0], "country");
    }

    #[test]
    fn statement_scoping() {
        // `total` belongs to orders, referenced only by the other statement.
        let l = labels("SELECT * FROM orders; SELECT tot| FROM customers", false);
        assert!(!l.contains(&"total".to_string()));
    }

    #[test]
    fn nothing_inside_strings_or_comments() {
        assert!(labels("SELECT 'sel|", false).is_empty());
        assert!(labels("-- sel|", false).is_empty());
        assert!(labels("SELECT 1 /* fro| */", false).is_empty());
    }

    #[test]
    fn empty_prefix_needs_force() {
        assert!(labels("SELECT |", false).is_empty());
        assert!(!labels("SELECT |", true).is_empty());
    }

    #[test]
    fn quoting() {
        assert_eq!(quote_if_needed(Dialect::Postgres, "users"), "users");
        assert_eq!(quote_if_needed(Dialect::Postgres, "UserId"), "\"UserId\"");
        assert_eq!(quote_if_needed(Dialect::MySql, "UserId"), "UserId");
        assert_eq!(quote_if_needed(Dialect::MySql, "order"), "`order`");
        assert_eq!(quote_if_needed(Dialect::Sqlite, "first name"), "\"first name\"");
    }

    const REPORT: &str = "WITH RECURSIVE
        params AS (SELECT DATE('2026-12-01') AS from_date, DATE('2026-12-29') AS to_date),
        calendar AS (SELECT from_date AS report_date FROM params UNION ALL
                     SELECT c.report_date + INTERVAL 1 DAY FROM calendar c CROSS JOIN params p),
        daily (oid, amount) AS (SELECT o.id, SUM(o.total) FROM orders o GROUP BY o.id),
        named AS (SELECT c.name, COUNT(*) n, o.total, o.total + 1 FROM customers c JOIN orders o ON 1=1)
        SELECT §";

    fn report(tail: &str, forced: bool) -> Vec<String> {
        labels(&REPORT.replace('§', tail), forced)
    }

    #[test]
    fn cte_names_and_columns() {
        let (s, pos) = at(&REPORT.replace('§', "x FROM |"));
        let a = analyze(&s, pos);
        let cols = |n: &str| a.ctes.iter().find(|c| c.name == n).map(|c| c.columns.clone()).unwrap_or_default();
        assert_eq!(cols("params"), ["from_date", "to_date"]);
        assert_eq!(cols("calendar"), ["report_date"]);
        assert_eq!(cols("daily"), ["oid", "amount"], "explicit column list wins");
        assert_eq!(cols("named"), ["name", "n", "total"], "expressions without an alias are skipped");

        // CTEs are suggested as tables, and their columns through aliases.
        assert_eq!(report("* FROM cal|", false)[0], "calendar");
        assert_eq!(report("cal.rep| FROM calendar cal", false), ["report_date"]);
        assert_eq!(report("d.am| FROM daily d", false), ["amount"]);
        assert!(report("to_d| FROM params", false).contains(&"to_date".to_string()));
    }

    #[test]
    fn no_suggestions_while_naming_or_on_variables() {
        assert!(labels("SELECT total AS tot|", false).is_empty(), "new alias");
        assert!(labels("SELECT total AS |", true).is_empty());
        assert!(labels("WITH ord|", false).is_empty(), "new CTE name");
        assert!(labels("WITH RECURSIVE cal|", false).is_empty());
        assert!(labels("SELECT @@session.time|", false).is_empty(), "system variable");
        assert!(labels("SELECT @@tim|", false).is_empty());
        // `CAST(x AS …)` still suggests (a type follows, not a name).
        let (s, pos) = at("SELECT CAST(total AS IN|");
        assert!(!analyze(&s, pos).naming, "CAST(… AS type) is not a new name");
        let (s, pos) = at("SELECT COUNT(x) AS cnt, CAST(total AS IN|");
        assert!(!analyze(&s, pos).naming);
        let (s, pos) = at("SELECT (a + b) AS su|");
        assert!(analyze(&s, pos).naming, "AS after a parenthesised expression is still a name");
    }

    #[test]
    fn schema_qualified_tables() {
        let mut c = catalog();
        c.default_schema = Some("public".into());
        c.tables = vec![
            SchemaTable { schema: Some("public".into()), name: "users".into(), kind: TableKind::Table },
            SchemaTable { schema: Some("sales".into()), name: "invoices".into(), kind: TableKind::Table },
        ];
        c.columns.insert("sales.invoices".into(), vec![col("amount", "numeric")]);
        let (s, pos) = at("SELECT * FROM inv|");
        let r = suggest(&analyze(&s, pos), &c, Dialect::Postgres, false, 10);
        assert_eq!(r[0].insert, "sales.invoices");
        let (s, pos) = at("SELECT i.am| FROM sales.invoices i");
        let r = suggest(&analyze(&s, pos), &c, Dialect::Postgres, false, 10);
        assert_eq!(r[0].label, "amount");
        let (s, pos) = at("SELECT * FROM sales.|");
        let r = suggest(&analyze(&s, pos), &c, Dialect::Postgres, false, 10);
        assert_eq!(r[0].label, "invoices");
    }
}
