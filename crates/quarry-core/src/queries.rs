//! Saved queries organised Postman-style: **collections** that hold nested
//! **folders** and **queries**, stored as plain files under the user's config
//! directory:
//!
//! ```text
//! <config>/quarry/queries/<Collection>/<Folder>/<Sub folder>/<name>.sql
//! ```
//!
//! A *folder path* is a list of names whose first element is the collection.
//! Every query lives inside a collection.

use std::path::{Path, PathBuf};

/// One saved query: `folder[0]` is its collection, the rest its folders.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SavedQuery {
    pub folder: Vec<String>,
    pub name: String,
}

impl SavedQuery {
    pub fn collection(&self) -> &str {
        self.folder.first().map(String::as_str).unwrap_or_default()
    }

    /// `Collection / Folder / name`
    pub fn breadcrumb(&self) -> String {
        let mut parts: Vec<&str> = self.folder.iter().map(String::as_str).collect();
        parts.push(&self.name);
        parts.join(" / ")
    }

    /// True if the query is stored in `folder` or one of its sub folders.
    pub fn is_under(&self, folder: &[String]) -> bool {
        self.folder.starts_with(folder)
    }
}

/// A collection (`path.len() == 1`) or folder with its contents, sorted by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderNode {
    pub name: String,
    pub path: Vec<String>,
    pub folders: Vec<FolderNode>,
    pub queries: Vec<SavedQuery>,
}

impl FolderNode {
    /// Number of queries in this folder and all sub folders.
    pub fn total_queries(&self) -> usize {
        self.queries.len() + self.folders.iter().map(FolderNode::total_queries).sum::<usize>()
    }

    /// Finds a descendant (or self) by path.
    pub fn find(&self, path: &[String]) -> Option<&FolderNode> {
        let rest = path.strip_prefix(self.path.as_slice())?;
        match rest.first() {
            None => Some(self),
            Some(next) => self.folders.iter().find(|f| &f.name == next)?.find(path),
        }
    }
}

/// Finds a collection or folder in a listing.
pub fn find_folder<'a>(collections: &'a [FolderNode], path: &[String]) -> Option<&'a FolderNode> {
    let first = path.first()?;
    collections.iter().find(|c| &c.name == first)?.find(path)
}

#[derive(Clone, Debug)]
pub struct QueryStore {
    root: PathBuf,
}

const EXT: &str = "sql";

impl QueryStore {
    /// Store in the default location. `QUARRY_QUERIES` overrides it; with
    /// `QUARRY_CONFIG` set, queries live next to that config file.
    pub fn open() -> Option<Self> {
        if let Ok(p) = std::env::var("QUARRY_QUERIES") {
            return Some(Self::at(p));
        }
        if let Ok(p) = std::env::var("QUARRY_CONFIG") {
            let parent = Path::new(&p).parent().map(Path::to_path_buf).unwrap_or_default();
            return Some(Self::at(parent.join("queries")));
        }
        dirs::config_dir().map(|d| Self::at(d.join("quarry").join("queries")))
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Checks a collection, folder or query name: non-empty, no path
    /// separators or characters that are invalid in file names, no leading dot.
    pub fn validate_name(name: &str, what: &str) -> Result<(), String> {
        let n = name.trim();
        if n.is_empty() {
            return Err(format!("Enter a {what} name"));
        }
        if n.starts_with('.') {
            return Err(format!("A {what} name cannot start with \".\""));
        }
        if n.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
            return Err(format!("A {what} name cannot contain / \\ : * ? \" < > |"));
        }
        Ok(())
    }

    fn dir(&self, folder: &[String]) -> Result<PathBuf, String> {
        if folder.is_empty() {
            return Err("Choose a collection".into());
        }
        let mut p = self.root.clone();
        for (i, part) in folder.iter().enumerate() {
            Self::validate_name(part, if i == 0 { "collection" } else { "folder" })?;
            p.push(part.trim());
        }
        Ok(p)
    }

    fn file(&self, folder: &[String], name: &str) -> Result<PathBuf, String> {
        Self::validate_name(name, "query")?;
        Ok(self.dir(folder)?.join(format!("{}.{EXT}", name.trim())))
    }

    pub fn exists(&self, folder: &[String], name: &str) -> bool {
        self.file(folder, name).is_ok_and(|p| p.is_file())
    }

    pub fn folder_exists(&self, folder: &[String]) -> bool {
        self.dir(folder).is_ok_and(|p| p.is_dir())
    }

    /// All collections with their folders and queries. A missing store is empty.
    pub fn list(&self) -> Vec<FolderNode> {
        self.read_node(&self.root, vec![]).folders
    }

    fn read_node(&self, dir: &Path, path: Vec<String>) -> FolderNode {
        let mut node =
            FolderNode { name: path.last().cloned().unwrap_or_default(), path: path.clone(), ..Default::default() };
        for entry in read_dir(dir) {
            let Some(file_name) = entry.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
            if file_name.starts_with('.') {
                continue;
            }
            if entry.is_dir() {
                let mut child = path.clone();
                child.push(file_name);
                node.folders.push(self.read_node(&entry, child));
            } else if !path.is_empty()
                && entry.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT))
                && let Some(stem) = entry.file_stem().and_then(|s| s.to_str())
            {
                node.queries.push(SavedQuery { folder: path.clone(), name: stem.to_string() });
            }
        }
        node.folders.sort_by_key(|f| f.name.to_lowercase());
        node.queries.sort_by_key(|q| q.name.to_lowercase());
        node
    }

    /// Creates a collection (`path.len() == 1`) or folder; its parent must exist.
    pub fn create_folder(&self, path: &[String]) -> Result<(), String> {
        let dir = self.dir(path)?;
        let what = if path.len() == 1 { "Collection" } else { "Folder" };
        if dir.exists() {
            return Err(format!("{what} \"{}\" already exists", path.last().map(|s| s.trim()).unwrap_or_default()));
        }
        if path.len() > 1 && !self.folder_exists(&path[..path.len() - 1]) {
            return Err("The parent folder no longer exists".into());
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())
    }

    /// Writes (or overwrites) a query, creating its folders if needed.
    pub fn save(&self, folder: &[String], name: &str, sql: &str) -> Result<SavedQuery, String> {
        let path = self.file(folder, name)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, sql).map_err(|e| e.to_string())?;
        Ok(SavedQuery { folder: folder.iter().map(|s| s.trim().to_string()).collect(), name: name.trim().to_string() })
    }

    pub fn load(&self, q: &SavedQuery) -> Result<String, String> {
        std::fs::read_to_string(self.file(&q.folder, &q.name)?).map_err(|e| e.to_string())
    }

    pub fn delete(&self, q: &SavedQuery) -> Result<(), String> {
        std::fs::remove_file(self.file(&q.folder, &q.name)?).map_err(|e| e.to_string())
    }

    /// Deletes a collection or folder with everything in it.
    pub fn delete_folder(&self, path: &[String]) -> Result<(), String> {
        std::fs::remove_dir_all(self.dir(path)?).map_err(|e| e.to_string())
    }

    /// Renames a collection or folder; returns its new path.
    pub fn rename_folder(&self, path: &[String], new_name: &str) -> Result<Vec<String>, String> {
        let mut new_path = path.to_vec();
        *new_path.last_mut().ok_or("Choose a collection")? = new_name.trim().to_string();
        let (from, to) = (self.dir(path)?, self.dir(&new_path)?);
        if from == to {
            return Ok(new_path);
        }
        // Allow changing only the letter case on case-insensitive file systems.
        let case_only = path.last().is_some_and(|old| old.eq_ignore_ascii_case(new_name.trim()));
        if to.exists() && !case_only {
            return Err(format!("\"{}\" already exists", new_name.trim()));
        }
        std::fs::rename(from, to).map_err(|e| e.to_string())?;
        Ok(new_path)
    }

    pub fn rename(&self, q: &SavedQuery, new_name: &str) -> Result<SavedQuery, String> {
        let (from, to) = (self.file(&q.folder, &q.name)?, self.file(&q.folder, new_name)?);
        let renamed = SavedQuery { folder: q.folder.clone(), name: new_name.trim().to_string() };
        if from == to {
            return Ok(renamed);
        }
        if to.exists() && !q.name.eq_ignore_ascii_case(new_name.trim()) {
            return Err(format!("A query named \"{}\" already exists here", new_name.trim()));
        }
        std::fs::rename(from, to).map_err(|e| e.to_string())?;
        Ok(renamed)
    }

    /// A name based on `base` that is not used yet in `folder`:
    /// `base`, `base 2`, `base 3`, …
    pub fn unique_name(&self, folder: &[String], base: &str) -> String {
        if !self.exists(folder, base) {
            return base.to_string();
        }
        (2..).map(|n| format!("{base} {n}")).find(|n| !self.exists(folder, n)).unwrap_or_default()
    }

    /// Copies a query next to itself as "<name> copy".
    pub fn duplicate(&self, q: &SavedQuery) -> Result<SavedQuery, String> {
        let sql = self.load(q)?;
        let name = self.unique_name(&q.folder, &format!("{} copy", q.name));
        self.save(&q.folder, &name, &sql)
    }

    /// Moves `.sql` files saved directly in the store root (by an earlier
    /// version without collections) into the collection `into`.
    pub fn migrate_root(&self, into: &str) -> Result<usize, String> {
        let loose: Vec<PathBuf> = read_dir(&self.root)
            .into_iter()
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT)))
            .collect();
        if loose.is_empty() {
            return Ok(0);
        }
        let dir = self.dir(&[into.to_string()])?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut moved = 0;
        for p in loose {
            let Some(name) = p.file_name() else { continue };
            let target = dir.join(name);
            if !target.exists() {
                std::fs::rename(&p, target).map_err(|e| e.to_string())?;
                moved += 1;
            }
        }
        Ok(moved)
    }
}

fn read_dir(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> QueryStore {
        let dir = std::env::temp_dir().join(format!("quarry-queries-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        QueryStore::at(dir)
    }

    fn p(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn nested_collections() {
        let s = temp_store("nested");
        assert!(s.list().is_empty());

        s.create_folder(&p(&["Shop"])).unwrap();
        assert!(s.create_folder(&p(&["Shop"])).is_err());
        s.create_folder(&p(&["Shop", "Reports"])).unwrap();
        assert!(s.create_folder(&p(&["Nope", "Child"])).is_err(), "parent must exist");
        s.save(&p(&["Shop"]), "all orders", "SELECT 1").unwrap();
        s.save(&p(&["Shop", "Reports", "Monthly"]), "revenue", "SELECT 2").unwrap();
        s.save(&p(&["Admin"]), "users", "SELECT 3").unwrap();
        assert!(s.save(&[], "loose", "x").is_err(), "queries need a collection");

        let list = s.list();
        let names: Vec<_> = list.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Admin", "Shop"]);
        let shop = &list[1];
        assert_eq!(shop.total_queries(), 2);
        assert_eq!(shop.queries[0].name, "all orders");
        let monthly = find_folder(&list, &p(&["Shop", "Reports", "Monthly"])).unwrap();
        assert_eq!(monthly.queries[0].breadcrumb(), "Shop / Reports / Monthly / revenue");
        assert!(monthly.queries[0].is_under(&p(&["Shop", "Reports"])));
        assert!(!monthly.queries[0].is_under(&p(&["Admin"])));

        let q = &monthly.queries[0];
        assert_eq!(s.load(q).unwrap(), "SELECT 2");
        let copy = s.duplicate(q).unwrap();
        assert_eq!(copy.name, "revenue copy");
        assert_eq!(s.duplicate(q).unwrap().name, "revenue copy 2");
        let renamed = s.rename(&copy, "rev").unwrap();
        assert_eq!(s.load(&renamed).unwrap(), "SELECT 2");
        assert!(s.rename(&renamed, "revenue").is_err(), "name taken");

        let new_path = s.rename_folder(&p(&["Shop", "Reports"]), "Analytics").unwrap();
        assert_eq!(new_path, p(&["Shop", "Analytics"]));
        assert!(s.exists(&p(&["Shop", "Analytics", "Monthly"]), "revenue"));
        assert!(s.rename_folder(&p(&["Shop"]), "Admin").is_err(), "collection name taken");

        s.delete_folder(&p(&["Shop", "Analytics"])).unwrap();
        assert_eq!(s.list()[1].total_queries(), 1);
        s.delete(&s.list()[1].queries[0]).unwrap();
        s.delete_folder(&p(&["Shop"])).unwrap();
        assert_eq!(s.list().len(), 1);
        let _ = std::fs::remove_dir_all(s.root());
    }

    #[test]
    fn migrates_loose_root_queries() {
        let s = temp_store("migrate");
        std::fs::create_dir_all(s.root()).unwrap();
        std::fs::write(s.root().join("old.sql"), "SELECT 9").unwrap();
        assert!(s.list().is_empty(), "root files are not part of any collection");
        assert_eq!(s.migrate_root("My Queries").unwrap(), 1);
        assert_eq!(s.load(&SavedQuery { folder: p(&["My Queries"]), name: "old".into() }).unwrap(), "SELECT 9");
        assert_eq!(s.migrate_root("My Queries").unwrap(), 0);
        let _ = std::fs::remove_dir_all(s.root());
    }

    #[test]
    fn rejects_unsafe_names() {
        let s = temp_store("names");
        for bad in ["", "  ", "..", ".hidden", "a/b", "a\\b", "x:y"] {
            assert!(s.save(&p(&["C"]), bad, "x").is_err(), "query name {bad:?}");
            assert!(s.create_folder(&p(&[bad])).is_err(), "collection name {bad:?}");
            assert!(s.save(&p(&["C", bad]), "q", "x").is_err(), "folder name {bad:?}");
        }
        assert!(s.save(&p(&["..", "escape"]), "q", "x").is_err());
        assert!(!s.root().exists());
    }
}
