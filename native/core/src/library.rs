//! Portable native libraries. Body files are authoritative. Metadata and the
//! write-ahead operation log live in SQLite, separate from the disposable index.
use crate::*;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
mod operations;
pub use operations::*;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub parent: String,
    pub path: String,
    pub order: i64,
    pub color: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub identity: String,
    #[serde(default)]
    pub stamp: (u64, u64),
}
impl Item {
    pub fn note(&self) -> bool {
        self.kind == "note"
    }
    pub fn book(&self) -> bool {
        self.kind == "notebook"
    }
    fn fresh(kind: &str, name: String, parent: &str, path: String, order: i64) -> Self {
        Self {
            id: id(),
            kind: kind.into(),
            name,
            parent: parent.into(),
            path,
            order,
            color: "#387bc3".into(),
            ..Self::default()
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trash {
    pub id: String,
    pub original_path: String,
    pub stored_path: String,
    pub deleted_at: u64,
    pub items: Vec<Item>,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub items: Vec<Item>,
    pub trash: Vec<Trash>,
    #[serde(default)]
    pub missing: Vec<Item>,
}
impl Catalog {
    pub fn get(&self, item: &str) -> Result<&Item> {
        self.items
            .iter()
            .find(|n| n.id == item)
            .context("目标在笔记库中不存在")
    }
    pub fn path(&self, rel: &str) -> Option<&Item> {
        self.items.iter().find(|n| n.path.eq_ignore_ascii_case(rel))
    }
    pub fn children(&self, parent: &str, sort: &str) -> Vec<&Item> {
        let mut items: Vec<_> = self.items.iter().filter(|e| e.parent == parent).collect();
        match sort {
            "名称" => items.sort_by_cached_key(|e| (e.note(), e.name.to_lowercase())),
            "最近修改" => items.sort_by_key(|e| (e.note(), std::cmp::Reverse(e.stamp.1))),
            _ => items.sort_by_key(|e| (e.note(), e.order)),
        }
        items
    }
    pub fn parent_path(&self, parent: &str, kind: &str) -> Result<String> {
        if kind == "notebook" && parent.is_empty() {
            return Ok(String::new());
        }
        let p = self.get(parent)?;
        ensure!(
            (kind == "chapter" && p.book())
                || (kind == "note" && matches!(&*p.kind, "notebook" | "chapter")),
            "请检查笔记本或章节层级"
        );
        Ok(p.path.clone())
    }
    fn next(&self, parent: &str, kind: &str) -> i64 {
        self.items
            .iter()
            .filter(|e| e.parent == parent && e.kind == kind)
            .map(|e| e.order)
            .max()
            .unwrap_or(-1)
            .saturating_add(1)
    }
    fn validate(&self, root: &Path) -> Result<()> {
        let mut ids = HashSet::new();
        let mut paths = HashSet::new();
        let mut folders = HashMap::new();
        for item in self
            .items
            .iter()
            .chain(self.missing.iter())
            .chain(self.trash.iter().flat_map(|t| &t.items))
        {
            ensure!(
                profile::valid_id(&item.id) && ids.insert(&item.id),
                "笔记编号无效或重复"
            );
            normal(&item.path)?;
            ensure!(
                matches!(&*item.kind, "notebook" | "chapter" | "note"),
                "未知条目"
            );
            ensure!(
                !item.note() || files::markdown(Path::new(&item.path)),
                "不支持的笔记类型"
            );
        }
        for item in &self.items {
            ensure!(
                paths.insert(item.path.to_lowercase()),
                "重复笔记路径 {}",
                item.path
            );
            if !item.note() {
                folders.insert(item.id.as_str(), item);
            }
        }
        for item in &self.items {
            let parent = item.path.rsplit_once('/').map(|x| x.0).unwrap_or("");
            if item.book() {
                ensure!(
                    item.parent.is_empty() && parent.is_empty(),
                    "笔记本层级错误"
                );
            } else {
                let p = folders
                    .get(item.parent.as_str())
                    .context("找不到父级目录")?;
                ensure!(
                    parent == p.path && (item.note() || p.book()),
                    "条目层级错误 {}",
                    item.path
                );
            }
        }
        for t in &self.trash {
            ensure!(
                profile::valid_id(&t.id)
                    && t.stored_path.starts_with(".inkdown/trash/")
                    && !t.items.is_empty(),
                "回收站记录无效"
            );
            normal(&t.original_path)?;
            checked(root, &t.stored_path)?;
        }
        Ok(())
    }
}

pub fn normal(path: &str) -> Result<()> {
    ensure!(
        path.split('/')
            .all(|s| valid_name(s) && !s.eq_ignore_ascii_case("assets")),
        "笔记路径无效 {path}"
    );
    Ok(())
}
fn fingerprint_of(path: &Path) -> Result<String> {
    let mut f = fs::File::open(path)?;
    ensure!(
        f.metadata()?.len() <= files::MAX_DOCUMENT as u64,
        "文件超过 32 MiB"
    );
    let mut b = Vec::new();
    std::io::Read::read_to_end(&mut f, &mut b)?;
    Ok(files::fingerprint(&b))
}
pub struct Library {
    pub root: PathBuf,
    db: Connection,
    pub catalog: Catalog,
    revision: i64,
    _lock: fs::File,
    db_identity: Option<String>,
    origin: Option<String>,
}

impl Library {
    pub fn create(dir: &Path) -> Result<Self> {
        let root = workspace::as_directory(dir)?;
        ensure!(
            fs::read_dir(&root)?.next().is_none(),
            "请选择空文件夹，新版不会覆盖原库"
        );
        Self::initialize(&root, Catalog::default())
    }
    pub(crate) fn initialize(root: &Path, catalog: Catalog) -> Result<Self> {
        let root = workspace::as_directory(root)?;
        catalog.validate(&root)?;
        for d in [".inkdown", ".inkdown/trash", ".inkdown/stage", "assets"] {
            fs::create_dir_all(checked(&root, d)?)?;
        }
        let path = checked(&root, ".inkdown/library.db")?;
        ensure!(!path.try_exists()?, "目标已有数据库");
        let file = Self::lock(&root)?;
        let db = Connection::open(&path)?;
        db.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;
         PRAGMA user_version=2;
         CREATE TABLE origin(uuid TEXT NOT NULL);
         CREATE TABLE state(revision INTEGER NOT NULL);
         INSERT INTO state VALUES(0);
         CREATE TABLE items(id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE COLLATE NOCASE, parent TEXT NOT NULL, ordinal INTEGER NOT NULL, value TEXT NOT NULL);
         CREATE INDEX children ON items(parent,ordinal);
         CREATE TABLE removed(id TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE missing(id TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE pending(id INTEGER PRIMARY KEY CHECK(id=1),value TEXT NOT NULL);
         CREATE TABLE history(seq INTEGER PRIMARY KEY, item TEXT NOT NULL, stamp INTEGER NOT NULL,hash TEXT NOT NULL,content TEXT NOT NULL);
         CREATE INDEX history_for_note ON history(item,seq);")?;
        let uuid = id();
        db.execute("INSERT INTO origin VALUES(?)", [&uuid])?;
        write_atomic(
            &checked(&root, ".inkdown/library.id")?,
            uuid.as_bytes(),
            false,
        )?;
        let mut lib = Self {
            root,
            db,
            catalog: Default::default(),
            revision: 0,
            _lock: file,
            db_identity: identity(&path),
            origin: Some(uuid),
        };
        lib.commit(catalog, false)?;
        lib.sync()?;
        Ok(lib)
    }
    fn lock(root: &Path) -> Result<fs::File> {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .truncate(false)
            .create(true)
            .open(checked(root, ".inkdown/access.lock")?)?;
        file.try_lock()
            .map_err(|_| anyhow!("另一个墨页窗口正在使用此笔记库"))?;
        Ok(file)
    }
    pub fn open(dir: &Path) -> Result<Self> {
        let root = workspace::as_directory(dir)?;
        let path = checked(&root, ".inkdown/library.db")?;
        ensure!(
            path.is_file(),
            if root.join(".inkdown/library.json").is_file() {
                "这是 0.5 版笔记库，请使用「迁移旧库」"
            } else {
                "未找到 .inkdown/library.db，请重选原生笔记库"
            }
        );
        let lock = Self::lock(&root)?;
        for s in [
            "library.db-journal",
            "library.db-wal",
            "library.db-shm",
            "stage",
            "trash",
        ] {
            checked(&root, format!(".inkdown/{s}"))?;
        }
        let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL;")?;
        ensure!(
            db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? == 2,
            "无法打开此版本的笔记库"
        );
        let origin = checked(&root, ".inkdown/library.id")?;
        let origin = if origin.try_exists()? {
            let expected = fs::read_to_string(&origin)?;
            ensure!(
                profile::valid_id(&expected)
                    && db.query_row("SELECT uuid FROM origin", [], |r| r.get::<_, String>(0))?
                        == expected,
                "数据库与此笔记库的编号不一致，请核对备份"
            );
            Some(expected)
        } else {
            None
        };
        fn load<T: serde::de::DeserializeOwned>(db: &Connection, sql: &str) -> Result<Vec<T>> {
            let vals = db
                .prepare(sql)?
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            vals.into_iter()
                .map(|s| Ok(serde_json::from_str(&s)?))
                .collect()
        }
        let catalog = Catalog {
            items: load(&db, "SELECT value FROM items ORDER BY rowid")?,
            trash: load(&db, "SELECT value FROM removed")?,
            missing: load(&db, "SELECT value FROM missing")?,
        };
        catalog.validate(&root)?;
        let revision = db.query_row("SELECT revision FROM state", [], |r| r.get(0))?;
        let mut lib = Self {
            root,
            db,
            catalog,
            revision,
            _lock: lock,
            db_identity: identity(&path),
            origin,
        };
        if !lib.pending()? {
            lib.sync()?;
        }
        Ok(lib)
    }
    pub fn pending(&self) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM pending)", [], |r| r.get(0))?)
    }
    /// A live SQLite connection can still refer to the old directory after
    /// its path has been reassigned. Never apply its catalog to another tree.
    pub fn verify_location(&self) -> Result<()> {
        let path = checked(&self.root, ".inkdown/library.db")?;
        ensure!(path.is_file(), "笔记库已移动或不可用，请重新选择");
        ensure!(
            self.db_identity.is_none() || identity(&path) == self.db_identity,
            "笔记库数据库已被替换，请核对后重新打开"
        );
        if let Some(expected) = &self.origin {
            let origin = checked(&self.root, ".inkdown/library.id")?;
            ensure!(
                fs::read_to_string(origin).is_ok_and(|id| id == *expected),
                "笔记库标识已改变或不可用，已暂停写入，请核对后重新打开"
            );
        }
        Ok(())
    }
    fn idle(&self) -> Result<()> {
        self.verify_location()?;
        ensure!(!self.pending()?, "请先恢复未完成的笔记库操作");
        Ok(())
    }
    fn commit(&mut self, catalog: Catalog, finish: bool) -> Result<()> {
        self.verify_location()?;
        catalog.validate(&self.root)?;
        let tx = self.db.transaction()?;
        ensure!(
            tx.execute(
                "UPDATE state SET revision=revision+1 WHERE revision=?",
                [self.revision]
            )? == 1,
            "笔记库已改变，请重新打开"
        );
        tx.execute_batch("DELETE FROM items; DELETE FROM removed; DELETE FROM missing;")?;
        {
            let mut st = tx.prepare("INSERT INTO items VALUES(?,?,?,?,?)")?;
            for n in &catalog.items {
                st.execute(params![
                    n.id,
                    n.path,
                    n.parent,
                    n.order,
                    serde_json::to_string(n)?
                ])?;
            }
            for e in &catalog.trash {
                tx.execute(
                    "INSERT INTO removed VALUES(?,?)",
                    params![e.id, serde_json::to_string(e)?],
                )?;
            }
            for e in &catalog.missing {
                tx.execute(
                    "INSERT INTO missing VALUES(?,?)",
                    params![e.id, serde_json::to_string(e)?],
                )?;
            }
        }
        if finish {
            tx.execute("DELETE FROM pending", [])?;
        }
        tx.commit()?;
        self.catalog = catalog;
        self.revision += 1;
        Ok(())
    }
    pub fn backup(&self, target: &Path) -> Result<()> {
        self.idle()?;
        ensure!(!target.try_exists()?, "备份目的地已存在");
        let dir = target.parent().context("备份位置无效")?;
        let tmp = tempfile::NamedTempFile::new_in(dir)?;
        self.db.backup(rusqlite::MAIN_DB, tmp.path(), None)?;
        Self::verify_backup(tmp.path(), &self.root)?;
        tmp.persist_noclobber(target)?;
        Ok(())
    }
    pub(crate) fn verify_backup(file: &Path, root: &Path) -> Result<()> {
        let db = Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
        ensure!(
            db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
            "备份未通过 SQLite 完整性检查"
        );
        ensure!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 2,
            "备份版本不匹配"
        );
        ensure!(
            db.query_row("SELECT count(*) FROM pending", [], |r| r.get::<_, i64>(0))? == 0,
            "备份存在未完成操作，请使用完整元数据备份"
        );
        let source = fs::read_to_string(checked(root, ".inkdown/library.id")?)
            .context("缺少原生笔记库的 .inkdown/library.id，无法判断备份归属")?;
        let from_db = db.query_row("SELECT uuid FROM origin", [], |r| r.get::<_, String>(0))?;
        ensure!(
            source == from_db && profile::valid_id(&source),
            "备份属于另一个笔记库"
        );
        Ok(())
    }
    pub fn identify(&self, path: &Path) -> Option<&Item> {
        let path = rel(&self.root, &clean_path(path)).ok()?;
        self.catalog.path(&path)
    }
    /// Reconcile without changing any Markdown bytes. An existing path wins
    /// across atomic replacement. An inode match alone never merges copies.
    pub fn sync(&mut self) -> Result<()> {
        self.sync_observed(&HashSet::new())
    }
    /// A real file notification takes precedence over size and timestamp. An
    /// editor can preserve both when publishing a replacement via rename.
    pub fn sync_observed(&mut self, changed: &HashSet<PathBuf>) -> Result<()> {
        self.idle()?;
        let mut remaining: HashMap<String, Item> = self
            .catalog
            .items
            .iter()
            .map(|n| (n.path.to_lowercase(), n.clone()))
            .collect();
        let mut next = Catalog {
            trash: self.catalog.trash.clone(),
            missing: self.catalog.missing.clone(),
            items: vec![],
        };
        let mut folders = HashMap::new();

        let mut order = HashMap::new();
        for n in &self.catalog.items {
            let rank = order
                .entry((n.parent.clone(), n.kind.clone()))
                .or_insert(0i64);
            *rank = (*rank).max(n.order.saturating_add(1));
        }
        let mut fresh = vec![];
        for entry in walkdir::WalkDir::new(&self.root)
            .max_depth(3)
            .sort_by_file_name()
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                e.depth() == 0
                    || e.file_name()
                        .to_str()
                        .is_some_and(|s| valid_name(s) && !s.eq_ignore_ascii_case("assets"))
            })
        {
            let entry = entry?;
            let depth = entry.depth();
            if depth == 0 {
                continue;
            }
            let path = entry.path();
            ensure!(
                !is_link(&entry.metadata()?),
                "库中存在链接，未跟随 {}",
                path.display()
            );
            let name = entry
                .file_name()
                .to_str()
                .context("不支持该文件名")?
                .to_owned();
            let kind = if entry.file_type().is_dir() && depth < 3 {
                if depth == 1 { "notebook" } else { "chapter" }
            } else if entry.file_type().is_file() && files::markdown(path) && depth > 1 {
                "note"
            } else {
                continue;
            };
            let relative = rel(&self.root, path)?;
            let parent = if depth == 1 {
                String::new()
            } else {
                folders
                    .get(path.parent().unwrap())
                    .cloned()
                    .context("父级目录缺失")?
            };
            let key = relative.to_lowercase();
            let mut n = if remaining.get(&key).is_some_and(|n| n.kind == kind) {
                remaining.remove(&key).unwrap()
            } else {
                let v = order.entry((parent.clone(), kind.to_string())).or_default();
                let n = Item::fresh(kind, name.clone(), &parent, relative.clone(), *v);
                *v = v.saturating_add(1);
                fresh.push(next.items.len());
                n
            };
            n.name = if kind == "note" {
                path.file_stem().unwrap().to_string_lossy().into_owned()
            } else {
                name
            };
            n.parent = parent;
            n.kind = kind.into();
            n.path = relative;
            if n.note() {
                let stamp = workspace::stamp(path).context("笔记状态已改变")?;
                if n.signature.is_empty() || n.stamp != stamp || changed.contains(path) {
                    n.stamp = stamp;
                    n.signature = fingerprint_of(path).unwrap_or_default();
                    n.identity = identity(path).unwrap_or_default();
                }
            } else {
                n.identity = identity(path).unwrap_or_default();
                folders.insert(path.to_path_buf(), n.id.clone());
            }

            next.items.push(n);
        }
        next.missing.extend(remaining.into_values());
        let mut counts = HashMap::new();
        for item in &next.items {
            *counts.entry(item.signature.clone()).or_insert(0usize) += 1;
        }
        for i in fresh {
            let n = &mut next.items[i];
            let mut candidates = next.missing.iter().enumerate().filter(|(_, old)| {
                old.kind == n.kind
                    && !n.identity.is_empty()
                    && old.identity == n.identity
                    && (!n.note()
                        || (!n.signature.is_empty()
                            && n.signature == old.signature
                            && counts.get(&n.signature) == Some(&1)))
            });
            if let Some((idx, _)) = candidates.next()
                && candidates.next().is_none()
            {
                let old = next.missing.remove(idx);
                let previous = n.id.clone();
                n.id = old.id.clone();
                n.tags = old.tags;
                n.order = old.order;
                n.color = old.color;
                if !n.note() {
                    for child in &mut next.items {
                        if child.parent == previous {
                            child.parent = old.id.clone()
                        }
                    }
                }
            }
        }
        if next.items != self.catalog.items || next.missing != self.catalog.missing {
            self.commit(next, false)?
        }
        Ok(())
    }
    /// Explicit resolution for an offline rename for which file identity is ambiguous.
    pub fn associate(&mut self, old_id: &str, new_id: &str) -> Result<()> {
        self.idle()?;
        let mut next = self.catalog.clone();
        let idx = next
            .missing
            .iter()
            .position(|n| n.id == old_id)
            .context("找不到原笔记记录")?;
        let old = next.missing.remove(idx);
        let n = next
            .items
            .iter_mut()
            .find(|n| n.id == new_id)
            .context("找不到目标")?;
        ensure!(
            n.note() && old.note() && n.signature == old.signature && !old.signature.is_empty(),
            "只可关联内容一致的笔记"
        );
        let current = checked(&self.root, &n.path)?;
        ensure!(
            fingerprint_of(&current)? == old.signature,
            "目标内容已变化，请刷新后重新确认"
        );
        if !old.path.eq_ignore_ascii_case(&n.path) {
            ensure!(
                !checked(&self.root, &old.path)?.try_exists()?,
                "原文件已重新出现，请刷新后核对"
            );
        }
        ensure!(
            self.history(new_id)?.is_empty() && n.tags.is_empty(),
            "目标已有历史或标签，不能覆盖"
        );
        n.id = old.id;
        n.tags = old.tags;
        n.color = old.color;
        n.order = old.order;
        self.commit(next, false)
    }
    pub fn style(
        &mut self,
        id: &str,
        color: Option<&str>,
        tags: Option<Vec<String>>,
        delta: i64,
    ) -> Result<()> {
        self.idle()?;
        let mut c = self.catalog.clone();
        let item = c.get(id)?.clone();
        if delta != 0 {
            let mut siblings: Vec<_> = c
                .items
                .iter_mut()
                .filter(|e| e.parent == item.parent && e.kind == item.kind)
                .collect();
            siblings.sort_by_key(|n| n.order);
            let a = siblings.iter().position(|e| e.id == id).unwrap();
            let b = (a as i64 + delta).clamp(0, siblings.len() as i64 - 1) as usize;
            let node = siblings.remove(a);
            siblings.insert(b, node);
            for (rank, n) in siblings.into_iter().enumerate() {
                n.order = rank as i64;
            }
        }
        let n = c.items.iter_mut().find(|e| e.id == id).unwrap();
        if let Some(value) = color {
            ensure!(
                value.len() == 7
                    && value.starts_with('#')
                    && value[1..].bytes().all(|c| c.is_ascii_hexdigit()),
                "颜色无效"
            );
            n.color = value.to_owned();
        }
        if let Some(t) = tags {
            n.tags = t;
        }
        self.commit(c, false)
    }
    pub fn history(&self, item: &str) -> Result<Vec<(i64, u64, usize)>> {
        Ok(self
            .db
            .prepare(
                "SELECT seq, stamp, length(content) FROM history WHERE item=? ORDER BY seq DESC",
            )?
            .query_map([item], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?)
    }
    pub fn version(&self, item: &str, seq: i64) -> Result<String> {
        Ok(self.db.query_row(
            "SELECT content FROM history WHERE item=? AND seq=?",
            params![item, seq],
            |r| r.get(0),
        )?)
    }
    pub fn save_note(&mut self, id: &str, expected: &str, text: &str) -> Result<files::Document> {
        self.idle()?;
        let item = self.catalog.get(id)?;
        ensure!(item.note(), "请选择笔记");
        let path = checked(&self.root, &item.path)?;
        let d = read(&path)?;
        ensure!(expected == d.fingerprint, "CONFLICT");
        if d.content == text {
            return Ok(d);
        }
        // Protect the previous text before the filesystem operation. If disk
        // replacement fails, a redundant snapshot is safe; losing one is not.
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO history(item,stamp,hash,content) VALUES(?,?,?,?)",
            params![id, now(), d.fingerprint, d.content],
        )?;
        tx.execute("DELETE FROM history WHERE item=?1 AND seq NOT IN (SELECT seq FROM history WHERE item=?1 ORDER BY seq DESC LIMIT 20)",[id])?;
        tx.commit()?;
        let updated = save(&path, text, Some(expected), d.bom, &d.newline)?;
        let n = self.catalog.items.iter_mut().find(|n| n.id == id).unwrap();
        n.signature = updated.fingerprint.clone();
        n.stamp = workspace::stamp(&path).unwrap_or_default();
        n.identity = identity(&path).unwrap_or_default();
        self.db.execute(
            "UPDATE items SET value=? WHERE id=?",
            params![serde_json::to_string(n)?, id],
        )?;
        Ok(updated)
    }
}
