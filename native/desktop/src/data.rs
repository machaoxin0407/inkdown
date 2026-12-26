use super::*;
use inkdown_core::{
    path_key, read,
    workspace::{Entry, Watch},
};

use std::time::Duration;

#[derive(Default)]
pub struct Data {
    pub lib: Option<Library>,
    pub selected: String,
    pub limit_book: Option<PathBuf>,
    pub pending: bool,
    pub workspace: Option<PathBuf>,
    pub target: Option<PathBuf>,
    pub entries: HashMap<PathBuf, Vec<Entry>>,
    pub limits: HashMap<PathBuf, usize>,
    pub all: Vec<PathBuf>,
    pub index_root: Option<PathBuf>,
    pub scan_version: Arc<AtomicU64>,
    pub index_gate: Arc<std::sync::Mutex<()>>,
    pub watch_attempts: u32,
    watch_notice: Option<String>,
    pub indexing: bool,
    pub searching: bool,
    pub watch: Option<Watch>,
    pub changes: HashSet<PathBuf>,
    pub retry: Option<Instant>,
    pub folded: HashSet<usize>,

    pub last_scan: Option<Instant>,
}
impl Desk {
    pub fn init_data(&mut self, w: &mut Window, cx: &mut Cx) {
        if !self.settings.workspace.is_empty() {
            let root = PathBuf::from(&self.settings.workspace);
            if root.is_dir() {
                self.data.workspace = Some(root.clone());
                self.data.target = Some(root);
                self.list_files(cx);
            } else {
                self.settings.workspace.clear();
            }
        }
        if !self.settings.library.is_empty() {
            let p = PathBuf::from(&self.settings.library);
            let id_path = p.join(".inkdown/library.id");
            let wrong_library = !self.settings.library_id.is_empty()
                && fs::read_to_string(&id_path)
                    .is_ok_and(|found| found != self.settings.library_id);
            match p.join(".inkdown/library.db").try_exists() {
                Ok(true) if wrong_library => {
                    self.settings.unavailable_library();
                    self.settings
                        .paths
                        .retain(|f| !Path::new(f).starts_with(&p));
                    self.fail(
                        "原路径已被另一个笔记库使用。请核对后重新选择，未自动关联。",
                        cx,
                    );
                }
                Ok(false) if p.join(".inkdown/library.id").is_file() => {
                    self.fail("笔记库缺少数据库，请从元数据备份恢复到副本", cx)
                }
                Ok(false) => {
                    self.settings.unavailable_library();
                    if let Err(e) = self.profile.store(&self.settings) {
                        self.fail(format!("无法记住失效的笔记库路径：{e}"), cx)
                    }
                }
                Ok(true) => match Library::open(&p) {
                    Ok(lib) => self.set_library(lib),
                    Err(e) => self.fail(format!("笔记库打开失败：{e:#}"), cx),
                },
                Err(e) => self.fail(format!("无法检查笔记库：{e}"), cx),
            }
        }
        self.scan_index(w, cx);
    }
    pub fn note_for(&self, p: &Path) -> Option<&Item> {
        self.data.lib.as_ref()?.identify(p).filter(|n| n.note())
    }
    pub fn current_note(&self) -> Option<&Item> {
        self.note_for(&self.current()?.path)
    }
    pub fn reveal_category(&mut self, id: &str) {
        self.data.selected = id.to_owned();
        self.settings.collapsed.remove(id);
        if let Some(category) = self.data.lib.as_ref().and_then(|l| l.catalog.get(id).ok()) {
            self.settings.collapsed.remove(&category.parent);
        }
    }
    pub fn current_book(&self) -> Option<PathBuf> {
        let lib = self.data.lib.as_ref()?;
        let current = lib.catalog.get(&self.data.selected).ok()?;
        let root = if current.book() {
            current
        } else {
            lib.catalog.get(&current.parent).ok()?
        };
        Some(lib.root.join(&root.path))
    }
    pub fn root_paths(&self) -> Vec<PathBuf> {
        let mut paths = vec![];
        if let Some(ws) = &self.data.workspace {
            paths.push(ws.clone())
        }
        if let Some(lib) = &self.data.lib {
            paths.push(lib.root.clone())
        }
        paths
    }
    pub fn set_library(&mut self, lib: Library) {
        let id = fs::read_to_string(lib.root.join(".inkdown/library.id")).unwrap_or_default();
        if let Some((_, path)) = &mut self.settings.migration {
            if *path == lib.root {
                self.settings.migration_id = id.clone();
            } else if !id.is_empty() && self.settings.migration_id == id && !path.is_dir() {
                *path = lib.root.clone();
            }
        }
        self.settings.attach_library(&lib.root, id);
        self.error = None;
        self.data.pending = lib.pending().unwrap_or(true);
        self.data.selected = lib
            .catalog
            .items
            .iter()
            .find(|n| n.book())
            .map(|n| n.id.clone())
            .unwrap_or_default();
        self.data.limit_book = None;
        self.data.lib = Some(lib);
        self.session_dirty = true;
    }
    pub fn library(&self) -> Result<&Library> {
        self.data.lib.as_ref().context("请先打开笔记库")
    }
    pub fn library_mut(&mut self) -> Result<&mut Library> {
        self.data.lib.as_mut().context("请先打开笔记库")
    }
    pub fn check_clean(&mut self, w: &mut Window, cx: &mut Cx) -> Result<()> {
        for i in 0..self.docs.len() {
            if self.note_for(&self.docs[i].path).is_some() {
                ensure!(!self.docs[i].external, "请先处理外部修改");
                if self.docs[i].dirty {
                    ensure!(self.save_tab(i, false, None, w, cx)?, "请先保存当前笔记");
                }
            }
        }
        Ok(())
    }
    pub fn open_library(
        &mut self,
        path: PathBuf,
        create: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Result<()> {
        self.check_clean(w, cx)?;
        ensure!(!self.data.pending, "请先处理之前的操作");
        if self
            .data
            .lib
            .as_ref()
            .is_none_or(|l| path_key(&l.root) != path_key(&path))
        {
            let lib = if create {
                Library::create(&path)?
            } else {
                Library::open(&path)?
            };
            self.set_library(lib);
        }
        self.select_side(Side::Books, w, cx);
        self.refresh_watcher(cx);
        self.scan_index(w, cx);
        self.layer = None;
        Ok(())
    }
    pub fn switch_workspace(&mut self, path: PathBuf, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let root = workspace::as_directory(&path)?;
        self.settings.workspace = files::display(&root);
        if self.docs.iter().any(|t| t.dirty) {
            self.notify("已保留所有未保存的标签", cx);
        }
        self.data.target = Some(root.clone());
        self.data.workspace = Some(root);
        self.data.limits.clear();
        self.back.clear();
        self.next.clear();
        self.select_side(Side::Files, w, cx);
        self.list_files(cx);
        self.scan_index(w, cx);
        self.refresh_watcher(cx);
        self.session_dirty = true;
        Ok(())
    }
    pub fn list_files(&mut self, cx: &mut Cx) {
        let Some(dir) = self.data.workspace.clone() else {
            return;
        };
        let mut stack = vec![dir];
        let mut entries = HashMap::new();
        while let Some(dir) = stack.pop() {
            match workspace::list(&dir) {
                Ok(items) => {
                    for e in items.iter().filter(|e| {
                        e.folder && self.settings.expanded.contains(&files::display(&e.path))
                    }) {
                        stack.push(e.path.clone())
                    }
                    entries.insert(dir, items);
                }
                Err(e) => self.fail(format!("{}：{e}", dir.display()), cx),
            }
        }
        self.data.entries = entries;
        cx.notify();
    }
    pub fn select_side(&mut self, side: Side, w: &mut Window, cx: &mut Cx) {
        let previous = self.settings.show_library;
        if side == Side::Files || side == Side::Books {
            self.settings.show_library = side == Side::Books
        }
        if side != Side::Books {
            self.data.limit_book = None;
        }
        self.side = side;
        if self.compact {
            self.drawer = true
        } else {
            self.settings.sidebar = true
        }
        self.sidebar_field.update(cx, |f, cx| {
            f.set_placeholder(
                match side {
                    Side::Outline => "过滤标题",
                    Side::Recent => "筛选最近文档",
                    Side::Books => "搜索笔记或标签",
                    Side::Files => "搜索标题或正文",
                },
                w,
                cx,
            );
            f.set_value(String::new(), w, cx)
        });
        self.sidebar_query.clear();
        self.queue_search();
        self.session_dirty = true;
        if self.settings.show_library != previous {
            self.scan_index(w, cx);
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }
    pub fn active_root(&self) -> Option<PathBuf> {
        if self.settings.show_library {
            self.data.lib.as_ref().map(|l| l.root.clone())
        } else {
            self.data.workspace.clone()
        }
    }
    pub fn scan_index(&mut self, w: &mut Window, cx: &mut Cx) {
        self.schedule_scan(false, false, w, cx);
    }
    pub fn schedule_scan(&mut self, incremental: bool, reset: bool, w: &mut Window, cx: &mut Cx) {
        let generation = self.data.scan_version.clone();
        let ticket = generation.fetch_add(1, Ordering::Relaxed) + 1;
        let selected = self.active_root();
        if self.data.index_root != selected {
            self.data.all.clear();
            self.data.last_scan = None;
        }
        self.query_version.fetch_add(1, Ordering::Relaxed);
        self.data.searching = false;
        self.data.index_root = selected.clone();
        let Some(root) = selected else {
            self.data.indexing = false;
            return;
        };
        let paths = if incremental
            && !self.data.indexing
            && self.data.last_scan.is_some()
            && !self.data.changes.is_empty()
            && self
                .data
                .changes
                .iter()
                .all(|p| files::markdown(p) && !p.is_dir())
        {
            Some(self.data.changes.iter().cloned().collect::<Vec<_>>())
        } else {
            None
        };
        self.data.indexing = true;
        let cache = self.profile.root.join("indexes");
        let gate = self.data.index_gate.clone();
        let task = cx.background_spawn(async move {
            let _guard = gate
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let stale = || generation.load(Ordering::Relaxed) != ticket;
            if stale() {
                return Ok(vec![]);
            }
            if reset {
                search::Index::reset(&cache, &root)?;
            }
            let mut index = search::Index::open(&cache, &root)?;
            if let Some(files) = paths {
                index.update(&files)?;
            } else {
                index.scan(stale)?;
            }
            index.paths()
        });
        cx.spawn_in(w, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |s, _, cx| {
                if ticket != s.data.scan_version.load(Ordering::Relaxed) {
                    return;
                }
                s.data.indexing = false;
                match result {
                    Ok(paths) => {
                        s.data.all = paths;
                        s.data.last_scan = Some(Instant::now());
                        if reset {
                            s.notify("已重建搜索索引", cx);
                        }
                    }
                    Err(e) => {
                        s.data.last_scan = None;
                        s.fail(format!("索引失败：{e}。可在更多操作中重建搜索索引。"), cx);
                    }
                }
                s.queue_search();
                cx.notify();
            });
        })
        .detach();
    }
    pub fn queue_search(&mut self) {
        self.query_version.fetch_add(1, Ordering::Relaxed);
        self.data.searching = false;
        self.query_due = None;
        if self.sidebar_query.trim().is_empty() {
            self.hit_list.clear();
            return;
        }
        if matches!(self.side, Side::Files | Side::Books) {
            self.query_due = Some(Instant::now())
        }
    }
    pub fn run_search(&mut self, w: &mut Window, cx: &mut Cx) {
        self.query_due = None;
        let q = self.sidebar_query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let version = self.query_version.clone();
        let ticket = version.fetch_add(1, Ordering::Relaxed) + 1;
        let root = self.active_root();
        let paths = self.data.all.clone();
        let scope = self.data.limit_book.clone();
        let tags = if self.settings.show_library {
            self.data
                .lib
                .iter()
                .flat_map(|l| {
                    l.catalog
                        .items
                        .iter()
                        .filter(|n| n.note() && !n.tags.is_empty())
                        .map(|n| (l.root.join(&n.path), n.tags.join("  #")))
                })
                .collect::<HashMap<_, _>>()
        } else {
            HashMap::new()
        };
        let overlays = self
            .docs
            .iter()
            .filter(|t| t.dirty || root.is_none())
            .map(|t| {
                (
                    if t.named() {
                        t.path.clone()
                    } else {
                        PathBuf::from(&t.name)
                    },
                    t.value(cx),
                )
            })
            .collect::<HashMap<_, _>>();
        let cache = self.profile.root.join("indexes");
        self.data.searching = true;
        let gate = self.data.index_gate.clone();
        let task = cx.background_spawn(async move {
            let _guard = gate
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let cancelled = || version.load(Ordering::Relaxed) != ticket;
            if cancelled() {
                return anyhow::Ok(vec![]);
            }
            let matcher = search::matcher(&q, false)?;
            let mut results = if let Some(dir) = root {
                let index = search::Index::open(&cache, &dir)?;
                index.search_in(&q, false, &overlays, scope.as_deref(), cancelled)?
            } else {
                let mut results = search::Results::default();
                for (path, text) in &overlays {
                    search::find(path, text, &matcher, &mut results, &cancelled)
                }
                results
            };
            let mut titles = vec![];
            let tag_matcher = search::matcher(q.trim_start_matches('#'), false).ok();
            if let Some(re) = tag_matcher {
                for (path, text) in tags {
                    if scope.as_ref().is_none_or(|root| path.starts_with(root))
                        && re.is_match(&text)
                    {
                        titles.push(search::Hit {
                            path,
                            line: 0,
                            byte: 0,
                            excerpt: format!("标签 · #{text}"),
                        });
                        if titles.len() >= 100 {
                            break;
                        }
                    }
                }
            }
            for path in paths.iter().chain(overlays.keys()) {
                if cancelled() {
                    break;
                }
                if scope.as_ref().is_some_and(|dir| !path.starts_with(dir)) {
                    continue;
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if matcher.is_match(&name) && !titles.iter().any(|h: &search::Hit| h.path == *path)
                {
                    titles.push(search::Hit {
                        path: path.clone(),
                        line: 0,
                        byte: 0,
                        excerpt: "文件名匹配".into(),
                    });
                    if titles.len() >= 100 {
                        break;
                    }
                }
            }
            titles.append(&mut results.hits);
            titles.truncate(search::CAP);
            anyhow::Ok(titles)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let res = task.await;
            let _ = weak.update_in(cx, |s, _, cx| {
                if s.query_version.load(Ordering::Relaxed) != ticket {
                    return;
                }
                s.data.searching = false;
                match res {
                    Ok(hits) => {
                        s.hit_list = hits;
                        if let Some(probe) = &s.scenario {
                            probe.search_complete();
                        }
                    }
                    Err(e) => s.fail(e, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn refresh_watcher(&mut self, cx: &mut Cx) {
        self.data.watch = None;
        self.data.changes.clear();
        self.data.retry = None;
        let paths = self
            .docs
            .iter()
            .filter(|d| d.named())
            .map(|d| d.path.clone())
            .collect::<Vec<_>>();
        let roots = self.root_paths();
        if paths.is_empty() && roots.is_empty() {
            self.finish_watch_retry(cx);
            return;
        }
        match Watch::start(&roots, &paths) {
            Ok(watch) => {
                self.data.watch = Some(watch);
                self.finish_watch_retry(cx);
            }
            Err(e) => {
                let delay = 10u64
                    .checked_shl(self.data.watch_attempts.min(3))
                    .unwrap_or(60)
                    .min(60);
                self.data.retry = Some(Instant::now() + Duration::from_secs(delay));
                if self.data.watch_attempts == 0 {
                    self.watch_failure(format!("文件监听不可用，已改为定时检查：{e}"), cx)
                }
                self.data.watch_attempts = self.data.watch_attempts.saturating_add(1);
            }
        }
    }
    fn watch_failure(&mut self, message: String, cx: &mut Cx) {
        // A connectivity warning must never replace an unrelated save error.
        if self.error.is_none() {
            self.data.watch_notice = Some(message.clone());
            self.fail(message, cx);
        }
    }
    fn finish_watch_retry(&mut self, cx: &mut Cx) {
        self.data.watch_attempts = 0;
        if let Some(message) = self.data.watch_notice.take()
            && self.error.as_ref() == Some(&message)
        {
            self.error = None;
            cx.notify();
        }
    }
    pub fn applied_rename(
        &mut self,
        src: &Path,
        dst: &Path,
        trash: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if !trash {
            self.settings.relocate(src, dst);
            for t in &mut self.docs {
                if let Ok(r) = t.path.strip_prefix(src) {
                    t.path = if r.as_os_str().is_empty() {
                        dst.to_owned()
                    } else {
                        dst.join(r)
                    };
                    t.name = t
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    t.stamp = None;
                }
            }
            for v in self.back.iter_mut().chain(&mut self.next) {
                if let Ok(r) = v.path.strip_prefix(src) {
                    v.path = if r.as_os_str().is_empty() {
                        dst.to_owned()
                    } else {
                        dst.join(r)
                    }
                }
            }
        } else {
            for i in (0..self.docs.len()).rev() {
                if self.docs[i].path.starts_with(src) && !self.docs[i].dirty {
                    let _ = self.close(i, false, w, cx);
                }
            }
        }
        self.session_dirty = true;
        self.refresh_watcher(cx);
        self.sync_external(w, cx);
        self.list_files(cx);
        self.scan_index(w, cx);
    }
    pub fn apply_plan(&mut self, plan: Plan, w: &mut Window, cx: &mut Cx) -> Result<()> {
        self.check_clean(w, cx)?;
        ensure!(
            !self
                .docs
                .iter()
                .any(|d| d.dirty && plan.changes.iter().any(|c| c.path == d.path)),
            "请先保存引用文件"
        );
        let root = self.library()?.root.clone();
        let src = root.join(&plan.source);
        let dst = root.join(&plan.destination);
        let action = plan.action.clone();
        let result = self.library_mut()?.execute(plan);
        self.data.pending = self.library()?.pending()?;
        result?;
        if action == "move" || action == "trash" {
            self.applied_rename(&src, &dst, action == "trash", w, cx);
        }
        self.scan_index(w, cx);
        self.notify("笔记库已更新", cx);
        Ok(())
    }
    pub fn note_locations(&self) -> HashMap<String, PathBuf> {
        self.data
            .lib
            .iter()
            .flat_map(|l| {
                l.catalog
                    .items
                    .iter()
                    .chain(&l.catalog.missing)
                    .filter(|n| n.note())
                    .map(|n| (n.id.clone(), l.root.join(&n.path)))
            })
            .collect()
    }
    pub fn relocate_notes(
        &mut self,
        previous: HashMap<String, PathBuf>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let Some(lib) = &self.data.lib else { return };
        let mut moved = false;
        for n in lib.catalog.items.iter().filter(|n| n.note()) {
            let Some(old) = previous.get(&n.id) else {
                continue;
            };
            let dest = lib.root.join(&n.path);
            if old == &dest || old.is_file() && path_key(old) != path_key(&dest) {
                continue;
            }
            self.settings.relocate(old, &dest);
            if self.docs.iter().any(|t| t.path == dest) {
                continue;
            }
            for t in &mut self.docs {
                if t.path == *old {
                    t.path = dest.clone();
                    t.name = dest
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    t.stamp = None;
                    t.external = false;
                    if t.dirty {
                        t.backed = 0;
                        t.last_draft = t.dirty_since;
                    }
                }
            }
            for v in self.back.iter_mut().chain(&mut self.next) {
                if v.path == *old {
                    v.path = dest.clone();
                }
            }
            moved = true;
        }
        if moved {
            self.set_title(w);
            self.graphics.clear();
            self.prepare_graphics(w, cx);
            self.session_dirty = true;
            cx.notify();
        }
    }
    pub fn sync_library(&mut self, w: &mut Window, cx: &mut Cx) -> Result<()> {
        if self.data.pending || self.data.lib.is_none() {
            return Ok(());
        }
        let before = self.note_locations();
        self.data
            .lib
            .as_mut()
            .context("请先打开笔记库")?
            .sync_observed(&self.data.changes)?;
        self.relocate_notes(before, w, cx);
        Ok(())
    }
    pub fn sync_external(&mut self, w: &mut Window, cx: &mut Cx) {
        let mut load = vec![];
        let detached_library = self
            .data
            .lib
            .as_ref()
            .filter(|l| l.verify_location().is_err());
        for (i, t) in self.docs.iter_mut().enumerate() {
            if detached_library.is_some_and(|l| t.path.starts_with(&l.root)) {
                t.external = true;
                t.stamp = None;
                continue;
            }
            if !t.named() {
                continue;
            }
            let stamp = workspace::stamp(&t.path);
            if stamp == t.stamp && !self.data.changes.contains(&t.path) {
                continue;
            }
            t.stamp = stamp;
            if let Ok(d) = read(&t.path) {
                if d.fingerprint == t.fingerprint {
                    if t.external {
                        t.external = false;
                        t.failed = false;
                        cx.notify();
                    }
                    continue;
                }
                if !t.dirty {
                    load.push(i);
                    continue;
                }
            }
            t.external = true;
            cx.notify();
        }
        for i in load {
            if let Err(e) = self.reload(i, w, cx) {
                self.fail(e, cx)
            }
        }
    }
    pub fn poll_data(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(watch) = &self.data.watch {
            match watch.drain() {
                Ok(v) if !v.is_empty() => {
                    self.data.changes.extend(v);
                    self.pending_watch.get_or_insert_with(Instant::now);
                }
                Err(e) => {
                    self.data.retry = Some(Instant::now() + Duration::from_secs(10));
                    self.data.watch_attempts = 1;
                    self.data.watch = None;
                    self.watch_failure(format!("监听中断，稍后自动重试：{e}"), cx);
                }
                _ => {}
            }
        }
        if self
            .query_due
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(250))
            && !self.data.indexing
            && !self.sidebar_field.read(cx).is_composing()
            && !self.docs.iter().any(|t| t.composing(cx))
        {
            self.run_search(w, cx)
        }
        let full = self.last_external.elapsed() > Duration::from_secs(10);
        let changed = self
            .pending_watch
            .is_some_and(|at| at.elapsed() > Duration::from_millis(300));
        let reconnect = self.data.retry.is_some_and(|t| Instant::now() >= t);
        if !full && !changed && !reconnect {
            return;
        }
        if full {
            self.last_external = Instant::now();
        }
        if changed {
            self.pending_watch = None;
        }
        let reconnect = reconnect || self.data.watch.as_ref().is_some_and(Watch::detached);
        let fallback = reconnect || full && self.data.retry.is_some();
        if reconnect {
            // Rebind before enumerating so changes during a scan cannot be lost.
            self.refresh_watcher(cx);
            self.data.changes.extend(
                self.docs
                    .iter()
                    .filter(|t| t.named())
                    .map(|t| t.path.clone()),
            );
        }
        if (changed || fallback)
            && self.data.lib.as_ref().is_some_and(|l| {
                l.root.is_dir()
                    && (fallback
                        || self.data.changes.is_empty()
                        || self.data.changes.iter().any(|p| p.starts_with(&l.root)))
            })
            && let Err(e) = self.sync_library(w, cx)
        {
            self.fail(e, cx)
        }
        self.sync_external(w, cx);
        if changed || fallback {
            if self.data.workspace.as_ref().is_some_and(|p| !p.is_dir()) {
                self.data.entries.clear();
            } else {
                if self.data.target.as_ref().is_some_and(|p| !p.is_dir()) {
                    self.data.target.clone_from(&self.data.workspace);
                }
                self.list_files(cx);
            }
            if let Some(root) = self.active_root() {
                if !root.is_dir()
                    || self.settings.show_library
                        && self
                            .data
                            .lib
                            .as_ref()
                            .is_some_and(|l| l.verify_location().is_err())
                {
                    self.data.scan_version.fetch_add(1, Ordering::Relaxed);
                    self.query_version.fetch_add(1, Ordering::Relaxed);
                    self.query_due = None;
                    self.data.indexing = false;
                    self.data.searching = false;
                    self.data.last_scan = None;
                    self.data.all.clear();
                    self.hit_list.clear();
                } else if fallback
                    || self.data.changes.is_empty()
                    || self.data.changes.iter().any(|p| p.starts_with(&root))
                {
                    self.schedule_scan(!fallback, false, w, cx);
                }
            }
            if self
                .data
                .changes
                .iter()
                .any(|p| workspace::allowed_image(p))
            {
                self.graphics.clear();
                self.prepare_graphics(w, cx)
            }
            self.data.changes.clear();
            cx.notify();
        }
    }
}
