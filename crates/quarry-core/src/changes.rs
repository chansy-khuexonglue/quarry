//! Pending grid edits (updates, deletes, inserts) and the SQL they translate to.
//!
//! This is UI-agnostic so it can be unit-tested and reused by any front-end.

use crate::dialect::Dialect;
use crate::model::{Cell, ColumnInfo, ResultSet, TableRef};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Identifies a row in an editable grid: a loaded row or a newly added one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowId {
    Existing(usize),
    New(usize),
}

/// A set of uncommitted changes against one page of table data.
#[derive(Default, Debug, Clone)]
pub struct ChangeSet {
    /// (row, col) → new value for existing rows.
    pub edits: HashMap<(usize, usize), Cell>,
    /// Existing rows marked for deletion.
    pub deleted: BTreeSet<usize>,
    /// New rows; `None` in a cell means "use the column default".
    pub new_rows: Vec<Vec<Option<Cell>>>,
}

impl ChangeSet {
    pub fn len(&self) -> usize {
        self.edits.len() + self.deleted.len() + self.new_rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn add_row(&mut self, ncols: usize) -> RowId {
        self.new_rows.push(vec![None; ncols]);
        RowId::New(self.new_rows.len() - 1)
    }

    /// Sets a cell. Setting an existing cell back to its original value drops the edit.
    pub fn set_value(&mut self, data: &ResultSet, row: RowId, col: usize, value: Cell) {
        match row {
            RowId::Existing(i) => {
                if data.rows[i][col] == value {
                    self.edits.remove(&(i, col));
                } else {
                    self.edits.insert((i, col), value);
                }
            }
            RowId::New(i) => {
                if let Some(r) = self.new_rows.get_mut(i) {
                    r[col] = Some(value);
                }
            }
        }
    }

    /// Resets a new-row cell to the column default.
    pub fn set_default(&mut self, new_row: usize, col: usize) {
        if let Some(r) = self.new_rows.get_mut(new_row) {
            r[col] = None;
        }
    }

    /// Marks/unmarks an existing row for deletion, or removes a new row.
    pub fn toggle_delete(&mut self, row: RowId) {
        match row {
            RowId::Existing(i) => {
                if !self.deleted.remove(&i) {
                    self.deleted.insert(i);
                }
            }
            RowId::New(i) => {
                if i < self.new_rows.len() {
                    self.new_rows.remove(i);
                }
            }
        }
    }

    pub fn is_deleted(&self, row: RowId) -> bool {
        matches!(row, RowId::Existing(i) if self.deleted.contains(&i))
    }

    /// Current value of a cell as `(value, modified)`.
    /// The outer `None` means "column default" (new rows only).
    pub fn value(&self, data: &ResultSet, row: RowId, col: usize) -> (Option<Cell>, bool) {
        match row {
            RowId::Existing(i) => match self.edits.get(&(i, col)) {
                Some(v) => (Some(v.clone()), true),
                None => (Some(data.rows[i][col].clone()), false),
            },
            RowId::New(i) => (self.new_rows.get(i).and_then(|r| r[col].clone()), true),
        }
    }

    /// Builds the statements that apply this change set, in order:
    /// deletes, updates, inserts. Updates/deletes require a primary key.
    pub fn build_statements(
        &self,
        dialect: Dialect,
        table: &TableRef,
        data: &ResultSet,
        pk: Option<&[usize]>,
    ) -> Result<Vec<String>, String> {
        let d = dialect;
        let q = d.qualified(table);
        let mut stmts = vec![];

        if !self.edits.is_empty() || !self.deleted.is_empty() {
            let pk = pk.ok_or("Table has no primary key; cannot update or delete rows")?;
            let row_where = |row: &[Cell]| -> String {
                pk.iter()
                    .map(|&i| match &row[i] {
                        None => format!("{} IS NULL", d.quote_ident(&data.columns[i])),
                        Some(v) => format!("{} = {}", d.quote_ident(&data.columns[i]), d.quote_literal(v)),
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ")
            };
            for &r in &self.deleted {
                stmts.push(format!("DELETE FROM {q} WHERE {}", row_where(&data.rows[r])));
            }
            let mut by_row: BTreeMap<usize, Vec<(usize, &Cell)>> = BTreeMap::new();
            for ((r, c), v) in &self.edits {
                if !self.deleted.contains(r) {
                    by_row.entry(*r).or_default().push((*c, v));
                }
            }
            for (r, mut changes) in by_row {
                changes.sort_by_key(|(c, _)| *c);
                let set = changes
                    .iter()
                    .map(|(c, v)| format!("{} = {}", d.quote_ident(&data.columns[*c]), d.literal_or_null(v)))
                    .collect::<Vec<_>>()
                    .join(", ");
                stmts.push(format!("UPDATE {q} SET {set} WHERE {}", row_where(&data.rows[r])));
            }
        }
        for row in &self.new_rows {
            let set: Vec<(usize, &Cell)> =
                row.iter().enumerate().filter_map(|(i, v)| v.as_ref().map(|v| (i, v))).collect();
            if set.is_empty() {
                stmts.push(match d {
                    Dialect::MySql => format!("INSERT INTO {q} () VALUES ()"),
                    _ => format!("INSERT INTO {q} DEFAULT VALUES"),
                });
            } else {
                let cols = set.iter().map(|(i, _)| d.quote_ident(&data.columns[*i])).collect::<Vec<_>>().join(", ");
                let vals = set.iter().map(|(_, v)| d.literal_or_null(v)).collect::<Vec<_>>().join(", ");
                stmts.push(format!("INSERT INTO {q} ({cols}) VALUES ({vals})"));
            }
        }
        Ok(stmts)
    }
}

/// Indices (within `data.columns`) of the primary-key columns, if all are present.
pub fn pk_indices(columns: &[ColumnInfo], data: &ResultSet) -> Option<Vec<usize>> {
    let pks: Vec<&ColumnInfo> = columns.iter().filter(|c| c.primary_key).collect();
    if pks.is_empty() {
        return None;
    }
    pks.iter().map(|pk| data.columns.iter().position(|c| *c == pk.name)).collect()
}
