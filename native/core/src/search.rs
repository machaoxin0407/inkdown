//! A disposable, per-root SQLite index. The library database is never used as
//! a cache. Loss of this file costs a scan, not a user's tags or history.
use crate::*;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const MAX_INDEX_TEXT: usize = 1024 * 1024;
pub const CAP: usize = 500;
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub line: usize,
    pub byte: usize,
    pub excerpt: String,
}
#[derive(Debug, Default)]
pub struct Results {
    pub hits: Vec<Hit>,
    pub skipped: usize,
    pub cancelled: bool,
    pub truncated: bool,
}

pub fn find(
    path: &Path,
    text: &str,
    re: &regex::Regex,
    out: &mut Results,
    cancel: &impl Fn() -> bool,
) {
    if text.is_empty() {
        return;
    }
    let mut prev = 0;
    let mut line = 0;
    for m in re.find_iter(text) {
        if cancel() {
            out.cancelled = true;
            return;
        }
        if out.hits.len() >= CAP {
            out.truncated = true;
            break;
        }
        line += text[prev..m.start()]
            .bytes()
            .filter(|c| *c == b'\n')
            .count();
        prev = m.start();
        let start = text.ceil_char_boundary(m.start().saturating_sub(72));
        let end = text.floor_char_boundary((m.end() + 108).min(text.len()));
        let excerpt = text[start..end].replace(['\n', '\t', '\r'], " ");
        out.hits.push(Hit {
            path: path.to_path_buf(),
            line,
            byte: m.start(),
            excerpt,
        });
    }
}
pub struct Index {
    db: Connection,
    root: PathBuf,
}
fn sql_literal(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
pub fn matcher(query: &str, sensitive: bool) -> Result<regex::Regex> {
    ensure!(
        !query.is_empty() && query.len() <= 8192,
        "请输入 1 至 8192 字节的搜索内容"
    );
    Ok(regex::RegexBuilder::new(&regex::escape(query))
        .case_insensitive(!sensitive)
        .build()?)
}
impl Index {
    /// Discard only the derived cache for this exact root. The library database
    /// is in a different directory and has a separate lifetime.
    pub fn reset(dir: &Path, root: &Path) -> Result<()> {
        let root = workspace::as_directory(root)?;
        let name = format!("{}.db", files::fingerprint(path_key(&root).as_bytes()));
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let f = checked(dir, format!("{name}{suffix}"))?;
            if f.try_exists()? {
                fs::remove_file(f)?;
            }
        }
        Ok(())
    }
    pub fn open(dir: &Path, root: &Path) -> Result<Self> {
        let root = workspace::as_directory(root)?;
        fs::create_dir_all(dir)?;
        let name = format!("{}.db", files::fingerprint(path_key(&root).as_bytes()));
        for suffix in ["-wal", "-shm", "-journal"] {
            checked(dir, format!("{name}{suffix}"))?;
        }
        let db = Connection::open(checked(dir, name)?)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
         CREATE TABLE IF NOT EXISTS indexed_root(id INTEGER PRIMARY KEY CHECK(id=1), identity TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS docs(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, size INTEGER NOT NULL, stamp INTEGER NOT NULL, body TEXT);
         CREATE VIRTUAL TABLE IF NOT EXISTS grams USING fts5(body,content='docs',content_rowid='id',tokenize='trigram');
         CREATE TRIGGER IF NOT EXISTS on_ins AFTER INSERT ON docs WHEN NEW.body IS NOT NULL BEGIN
          INSERT INTO grams(rowid,body) VALUES(NEW.id,NEW.body); END;
         CREATE TRIGGER IF NOT EXISTS on_del AFTER DELETE ON docs WHEN OLD.body IS NOT NULL BEGIN
          INSERT INTO grams(grams,rowid,body) VALUES('delete',OLD.id,OLD.body); END;")?;
        Ok(Self { db, root })
    }
    pub fn paths(&self) -> Result<Vec<PathBuf>> {
        let mut st = self
            .db
            .prepare("SELECT path FROM docs ORDER BY path COLLATE NOCASE")?;
        let rows = st.query_map([], |row| row.get::<_, String>(0))?;
        let mut result = vec![];
        for path in rows {
            result.push(self.root.join(path?))
        }
        Ok(result)
    }
    fn put(conn: &Connection, root: &Path, path: &Path, force: bool) -> Result<()> {
        let name = rel(root, path)?;
        let Some((size, stamp)) = workspace::stamp(path) else {
            conn.execute("DELETE FROM docs WHERE path=?1", [name])?;
            return Ok(());
        };
        if !force
            && conn
                .prepare_cached("SELECT 1 FROM docs WHERE path=? AND size=? AND stamp=?")?
                .query_row(params![&name, size, stamp], |_| Ok(()))
                .optional()?
                .is_some()
        {
            return Ok(());
        }
        let body = if size <= MAX_INDEX_TEXT as u64 {
            fs::read_to_string(path)
                .ok()
                .map(|s| s.trim_start_matches('\u{feff}').replace("\r\n", "\n"))
        } else {
            None
        };
        conn.prepare_cached("DELETE FROM docs WHERE path=?")?
            .execute([&name])?;
        conn.prepare_cached("INSERT INTO docs(path,size,stamp,body) VALUES(?,?,?,?)")?
            .execute(params![name, size, stamp, body])?;
        Ok(())
    }
    /// Incremental change events can force a re-read even on coarse timestamp volumes.
    pub fn update(&mut self, paths: &[PathBuf]) -> Result<()> {
        let tx = self.db.transaction()?;
        for p in paths {
            if !p.starts_with(&self.root) || !files::markdown(p) {
                continue;
            }
            let local = rel(&self.root, p)?;
            if local.split('/').any(workspace::excluded) {
                continue;
            }
            if checked(&self.root, &local).is_ok() {
                Self::put(&tx, &self.root, p, true)?;
            } else {
                tx.execute("DELETE FROM docs WHERE path=?", [local])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn scan(&mut self, cancel: impl Fn() -> bool) -> Result<usize> {
        let mut seen = HashSet::new();
        let root_id = identity(&self.root);
        let tx = self.db.transaction()?;
        let previous: Option<String> = tx
            .query_row("SELECT identity FROM indexed_root WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()?;
        // A replacement tree may have identical names, sizes and timestamps.
        // Keep the normal stamp fast path only for the same directory.
        let replaced = previous != root_id;
        if replaced {
            tx.execute("DELETE FROM indexed_root", [])?;
            if let Some(value) = &root_id {
                tx.execute("INSERT INTO indexed_root VALUES(1,?)", [value])?;
            }
        }
        for file in workspace::documents(&self.root) {
            if cancel() {
                return Ok(0);
            }
            Self::put(&tx, &self.root, &file, replaced)?;
            seen.insert(rel(&self.root, &file)?);
        }
        let known = tx
            .prepare("SELECT path FROM docs")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for name in known {
            if !seen.contains(&name) {
                tx.execute("DELETE FROM docs WHERE path=?", [name])?;
            }
        }
        ensure!(
            self.root.is_dir() && identity(&self.root) == root_id,
            "索引期间目录已移动，请刷新"
        );
        tx.commit()?;
        Ok(seen.len())
    }
    pub fn search(
        &self,
        q: &str,
        sensitive: bool,
        overlays: &HashMap<PathBuf, String>,
        cancel: impl Fn() -> bool,
    ) -> Result<Results> {
        self.search_in(q, sensitive, overlays, None, cancel)
    }
    pub fn search_in(
        &self,
        q: &str,
        sensitive: bool,
        overlays: &HashMap<PathBuf, String>,
        scope: Option<&Path>,
        cancel: impl Fn() -> bool,
    ) -> Result<Results> {
        let mut out = Results::default();
        let re = matcher(q, sensitive)?;
        let mut skip = HashSet::new();
        for (path, body) in overlays {
            if cancel() {
                out.cancelled = true;
                return Ok(out);
            }
            if !path.starts_with(&self.root) || scope.is_some_and(|s| !path.starts_with(s)) {
                continue;
            }
            find(path, body, &re, &mut out, &cancel);
            skip.insert(path_key(path));
        }
        // Trigrams narrow down long terms. Short Chinese terms and exceptional
        // Unicode folding use the stored body so no match disappears at length 1/2.
        let grams = q.chars().count() >= 3
            && !q.contains('\0')
            && (sensitive
                || q.chars()
                    .all(|c| c.is_ascii() || ('\u{3400}'..='\u{9fff}').contains(&c)));
        let mut stmt = self.db.prepare(if grams {
            "SELECT path,body FROM docs WHERE id IN (SELECT rowid FROM grams WHERE grams MATCH ?1)
             UNION ALL SELECT path,body FROM docs WHERE body IS NULL"
        } else {
            "SELECT path,body FROM docs WHERE ?1 IS NOT NULL"
        })?;
        let mut rows = stmt.query([sql_literal(q)])?;
        while let Some(row) = rows.next()? {
            if cancel() {
                out.cancelled = true;
                break;
            }
            if out.truncated {
                break;
            }
            let name: String = row.get(0)?;
            let p = self.root.join(&name);
            if scope.is_some_and(|s| !p.starts_with(s))
                || !skip.is_empty() && skip.contains(&path_key(&p))
            {
                continue;
            }
            if let Some(body) = row.get::<_, Option<String>>(1)? {
                find(&p, &body, &re, &mut out, &cancel);
            } else if let Ok(valid) = checked(&self.root, &name)
                && let Ok(doc) = read(&valid)
            {
                find(&p, &doc.content, &re, &mut out, &cancel);
            } else {
                out.skipped += 1;
            }
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replaced_root_rechecks_identical_timestamps() {
        let d = tempfile::tempdir().unwrap();
        let folder = d.path().join("tree");
        fs::create_dir(&folder).unwrap();
        let note = folder.join("a.md");
        fs::write(&note, "old").unwrap();
        let time = note.metadata().unwrap().modified().unwrap();
        let mut index = Index::open(&d.path().join("cache"), &folder).unwrap();
        index.scan(|| false).unwrap();
        fs::rename(&folder, d.path().join("old")).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(&note, "new").unwrap();
        fs::File::options()
            .write(true)
            .open(&note)
            .unwrap()
            .set_modified(time)
            .unwrap();
        assert_eq!(
            workspace::stamp(&note),
            workspace::stamp(&d.path().join("old/a.md"))
        );
        index.scan(|| false).unwrap();
        let results = index
            .search("new", false, &HashMap::new(), || false)
            .unwrap();
        assert_eq!(results.hits.len(), 1);
    }
    #[test]
    fn full_text_overlay_and_short_chinese() {
        let d = tempfile::tempdir().unwrap();
        let root = workspace::as_directory(d.path()).unwrap();
        let a = root.join("一.md");
        let b = root.join("二.md");
        fs::write(&a, "中文全文检索 hello").unwrap();
        fs::write(&b, "world\n中文全文检索 HELLO").unwrap();
        let mut idx = Index::open(&root.join(".test"), &root).unwrap();
        assert_eq!(idx.scan(|| false).unwrap(), 2);
        for (q, count) in [("中文全文", 2), ("中文", 2), ("文", 4), ("hello", 2)] {
            assert_eq!(
                idx.search(q, false, &HashMap::new(), || false)
                    .unwrap()
                    .hits
                    .len(),
                count
            )
        }
        let overlay = HashMap::from([(a.clone(), "changed".into())]);
        let r = idx.search("全文检索", false, &overlay, || false).unwrap();
        assert_eq!(r.hits.len(), 1);
        assert_eq!(r.hits[0].line, 1);
        assert_eq!(
            idx.search("changed", false, &overlay, || false)
                .unwrap()
                .hits
                .len(),
            1
        );
        fs::write(&b, "new text").unwrap();
        idx.update(&[b]).unwrap();
        assert_eq!(
            idx.search("hello", false, &HashMap::new(), || false)
                .unwrap()
                .hits
                .len(),
            1
        );
        assert!(
            idx.search("hello", false, &HashMap::new(), || true)
                .unwrap()
                .cancelled
        );
    }
    #[test]
    fn cap_unicode() {
        let mut out = Results::default();
        find(
            Path::new("m.md"),
            &"好🎶".repeat(600),
            &matcher("好", true).unwrap(),
            &mut out,
            &|| false,
        );
        assert_eq!(out.hits.len(), 500);
        assert!(out.truncated);
    }

    #[test]
    fn folder_scope_and_damaged_cache_rebuild() {
        let dir = tempfile::tempdir().unwrap();
        let root = workspace::as_directory(dir.path()).unwrap();
        let folder = root.join("B");
        fs::create_dir(&folder).unwrap();
        let source = folder.join("inside.md");
        fs::write(&source, "目标内容").unwrap();
        fs::write(root.join("outside.md"), "目标内容\n".repeat(800)).unwrap();
        let cache = root.join(".cache");
        let mut search = Index::open(&cache, &root).unwrap();
        search.scan(|| false).unwrap();
        let all = search
            .search("目标内容", false, &HashMap::new(), || false)
            .unwrap();
        assert_eq!(all.hits.len(), CAP);
        assert!(all.truncated);
        let hit = search
            .search_in("目标内容", false, &HashMap::new(), Some(&folder), || false)
            .unwrap();
        assert_eq!(hit.hits.len(), 1);
        assert_eq!(hit.hits[0].path, source);
        fs::write(&source, "全新文档").unwrap();
        search.update(std::slice::from_ref(&source)).unwrap();
        assert_eq!(
            search
                .search("全新文档", false, &HashMap::new(), || false)
                .unwrap()
                .hits
                .len(),
            1
        );
        drop(search);
        let f = fs::read_dir(&cache)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        fs::write(f, "broken").unwrap();
        assert!(Index::open(&cache, &root).is_err());
        Index::reset(&cache, &root).unwrap();
        let mut search = Index::open(&cache, &root).unwrap();
        assert_eq!(search.scan(|| false).unwrap(), 2);
        assert_eq!(fs::read_to_string(source).unwrap(), "全新文档");
    }
}
