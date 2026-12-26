//! Native profiles are deliberately disjoint from WebView2 user data.
use crate::*;
use inkdown_markdown::wire::Paper;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub enum Mode {
    #[default]
    Read,
    Edit,
    Split,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Position {
    pub path: String,
    pub line: f64,
    pub cursor: usize,
    pub editor_line: usize,
    pub progress: f64,
    pub mode: Mode,
    pub updated_at: u64,
    pub edit: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub path: String,
    pub content: String,
    pub fingerprint: String,
    pub bom: bool,
    pub newline: String,
    pub position: Position,
    pub updated_at: u64,
}
/// The draft limit allows edits beyond the 32 MiB *on-disk document* boundary.
/// Serialize on a worker. The UI checks the document generation before atomically
/// publishing the snapshot so an old job cannot resurrect a discarded draft.
pub struct PreparedDraft {
    file: tempfile::NamedTempFile,
    id: String,
}
impl PreparedDraft {
    pub fn commit(self, root: &Path) -> Result<()> {
        persist_prepared(
            self.file,
            &checked(root, format!("drafts/{}.json", self.id))?,
        )?;
        Ok(())
    }
}
impl Draft {
    pub fn prepare(&self, root: &Path) -> Result<PreparedDraft> {
        ensure!(self.valid(), "草稿无效或大于 64 MiB");
        let mut file = tempfile::NamedTempFile::new_in(checked(root, "drafts")?)?;
        {
            let mut writer = std::io::BufWriter::new(&mut file);
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()?;
        }
        file.as_file().sync_all()?;
        Ok(PreparedDraft {
            file,
            id: self.id.clone(),
        })
    }
    fn valid(&self) -> bool {
        matches!(self.version, 1 | 2)
            && self.content.len() <= 2 * files::MAX_DOCUMENT
            && valid_id(&self.id)
    }
}
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 96 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Session {
    pub theme: Theme,
    pub sidebar: bool,
    pub show_library: bool,
    pub zoom: i32,
    pub paths: Vec<String>,
    pub active_path: String,
    pub recent: Vec<String>,
    pub closed: Vec<String>,
    pub positions: Vec<Position>,
    pub workspace: String,
    pub library: String,
    pub library_id: String,
    pub moved_libraries: Vec<(String, String)>,
    pub unavailable: String,
    pub migration: Option<(PathBuf, PathBuf)>,
    pub migration_id: String,
    pub expanded: HashSet<String>,
    pub collapsed: HashSet<String>,
    pub ratio: f32,
    pub side_width: f32,
    pub reading_font: String,
    pub reading_size: f32,
    pub reading_width: f32,
    pub line_height: f32,
    pub paper: Paper,
    pub maximized: bool,
    pub window_size: [f32; 2],
    pub sort: String,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            sidebar: true,
            show_library: false,
            zoom: 100,
            paths: vec![],
            active_path: String::new(),
            recent: vec![],
            closed: vec![],
            positions: vec![],
            workspace: String::new(),
            library: String::new(),
            library_id: String::new(),
            moved_libraries: Vec::new(),
            unavailable: String::new(),
            migration: None,
            migration_id: String::new(),
            expanded: HashSet::new(),
            collapsed: HashSet::new(),
            ratio: 0.48,
            side_width: 268.,
            reading_font: "Microsoft YaHei UI".into(),
            reading_size: 16.,
            reading_width: 860.,
            line_height: 1.75,
            paper: Paper::default(),
            maximized: false,
            window_size: [1240., 820.],
            sort: "手动".into(),
        }
    }
}
impl Session {
    pub fn bounds(&mut self) {
        self.ratio = self.ratio.clamp(0.28, 0.72);
        self.zoom = self.zoom.clamp(50, 200);
        self.side_width = self.side_width.clamp(218., 420.);
        self.reading_size = self.reading_size.clamp(14., 24.);
        self.reading_width = self.reading_width.clamp(640., 1200.);
        self.line_height = self.line_height.clamp(1.4, 2.2);
        for n in &mut self.paper.margins {
            *n = (*n).clamp(5, 50);
        }
        self.window_size[0] = self.window_size[0].clamp(760., 8192.);
        self.window_size[1] = self.window_size[1].clamp(520., 8192.);
    }
    pub fn remember(&mut self, path: &str, closed: bool) {
        if path.is_empty() {
            return;
        }
        let list = if closed {
            &mut self.closed
        } else {
            &mut self.recent
        };
        list.retain(|s| !s.eq_ignore_ascii_case(path));
        list.insert(0, path.to_string());
        list.truncate(if closed { 20 } else { 30 });
    }
    pub fn remember_position(&mut self, pos: Position) {
        if pos.path.is_empty() {
            return;
        }
        self.positions
            .retain(|p| !p.path.eq_ignore_ascii_case(&pos.path));
        self.positions.insert(0, pos);
        self.positions.truncate(200)
    }
    pub fn relocate(&mut self, from: &Path, to: &Path) {
        let update = |s: &mut String| {
            if let Ok(rest) = Path::new(s).strip_prefix(from) {
                *s = files::display(&if rest.as_os_str().is_empty() {
                    to.to_owned()
                } else {
                    to.join(rest)
                });
            }
        };
        for p in self
            .recent
            .iter_mut()
            .chain(&mut self.closed)
            .chain(&mut self.paths)
        {
            update(p)
        }
        for pos in &mut self.positions {
            update(&mut pos.path)
        }
        update(&mut self.active_path)
    }
    pub fn attach_library(&mut self, root: &Path, id: String) {
        let dest = files::display(root);
        if !id.is_empty() && self.library_id == id {
            let previous = if !self.unavailable.is_empty() {
                self.unavailable.clone()
            } else {
                self.library.clone()
            };
            if !previous.is_empty()
                && !previous.eq_ignore_ascii_case(&dest)
                && (!Path::new(&previous).exists()
                    || !self.unavailable.is_empty()
                        && fs::read_to_string(Path::new(&previous).join(".inkdown/library.id"))
                            .is_ok_and(|other| other != id))
            {
                self.relocate(Path::new(&previous), root);
                for (_, old_dest) in &mut self.moved_libraries {
                    if *old_dest == previous {
                        *old_dest = dest.clone();
                    }
                }
                self.moved_libraries
                    .retain(|(src, _)| src != &previous && src != &dest);
                self.moved_libraries.insert(0, (previous, dest.clone()));
                self.moved_libraries.truncate(50);
            }
        }
        self.unavailable.clear();
        self.library_id = id;
        self.library = dest;
    }
    pub fn resolve_draft(&self, draft: &mut Draft) {
        if draft.path.is_empty() || Path::new(&draft.path).exists() {
            return;
        }
        for (before, after) in &self.moved_libraries {
            if let Ok(relative) = Path::new(&draft.path).strip_prefix(before) {
                let target = Path::new(after).join(relative);
                if target.is_file() {
                    draft.path = files::display(&target);
                    draft.position.path = draft.path.clone();
                }
                break;
            }
        }
    }
    pub fn unavailable_library(&mut self) {
        self.unavailable = std::mem::take(&mut self.library);
        self.paths
            .retain(|s| !Path::new(s).starts_with(&self.unavailable) || Path::new(s).is_file());
    }
}
pub struct Profile {
    pub root: PathBuf,
    _guard: fs::File,
}
/// Writers serialize only while publishing their small messages. Sequence
/// numbers may restart once the queue is empty. Wall-clock changes, equal file
/// times and random directory enumeration must not change the active tab.
fn inbox_lock(root: &Path) -> Result<fs::File> {
    Ok(fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(checked(root, "inbox.lock")?)?)
}
fn queued(root: &Path) -> Result<Vec<(u64, PathBuf)>> {
    let mut entries = Vec::new();
    for e in fs::read_dir(checked(root, "inbox")?)? {
        let e = e?;
        let path = e.path();
        if !e.file_type()?.is_file()
            || file_type(&path) != "json"
            || e.metadata()?.len() > 256 * 1024
        {
            continue;
        }
        let key = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        entries.push((key, path));
    }
    entries.sort_unstable();
    Ok(entries)
}
impl Profile {
    pub fn acquire(root: &Path, paths: &[PathBuf]) -> Result<Option<Self>> {
        fs::create_dir_all(root)?;
        for sub in ["drafts", "inbox", "indexes"] {
            fs::create_dir_all(checked(root, sub)?)?;
        }
        let guard = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(checked(root, "instance.lock")?)?;
        match guard.try_lock() {
            Ok(()) => Ok(Some(Self {
                root: root.to_owned(),
                _guard: guard,
            })),
            Err(fs::TryLockError::WouldBlock) => {
                let paths: Vec<_> = paths
                    .iter()
                    .filter(|p| p.is_dir() || p.is_file() && files::markdown(p))
                    .map(|p| files::display(p))
                    .collect();
                let queue = inbox_lock(root)?;
                queue.lock()?;
                let messages = queued(root)?;
                let next = messages
                    .last()
                    .map_or(0, |(key, _)| *key)
                    .checked_add(1)
                    .context("打开请求过多")?;
                write_atomic(
                    &checked(root, format!("inbox/{next:020}.json"))?,
                    &serde_json::to_vec(&paths)?,
                    false,
                )?;
                Ok(None)
            }
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
    pub fn messages(&self) -> Result<Option<Vec<String>>> {
        // The window never blocks waiting for a secondary process.
        let queue = inbox_lock(&self.root)?;
        match queue.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        let mut result = None;
        for (_, path) in queued(&self.root)? {
            let Ok(raw) = fs::read(&path) else { break };
            if let Ok(paths) = serde_json::from_slice::<Vec<String>>(&raw) {
                // Leave the remaining batch queued if a transient file lock
                // prevents acknowledgement. Deliver earlier messages once.
                if fs::remove_file(&path).is_err() {
                    break;
                }
                result.get_or_insert_with(Vec::new).extend(paths);
            }
        }
        drop(queue);
        if let Some(paths) = &mut result {
            paths.retain(|s| {
                let path = Path::new(s);
                path.is_dir() || files::markdown(path) && path.is_file()
            });
        }
        Ok(result)
    }
    pub fn session(&self) -> Result<Session> {
        let p = self.root.join("session.json");
        if !p.try_exists()? {
            return Ok(Session::default());
        }
        let data = fs::read(&p)?;
        match serde_json::from_slice::<Session>(&data) {
            Ok(mut s) => {
                s.bounds();
                Ok(s)
            }
            Err(e) => {
                write_atomic(
                    &self.root.join(format!("session-{}.bak", id())),
                    &data,
                    false,
                )?;
                Err(anyhow!("配置读取失败，已保留备份。{e}"))
            }
        }
    }
    pub fn store(&self, s: &Session) -> Result<()> {
        write_atomic(
            &self.root.join("session.json"),
            &serde_json::to_vec(s)?,
            true,
        )
    }
    pub fn drafts(&self) -> Result<(Vec<Draft>, Vec<String>)> {
        load_drafts(&self.root)
    }
    pub fn save_draft(&self, draft: &Draft) -> Result<()> {
        draft.prepare(&self.root)?.commit(&self.root)
    }
    pub fn clear_draft(&self, id: &str) -> Result<()> {
        ensure!(valid_id(id), "草稿编号无效");
        let p = checked(&self.root, format!("drafts/{id}.json"))?;
        if p.try_exists()? {
            fs::remove_file(&p)?;
        }
        Ok(())
    }
}

pub fn load_drafts(root: &Path) -> Result<(Vec<Draft>, Vec<String>)> {
    let mut warnings = vec![];
    let mut drafts = vec![];
    let dir = checked(root, "drafts")?;
    if !dir.try_exists()? {
        return Ok((drafts, warnings));
    }
    for e in fs::read_dir(dir)? {
        let e = e?;
        let path = e.path();
        if file_type(&path) != "json" {
            continue;
        }
        if e.file_type()?.is_file()
            && e.metadata()?.len() < 390 * 1024 * 1024
            && let Ok(bytes) = fs::read(&path)
            && let Ok(d) = serde_json::from_slice::<Draft>(&bytes)
            && d.valid()
            && path.file_stem() == Some(d.id.as_ref())
        {
            drafts.push(d);
            continue;
        }
        warnings.push(format!("{} 不能读取，原草稿仍在磁盘上", path.display()));
    }
    drafts.sort_by_key(|d| std::cmp::Reverse(d.updated_at));
    Ok((drafts, warnings))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn second_instance_only_forwards_files() {
        let d = tempfile::tempdir().unwrap();
        let p = Profile::acquire(d.path(), &[]).unwrap().unwrap();
        let note = d.path().join("一.md");
        fs::write(&note, "ok").unwrap();
        assert!(
            Profile::acquire(d.path(), &[note.clone(), d.path().join("missing.md")])
                .unwrap()
                .is_none()
        );
        assert_eq!(p.messages().unwrap().unwrap(), [files::display(&note)]);
        assert!(p.messages().unwrap().is_none());
        assert!(p.clear_draft("../x").is_err());
    }
    #[test]
    fn secondary_launches_keep_publication_order_and_batch_boundaries() {
        let dir = tempfile::tempdir().unwrap();
        let primary = Profile::acquire(dir.path(), &[]).unwrap().unwrap();
        let extra = dir.path().join("重复打开.md");
        fs::write(&extra, "重复").unwrap();
        let mut expected = Vec::new();
        for n in (0..18).rev() {
            let note = dir.path().join(format!("文档 {n}.md"));
            fs::write(&note, "新标签").unwrap();
            expected.extend([files::display(&extra), files::display(&note)]);
            assert!(
                Profile::acquire(dir.path(), &[extra.clone(), note])
                    .unwrap()
                    .is_none()
            );
        }
        let lock = inbox_lock(dir.path()).unwrap();
        lock.lock().unwrap();
        assert!(primary.messages().unwrap().is_none());
        drop(lock);
        assert_eq!(primary.messages().unwrap().unwrap(), expected);
        assert!(primary.messages().unwrap().is_none());
        assert!(Profile::acquire(dir.path(), &[]).unwrap().is_none());
        assert_eq!(primary.messages().unwrap().unwrap(), Vec::<String>::new());
    }
    #[test]
    fn missing_only_once() {
        let mut s = Session {
            library: "C:/gone".into(),
            paths: vec!["C:/gone/a.md".into(), "C:/another/test.md".into()],
            ..Default::default()
        };
        s.unavailable_library();
        assert_eq!(s.library, "");
        assert_eq!(s.unavailable, "C:/gone");
        assert_eq!(s.paths.len(), 1);
    }
}
