//! Postman-style query collections: saving query tabs, and creating,
//! renaming, duplicating and deleting collections, folders and queries.

use super::{DbApp, QueryDelete};
use crate::state::Action;
use crate::ui::dialogs::confirm::{ModalKind, modal};
use crate::ui::dialogs::name::{NameDialog, NamePurpose, NameResult};
use crate::ui::dialogs::save_query::{SaveQueryDialog, SaveResult};
use crate::ui::tabs::TabKind;
use crate::ui::tabs::query::QueryTab;
use eframe::egui;
use quarry_core::{QueryStore, SavedQuery, find_folder};

/// Collection that receives queries saved before collections existed.
pub(super) const DEFAULT_COLLECTION: &str = "My Queries";

impl DbApp {
    /// Re-reads the collections for the sidebar.
    pub(super) fn reload_queries(&mut self) {
        self.query_list = self.query_store.as_ref().map(QueryStore::list).unwrap_or_default();
    }

    fn store(&mut self) -> Option<QueryStore> {
        if self.query_store.is_none() {
            self.session.status = "Cannot save queries: no config directory available".into();
        }
        self.query_store.clone()
    }

    fn query_tab_mut(&mut self, tab: u64) -> Option<&mut QueryTab> {
        self.tabs.iter_mut().find_map(|t| match &mut t.kind {
            TabKind::Query(q) if t.id == tab => Some(q),
            _ => None,
        })
    }

    fn query_tabs_mut(&mut self) -> impl Iterator<Item = &mut QueryTab> {
        self.tabs.iter_mut().filter_map(|t| match &mut t.kind {
            TabKind::Query(q) => Some(q),
            _ => None,
        })
    }

    /// Names of the collections, or of the folders and queries in `parent`.
    fn names_in(&self, parent: &[String], queries: bool) -> Vec<String> {
        if parent.is_empty() {
            return self.query_list.iter().map(|c| c.name.clone()).collect();
        }
        match find_folder(&self.query_list, parent) {
            Some(n) if queries => n.queries.iter().map(|q| q.name.clone()).collect(),
            Some(n) => n.folders.iter().map(|f| f.name.clone()).collect(),
            None => vec![],
        }
    }

    /// Saves query tab `tab` as `folder/name` and links the tab to it.
    fn save_query_tab(&mut self, tab: u64, folder: &[String], name: &str) {
        let Some(store) = self.store() else { return };
        let Some(q) = self.query_tab_mut(tab) else {
            self.session.status = "Save failed: the query tab was closed".into();
            return;
        };
        let sql = q.sql.clone();
        match store.save(folder, name, &sql) {
            Ok(saved) => {
                self.session.status = format!("Saved {}", saved.breadcrumb());
                self.reveal_folder = Some(saved.folder.clone());
                if let Some(q) = self.query_tab_mut(tab) {
                    q.mark_saved(saved, sql);
                }
            }
            Err(e) => self.session.error_popup = Some(format!("Could not save the query: {e}")),
        }
        self.reload_queries();
    }

    fn open_saved(&mut self, saved: SavedQuery, sql: String) {
        self.query_counter += 1;
        let mut q = QueryTab::new(self.default_conn(), None, Some(sql.clone()), self.query_counter);
        q.mark_saved(saved, sql);
        self.add_tab(TabKind::Query(q));
    }

    pub(super) fn apply_collection(&mut self, action: Action) {
        let busy = self.save_dialog.is_some() || self.name_dialog.is_some() || self.confirm_delete_query.is_some();
        match action {
            Action::SaveQuery { tab, save_as } => {
                if busy {
                    return;
                }
                let Some(store) = self.store() else { return };
                let Some(q) = self.query_tab_mut(tab) else { return };
                match (q.saved.clone(), save_as) {
                    (Some(s), false) => self.save_query_tab(tab, &s.folder, &s.name),
                    (saved, _) => {
                        let name = saved
                            .as_ref()
                            .map(|s| s.name.clone())
                            .or_else(|| q.file.as_ref().and_then(|f| f.file_stem()).map(|n| n.to_string_lossy().into()))
                            .unwrap_or_else(|| format!("Query {}", q.number()));
                        let folder = saved.map(|s| s.folder).unwrap_or_default();
                        self.save_dialog = Some(SaveQueryDialog::new(tab, name, folder, store));
                    }
                }
            }
            Action::OpenSavedQuery(saved) => {
                let existing =
                    self.tabs.iter().find(|t| matches!(&t.kind, TabKind::Query(q) if q.saved.as_ref() == Some(&saved)));
                if let Some(tab) = existing {
                    self.active = Some(tab.id);
                    return;
                }
                let Some(store) = self.store() else { return };
                match store.load(&saved) {
                    Ok(sql) => self.open_saved(saved, sql),
                    Err(e) => {
                        self.session.error_popup = Some(format!("Could not open \"{}\": {e}", saved.name));
                        self.reload_queries();
                    }
                }
            }
            Action::NewQueryIn(folder) => {
                let Some(store) = self.store() else { return };
                let name = store.unique_name(&folder, "New Query");
                match store.save(&folder, &name, "") {
                    Ok(saved) => {
                        self.reveal_folder = Some(folder);
                        self.session.status = format!("Created {}", saved.breadcrumb());
                        self.open_saved(saved, String::new());
                    }
                    Err(e) => self.session.error_popup = Some(format!("Could not create the query: {e}")),
                }
                self.reload_queries();
            }
            Action::DuplicateSavedQuery(q) => {
                let Some(store) = self.store() else { return };
                match store.duplicate(&q) {
                    Ok(copy) => self.session.status = format!("Duplicated as {}", copy.breadcrumb()),
                    Err(e) => self.session.error_popup = Some(format!("Could not duplicate \"{}\": {e}", q.name)),
                }
                self.reload_queries();
            }
            Action::NewCollection | Action::NewQueryFolder(_) | Action::RenameQueryFolder(_)
                if busy || self.store().is_none() => {}
            Action::RenameSavedQuery(_) if busy || self.store().is_none() => {}
            Action::NewCollection => {
                let taken = self.names_in(&[], false);
                self.name_dialog = Some(NameDialog::new(NamePurpose::NewCollection, taken));
            }
            Action::NewQueryFolder(parent) => {
                let taken = self.names_in(&parent, false);
                self.name_dialog = Some(NameDialog::new(NamePurpose::NewFolder { parent }, taken));
            }
            Action::RenameQueryFolder(path) => {
                let taken = self.names_in(&path[..path.len().saturating_sub(1)], false);
                self.name_dialog = Some(NameDialog::new(NamePurpose::RenameFolder { path }, taken));
            }
            Action::RenameSavedQuery(query) => {
                let taken = self.names_in(&query.folder, true);
                self.name_dialog = Some(NameDialog::new(NamePurpose::RenameQuery { query }, taken));
            }
            Action::DeleteSavedQuery(q) if !busy => self.confirm_delete_query = Some(QueryDelete::Query(q)),
            Action::DeleteQueryFolder(f) if !busy => self.confirm_delete_query = Some(QueryDelete::Folder(f)),
            _ => {}
        }
    }

    fn apply_name(&mut self, purpose: NamePurpose, name: String) {
        let Some(store) = self.store() else { return };
        let res = match purpose {
            NamePurpose::NewCollection => store.create_folder(std::slice::from_ref(&name)).map(|()| {
                self.reveal_folder = Some(vec![name.clone()]);
                format!("Created collection \"{name}\"")
            }),
            NamePurpose::NewFolder { mut parent } => {
                parent.push(name.clone());
                store.create_folder(&parent).map(|()| {
                    let msg = format!("Created folder {}", parent.join(" / "));
                    self.reveal_folder = Some(parent);
                    msg
                })
            }
            NamePurpose::RenameFolder { path } => store.rename_folder(&path, &name).map(|new_path| {
                // Re-point open tabs (and their folders) to the new location.
                for q in self.query_tabs_mut() {
                    if let Some(s) = &mut q.saved
                        && s.is_under(&path)
                    {
                        s.folder.splice(..path.len(), new_path.iter().cloned());
                    }
                }
                format!("Renamed to {}", new_path.join(" / "))
            }),
            NamePurpose::RenameQuery { query } => store.rename(&query, &name).map(|renamed| {
                for q in self.query_tabs_mut() {
                    if q.saved.as_ref() == Some(&query) {
                        q.saved = Some(renamed.clone());
                    }
                }
                format!("Renamed to {}", renamed.breadcrumb())
            }),
        };
        match res {
            Ok(msg) => self.session.status = msg,
            Err(e) => self.session.error_popup = Some(e),
        }
        self.reload_queries();
    }

    /// Unlinks open tabs from saved queries that were deleted.
    fn forget_deleted(&mut self, deleted: &QueryDelete) {
        for q in self.query_tabs_mut() {
            let gone = match (deleted, &q.saved) {
                (QueryDelete::Query(d), Some(s)) => d == s,
                (QueryDelete::Folder(f), Some(s)) => s.is_under(f),
                _ => false,
            };
            if gone {
                q.saved = None;
                q.clean_sql = None;
            }
        }
    }

    /// Save / name dialogs and delete confirmation.
    pub(super) fn collection_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(dialog) = &mut self.save_dialog {
            match dialog.show(ctx) {
                SaveResult::None => {}
                SaveResult::Cancel => {
                    self.save_dialog = None;
                    // Folders created inside the dialog should show up anyway.
                    self.reload_queries();
                }
                SaveResult::Submit { folder, name } => {
                    let tab = dialog.tab;
                    self.save_dialog = None;
                    self.save_query_tab(tab, &folder, &name);
                }
            }
        }

        if let Some(dialog) = &mut self.name_dialog {
            match dialog.show(ctx) {
                NameResult::None => {}
                NameResult::Cancel => self.name_dialog = None,
                NameResult::Submit(name) => {
                    let purpose = dialog.purpose.clone();
                    self.name_dialog = None;
                    self.apply_name(purpose, name);
                }
            }
        }

        if let Some(target) = self.confirm_delete_query.clone() {
            let (title, message) = match &target {
                QueryDelete::Query(q) => ("Delete Query".to_string(), format!("Delete \"{}\"?", q.breadcrumb())),
                QueryDelete::Folder(f) => {
                    let what = if f.len() == 1 { "Collection" } else { "Folder" };
                    let count = find_folder(&self.query_list, f).map(|n| n.total_queries()).unwrap_or(0);
                    let contents = match count {
                        0 => String::new(),
                        1 => " and the query in it".into(),
                        n => format!(" and the {n} queries in it"),
                    };
                    (format!("Delete {what}"), format!("Delete \"{}\"{contents}?", f.join(" / ")))
                }
            };
            let mut decision = None;
            modal(ctx, "confirm_delete_query", ModalKind::Danger, &title, &message, None, "Delete", &mut decision);
            match decision {
                Some(true) => {
                    self.confirm_delete_query = None;
                    let res = self.query_store.as_ref().map(|s| match &target {
                        QueryDelete::Query(q) => s.delete(q),
                        QueryDelete::Folder(f) => s.delete_folder(f),
                    });
                    match res {
                        Some(Ok(())) => {
                            self.forget_deleted(&target);
                            self.session.status = format!("{title}: done");
                        }
                        Some(Err(e)) => self.session.error_popup = Some(format!("{title} failed: {e}")),
                        None => {}
                    }
                    self.reload_queries();
                }
                Some(false) => self.confirm_delete_query = None,
                None => {}
            }
        }
    }
}
