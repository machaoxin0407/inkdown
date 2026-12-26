//! Notebook actions, recovery workflows and file commands.
use super::*;
use inkdown_core::migrate;

fn time_label(stamp: u64) -> String {
    let elapsed = inkdown_core::now().saturating_sub(stamp) / 1000;
    match elapsed {
        0..=59 => "刚刚".into(),
        60..=3599 => format!("{} 分钟前", elapsed / 60),
        3600..=86399 => format!("{} 小时前", elapsed / 3600),
        _ => format!("{} 天前", elapsed / 86400),
    }
}
impl Desk {
    pub(super) fn library_action(&mut self, cmd: Cmd, w: &mut Window, cx: &mut Cx) -> Result<()> {
        macro_rules! choice {
            ($a:expr,$b:expr,$c:expr,$d:expr) => {
                Choice::new($a, $b, $c, $d)
            };
        }
        match cmd {
            Menu => {
                let mut actions = vec![
                    choice!("file-plus", "新建文档", "Ctrl+T", NewTab),
                    choice!("file-text", "打开文档", "Ctrl+O", PickFiles),
                    choice!("folder-open", "打开文件夹", "Ctrl+Shift+O", Folder),
                    choice!(
                        "rotate-ccw",
                        "重新打开关闭的文档",
                        "Ctrl+Shift+T",
                        RecentClosed
                    ),
                    choice!("search", "工作区搜索", "Ctrl+Shift+F", Search),
                    choice!("archive-restore", "草稿恢复", "", Drafts),
                ];
                if self.current().is_some() {
                    actions.extend([
                        choice!("save", "保存", "Ctrl+S", Save(false)),
                        choice!("save-all", "另存为", "Ctrl+Shift+S", Save(true)),
                        choice!("file-down", "导出 PDF", "Ctrl+Shift+P", Pdf),
                        choice!("undo-2", "撤销", "Ctrl+Z", Undo(false)),
                        choice!("redo-2", "重做", "Ctrl+Y", Undo(true)),
                        choice!("x", "关闭文档", "Ctrl+W", Close(self.active)),
                    ]);
                }
                if self.active_root().is_some() {
                    actions.push(choice!("refresh-cw", "重建搜索索引", "", Reindex));
                }
                actions.push(choice!("settings", "设置", "Ctrl+,", Preferences));
                self.picker("", actions, false, w, cx);
            }
            Quick => {
                let mut choices = vec![];
                let mut added = HashSet::new();
                for (i, t) in self.docs.iter().enumerate() {
                    if t.named() {
                        added.insert(path_key(&t.path));
                    }
                    choices.push(choice!(
                        "file-text",
                        t.name.clone(),
                        format!("已打开   {}", files::display(&t.path)),
                        ChooseTab(i)
                    ));
                }
                for path in self
                    .settings
                    .recent
                    .iter()
                    .map(PathBuf::from)
                    .chain(self.data.all.iter().cloned())
                {
                    if added.insert(path_key(&path)) {
                        choices.push(choice!(
                            "file",
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string(),
                            files::display(&path),
                            Open(path)
                        ));
                    }
                }
                choices.push(choice!(
                    "folder-open",
                    "从磁盘打开文档",
                    "Ctrl+O",
                    PickFiles
                ));
                self.picker("快速打开", choices, true, w, cx)
            }
            InsertMenu => {
                let mut choices = vec![
                    choice!("link", "网页链接", "", StartForm(Form::Link)),
                    choice!("image", "本地图片", "", InsertImage),
                    choice!(
                        "table-2",
                        "表格",
                        "",
                        Insert("\n| 标题 | 内容 |\n| --- | --- |\n| 示例 |  |\n".into())
                    ),
                    choice!("square-check", "任务列表", "", Insert("\n- [ ] ".into())),
                    choice!("code", "代码块", "", Insert("\n```\n\n```\n".into())),
                ];
                if self.current_note().is_some() {
                    choices.insert(
                        1,
                        choice!("book-marked", "笔记链接", "", InternalLink(String::new())),
                    );
                }
                self.picker("插入", choices, false, w, cx)
            }
            ToggleDir(path) => {
                self.data.target = Some(path.clone());
                let key = files::display(&path);
                if !self.settings.expanded.insert(key.clone()) {
                    self.settings.expanded.remove(&key);
                }
                self.list_files(cx);
                self.session_dirty = true;
            }
            More(p) => *self.data.limits.entry(p).or_insert(150) += 150,
            FileActions(p) => {
                let mut choices = vec![];
                if p.is_dir() {
                    choices.push(choice!(
                        "file-plus",
                        "新建文档",
                        "",
                        StartForm(Form::Directory(p.clone(), false))
                    ));
                    choices.push(choice!(
                        "folder-plus",
                        "新建文件夹",
                        "",
                        StartForm(Form::Directory(p.clone(), true))
                    ));
                } else {
                    choices.push(choice!(
                        "pencil",
                        "重命名",
                        "",
                        StartForm(Form::Rename(p.clone()))
                    ));
                }
                choices.push(choice!("folder", "在资源管理器中显示", "", Reveal(p)));
                choices.push(choice!("refresh-cw", "刷新目录", "F5", Refresh));
                self.picker("文件操作", choices, false, w, cx);
            }
            Reveal(p) => {
                let mut explorer = std::process::Command::new("explorer.exe");
                if p.is_file() {
                    explorer.arg("/select,");
                }
                explorer.arg(p).spawn()?;
            }
            LibraryMenu => {
                let mut choices = vec![];
                if self.data.lib.is_some() {
                    choices.extend([
                        choice!(
                            "book-plus",
                            "新建笔记本",
                            "",
                            StartForm(Form::Create("".into(), "notebook".into(), None))
                        ),
                        choice!("notebook-pen", "从模板新建", "", Templates),
                        choice!("import", "导入 Markdown", "", Import),
                        choice!("arrow-down-up", "调整排序", "", Sort),
                        choice!("fold-vertical", "收起全部分类", "", CollapseAll),
                        choice!("trash", "回收站", "", TrashList),
                        choice!("refresh-cw", "刷新笔记库", "F5", Refresh),
                        choice!("database-backup", "备份元数据", "", BackupLibrary),
                        choice!("folder-output", "导出 Markdown 与附件", "", ExportLibrary),
                    ]);
                }
                choices.extend([
                    choice!("folder-plus", "创建笔记库", "", OpenLibrary(true)),
                    choice!("folder-open", "打开原生笔记库", "", OpenLibrary(false)),
                    choice!("archive-restore", "迁移 0.5 版笔记库", "", Migrate),
                    choice!(
                        "database-backup",
                        "从元数据备份恢复到副本",
                        "",
                        RestoreLibrary(false)
                    ),
                    choice!(
                        "folder-sync",
                        "按当前文件夹重建副本",
                        "",
                        RestoreLibrary(true)
                    ),
                ]);
                self.picker("笔记库操作", choices, false, w, cx);
            }
            OpenLibrary(create) => {
                if let Some(p) = FileDialog::new()
                    .set_title(if create {
                        "选择一个空文件夹"
                    } else {
                        "打开原生笔记库"
                    })
                    .pick_folder()
                {
                    self.open_library(p, create, w, cx)?;
                }
            }
            RetryLibrary => {
                self.open_library(self.settings.unavailable.clone().into(), false, w, cx)?
            }
            ForgetLibrary => {
                self.settings.unavailable.clear();
                self.session_dirty = true;
            }
            Migrate => {
                let Some(src) = FileDialog::new()
                    .set_title("选择旧版笔记库（只读）")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let Some(parent) = FileDialog::new()
                    .set_title("选择存放新笔记库和备份的上级目录")
                    .pick_folder()
                else {
                    return Ok(());
                };
                self.check_clean(w, cx)?;
                self.layer = None;
                self.error = None;
                w.focus(&self.focus, cx);
                self.active_task = Some("正在迁移并核对笔记库…".into());
                let job = cx.background_spawn(async move { migrate::migrate(&src, &parent) });
                cx.spawn_in(w,async move|weak,cx|{
                    let res=job.await;
                    let _=weak.update_in(cx,|s,w,cx|{
                        s.active_task=None;
                        match res{
                            Ok(r)=>{
                                let message=format!("已核对 {} 篇笔记、{} 个附件、{} 个回收站条目。\n新库  {}\n备份  {}\n{}",r.notes,r.attachments,r.trash,r.destination.display(),r.backup.display(),r.warnings.join("\n"));
                                s.settings.migration=Some((r.source,r.destination.clone()));s.session_dirty=true;
                                if let Err(e)=s.open_library(r.destination,false,w,cx){s.fail(e,cx)}
                                s.layer=Some(Layer::Report("迁移结果".into(),message));
                            }
                            Err(e)=>s.fail(format!("迁移未完成：{e:#}"),cx)
                        }
                        cx.notify()
                    });
                }).detach();
            }
            RestoreLibrary(rebuild) => {
                self.check_clean(w, cx)?;
                let Some(src) = FileDialog::new()
                    .set_title("选择需要恢复的原生库（仅复制，不覆盖）")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let backup = if rebuild {
                    None
                } else {
                    let Some(db) = FileDialog::new()
                        .set_title("选择此库先前导出的元数据备份")
                        .add_filter("SQLite 备份", &["db", "bak"])
                        .pick_file()
                    else {
                        return Ok(());
                    };
                    Some(db)
                };
                let Some(parent) = FileDialog::new()
                    .set_title("选择存放恢复副本的上级目录")
                    .pick_folder()
                else {
                    return Ok(());
                };
                self.layer = None;
                self.error = None;
                self.active_task = Some("正在核对元数据并创建恢复副本…".into());
                w.focus(&self.focus, cx);
                let job = cx.background_spawn(async move {
                    match backup {
                        Some(db) => migrate::recover_copy(&src, &db, &parent),
                        None => migrate::rebuild_copy(&src, &parent),
                    }
                });
                cx.spawn_in(w,async move|weak,cx|{
                    let result=job.await;
                    let _=weak.update_in(cx,|s,w,cx|{
                        s.active_task=None;
                        match result{
                            Ok((dir,notes))=>{
                                let summary=if rebuild{"已按笔记本和章节目录重建副本。原库未改动。"}else{"已复制原库中的正文和附件，目录、标签与历史来自所选备份。原库未改动。"};
                                let content=format!("{summary}\n\n{}\n{}",dir.display(),notes.join("\n"));
                                if let Err(e)=s.open_library(dir,false,w,cx){s.fail(e,cx)}
                                s.layer=Some(Layer::Report("已创建恢复副本".into(),content));
                            }
                            Err(e)=>s.fail(format!("恢复未完成：{e:#}"),cx)
                        }
                        cx.notify();
                    });
                }).detach();
            }
            ImportPreference => {
                let Some(p) = FileDialog::new()
                    .set_title("选择旧版应用数据目录（含 drafts 或 positions.json）")
                    .pick_folder()
                else {
                    return Ok(());
                };
                let (old, new) = self
                    .settings
                    .migration
                    .clone()
                    .unwrap_or_else(|| (p.clone(), p.clone()));
                let warnings =
                    migrate::profile_data(&self.profile, &mut self.settings, &p, &old, &new)?;
                self.layer = None;
                self.notify("已导入草稿与阅读位置", cx);
                self.check_recovery(cx);
                if !warnings.is_empty() {
                    self.fail(warnings.join("\n"), cx);
                }
            }
            ExportLibrary => {
                self.check_clean(w, cx)?;
                if let Some(parent) = FileDialog::new().set_title("选择导出目录").pick_folder()
                {
                    let dir = migrate::export_copy(&self.library()?.root, &parent)?;
                    self.notify(format!("已导出到 {}", dir.display()), cx);
                }
            }
            BackupLibrary => {
                if let Some(p) = FileDialog::new()
                    .set_file_name(format!("墨页元数据-{}.db", inkdown_core::now()))
                    .save_file()
                {
                    self.library()?.backup(&p)?;
                    self.notify("元数据已备份，正文与附件需另行保留", cx);
                }
            }
            Import => {
                self.check_clean(w, cx)?;
                let parent = self.note_parent()?;
                ensure!(!parent.is_empty(), "请先新建一个笔记本");
                if let Some(paths) = FileDialog::new()
                    .add_filter("Markdown", &["md", "markdown", "mdown"])
                    .pick_files()
                {
                    self.layer = Some(Layer::Plan(
                        self.library()?.prepare_import(&parent, &paths)?,
                    ));
                }
            }
            Templates => {
                let parent = self.note_parent()?;
                let items = [
                    (
                        "知识点",
                        "# {{标题}}\n\n## 核心概念\n\n## 示例\n\n## 延伸阅读\n",
                    ),
                    (
                        "会议纪要",
                        "# {{标题}}\n\n## 讨论要点\n\n## 后续行动\n\n- [ ] ",
                    ),
                    ("阅读笔记", "# {{标题}}\n\n## 摘录\n\n> \n\n## 想法\n"),
                ]
                .into_iter()
                .map(|(title, text)| {
                    Choice::new(
                        "notebook-pen",
                        title,
                        "",
                        StartForm(Form::Create(
                            parent.clone(),
                            "note".into(),
                            Some(text.into()),
                        )),
                    )
                })
                .collect();
                self.picker("从模板新建", items, false, w, cx);
            }
            Sort => self.picker(
                "排序方式",
                ["手动", "名称", "最近修改"]
                    .into_iter()
                    .map(|name| Choice::new("list", name, "", SortBy(name.into())))
                    .collect(),
                false,
                w,
                cx,
            ),
            SortBy(value) => {
                self.settings.sort = value;
                self.session_dirty = true;
            }
            SelectItem(id) => {
                self.data.selected = id.clone();
                if !self.settings.collapsed.insert(id.clone()) {
                    self.settings.collapsed.remove(&id);
                }
                self.session_dirty = true;
            }
            ItemMenu(id) => {
                let n = self.library()?.catalog.get(&id)?.clone();
                self.data.selected = if n.note() {
                    n.parent.clone()
                } else {
                    id.clone()
                };
                let mut choices = vec![];
                if n.book() {
                    choices.push(choice!(
                        "folder-plus",
                        "新建章节",
                        "",
                        StartForm(Form::Create(id.clone(), "chapter".into(), None))
                    ))
                }
                if n.note() {
                    choices.push(choice!(
                        "clock-arrow-left",
                        "历史版本",
                        "",
                        History(id.clone())
                    ));
                    choices.push(choice!(
                        "tags",
                        "编辑标签",
                        n.tags.join(" "),
                        StartForm(Form::Tags(id.clone()))
                    ));
                }
                if !n.note() {
                    choices.push(choice!(
                        "file-plus",
                        "新建笔记",
                        "",
                        StartForm(Form::Create(id.clone(), "note".into(), None))
                    ));
                }
                if !n.book() {
                    choices.push(choice!("folder-input", "移动到…", "", Move(id.clone())));
                }
                choices.extend([
                    choice!(
                        "pencil",
                        "重命名",
                        "",
                        StartForm(Form::RenameItem(id.clone()))
                    ),
                    choice!("palette", "颜色", "", TagsColor(id.clone())),
                    choice!("arrow-up", "上移", "", Order(id.clone(), -1)),
                    choice!("arrow-down", "下移", "", Order(id.clone(), 1)),
                    choice!(
                        "folder",
                        "在资源管理器中显示",
                        "",
                        Reveal(self.library()?.root.join(n.path))
                    ),
                    choice!("trash", "移至回收站", "", Trash(id)),
                ]);
                self.picker(&n.name, choices, false, w, cx)
            }
            TagsColor(id) => self.picker(
                "选择颜色",
                [
                    ("湖蓝", "#0075c5"),
                    ("紫罗兰", "#7860d6"),
                    ("嫩绿", "#259755"),
                    ("琥珀", "#c17b07"),
                    ("玫红", "#c23a70"),
                ]
                .into_iter()
                .map(|(label, hex)| {
                    Choice::new("palette", label, hex, Color(id.clone(), hex.into()))
                })
                .collect(),
                false,
                w,
                cx,
            ),
            Color(id, hex) => self.library_mut()?.style(&id, Some(&hex), None, 0)?,
            Order(id, n) => {
                self.library_mut()?.style(&id, None, None, n)?;
                self.settings.sort = "手动".into();
                self.session_dirty = true;
            }
            Move(id) => {
                let c = &self.library()?.catalog;
                let item = c.get(&id)?;
                let list = c
                    .items
                    .iter()
                    .filter(|n| !n.note() && n.id != item.parent && (n.book() || item.note()))
                    .map(|n| {
                        Choice::new(
                            "folder",
                            n.path.clone(),
                            "",
                            MoveTo(id.clone(), n.id.clone()),
                        )
                    })
                    .collect();
                self.picker("选择目标位置", list, true, w, cx)
            }
            DropItem(id, target) => {
                if id == target {
                    return Ok(());
                }
                let c = &self.library()?.catalog;
                let a = c.get(&id)?;
                let b = c.get(&target)?;
                if a.parent == b.parent && a.kind == b.kind {
                    let mut siblings = c
                        .items
                        .iter()
                        .filter(|n| n.parent == a.parent && n.kind == a.kind)
                        .collect::<Vec<_>>();
                    siblings.sort_by_key(|n| n.order);
                    let from = siblings
                        .iter()
                        .position(|n| n.id == id)
                        .context("找不到拖动条目")?;
                    let to = siblings
                        .iter()
                        .position(|n| n.id == target)
                        .context("找不到目标条目")?;
                    self.library_mut()?
                        .style(&id, None, None, to as i64 - from as i64)?;
                    self.settings.sort = "手动".into();
                    self.session_dirty = true;
                } else {
                    ensure!(!a.book(), "笔记本只能在顶层调整顺序");
                    let parent = if b.note() {
                        b.parent.clone()
                    } else {
                        b.id.clone()
                    };
                    if a.parent != parent {
                        self.library_action(MoveTo(id, parent), w, cx)?;
                    }
                }
            }
            MoveTo(id, parent) => {
                self.check_clean(w, cx)?;
                self.layer = Some(Layer::Plan(self.library()?.prepare_move(&id, &parent, "")?));
            }
            Trash(id) => {
                self.check_clean(w, cx)?;
                self.layer = Some(Layer::Plan(self.library()?.prepare_trash(&id)?));
            }
            TrashList => {
                let list = self
                    .library()?
                    .catalog
                    .trash
                    .iter()
                    .rev()
                    .map(|t| {
                        Choice::new(
                            "archive-restore",
                            t.original_path.clone(),
                            format!("{} 个项目 · {}", t.items.len(), time_label(t.deleted_at)),
                            RestoreTo(t.id.clone()),
                        )
                    })
                    .collect();
                self.picker("回收站", list, true, w, cx)
            }
            RestoreTo(id) => {
                let c = &self.library()?.catalog;
                let item = &c
                    .trash
                    .iter()
                    .find(|t| t.id == id)
                    .context("项目不存在")?
                    .items[0];
                let mut list = vec![choice!(
                    "archive-restore",
                    "恢复到原位置",
                    "",
                    StartForm(Form::Restore(id.clone(), None))
                )];
                if !item.book() {
                    list.extend(
                        c.items
                            .iter()
                            .filter(|e| e.book() || !e.note() && item.note())
                            .map(|n| {
                                Choice::new(
                                    "folder",
                                    n.path.clone(),
                                    "",
                                    StartForm(Form::Restore(id.clone(), Some(n.id.clone()))),
                                )
                            }),
                    );
                }
                self.picker("恢复位置", list, true, w, cx)
            }
            Recover(preserve) => {
                let before = self.note_locations();
                if let Err(e) = self.library_mut()?.recover(preserve) {
                    if preserve {
                        return Err(e);
                    }
                    self.confirm(
                        "未能完成恢复",
                        format!("{e:#}\n是否跳过已被外部改动的引用，保留磁盘内容并继续？"),
                        Recover(true),
                    );
                } else {
                    self.data.pending = false;
                    self.relocate_notes(before, w, cx);
                    self.sync_external(w, cx);
                    self.list_files(cx);
                    self.scan_index(w, cx);
                    self.notify("已完成恢复", cx)
                }
            }
            Association => {
                let c = &self.library()?.catalog;
                let mut items = vec![];
                for a in c
                    .missing
                    .iter()
                    .filter(|a| a.note() && !a.signature.is_empty())
                {
                    for b in c
                        .items
                        .iter()
                        .filter(|b| b.note() && a.signature == b.signature)
                    {
                        items.push(choice!(
                            "link",
                            format!("{} → {}", a.path, b.path),
                            "关联此笔记与原标签、历史",
                            Associate(a.id.clone(), b.id.clone())
                        ));
                    }
                }
                if items.is_empty() {
                    let paths = c
                        .missing
                        .iter()
                        .map(|item| item.path.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.layer = Some(Layer::Report(
                        "暂未找到可以关联的文件".into(),
                        format!(
                            "原标签与历史已保留。可以将原文件移回库中，再按 F5 刷新。\n\n{paths}"
                        ),
                    ));
                } else {
                    self.picker("确认原笔记的新位置", items, true, w, cx)
                }
            }
            Associate(a, b) => {
                let prev = self.note_locations();
                self.library_mut()?.associate(&a, &b)?;
                self.relocate_notes(prev, w, cx);
                self.queue_search();
                self.notify("已关联原笔记的标签和历史", cx)
            }
            History(id) => {
                let entries = self
                    .library()?
                    .history(&id)?
                    .iter()
                    .map(|(seq, time, len)| {
                        Choice::new(
                            "clock-arrow-left",
                            format!("版本 {seq} · {len} 字符"),
                            format!("已保存 · {}", time_label(*time)),
                            Version(id.clone(), *seq),
                        )
                    })
                    .collect();
                self.picker("选择历史版本，打开为新文档", entries, true, w, cx)
            }
            Version(id, seq) => {
                let text = self.library()?.version(&id, seq)?;
                self.new_doc(w, cx);
                self.insert_text(text, w, cx);
            }
            Review(j) => match &mut self.layer {
                Some(Layer::Plan(p)) => p.changes[j].selected = !p.changes[j].selected,
                Some(Layer::Rename(p)) => p.changes[j].selected = !p.changes[j].selected,
                _ => {}
            },
            Apply => match self.layer.take() {
                Some(Layer::Plan(plan)) => self.apply_plan(plan, w, cx)?,
                Some(Layer::Rename(op)) => {
                    self.apply_workspace_rename(op, w, cx)?;
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}
