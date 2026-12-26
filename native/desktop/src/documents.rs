use super::*;
use inkdown_core::{now, path_key, read};

pub struct Tab {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub original: String,
    pub bom: bool,
    pub newline: String,
    pub fingerprint: String,
    pub stamp: Option<(u64, u64)>,
    pub editor: Option<Entity<EditorState>>,
    pub mode: Mode,
    pub article: Arc<Article>,
    pub line: usize,
    pub top: usize,
    pub progress: f32,
    pub pinned_heading: Option<usize>,
    pub view_offset: Option<f32>,
    pub cursor: usize,
    pub characters: usize,
    pub dirty: bool,
    pub external: bool,
    pub live: bool,
    pub manual: bool,
    pub failed: bool,
    pub revision: u64,
    pub parsed: Option<u64>,
    pub parsing: bool,
    pub token: Arc<AtomicU64>,
    pub pending_anchor: Option<String>,
    pub scroll_editor: Option<usize>,
    pub last_edit: Instant,
    pub dirty_since: Instant,
    pub backed: u64,
    pub drafting: bool,
    pub last_draft: Instant,
    pub programmatic: Option<gpui_component::input::Rope>,
    pub task_back: Vec<(usize, bool)>,
    pub task_next: Vec<(usize, bool)>,
    pub last_editor_scroll: Option<f64>,
    pub _change: Option<Subscription>,
}
impl Tab {
    pub fn new(path: PathBuf, content: String, mode: Mode) -> Self {
        let large = content.len() >= LARGE;
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "未命名.md".into());
        let characters = content.chars().count();
        let stamp = workspace::stamp(&path);
        Self {
            id: inkdown_core::id(),
            path,
            name,
            original: content,
            bom: false,
            newline: "LF".into(),
            fingerprint: String::new(),
            stamp,
            editor: None,
            mode,
            article: Arc::new(Article::default()),
            line: 0,
            top: 0,
            progress: 0.,
            pinned_heading: None,
            view_offset: None,
            cursor: 0,
            characters,
            dirty: false,
            external: false,
            live: !large,
            manual: large,
            failed: false,
            revision: 0,
            parsed: None,
            parsing: false,
            token: Arc::new(AtomicU64::new(0)),
            pending_anchor: None,
            scroll_editor: None,
            last_edit: Instant::now(),
            dirty_since: Instant::now(),
            backed: 0,
            drafting: false,
            last_draft: Instant::now(),
            programmatic: None,
            task_back: vec![],
            task_next: vec![],
            last_editor_scroll: None,
            _change: None,
        }
    }
    fn from_doc(doc: files::Document, mode: Mode) -> Self {
        let mut tab = Self::new(doc.path.into(), doc.content, mode);
        tab.bom = doc.bom;
        tab.newline = doc.newline;
        tab.fingerprint = doc.fingerprint;
        tab
    }
    pub fn named(&self) -> bool {
        !self.path.as_os_str().is_empty()
    }
    pub fn value(&self, cx: &App) -> String {
        self.editor
            .as_ref()
            .map_or_else(|| self.original.clone(), |e| e.read(cx).text().to_string())
    }
    pub fn composing(&self, cx: &App) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|e| e.read(cx).is_composing())
    }
    pub fn changed(&mut self, cx: &App) {
        self.revision += 1;
        self.token.fetch_add(1, Ordering::Relaxed);
        self.parsing = false;
        if !self.dirty {
            self.dirty_since = Instant::now();
        }
        self.last_edit = Instant::now();
        self.dirty = true;
        if let Some(e) = &self.editor {
            let r = e.read(cx).text();
            if r.len() == self.original.len() {
                self.dirty = *r != self.original;
            }
            self.characters = r.len_chars();
            if !self.manual && r.len() >= LARGE {
                self.manual = true;
                self.live = false;
            }
        }
    }
    pub fn position(&self, cx: &App) -> Position {
        let cursor = self
            .editor
            .as_ref()
            .map_or(self.cursor, |e| e.read(cx).cursor());
        Position {
            path: files::display(&self.path),
            line: self.line as f64,
            cursor,
            editor_line: self
                .editor
                .as_ref()
                .map_or(self.line, |e| e.read(cx).cursor_position().line as usize),
            progress: f64::from(self.progress),
            mode: self.mode,
            updated_at: now(),
            edit: self.mode != Mode::Read,
        }
    }
    pub fn draft(&self, cx: &App) -> Draft {
        Draft {
            version: 2,
            id: self.id.clone(),
            name: self.name.clone(),
            path: files::display(&self.path),
            content: self.value(cx),
            fingerprint: self.fingerprint.clone(),
            bom: self.bom,
            newline: self.newline.clone(),
            position: self.position(cx),
            updated_at: now(),
        }
    }
}
impl Drop for Tab {
    fn drop(&mut self) {
        self.token.fetch_add(1, Ordering::Relaxed);
    }
}
#[derive(Clone)]
pub struct Visit {
    pub id: String,
    pub path: PathBuf,
    pub line: usize,
    pub cursor: usize,
}
#[derive(Default)]
pub struct Find {
    pub hits: Vec<(usize, Range<usize>)>,
    pub selected: usize,
    pub sensitive: bool,
}

impl Desk {
    pub fn current(&self) -> Option<&Tab> {
        self.docs.get(self.active)
    }
    pub fn current_mut(&mut self) -> Option<&mut Tab> {
        self.docs.get_mut(self.active)
    }
    pub fn startup(&mut self, args: Vec<PathBuf>, w: &mut Window, cx: &mut Cx) {
        let mut files = vec![];
        for p in args {
            if p.is_dir() {
                self.settings.workspace = files::display(&p);
                self.side = Side::Files;
                self.settings.show_library = false;
            } else {
                files.push(p)
            }
        }
        self.init_data(w, cx);
        let restored = files.is_empty();
        if restored {
            files.extend(self.settings.paths.iter().map(PathBuf::from));
        }
        for p in files {
            if restored && !p.is_file() {
                continue;
            }
            match self.load(&p, None) {
                Ok(i) => self.active = i,
                Err(e) => self.fail(e, cx),
            }
        }
        if restored
            && let Some(i) = self
                .docs
                .iter()
                .position(|t| files::display(&t.path) == self.settings.active_path)
        {
            self.active = i;
        }
        if self.docs.is_empty()
            && self.settings.workspace.is_empty()
            && self.settings.library.is_empty()
        {
            let mut tab = Tab::new(PathBuf::new(), WELCOME.to_owned(), Mode::Read);
            tab.name = "欢迎使用.md".to_string();
            self.docs.push(tab);
        }
        self.show_active(w, cx);
        self.refresh_watcher(cx);
        self.check_recovery(cx);
    }
    pub fn load(&mut self, path: &Path, mode: Option<Mode>) -> Result<usize> {
        let path = inkdown_core::clean_path(&inkdown_core::canonical(path)?);
        let key = path_key(&path);
        if let Some(i) = self
            .docs
            .iter()
            .position(|t| t.named() && path_key(&t.path) == key)
        {
            return Ok(i);
        }
        ensure!(
            !path.components().any(|c| c.as_os_str() == ".inkdown"),
            "请通过回收站恢复此笔记"
        );
        let doc = read(&path)?;
        let saved = self
            .settings
            .positions
            .iter()
            .find(|p| p.path.eq_ignore_ascii_case(&doc.path));
        let mut tab = Tab::from_doc(doc, mode.or(saved.map(|p| p.mode)).unwrap_or_default());
        if let Some(pos) = saved {
            tab.cursor = pos.cursor;
            tab.line = pos.line as usize;
        }
        self.settings.remember(&files::display(&tab.path), false);
        self.docs.push(tab);
        Ok(self.docs.len() - 1)
    }
    pub fn open(&mut self, path: &Path, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let i = self.load(path, None)?;
        self.select(i, true, w, cx);
        self.refresh_watcher(cx);
        Ok(())
    }
    pub fn new_doc(&mut self, w: &mut Window, cx: &mut Cx) {
        let mut t = Tab::new(PathBuf::new(), String::new(), Mode::Edit);
        let mut n = 1;
        while self.docs.iter().any(|v| v.name == t.name) {
            n += 1;
            t.name = format!("未命名 {n}.md");
        }
        self.docs.push(t);
        self.select(self.docs.len() - 1, true, w, cx);
    }
    fn visit(&self, cx: &App) -> Option<Visit> {
        self.current().map(|t| Visit {
            id: t.id.clone(),
            path: t.path.clone(),
            line: t.line,
            cursor: t.position(cx).cursor,
        })
    }
    pub fn record(&mut self, cx: &App) {
        if let Some(v) = self.visit(cx) {
            self.back.push(v);
            self.next.clear();
        }
        if self.back.len() > 100 {
            self.back.remove(0);
        }
    }
    pub fn navigate(&mut self, forward: bool, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let current = self.visit(cx);
        while let Some(visit) = if forward {
            self.next.pop()
        } else {
            self.back.pop()
        } {
            let i = if let Some(i) = self.docs.iter().position(|d| d.id == visit.id) {
                i
            } else if visit.path.is_file() {
                self.load(&visit.path, None)?
            } else {
                continue;
            };
            if let Some(pos) = current {
                if forward {
                    self.back.push(pos)
                } else {
                    self.next.push(pos)
                }
            }
            self.docs[i].line = visit.line;
            self.docs[i].cursor = visit.cursor;
            self.select(i, false, w, cx);
            if let Some(e) = &self.docs[i].editor {
                let p = e
                    .read(cx)
                    .text()
                    .to_string()
                    .floor_char_boundary(visit.cursor);
                e.update(cx, |state, cx| state.set_selected_range(p..p, cx));
            }
            break;
        }
        Ok(())
    }
    pub fn select(&mut self, i: usize, record: bool, w: &mut Window, cx: &mut Cx) {
        if i >= self.docs.len() {
            return;
        }
        if self.active != i && record {
            self.record(cx);
        }
        if self.active != i
            && let Some(tab) = self.current_mut()
        {
            tab.token.fetch_add(1, Ordering::Relaxed);
            tab.parsing = false;
        }
        self.active = i;
        self.drawer = false;
        self.layer = None;
        self.find = None;
        self.show_active(w, cx);
    }
    pub fn show_active(&mut self, w: &mut Window, cx: &mut Cx) {
        self.session_dirty = true;
        self.data.folded.clear();
        if let Some(t) = self.current() {
            self.settings.remember(&files::display(&t.path), false);
            if let Some(n) = self.current_note() {
                let parent = if n.note() {
                    n.parent.clone()
                } else {
                    n.id.clone()
                };
                self.reveal_category(&parent);
            }
            self.reflow(false);
            if self.docs[self.active].mode != Mode::Read {
                self.ensure_editor(self.active, true, w, cx);
            } else {
                w.focus(&self.focus, cx);
            }
            if self.docs[self.active].parsed != Some(self.docs[self.active].revision)
                && (self.docs[self.active].live || self.docs[self.active].parsed.is_none())
            {
                self.parse_active(w, cx);
            } else {
                self.prepare_graphics(w, cx);
            }
        } else {
            self.page_scroll.reset(0);
            w.focus(&self.focus, cx);
        }
        self.set_title(w);
        cx.notify()
    }
    pub fn set_title(&mut self, w: &mut Window) {
        let label = self
            .current()
            .map(|t| format!("{}{} — ", if t.dirty { "● " } else { "" }, t.name))
            .unwrap_or_default();
        let label = format!("{label}墨页 · Inkdown");
        if self.header_title != label {
            w.set_window_title(&label);
            self.header_title = label
        }
    }
    pub fn ensure_editor(&mut self, i: usize, focus: bool, w: &mut Window, cx: &mut Cx) {
        if self.docs[i].editor.is_none() {
            let t = &mut self.docs[i];
            let id = t.id.clone();
            let p = t
                .original
                .floor_char_boundary(t.cursor.min(t.original.len()));
            let e = cx.new(|cx| {
                let input = EditorState::new(w, cx)
                    .default_value(t.original.clone())
                    .line_number(true)
                    .soft_wrap(t.original.len() < LARGE)
                    .smart_indent(false)
                    .searchable(true)
                    .replaceable(true);
                if t.original.len() < 256 * 1024 {
                    input.language("markdown")
                } else {
                    input
                }
            });
            if p > 0 {
                e.update(cx, |editor, cx| editor.set_selected_range(p..p, cx));
            }
            t._change = Some(
                cx.subscribe_in(&e, w, move |s, _, event: &InputEvent, w, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    if let Some(index) = s.docs.iter().position(|t| t.id == id) {
                        let tab = &mut s.docs[index];
                        if let Some(expected) = tab.programmatic.take()
                            && tab
                                .editor
                                .as_ref()
                                .is_some_and(|ed| ed.read(cx).text() == &expected)
                        {
                            return;
                        }
                        tab.task_back.clear();
                        tab.task_next.clear();
                        s.mark_edited(index, w, cx);
                    }
                }),
            );
            t.editor = Some(e);
        }
        if focus && let Some(e) = &self.docs[i].editor {
            e.update(cx, |ed, cx| ed.focus(w, cx));
        }
    }
    pub fn mark_edited(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        self.scroll_clock.touch();
        self.docs[i].changed(cx);
        if !self.docs[i].dirty {
            self.docs[i].backed = self.docs[i].revision;
            let _ = self.profile.clear_draft(&self.docs[i].id);
        }
        self.set_title(w);
        self.queue_search();
        cx.notify();
    }
    pub fn mode(&mut self, mode: Mode, w: &mut Window, cx: &mut Cx) {
        if self.current().is_none() {
            return;
        }
        self.find = None;
        let i = self.active;
        let t = &mut self.docs[i];
        if t.mode == Mode::Read && mode != Mode::Read && t.line > 0 {
            t.scroll_editor = Some(t.line);
        }
        if mode == Mode::Read
            && let Some(ed) = &t.editor
            && ed.read(cx).search_session().open
        {
            ed.update(cx, |v, cx| v.close_search(cx));
        }
        t.mode = mode;
        self.reflow(true);
        if mode != Mode::Read {
            self.ensure_editor(i, true, w, cx)
        } else {
            w.focus(&self.focus, cx)
        }
        if mode != Mode::Edit
            && self.docs[i].parsed != Some(self.docs[i].revision)
            && (self.docs[i].live || self.docs[i].parsed.is_none())
        {
            self.parse_active(w, cx);
        }
        self.session_dirty = true;
        cx.notify()
    }
    pub fn reflow(&mut self, keep_top: bool) {
        let Some(t) = self.docs.get_mut(self.active) else {
            return;
        };
        let n = t.article.blocks.len();
        if !keep_top {
            t.top = t.article.block_for_line(t.line)
        }
        t.top = t.top.min(n.saturating_sub(1));
        t.view_offset = None;
        self.page_scroll.reset_with_uniform_height(n, px(50.));
        if n > 0 {
            self.page_scroll.scroll_to(ListOffset {
                item_ix: t.top,
                offset_in_item: px(0.),
            })
        }
    }
    pub fn parse_active(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current_mut() else { return };
        if t.composing(cx) {
            return;
        }
        let revision = t.revision;
        let token = t.token.clone();
        let ticket = token.fetch_add(1, Ordering::Relaxed) + 1;
        let id = t.id.clone();
        let text = t.value(cx);
        t.parsing = true;
        let task = cx.background_spawn(async move {
            inkdown_markdown::parse_until(&text, || token.load(Ordering::Relaxed) != ticket)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let Some(article) = task.await else { return };
            let _ = weak.update_in(cx, |s, w, cx| {
                let Some(t) = s.current_mut() else { return };
                if t.id != id || t.revision != revision || t.token.load(Ordering::Relaxed) != ticket
                {
                    return;
                }
                t.article = Arc::new(article);
                t.parsed = Some(revision);
                t.parsing = false;
                if let Some(anchor) = t.pending_anchor.take() {
                    t.line = t
                        .article
                        .headings
                        .iter()
                        .find(|h| h.slug == anchor)
                        .map(|h| t.article.blocks[h.block].line)
                        .unwrap_or(0);
                }
                if let Some(probe) = &s.scenario {
                    probe.parsing_complete();
                }
                s.reflow(false);
                s.update_find(w, cx);
                s.prepare_graphics(w, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn go_block(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current_mut() else { return };
        let Some(b) = t.article.blocks.get(i) else {
            return;
        };
        t.line = b.line;
        t.top = i;
        t.pinned_heading = Some(i);
        t.view_offset = None;
        if t.mode != Mode::Read {
            let p = b.start;
            if let Some(ed) = &t.editor {
                ed.update(cx, |v, cx| {
                    let p = p.min(v.text().len());
                    v.set_selected_range(p..p, cx);
                    v.focus(w, cx);
                });
            }
        }
        self.page_scroll.scroll_to(ListOffset {
            item_ix: i,
            offset_in_item: px(0.),
        });
        self.drawer = false;
        self.session_dirty = true;
        cx.notify()
    }
    pub fn update_find(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(f) = &mut self.find else { return };
        let Some(t) = self.docs.get(self.active) else {
            return;
        };
        let q = self.find_field.read(cx).value();
        f.selected = 0;
        f.hits = t.article.search(&q, f.sensitive, 5000);
        self.select_hit(w, cx);
    }
    pub fn select_hit(&mut self, _w: &mut Window, cx: &mut Cx) {
        if let Some(f) = &self.find
            && let Some((i, _)) = f.hits.get(f.selected)
        {
            self.page_scroll.scroll_to_reveal_item(*i);
        }
        cx.notify()
    }
    pub fn replace(
        &mut self,
        range: Option<Range<usize>>,
        value: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.replace_at(self.active, range, value, w, cx);
    }
    pub fn replace_at(
        &mut self,
        i: usize,
        range: Option<Range<usize>>,
        value: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if i >= self.docs.len() {
            return;
        }
        self.ensure_editor(i, false, w, cx);
        let ed = self.docs[i].editor.as_ref().unwrap();
        ed.update(cx, |ed, cx| {
            if let Some(r) = range {
                ed.set_selected_range(r, cx);
            }
            ed.replace(value, w, cx);
        });
        self.docs[i].programmatic = Some(ed.read(cx).text().clone());
        self.mark_edited(i, w, cx)
    }
    pub fn set_task(
        &mut self,
        offset: usize,
        yes: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Result<()> {
        let t = self.current().context("没有打开的文档")?;
        let text = t.value(cx);
        ensure!(
            matches!(text.get(offset..offset + 3), Some("[ ]" | "[x]" | "[X]")),
            "原文已更改，请刷新预览"
        );
        self.replace(
            Some(offset + 1..offset + 2),
            if yes { "x" } else { " " }.into(),
            w,
            cx,
        );
        self.parse_active(w, cx);
        Ok(())
    }
}

impl Desk {
    pub fn persist(&mut self, w: &Window, cx: &App) -> Result<()> {
        self.settings.paths = self
            .docs
            .iter()
            .filter(|t| t.named())
            .map(|t| files::display(&t.path))
            .collect();
        self.settings.active_path = self
            .current()
            .map(|t| files::display(&t.path))
            .unwrap_or_default();
        self.settings.maximized = w.is_maximized();
        if !w.is_maximized() {
            let size = w.viewport_size();
            self.settings.window_size = [size.width.into(), size.height.into()];
        }
        for t in &self.docs {
            self.settings.remember_position(t.position(cx))
        }
        self.profile.store(&self.settings)
    }
    pub fn request_quit(&mut self, w: &mut Window, cx: &mut Cx) -> bool {
        if self.closing {
            return true;
        }
        if self.active_task.is_some() {
            self.fail("请等待当前操作完成后再退出", cx);
            return false;
        }
        if let Some(i) = self.docs.iter().position(|t| t.dirty) {
            self.select(i, false, w, cx);
            w.focus(&self.focus, cx);
            self.layer = Some(Layer::Close {
                index: i,
                exit: true,
            });
            cx.notify();
            return false;
        }
        if let Err(e) = self.persist(w, cx) {
            self.fail(e, cx);
            return false;
        }
        self.closing = true;
        true
    }
    pub fn close(&mut self, i: usize, discard: bool, w: &mut Window, cx: &mut Cx) -> Result<()> {
        if i >= self.docs.len() {
            return Ok(());
        }
        if self.docs[i].dirty && !discard {
            self.select(i, false, w, cx);
            w.focus(&self.focus, cx);
            self.layer = Some(Layer::Close {
                index: i,
                exit: false,
            });
            cx.notify();
            return Ok(());
        }
        self.profile.clear_draft(&self.docs[i].id)?;
        let t = self.docs.remove(i);
        self.settings.remember_position(t.position(cx));
        self.settings.remember(&files::display(&t.path), true);
        let previous = self.active;
        if i < self.active {
            self.active -= 1
        }
        self.active = self.active.min(self.docs.len().saturating_sub(1));
        if i == previous {
            self.find = None;
            self.show_active(w, cx);
        }
        self.refresh_watcher(cx);
        self.session_dirty = true;
        cx.notify();
        Ok(())
    }
    pub fn save_tab(
        &mut self,
        i: usize,
        as_new: bool,
        explicit: Option<&str>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Result<bool> {
        let Some(t) = self.docs.get(i) else {
            return Ok(false);
        };
        ensure!(!t.composing(cx), "请先完成当前输入法组合");
        if t.dirty {
            self.profile.save_draft(&t.draft(cx))?;
            self.docs[i].backed = self.docs[i].revision;
        }
        let t = &self.docs[i];
        let mut path = t.path.clone();
        let mut expected = explicit
            .map(str::to_string)
            .or_else(|| (!t.fingerprint.is_empty()).then(|| t.fingerprint.clone()));
        if as_new || !t.named() {
            let Some(dest) = rfd::FileDialog::new()
                .set_title("保存 Markdown 文档")
                .set_file_name(&t.name)
                .add_filter("Markdown", &["md", "markdown", "mdown"])
                .save_file()
            else {
                return Ok(false);
            };
            path = dest;
            if path.extension().is_none() {
                path.set_extension("md");
            }
            ensure!(
                !self
                    .docs
                    .iter()
                    .enumerate()
                    .any(|(j, d)| i != j && d.named() && path_key(&d.path) == path_key(&path)),
                "该文档已在其他标签打开"
            );
            if path_key(&path) != path_key(&t.path) {
                expected = if path.exists() {
                    Some(read(&path)?.fingerprint)
                } else {
                    None
                };
            }
        }
        let dir = inkdown_core::canonical(path.parent().context("无效保存目录")?)?;
        let path = inkdown_core::clean_path(&dir.join(path.file_name().context("无效文件名")?));
        let text = t.value(cx);
        let note = self
            .data
            .lib
            .as_ref()
            .and_then(|lib| lib.identify(&path))
            .map(|n| n.id.clone());
        let result =
            if let (Some(lib), Some(id), Some(version)) = (&mut self.data.lib, note, &expected) {
                lib.save_note(&id, version, &text)
            } else {
                inkdown_core::save(&path, &text, expected.as_deref(), t.bom, &t.newline)
            };
        match result {
            Ok(d) => {
                let t = &mut self.docs[i];
                let same_file = t.path == path;
                t.original = d.content;
                t.fingerprint = d.fingerprint;
                t.path = path;
                t.name = t.path.file_name().unwrap().to_string_lossy().into_owned();
                t.stamp = workspace::stamp(&t.path);
                t.dirty = false;
                t.external = false;
                t.failed = false;
                t.backed = t.revision;
                self.profile.clear_draft(&t.id)?;
                self.settings.remember(&files::display(&t.path), false);
                self.session_dirty = true;
                if !same_file {
                    self.refresh_watcher(cx);
                    self.graphics.clear();
                    self.prepare_graphics(w, cx);
                }
                self.pending_watch = Some(Instant::now());
                self.set_title(w);
                cx.notify();
                Ok(true)
            }
            Err(e) => {
                self.docs[i].failed = true;
                if e.to_string().contains("CONFLICT") {
                    self.docs[i].external = true;
                    if self.layer.is_none() && i == self.active {
                        self.compare(i, w, cx)?;
                    }
                    return Err(anyhow!("磁盘版本已变化。编辑与草稿已保留，请比较版本。"));
                }
                Err(e)
            }
        }
    }
    pub fn compare(&mut self, i: usize, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let t = self.docs.get(i).context("文档已关闭")?;
        let disk = if t.path.try_exists()? {
            Some(read(&t.path)?)
        } else {
            None
        };
        let text = t.value(cx);
        let before = disk.as_ref().map_or("", |d| &d.content);
        let changes = workspace::diff(before, &text);
        let fingerprint = disk.as_ref().map(|d| d.fingerprint.clone());
        let before = disk.map_or_else(|| "原文件已被删除或移动".into(), |d| d.content);
        let mut editor = |text: String, cx: &mut Cx| {
            let wrap = text.len() < LARGE;
            cx.new(|cx| {
                EditorState::new(w, cx)
                    .default_value(text)
                    .line_number(true)
                    .soft_wrap(wrap)
                    .replaceable(false)
                    .searchable(true)
            })
        };
        let left = editor(before, cx);
        let right = editor(text, cx);
        w.focus(&self.focus, cx);
        self.layer = Some(Layer::Conflict {
            index: i,
            fingerprint,
            changes,
            left,
            right,
        });
        cx.notify();
        Ok(())
    }
    pub fn reload(&mut self, i: usize, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let t = self.docs.get(i).context("文档已关闭")?;
        let mut updated = Tab::from_doc(read(&t.path)?, t.mode);
        updated.line = t.line;
        updated.cursor = t.position(cx).cursor;
        self.profile.clear_draft(&t.id)?;
        self.docs[i] = updated;
        if i == self.active {
            self.show_active(w, cx);
        }
        Ok(())
    }
    pub fn check_recovery(&mut self, cx: &mut Cx) {
        match self.profile.drafts() {
            Ok((mut drafts, warnings)) => {
                drafts.retain(|d| !self.docs.iter().any(|t| t.id == d.id));
                if !warnings.is_empty() {
                    self.fail(warnings.join("\n"), cx);
                }
                if !drafts.is_empty() {
                    self.layer = Some(Layer::Recovery(drafts));
                    cx.notify();
                }
            }
            Err(e) => self.fail(e, cx),
        }
    }
    pub fn restore_draft(&mut self, id: &str, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let mut drafts = self.profile.drafts()?.0;
        let mut d = drafts.remove(
            drafts
                .iter()
                .position(|d| d.id == id)
                .context("找不到草稿")?,
        );
        self.settings.resolve_draft(&mut d);
        let mut t = if !d.path.is_empty() && Path::new(&d.path).is_file() {
            match read(Path::new(&d.path)) {
                Ok(disk) => Tab::from_doc(disk, Mode::Split),
                Err(e) => {
                    self.fail(
                        format!("原文件无法读取，已作为副本恢复草稿，请另存。{e}"),
                        cx,
                    );
                    Tab::new(PathBuf::new(), String::new(), Mode::Split)
                }
            }
        } else {
            Tab::new(PathBuf::new(), String::new(), Mode::Split)
        };
        t.bom = d.bom;
        t.newline = d.newline;
        t.name = d.name;
        t.id = d.id;
        t.line = d.position.line as usize;
        t.external = t.named() && t.fingerprint != d.fingerprint;
        if t.external {
            t.fingerprint = d.fingerprint;
        }
        let i = if let Some(i) = self
            .docs
            .iter()
            .position(|e| t.named() && path_key(&t.path) == path_key(&e.path))
        {
            ensure!(!self.docs[i].dirty, "请先保存此文档当前修改");
            self.docs[i] = t;
            i
        } else {
            self.docs.push(t);
            self.docs.len() - 1
        };
        self.ensure_editor(i, false, w, cx);
        let p = d
            .content
            .floor_char_boundary(d.position.cursor.min(d.content.len()));
        self.docs[i].editor.as_ref().unwrap().update(cx, |e, cx| {
            e.set_value(d.content, w, cx);
            e.set_selected_range(p..p, cx);
        });
        self.docs[i].changed(cx);
        if !self.docs[i].dirty && self.docs[i].named() {
            self.profile.clear_draft(&self.docs[i].id)?;
        }
        self.select(i, false, w, cx);
        self.refresh_watcher(cx);
        Ok(())
    }
    pub fn poll_docs(&mut self, w: &mut Window, cx: &mut Cx) {
        let mut autosave = vec![];
        let mut warnings = vec![];
        let mut parse = false;
        if let Some(t) = self.docs.get_mut(self.active) {
            if !t.parsing
                && t.parsed != Some(t.revision)
                && t.live
                && t.last_edit.elapsed() > Duration::from_millis(220)
                && (t.mode != Mode::Edit || self.side == Side::Outline)
            {
                parse = true
            }
            if t.mode != Mode::Edit && !t.article.blocks.is_empty() {
                let top = self
                    .page_scroll
                    .logical_scroll_top()
                    .item_ix
                    .min(t.article.blocks.len() - 1);
                let y = f32::from(-self.page_scroll.scroll_px_offset_for_scrollbar().y).max(0.);
                let limit = f32::from(self.page_scroll.max_offset_for_scrollbar().y);
                let progress = if y < 0.5 || limit < 0.5 {
                    0.
                } else if y >= limit - 1. {
                    1.
                } else {
                    y / limit
                };
                if progress < 1.
                    && t.view_offset.is_some_and(|p| (p - y).abs() > 1.)
                    && t.pinned_heading != Some(top)
                {
                    t.pinned_heading = None;
                }
                t.view_offset = Some(y);
                if top != t.top || (progress * 100.).round() != (t.progress * 100.).round() {
                    t.progress = progress;
                    t.top = top;
                    t.line = t
                        .article
                        .blocks
                        .get(t.pinned_heading.unwrap_or(top))
                        .map_or(0, |b| b.line);
                    self.session_dirty = true;
                    cx.notify();
                }
            }
            if let Some(e) = &t.editor
                && t.mode != Mode::Read
            {
                let v = e.read(cx);
                let cursor = v.cursor();
                if cursor != t.cursor {
                    t.cursor = cursor;
                    self.session_dirty = true;
                }
                let scroll = v.scroll_y_f64();
                if let Some(line) = t.scroll_editor.take() {
                    e.update(cx, |v, cx| {
                        v.set_cursor_position(
                            gpui_component::input::Position::new(line as u32, 0),
                            w,
                            cx,
                        )
                    });
                } else if let Some(range) = v.visible_row_range()
                    && t.last_editor_scroll != Some(scroll)
                {
                    if t.last_editor_scroll.is_some() || t.mode == Mode::Edit {
                        t.line = range.start;
                        if t.mode == Mode::Split && t.parsed == Some(t.revision) {
                            let index = t.article.block_for_line(t.line);
                            if t.top != index {
                                t.top = index;
                                t.pinned_heading = None;
                                self.page_scroll.scroll_to(ListOffset {
                                    item_ix: index,
                                    offset_in_item: px(0.),
                                });
                            }
                        }
                        self.session_dirty = true;
                        cx.notify();
                    }
                    t.last_editor_scroll = Some(scroll);
                }
            }
        }
        if parse {
            self.parse_active(w, cx)
        }
        for (i, t) in self.docs.iter_mut().enumerate() {
            if !t.dirty || t.composing(cx) {
                continue;
            }
            if t.backed != t.revision
                && !t.drafting
                && t.last_draft.elapsed() >= Duration::from_millis(1000)
                && (t.last_edit.elapsed() >= Duration::from_millis(700)
                    || t.last_draft.elapsed() > Duration::from_secs(5))
            {
                let id = t.id.clone();
                let token = t.token.clone();
                let revision = t.revision;
                let saved_path = t.path.clone();
                let draft = t.draft(cx);
                let root = self.profile.root.clone();
                // Keep a single in-flight write per tab, including during long input.
                t.drafting = true;
                let write = cx.background_spawn(async move { draft.prepare(&root) });
                cx.spawn_in(w, async move |weak, cx| {
                    let result = write.await;
                    let _ = weak.update_in(cx, |s, _, cx| {
                        let Some(tab) = s
                            .docs
                            .iter_mut()
                            .find(|t| t.id == id && Arc::ptr_eq(&token, &t.token))
                        else {
                            return;
                        };
                        tab.drafting = false;
                        if tab.path == saved_path && tab.dirty && tab.backed < revision {
                            match result.and_then(|file| file.commit(&s.profile.root)) {
                                Ok(()) => tab.backed = revision,
                                Err(e) => {
                                    let msg = format!("{} 草稿写入失败：{e}", tab.name);
                                    s.fail(msg, cx);
                                }
                            }
                        }
                    });
                })
                .detach();
                t.last_draft = Instant::now();
            }
            if !t.external
                && !t.failed
                && !self.data.pending
                && self.active_task.is_none()
                && !matches!(&self.layer, Some(Layer::Conflict{index,..}|Layer::Close{index,..}) if *index==i)
                && !(i == self.active && matches!(self.layer, Some(Layer::Export(_))))
                && (t.last_edit.elapsed() >= Duration::from_secs(2)
                    || t.dirty_since.elapsed() >= Duration::from_secs(10))
                && self
                    .data
                    .lib
                    .as_ref()
                    .is_some_and(|l| l.identify(&t.path).is_some())
            {
                autosave.push(i);
            }
        }
        for i in autosave {
            if let Err(e) = self.save_tab(i, false, None, w, cx) {
                self.docs[i].failed = true;
                warnings.push(format!("笔记自动保存失败：{e}"))
            }
        }
        if !warnings.is_empty() {
            self.fail(warnings.join(" · "), cx);
        }
    }
}
