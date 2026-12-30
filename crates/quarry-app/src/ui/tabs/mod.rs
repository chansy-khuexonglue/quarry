//! Workspace tabs. Each tab kind lives in its own module.

pub mod design;
pub mod query;
pub mod table;

use design::DesignTab;
use query::QueryTab;
use table::TableTab;

// Only a handful of tabs ever exist, so variant size does not matter.
#[allow(clippy::large_enum_variant)]
pub enum TabKind {
    Query(QueryTab),
    Table(TableTab),
    Design(DesignTab),
}

pub struct Tab {
    pub id: u64,
    pub kind: TabKind,
}

impl Tab {
    pub fn has_unsaved(&self) -> bool {
        match &self.kind {
            TabKind::Table(t) => t.pending_count() > 0,
            TabKind::Design(d) => d.has_unsaved(),
            TabKind::Query(_) => false,
        }
    }

    pub fn is_busy(&self) -> bool {
        match &self.kind {
            TabKind::Query(q) => q.is_busy(),
            TabKind::Table(t) => t.is_busy(),
            TabKind::Design(d) => d.is_busy(),
        }
    }
}
