//! SQL dialect differences: identifier/literal quoting and name qualification.

use crate::config::DbKind;
use crate::model::{Cell, TableRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Sqlite,
    Postgres,
    MySql,
}

impl Dialect {
    pub fn from_kind(kind: DbKind) -> Self {
        match kind {
            DbKind::Sqlite => Dialect::Sqlite,
            DbKind::Postgres => Dialect::Postgres,
            DbKind::MySql => Dialect::MySql,
        }
    }

    pub fn quote_ident(self, ident: &str) -> String {
        match self {
            Dialect::MySql => format!("`{}`", ident.replace('`', "``")),
            _ => format!("\"{}\"", ident.replace('"', "\"\"")),
        }
    }

    pub fn quote_literal(self, value: &str) -> String {
        match self {
            Dialect::MySql => format!("'{}'", value.replace('\\', "\\\\").replace('\'', "''")),
            _ => format!("'{}'", value.replace('\'', "''")),
        }
    }

    pub fn literal_or_null(self, value: &Cell) -> String {
        match value {
            None => "NULL".to_string(),
            Some(v) => self.quote_literal(v),
        }
    }

    /// Name usable in a statement executed against `table.database`.
    pub fn qualified(self, table: &TableRef) -> String {
        match self {
            Dialect::Sqlite => self.quote_ident(&table.name),
            Dialect::MySql => format!("{}.{}", self.quote_ident(&table.database), self.quote_ident(&table.name)),
            Dialect::Postgres => match &table.schema {
                Some(s) => format!("{}.{}", self.quote_ident(s), self.quote_ident(&table.name)),
                None => self.quote_ident(&table.name),
            },
        }
    }

    /// Whether this backend groups tables under schemas inside a database.
    pub fn has_schemas(self) -> bool {
        self == Dialect::Postgres
    }

    pub fn label(self) -> &'static str {
        match self {
            Dialect::Sqlite => "SQLite",
            Dialect::Postgres => "PostgreSQL",
            Dialect::MySql => "MySQL",
        }
    }
}

/// SQL text with string literals, quoted identifiers (except backticks, which
/// are themselves a MySQL marker) and comments blanked out, upper-cased.
fn code_only(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                out.push(' ');
                while let Some(n) = chars.next() {
                    if n == c {
                        if chars.peek() == Some(&c) {
                            chars.next();
                            continue;
                        }
                        break;
                    }
                }
            }
            '-' if chars.peek() == Some(&'-') => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                for n in chars.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
                out.push(' ');
            }
            _ => out.extend(c.to_uppercase()),
        }
    }
    out
}

/// Syntax that only `dialect` accepts, found in `code` (see [`code_only`]).
fn markers(code: &str, dialect: Dialect) -> Option<&'static str> {
    let has_call = |name: &str| {
        code.match_indices(name).any(|(i, _)| {
            let before_ok = code[..i].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
            before_ok && code[i + name.len()..].trim_start().starts_with('(')
        })
    };
    let words: Vec<&str> = code.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect();
    match dialect {
        Dialect::MySql => {
            if code.contains("@@") {
                return Some("@@ system variables");
            }
            // `INTERVAL 1 DAY` (PostgreSQL needs `INTERVAL '1 day'`).
            if words.windows(3).any(|w| w[0] == "INTERVAL" && w[1].chars().all(|c| c.is_ascii_digit())) {
                return Some("INTERVAL n UNIT");
            }
            if code.contains('`') {
                return Some("`backtick` identifiers");
            }
            ["CONVERT_TZ", "IFNULL", "DATE_FORMAT", "STR_TO_DATE", "DATE_ADD", "DATE_SUB", "UNIX_TIMESTAMP", "IF"]
                .into_iter()
                .find(|f| has_call(f))
        }
        Dialect::Postgres => {
            if code.contains("::") {
                return Some(":: casts");
            }
            if words.contains(&"ILIKE") {
                return Some("ILIKE");
            }
            ["DATE_TRUNC", "TO_CHAR", "STRING_AGG", "GENERATE_SERIES", "TO_TIMESTAMP"].into_iter().find(|f| has_call(f))
        }
        Dialect::Sqlite => ["STRFTIME", "JULIANDAY", "IIF"].into_iter().find(|f| has_call(f)),
    }
}

/// If `sql` uses syntax of another database than `running_on`, names that
/// database and one piece of evidence, e.g. `(MySql, "INTERVAL n UNIT")`.
/// Used to explain errors from running a query on the wrong connection.
pub fn foreign_syntax(sql: &str, running_on: Dialect) -> Option<(Dialect, &'static str)> {
    let code = code_only(sql);
    [Dialect::MySql, Dialect::Postgres, Dialect::Sqlite]
        .into_iter()
        .filter(|d| *d != running_on)
        // Functions SQLite borrowed are not evidence against it.
        .find_map(|d| markers(&code, d).map(|m| (d, m)))
}

#[cfg(test)]
mod foreign_tests {
    use super::*;

    #[test]
    fn detects_mysql_syntax_on_postgres() {
        let sql = include_str!("../tests/sql/mysql_ticket_report.sql");
        let hit = foreign_syntax(sql, Dialect::Postgres);
        assert_eq!(hit.map(|h| h.0), Some(Dialect::MySql));
        assert_eq!(foreign_syntax("SELECT d + INTERVAL 1 DAY FROM t", Dialect::Postgres).unwrap().1, "INTERVAL n UNIT");
        assert!(foreign_syntax(sql, Dialect::MySql).is_none(), "fine where it belongs");
    }

    #[test]
    fn detects_postgres_syntax_on_mysql() {
        assert_eq!(foreign_syntax("SELECT id::text FROM t", Dialect::MySql), Some((Dialect::Postgres, ":: casts")));
        assert_eq!(foreign_syntax("SELECT 1 WHERE a ILIKE 'x%'", Dialect::MySql).unwrap().0, Dialect::Postgres);
    }

    #[test]
    fn ignores_strings_comments_and_portable_sql() {
        assert!(foreign_syntax("SELECT '@@x::y', \"IF\"(1) -- INTERVAL 1 DAY\nFROM t", Dialect::Postgres).is_none());
        assert!(foreign_syntax("SELECT a /* `x` */ FROM t WHERE b IN (1, 2)", Dialect::Postgres).is_none());
        assert!(foreign_syntax("SELECT COUNT(*), COALESCE(a, 0) FROM t", Dialect::MySql).is_none());
        assert!(foreign_syntax("SELECT notif(1), modif (2) FROM t", Dialect::Postgres).is_none(), "IF only as a word");
        assert_eq!(foreign_syntax("select if (a, 1, 2) from t", Dialect::Postgres).unwrap().1, "IF");
    }
}
