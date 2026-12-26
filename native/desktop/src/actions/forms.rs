//! Apply a confirmed form or link update, retaining unsaved document buffers.
use super::*;

impl Desk {
    pub(super) fn setting(&mut self, key: &str, n: i32, w: &mut Window, cx: &mut Cx) {
        let s = &mut self.settings;
        match key {
            "theme" => self.act(Theme, w, cx),
            "font" => {
                let fonts = [
                    "Microsoft YaHei UI",
                    "SimSun",
                    "KaiTi",
                    "Segoe UI",
                    "Cascadia Mono",
                ];
                let cur = fonts.iter().position(|f| *f == s.reading_font).unwrap_or(0);
                s.reading_font =
                    fonts[(cur as i32 + n).rem_euclid(fonts.len() as i32) as usize].to_string();
            }
            "size" => s.reading_size += n as f32,
            "line" => s.line_height += n as f32 * 0.1,
            "width" => s.reading_width += n as f32 * 40.,
            "zoom" => s.zoom += n * 10,
            _ => {}
        }
        self.settings.bounds();
        self.reflow(true);
        self.session_dirty = true;
        cx.notify();
    }
    pub(super) fn note_parent(&self) -> Result<String> {
        let c = &self.library()?.catalog;
        Ok(c.get(&self.data.selected)
            .ok()
            .map(|n| {
                if n.note() {
                    n.parent.clone()
                } else {
                    n.id.clone()
                }
            })
            .or_else(|| c.items.iter().find(|n| n.book()).map(|n| n.id.clone()))
            .unwrap_or_default())
    }
    pub fn complete_form(
        &mut self,
        form: Form,
        value: &str,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Result<()> {
        match form {
            Form::Directory(p, folder) => {
                let mut name = value.to_owned();
                if !folder && !files::markdown(Path::new(value)) {
                    name.push_str(".md")
                }
                let target = inkdown_core::create_child(&p, &name, folder)?;
                self.settings.expanded.insert(files::display(&p));
                self.list_files(cx);
                if !folder {
                    self.open(&target, w, cx)?;
                    self.mode(crate::Mode::Edit, w, cx);
                }
            }
            Form::Rename(p) => {
                if let Some(n) = self.note_for(&p) {
                    let id = n.id.clone();
                    let name = if files::markdown(Path::new(value)) {
                        Path::new(value)
                            .file_stem()
                            .and_then(|v| v.to_str())
                            .unwrap_or(value)
                    } else {
                        value
                    };
                    return self.complete_form(Form::RenameItem(id), name, w, cx);
                }
                let root = self
                    .data
                    .workspace
                    .clone()
                    .filter(|dir| p.starts_with(dir))
                    .unwrap_or_else(|| p.parent().unwrap().to_owned());
                ensure!(
                    !self.docs.iter().any(|d| d.composing(cx)),
                    "请先完成输入法组合"
                );
                let overlays = self
                    .docs
                    .iter()
                    .filter(|d| d.dirty && d.path.starts_with(&root))
                    .map(|d| (d.path.clone(), d.value(cx)))
                    .collect::<HashMap<_, _>>();
                let name = if files::markdown(Path::new(value)) {
                    value.into()
                } else {
                    format!("{value}.md")
                };
                self.active_task = Some("正在检查相关链接…".into());
                w.focus(&self.focus, cx);
                let job = cx.background_spawn(async move {
                    workspace::Rename::prepare_buffered(&root, &p, &name, &overlays)
                });
                cx.spawn_in(w, async move |weak, cx| {
                    let result = job.await;
                    let _ = weak.update_in(cx, |s, _, cx| {
                        s.active_task = None;
                        match result {
                            Ok(op) => s.layer = Some(Layer::Rename(op)),
                            Err(e) => s.fail(format!("{e:#}"), cx),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Form::Link => {
                ensure!(
                    value.starts_with("http://") || value.starts_with("https://"),
                    "请输入有效的网页链接"
                );
                let label = self
                    .current()
                    .and_then(|d| d.editor.as_ref())
                    .map(|e| e.read(cx).selected_value().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "链接".into());
                self.insert_text(
                    format!(
                        "[{}](<{}>)",
                        label.replace(']', r"\]"),
                        value.replace('>', "%3E")
                    ),
                    w,
                    cx,
                );
            }
            Form::Create(mut parent, kind, template) => {
                self.check_clean(w, cx)?;
                let name = if value.is_empty() {
                    match kind.as_str() {
                        "note" => "未命名笔记",
                        "notebook" => "未命名笔记本",
                        _ => "未命名章节",
                    }
                } else {
                    value
                };
                let lib = self.library_mut()?;
                if kind == "note" && parent.is_empty() {
                    parent = lib.create_item("", "notebook", "我的笔记", "")?.id;
                }
                let text = template
                    .map(|s| s.replace("{{标题}}", name))
                    .unwrap_or_default();
                let note = lib.create_item(&parent, &kind, name, &text)?;
                let path = lib.root.join(&note.path);
                self.settings.collapsed.remove(&parent);
                self.data.selected = if note.note() { parent } else { note.id.clone() };
                if note.note() {
                    self.open(&path, w, cx)?;
                    self.mode(crate::Mode::Edit, w, cx);
                }
                self.scan_index(w, cx);
            }
            Form::RenameItem(id) => {
                self.check_clean(w, cx)?;
                let lib = self.library()?;
                let plan = lib.prepare_move(&id, &lib.catalog.get(&id)?.parent, value)?;
                self.layer = Some(Layer::Plan(plan));
            }
            Form::Restore(id, parent) => {
                self.check_clean(w, cx)?;
                self.layer = Some(Layer::Plan(self.library()?.prepare_restore(
                    &id,
                    parent.as_deref(),
                    Some(value),
                )?));
            }
            Form::Tags(id) => {
                let mut tags: Vec<String> = value
                    .split([',', '，'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                tags.sort();
                tags.dedup();
                self.library_mut()?.style(&id, None, Some(tags), 0)?;
                self.queue_search();
            }
        }
        Ok(())
    }
    pub fn apply_workspace_rename(
        &mut self,
        op: workspace::Rename,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Result<()> {
        let mut local = vec![];
        for c in op.changes.iter().filter(|c| c.selected) {
            let path = if c.path == op.to { &op.from } else { &c.path };
            let tab = self.docs.iter().enumerate().find(|(_, d)| d.path == *path);
            if let Some(hash) = &c.buffer_hash {
                let (i, t) = tab.context("编辑标签已关闭，请重新预览")?;
                ensure!(
                    t.dirty
                        && !t.composing(cx)
                        && files::fingerprint(t.value(cx).as_bytes()) == *hash,
                    "编辑缓冲已变化，请重新预览"
                );
                self.profile.save_draft(&t.draft(cx))?;
                local.push((i, c.text.clone()));
            } else if let Some((_, t)) = tab {
                ensure!(!t.dirty && !t.composing(cx), "文档已编辑，请重新预览");
            }
        }
        if let Some(t) = self.docs.iter().find(|t| t.dirty && t.path == op.from) {
            ensure!(!t.composing(cx), "请先完成组合输入");
            self.profile.save_draft(&t.draft(cx))?;
        }
        let errors = op.execute()?;
        self.applied_rename(&op.from, &op.to, false, w, cx);
        for (i, text) in local {
            let len = self.docs[i].value(cx).len();
            self.replace_at(i, Some(0..len), text, w, cx);
        }
        for t in self.docs.iter_mut().filter(|t| t.dirty) {
            if t.path == op.to || op.changes.iter().any(|c| c.selected && c.path == t.path) {
                self.profile.save_draft(&t.draft(cx))?;
                t.backed = t.revision;
            }
        }
        self.set_title(w);
        if errors.is_empty() {
            self.notify(
                format!(
                    "已重命名，处理 {} 个引用文件",
                    op.changes.iter().filter(|c| c.selected).count()
                ),
                cx,
            );
        } else {
            self.layer = Some(Layer::Report(
                "重命名已完成，以下引用需检查".into(),
                errors.join("\n"),
            ));
        }
        Ok(())
    }
}
