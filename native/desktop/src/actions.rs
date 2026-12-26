//! Keyboard and toolbar commands share dispatch and focus restoration.
mod attachments;
mod catalog;
mod forms;
use super::*;
use Cmd::*;
use gpui_component::input::{Redo as RedoAction, Undo as UndoAction};
use inkdown_core::path_key;
use rfd::FileDialog;

impl Desk {
    pub fn act(&mut self, cmd: Cmd, w: &mut Window, cx: &mut Cx) {
        if let Err(e) = self.perform(cmd, w, cx) {
            self.fail(format!("{e:#}"), cx)
        }
        cx.notify();
    }
    pub fn on_key(&mut self, ev: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let k = &ev.keystroke;
        let key = k.key.to_ascii_lowercase();
        let key = key.as_str();
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let shift = k.modifiers.shift;
        let mut cmd = None;
        if self.layer.is_none()
            && !ctrl
            && matches!(key, "left" | "right")
            && (self.split_focus.is_focused(w) || self.rail_focus.is_focused(w))
        {
            let step = if key == "left" { -1. } else { 1. };
            if self.split_focus.is_focused(w) {
                self.settings.ratio += step * 0.025
            } else {
                self.settings.side_width += step * 12.;
            }
            self.settings.bounds();
            self.reflow(true);
            self.session_dirty = true;
            cx.stop_propagation();
            w.prevent_default();
            cx.notify();
            return;
        }
        if self.current().is_some_and(|t| t.composing(cx))
            || self.sidebar_field.read(cx).is_composing()
            || self.find_field.read(cx).is_composing()
        {
            return;
        }
        if key == "escape"
            && self.layer.is_none()
            && self.current().is_some_and(|t| {
                t.mode != crate::Mode::Read
                    && t.editor
                        .as_ref()
                        .is_some_and(|e| e.read(cx).search_session().open)
            })
        {
            return;
        }
        if self.layer.is_some() {
            match key {
                "escape" if !self.field.read(cx).is_composing() => cmd = Some(Cancel),
                "enter"
                    if matches!(
                        self.layer,
                        Some(Layer::Confirm { .. } | Layer::Picker(Picker { filter: false, .. }))
                    ) =>
                {
                    cmd = Some(Submit)
                }
                "down" | "up" if !self.field.read(cx).is_composing() => {
                    if let Some(Layer::Picker(p)) = &mut self.layer {
                        let total = p.visible(&self.field.read(cx).value()).len();
                        p.cursor = if key == "down" {
                            (p.cursor + 1).min(total.saturating_sub(1))
                        } else {
                            p.cursor.saturating_sub(1)
                        };
                        p.scroll.scroll_to_item(p.cursor);
                        cx.stop_propagation();
                        w.prevent_default();
                        cx.notify();
                        return;
                    }
                }
                _ => {}
            }
        } else if ctrl {
            cmd = match (key, shift) {
                ("o", false) => Some(PickFiles),
                ("o", true) => Some(Folder),
                ("p", false) => Some(Quick),
                ("p", true) => Some(Pdf),
                ("n", _) => Some(if self.settings.show_library {
                    New
                } else {
                    NewTab
                }),
                ("s", v) => Some(Save(v)),
                ("w", _) => Some(Close(self.active)),
                ("e", _) => Some(Mode(
                    if self.current().is_some_and(|t| t.mode == crate::Mode::Read) {
                        crate::Mode::Edit
                    } else {
                        crate::Mode::Read
                    },
                )),
                ("h", _) => Some(FindReplace),
                ("f", false) => Some(Find),
                ("f", true) => Some(Search),
                ("b", _) => Some(ToggleSide),
                ("1", _) => Some(Mode(crate::Mode::Read)),
                ("2", _) => Some(Mode(crate::Mode::Edit)),
                ("3", _) => Some(Mode(crate::Mode::Split)),
                ("t", true) => Some(RecentClosed),
                ("t", false) => Some(NewTab),
                ("=" | "+", _) => Some(Zoom(10)),
                ("-" | "_", _) => Some(Zoom(-10)),
                ("0", _) => Some(Zoom(0)),
                (",", _) => Some(Preferences),
                ("tab", _) if !self.docs.is_empty() => Some(ChooseTab(
                    (self.active + if shift { self.docs.len() - 1 } else { 1 }) % self.docs.len(),
                )),
                ("z" | "y", _)
                    if self.current().is_some_and(|t| t.mode == crate::Mode::Read)
                        && self.focus.is_focused(w) =>
                {
                    Some(Undo(shift || key == "y"))
                }
                _ => None,
            }
        } else if k.modifiers.alt {
            cmd = match key {
                "left" => Some(Navigate(false)),
                "right" => Some(Navigate(true)),
                _ => None,
            };
        } else if key == "escape" && !self.current().is_some_and(|t| t.composing(cx)) {
            cmd = Some(Cancel)
        } else if key == "f5" {
            cmd = Some(Refresh)
        } else if self.current().is_some_and(|d| d.mode == crate::Mode::Read)
            && self.focus.is_focused(w)
        {
            match key {
                "home" => cmd = Some(Goto(0)),
                "end" => {
                    if let Some(t) = self.current_mut() {
                        t.pinned_heading = None;
                    }
                    self.page_scroll.scroll_to_end();
                    cx.notify();
                }
                "up" | "down" | "pageup" | "pagedown" | "space" => {
                    let magnitude = if matches!(key, "up" | "down") {
                        50.
                    } else {
                        f32::from(w.viewport_size().height) * 0.68
                    };
                    if let Some(t) = self.current_mut() {
                        t.pinned_heading = None;
                    }
                    self.page_scroll
                        .scroll_by(px(if matches!(key, "up" | "pageup") || shift {
                            -magnitude
                        } else {
                            magnitude
                        }));
                    cx.notify();
                }
                _ => {}
            }
        }
        if let Some(cmd) = cmd {
            cx.stop_propagation();
            w.prevent_default();
            self.act(cmd, w, cx);
        }
    }
    pub fn perform(&mut self, cmd: Cmd, w: &mut Window, cx: &mut Cx) -> Result<()> {
        if self.active_task.is_some() {
            return Ok(());
        }
        let i = self.active;
        match cmd {
            Cancel => {
                if self.layer.take().is_none() && self.find.take().is_none() {
                    self.drawer = false;
                    self.error = None;
                }
                self.restore_focus(w, cx)
            }
            Clear => {
                self.msg = None;
                self.error = None;
            }
            Section(side) => self.select_side(side, w, cx),
            ToggleSide => {
                if self.compact {
                    self.drawer = !self.drawer
                } else {
                    self.settings.sidebar = !self.settings.sidebar
                }
                self.session_dirty = true;
                self.reflow(true);
            }
            Theme => {
                self.settings.theme = match self.settings.theme {
                    ModeTheme::System => ModeTheme::Light,
                    ModeTheme::Light => ModeTheme::Dark,
                    ModeTheme::Dark => ModeTheme::System,
                };
                self.apply_theme(w, cx);
                self.prepare_graphics(w, cx);
            }
            Mode(mode) => self.mode(mode, w, cx),
            Zoom(delta) => {
                self.settings.zoom = if delta == 0 {
                    100
                } else {
                    (self.settings.zoom + delta).clamp(50, 200)
                };
                self.session_dirty = true;
                self.reflow(true);
            }
            Preferences => {
                self.layer = Some(Layer::Preferences);
                w.focus(&self.focus, cx);
            }
            Help => {
                if let Some(index) = self
                    .docs
                    .iter()
                    .position(|t| !t.named() && t.name == "欢迎使用.md")
                {
                    self.select(index, true, w, cx);
                } else {
                    let mut t = Tab::new(PathBuf::new(), WELCOME.into(), crate::Mode::Read);
                    t.name = "欢迎使用.md".into();
                    self.docs.push(t);
                    self.select(self.docs.len() - 1, true, w, cx);
                }
            }
            New => {
                if self.settings.show_library && self.data.lib.is_some() {
                    let parent = self.note_parent()?;
                    self.form(Form::Create(parent, "note".into(), None), w, cx)?;
                } else if !self.settings.show_library
                    && let Some(p) = self.data.target.clone()
                {
                    self.form(Form::Directory(p, false), w, cx)?;
                } else {
                    self.new_doc(w, cx)
                }
            }
            NewTab => self.new_doc(w, cx),
            PickFiles => {
                if let Some(paths) = FileDialog::new()
                    .add_filter("Markdown", &["md", "markdown", "mdown"])
                    .pick_files()
                {
                    for path in paths {
                        self.open(&path, w, cx)?
                    }
                }
            }
            Folder => {
                if let Some(path) = FileDialog::new().set_title("打开文件夹").pick_folder() {
                    self.switch_workspace(path, w, cx)?
                }
            }
            Workspace(p) => self.switch_workspace(p, w, cx)?,
            Open(path) => self.open(&path, w, cx)?,
            ChooseTab(n) => self.select(n, true, w, cx),
            Navigate(forward) => self.navigate(forward, w, cx)?,
            RecentClosed => {
                if let Some(path) = self.settings.closed.first().cloned() {
                    self.open(Path::new(&path), w, cx)?;
                    self.settings.closed.remove(0);
                }
            }
            Close(index) => self.close(index, false, w, cx)?,
            CloseChoice(keep) => {
                if let Some(Layer::Close { index, exit }) = self.layer.take() {
                    if keep && !self.save_tab(index, false, None, w, cx)? {
                        return Ok(());
                    }
                    if exit {
                        if !keep {
                            self.close(index, true, w, cx)?;
                        }
                        if self.request_quit(w, cx) {
                            w.remove_window()
                        }
                    } else {
                        self.close(index, true, w, cx)?;
                    }
                }
            }
            Save(as_new) => {
                let target = if let Some(Layer::Conflict { index, .. }) = &self.layer {
                    *index
                } else {
                    i
                };
                self.layer = None;
                if self.save_tab(target, as_new, None, w, cx)? {
                    self.notify("已保存", cx)
                }
            }
            Compare(index) => self.compare(index, w, cx)?,
            Reload(index) => {
                self.layer = None;
                self.reload(index, w, cx)?;
            }
            Overwrite(index, hash) => {
                self.layer = None;
                self.save_tab(index, false, Some(&hash), w, cx)?;
            }
            Find | FindReplace => {
                if self.current().is_none() {
                    return Ok(());
                }
                let replace = matches!(cmd, FindReplace);
                if replace && self.docs[i].mode == crate::Mode::Read {
                    self.mode(crate::Mode::Edit, w, cx);
                }
                if let Some(editor) = &self.docs[i].editor
                    && (replace
                        || self.docs[i].mode == crate::Mode::Edit
                        || self.docs[i].mode == crate::Mode::Split
                            && editor.read(cx).focus_handle(cx).is_focused(w))
                {
                    self.find = None;
                    editor.update(cx, |v, cx| {
                        v.focus(w, cx);
                        v.open_search(replace, cx);
                    });
                    return Ok(());
                }
                self.find = Some(documents::Find::default());
                self.find_field.update(cx, |f, cx| {
                    f.focus(w, cx);
                    f.select_all(w, cx);
                });
                self.update_find(w, cx);
            }
            NextMatch(delta) => {
                if let Some(f) = &mut self.find
                    && !f.hits.is_empty()
                {
                    f.selected =
                        (f.selected as i32 + delta).rem_euclid(f.hits.len() as i32) as usize;
                }
                self.select_hit(w, cx)
            }
            ToggleCase => {
                if let Some(f) = &mut self.find {
                    f.sensitive = !f.sensitive;
                }
                self.update_find(w, cx);
            }
            Search => {
                let side = if self.settings.show_library {
                    Side::Books
                } else {
                    Side::Files
                };
                self.select_side(side, w, cx);
                self.sidebar_field.update(cx, |f, cx| {
                    f.focus(w, cx);
                    f.select_all(w, cx);
                });
            }
            Hit(h) => {
                let index = if let Some(j) = self
                    .docs
                    .iter()
                    .position(|t| !t.named() && h.path == Path::new(&t.name))
                {
                    j
                } else {
                    self.load(&h.path, None)?
                };
                self.select(index, true, w, cx);
                let query = self.sidebar_query.trim();
                let text = self.docs[index].value(cx);
                let p = search::matcher(query, false).ok().and_then(|re| {
                    re.find_iter(&text)
                        .min_by_key(|m| m.start().abs_diff(h.byte))
                        .map(|m| m.range())
                });
                let cursor = p.unwrap_or_else(|| {
                    let at = text.floor_char_boundary(h.byte);
                    at..at
                });
                self.docs[index].line =
                    text[..cursor.start].bytes().filter(|c| *c == b'\n').count();
                self.mode(crate::Mode::Split, w, cx);
                if cursor.is_empty()
                    && h.excerpt != "文件名匹配"
                    && !h.excerpt.starts_with("标签 · ")
                {
                    self.notify("原匹配已变化，已定位到附近位置", cx);
                }
                self.docs[index].scroll_editor = None;
                self.docs[index]
                    .editor
                    .as_ref()
                    .unwrap()
                    .update(cx, |ed, cx| ed.set_selected_range(cursor, cx));
                self.reflow(false);
            }
            TagSearch(query) => {
                self.select_side(Side::Books, w, cx);
                self.sidebar_field.update(cx, |f, cx| {
                    f.set_value(query.clone(), w, cx);
                    f.focus(w, cx);
                });
                self.sidebar_query = query;
                self.queue_search();
            }
            Href(url) => {
                ensure!(
                    self.current().is_some_and(|t| t.parsed == Some(t.revision)),
                    "请刷新过期预览"
                );
                self.follow(&url, w, cx)?;
            }
            Goto(index) => {
                self.record(cx);
                self.go_block(index, w, cx);
            }
            LimitBook => {
                self.data.limit_book = if self.data.limit_book.is_some() {
                    None
                } else {
                    self.current_book()
                };
                self.hit_list.clear();
                self.queue_search();
            }
            CollapseAll => {
                self.settings.collapsed = self
                    .library()?
                    .catalog
                    .items
                    .iter()
                    .filter(|n| !n.note())
                    .map(|n| n.id.clone())
                    .collect();
                self.session_dirty = true;
            }
            Locate => {
                if let Some(n) = self.current_note() {
                    let id = n.parent.clone();
                    self.reveal_category(&id);
                    self.select_side(Side::Books, w, cx);
                } else if let Some(t) = self.current()
                    && let Some(parent) = t.path.parent()
                {
                    let parent = parent.to_path_buf();
                    if self
                        .data
                        .workspace
                        .as_ref()
                        .is_some_and(|root| parent.starts_with(root))
                    {
                        for dir in parent
                            .ancestors()
                            .take_while(|d| Some(*d) != self.data.workspace.as_deref())
                        {
                            self.settings.expanded.insert(files::display(dir));
                        }
                        self.data.target = Some(parent);
                        self.select_side(Side::Files, w, cx);
                        self.list_files(cx);
                    } else {
                        self.switch_workspace(parent, w, cx)?;
                    }
                }
            }
            ToggleHeading(index) => {
                if !self.data.folded.insert(index) {
                    self.data.folded.remove(&index);
                }
            }
            Preview(toggle) => {
                if toggle && let Some(t) = self.current_mut() {
                    t.live = !t.live;
                }
                self.parse_active(w, cx)
            }
            Task(offset, yes) => {
                ensure!(
                    self.current().is_some_and(|t| t.parsed == Some(t.revision)),
                    "请刷新过期预览"
                );
                self.set_task(offset, yes, w, cx)?;
                self.docs[i].task_back.push((offset, yes));
                self.docs[i].task_next.clear();
            }
            Undo(redo) => {
                if let Some(t) = self.current_mut() {
                    if t.mode == crate::Mode::Read {
                        let op = if redo {
                            t.task_next.pop()
                        } else {
                            t.task_back.pop()
                        };
                        if let Some((offset, yes)) = op {
                            self.set_task(offset, if redo { yes } else { !yes }, w, cx)?;
                            let t = &mut self.docs[i];
                            if redo {
                                t.task_back.push((offset, yes))
                            } else {
                                t.task_next.push((offset, yes))
                            }
                        }
                    } else if let Some(ed) = &t.editor {
                        ed.update(cx, |ed, cx| ed.focus(w, cx));
                        if redo {
                            w.dispatch_action(Box::new(RedoAction), cx)
                        } else {
                            w.dispatch_action(Box::new(UndoAction), cx)
                        }
                    }
                }
            }
            Copy(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.notify("已复制", cx);
            }
            Insert(text) => self.insert_text(text, w, cx),
            InsertImage => {
                if let Some(path) = FileDialog::new()
                    .add_filter("图片", &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"])
                    .pick_file()
                {
                    self.attach_path(&path, w, cx)?;
                }
            }
            InternalLink(target) if target.is_empty() => {
                let choices = self
                    .library()?
                    .catalog
                    .items
                    .iter()
                    .filter(|n| n.note())
                    .map(|n| {
                        Choice::new(
                            "file-text",
                            n.name.clone(),
                            n.path.clone(),
                            Cmd::InternalLink(n.id.clone()),
                        )
                    })
                    .collect();
                self.picker("插入笔记链接", choices, true, w, cx);
            }
            InternalLink(target) => {
                let path = self
                    .library()?
                    .root
                    .join(&self.library()?.catalog.get(&target)?.path);
                let url = links::relative(&self.current().context("请先打开笔记")?.path, &path)
                    .context("请先保存文档")?;
                self.insert_text(
                    format!(
                        "[{}]({})",
                        self.library()?.catalog.get(&target)?.name,
                        links::encode(&url)
                    ),
                    w,
                    cx,
                )
            }
            Submit => self.submit(w, cx)?,
            Pick(n) => self.pick(n, w, cx)?,
            StartForm(f) => self.form(f, w, cx)?,
            CreateWhere => {
                let Some(Layer::Form {
                    form: Form::Create(_, kind, template),
                    ..
                }) = &self.layer
                else {
                    return Ok(());
                };
                let name = self.field.read(cx).value().to_string();
                let choices = self
                    .library()?
                    .catalog
                    .items
                    .iter()
                    .filter(|n| n.book() || kind == "note" && !n.note())
                    .map(|n| {
                        Choice::new(
                            "folder",
                            n.path.clone(),
                            "",
                            CreateHere(
                                Form::Create(n.id.clone(), kind.clone(), template.clone()),
                                name.clone(),
                            ),
                        )
                    })
                    .collect::<Vec<_>>();
                if choices.is_empty() {
                    self.notify("首篇笔记会自动保存在「我的笔记」中", cx);
                } else {
                    self.picker("选择保存位置", choices, true, w, cx);
                }
            }
            CreateHere(form, name) => {
                self.form(form, w, cx)?;
                self.modal_input(&name, "输入名称", w, cx);
            }
            Drafts => self.check_recovery(cx),
            RestoreDraft(id) => {
                self.layer = None;
                self.restore_draft(&id, w, cx)?;
                if self.current().is_some_and(|t| t.external) {
                    self.compare(self.active, w, cx)?;
                } else if self
                    .profile
                    .drafts()?
                    .0
                    .iter()
                    .any(|d| !self.docs.iter().any(|t| t.id == d.id))
                {
                    self.notify("已恢复。其余草稿可从「更多操作 → 草稿恢复」打开", cx);
                }
            }
            DropDraft(id) => {
                self.profile.clear_draft(&id)?;
                self.layer = None;
                self.check_recovery(cx);
            }
            Pdf => self.begin_pdf(w, cx)?,
            Page(delta) => self.pdf_page(delta),
            Paper(key, value) => self.pdf_settings(key, value, w, cx)?,
            WritePdf => self.write_pdf(w, cx)?,
            Settings(key, delta) => self.setting(key, delta, w, cx),
            Reindex => {
                self.error = None;
                self.schedule_scan(false, true, w, cx);
            }
            Refresh => {
                self.sync_library(w, cx)?;
                self.list_files(cx);
                self.sync_external(w, cx);
                self.scan_index(w, cx);
                self.graphics.clear();
                self.parse_active(w, cx);
            }
            other => self.library_action(other, w, cx)?,
        }
        Ok(())
    }
    pub fn restore_focus(&self, w: &mut Window, cx: &mut Cx) {
        if let Some(t) = self.current()
            && t.mode != crate::Mode::Read
            && let Some(e) = &t.editor
        {
            e.update(cx, |ed, cx| ed.focus(w, cx));
        } else {
            w.focus(&self.focus, cx)
        }
    }
    fn insert_text(&mut self, s: String, w: &mut Window, cx: &mut Cx) {
        if self.current().is_none() {
            self.new_doc(w, cx);
        }
        if self.docs[self.active].mode == crate::Mode::Read {
            self.mode(crate::Mode::Edit, w, cx)
        }
        self.replace(None, s, w, cx);
        self.restore_focus(w, cx);
    }
    fn follow(&mut self, url: &str, w: &mut Window, cx: &mut Cx) -> Result<()> {
        if ["https://", "http://", "mailto:"]
            .iter()
            .any(|p| url.to_lowercase().starts_with(p))
            && !url.chars().any(char::is_control)
        {
            cx.open_url(url);
            return Ok(());
        }
        let t = self.current().context("没有活动文档")?;
        ensure!(t.revision == t.parsed.unwrap_or(0), "预览过期，请刷新");
        if !url.starts_with('#') {
            let path = links::resolve(&t.path, url).context("仅支持相对链接或网页链接")?;
            ensure!(
                path.is_absolute() && files::markdown(&path),
                "请选择本地 Markdown 链接"
            );
            self.open(&path, w, cx)?;
        } else {
            self.record(cx)
        }
        if let Some((_, anchor)) = url.split_once('#') {
            let anchor = percent_encoding::percent_decode_str(anchor)
                .decode_utf8_lossy()
                .to_string();
            let t = &mut self.docs[self.active];
            if t.parsing {
                t.pending_anchor = Some(anchor);
            } else if let Some(at) = t
                .article
                .headings
                .iter()
                .find(|h| h.slug == anchor || h.title == anchor)
                .map(|h| h.block)
            {
                self.go_block(at, w, cx);
            } else {
                return Err(anyhow!("未找到章节 {anchor}"));
            }
        }
        Ok(())
    }
}
