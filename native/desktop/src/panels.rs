use super::*;
#[derive(Clone, Debug)]
pub enum Form {
    Directory(PathBuf, bool),
    Rename(PathBuf),
    Create(String, String, Option<String>),
    RenameItem(String),
    Restore(String, Option<String>),
    Tags(String),
    Link,
}
#[derive(Clone)]
pub struct Choice {
    pub icon: &'static str,
    pub label: String,
    pub detail: String,
    pub cmd: Cmd,
}
impl Choice {
    pub fn new(
        icon: &'static str,
        label: impl Into<String>,
        detail: impl Into<String>,
        cmd: Cmd,
    ) -> Self {
        Self {
            icon,
            label: label.into(),
            detail: detail.into(),
            cmd,
        }
    }
}
pub struct Picker {
    pub title: String,
    pub items: Vec<Choice>,
    pub cursor: usize,
    pub filter: bool,
    pub scroll: ScrollHandle,
    pub anchor: Point<Pixels>,
}
impl Picker {
    pub fn visible(&self, q: &str) -> Vec<&Choice> {
        let q = q.trim().to_lowercase();
        if !self.filter || q.is_empty() {
            return self.items.iter().take(200).collect();
        }
        let mut ranked = vec![];
        for item in &self.items {
            let name = item.label.to_lowercase();
            let score = if name == q {
                0
            } else if name.starts_with(&q) {
                1
            } else if name.contains(&q) {
                2
            } else {
                let detail = item.detail.to_lowercase();
                if detail.contains(&q) {
                    3
                } else if fuzzy(&name, &q) {
                    4
                } else if fuzzy(&detail, &q) {
                    5
                } else {
                    continue;
                }
            };
            ranked.push((score, item));
        }
        ranked.sort_by_key(|(score, _)| *score);
        ranked
            .into_iter()
            .map(|(_, choice)| choice)
            .take(200)
            .collect()
    }
}
fn fuzzy(s: &str, q: &str) -> bool {
    let mut chars = s.chars();
    q.chars()
        .filter(|c| !c.is_whitespace())
        .all(|ch| chars.any(|c| ch == c))
}
pub enum Layer {
    Picker(Picker),
    Form {
        title: String,
        tip: String,
        form: Form,
    },
    Confirm {
        title: String,
        detail: String,
        action: Cmd,
    },
    Close {
        index: usize,
        exit: bool,
    },
    Conflict {
        index: usize,
        fingerprint: Option<String>,
        changes: String,
        left: Entity<EditorState>,
        right: Entity<EditorState>,
    },
    Recovery(Vec<Draft>),
    Preferences,
    Plan(Plan),
    Rename(workspace::Rename),
    Export(PdfView),
    Report(String, String),
}
#[derive(Clone)]
pub enum Cmd {
    Section(Side),
    ToggleSide,
    Theme,
    Mode(Mode),
    Menu,
    Preferences,
    Help,
    Quick,
    Search,
    Find,
    FindReplace,
    TagSearch(String),
    LimitBook,
    CollapseAll,
    Locate,
    NextMatch(i32),
    ToggleCase,
    New,
    NewTab,
    PickFiles,
    Folder,
    Open(PathBuf),
    Workspace(PathBuf),
    ChooseTab(usize),
    Navigate(bool),
    RecentClosed,
    Close(usize),
    Save(bool),
    CloseChoice(bool),
    Cancel,
    Submit,
    Pick(usize),
    Zoom(i32),
    Refresh,
    Reindex,
    Clear,
    Compare(usize),
    Reload(usize),
    Overwrite(usize, String),
    Undo(bool),
    Task(usize, bool),
    Goto(usize),
    ToggleHeading(usize),
    Copy(String),
    Href(String),
    Hit(search::Hit),
    InsertMenu,
    Insert(String),
    InsertImage,
    InternalLink(String),
    Preview(bool),
    ToggleDir(PathBuf),
    More(PathBuf),
    FileActions(PathBuf),
    Reveal(PathBuf),
    StartForm(Form),
    CreateWhere,
    CreateHere(Form, String),
    OpenLibrary(bool),
    RetryLibrary,
    ForgetLibrary,
    Migrate,
    ImportPreference,
    ExportLibrary,
    BackupLibrary,
    RestoreLibrary(bool),
    LibraryMenu,
    SelectItem(String),
    ItemMenu(String),
    Move(String),
    MoveTo(String, String),
    DropItem(String, String),
    Trash(String),
    TrashList,
    Recover(bool),
    RestoreTo(String),
    TagsColor(String),
    Color(String, String),
    Order(String, i64),
    Import,
    Association,
    Associate(String, String),
    History(String),
    Version(String, i64),
    Templates,
    Sort,
    SortBy(String),
    Review(usize),
    Apply,
    RestoreDraft(String),
    DropDraft(String),
    Drafts,
    Settings(&'static str, i32),
    Pdf,
    Paper(&'static str, i32),
    Page(i32),
    WritePdf,
}
impl Desk {
    pub fn picker(
        &mut self,
        title: &str,
        items: Vec<Choice>,
        filter: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.layer = Some(Layer::Picker(Picker {
            title: title.into(),
            items,
            cursor: 0,
            filter,
            scroll: ScrollHandle::new(),
            anchor: w.mouse_position(),
        }));
        if filter {
            self.modal_input("", "输入名称或路径筛选", w, cx)
        } else {
            w.focus(&self.focus, cx)
        }
        cx.notify()
    }
    pub fn form(&mut self, form: Form, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let (title, value, hint) = match &form {
            Form::Directory(_, true) => ("新建文件夹", String::new(), "输入文件夹名称"),
            Form::Directory(_, false) => ("新建文档", String::new(), "输入文件名，自动补上 .md"),
            Form::Rename(p) => (
                "重命名文档",
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                "修改名称后可预览引用变化",
            ),
            Form::Create(_, kind, _) => (
                match &**kind {
                    "notebook" => "新建笔记本",
                    "chapter" => "新建章节",
                    _ => "新建笔记",
                },
                String::new(),
                "输入名称，Enter 确认",
            ),
            Form::RenameItem(id) => (
                "重命名",
                self.library()?.catalog.get(id)?.name.clone(),
                "可在下一步检查受影响的引用",
            ),
            Form::Restore(id, _) => (
                "恢复笔记",
                self.library()?
                    .catalog
                    .trash
                    .iter()
                    .find(|n| n.id == *id)
                    .context("回收站中未找到")?
                    .items[0]
                    .name
                    .clone(),
                "名称已被占用时请更改名称",
            ),
            Form::Tags(id) => (
                "编辑标签",
                self.library()?.catalog.get(id)?.tags.join("，"),
                "多个标签用逗号分隔",
            ),
            Form::Link => (
                "插入网页链接",
                String::new(),
                "输入 https:// 或 http:// 开头的网址",
            ),
        };
        self.layer = Some(Layer::Form {
            title: title.into(),
            tip: hint.into(),
            form,
        });
        self.modal_input(&value, hint, w, cx);
        Ok(())
    }
    pub fn confirm(&mut self, title: &str, detail: impl Into<String>, action: Cmd) {
        self.layer = Some(Layer::Confirm {
            title: title.into(),
            detail: detail.into(),
            action,
        });
    }
    pub fn pick(&mut self, i: usize, w: &mut Window, cx: &mut Cx) -> Result<()> {
        if let Some(Layer::Picker(p)) = &self.layer {
            let q = self.field.read(cx).value();
            if let Some(choice) = p.visible(&q).get(i) {
                let cmd = choice.cmd.clone();
                self.layer = None;
                w.focus(&self.focus, cx);
                self.perform(cmd, w, cx)?;
            }
        }
        Ok(())
    }
    pub fn submit(&mut self, w: &mut Window, cx: &mut Cx) -> Result<()> {
        if self.field.read(cx).is_composing() {
            return Ok(());
        }
        let value = self.field.read(cx).value().trim().to_owned();
        match &self.layer {
            Some(Layer::Picker(p)) => return self.pick(p.cursor, w, cx),
            Some(Layer::Confirm { action, .. }) => {
                let cmd = action.clone();
                self.layer = None;
                return self.perform(cmd, w, cx);
            }
            Some(Layer::Form { form, .. }) => {
                let form = form.clone();
                self.layer = None;
                w.focus(&self.focus, cx);
                self.complete_form(form, &value, w, cx)?;
            }
            _ => {}
        }
        Ok(())
    }
}

impl Desk {
    pub fn overlay(&self, w: &Window, cx: &mut Cx) -> Option<AnyElement> {
        let p = self.colors();
        if let Some(message) = &self.active_task {
            return Some(
                row()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .justify_center()
                    .bg(rgba(0x11182752))
                    .child(
                        row()
                            .p_5()
                            .gap_2()
                            .rounded(px(9.))
                            .bg(p.overlay)
                            .shadow_lg()
                            .child(icon("loader", 18.))
                            .child(message.clone()),
                    )
                    .into_any_element(),
            );
        }
        let layer = self.layer.as_ref()?;
        let h = f32::from(w.viewport_size().height);
        let width = f32::from(w.viewport_size().width);
        let mut size: f32 = 470.;
        let mut content = col().gap(px(12.)).min_h_0();
        let mut actions = row().justify_end().gap_2().flex_shrink_0();
        let title: String;
        let mut menu = false;
        let mut menu_x = 0f32;
        let mut menu_y = 0f32;
        let cancel = || self.text_button("cancel", "取消", Cmd::Cancel, false, cx);
        let accept = |label: &str, cmd| self.text_button("ok", label.to_owned(), cmd, true, cx);
        match layer {
            Layer::Picker(pick) => {
                title = pick.title.clone();
                menu = !pick.filter;
                size = if menu { 315. } else { 580. };
                if pick.filter {
                    content = content.child(Input::new(&self.field));
                }
                let query = self.field.read(cx).value();
                let items = pick.visible(&query);
                if menu {
                    let title_height = if title.is_empty() { 0. } else { 34. };
                    let height = (items.len().max(1) as f32 * 34.)
                        .min((h - 210.).clamp(180., 510.))
                        + title_height
                        + 22.;
                    if title.is_empty() {
                        menu_x = width - size - 14.;
                        menu_y = 87.;
                    } else {
                        let x = f32::from(pick.anchor.x);
                        menu_x = if x > width * 0.65 {
                            x - size + 18.
                        } else {
                            x - 18.
                        };
                        menu_x = menu_x.clamp(14., (width - size - 14.).max(14.));
                        menu_y = (f32::from(pick.anchor.y) + 15.)
                            .clamp(48., (h - height - 20.).max(48.));
                    }
                }
                let mut rows = col()
                    .id("choices")
                    .w_full()
                    .track_scroll(&pick.scroll)
                    .max_h(px((h - 210.).clamp(180., 510.)))
                    .overflow_y_scroll();
                if items.is_empty() {
                    rows = rows.child(txt("没有匹配的条目").p_3().text_color(p.sub));
                }
                for (i, item) in items.iter().enumerate() {
                    let mut button = self
                        .button(format!("choice{i}"), Cmd::Pick(i), cx)
                        .w_full()
                        .h(px(if menu { 34. } else { 47. }))
                        .px(px(9.))
                        .flex_shrink_0()
                        .gap(px(10.))
                        .child(icon(item.icon, 16.))
                        .when(i == pick.cursor, |b| b.bg(p.selected).text_color(p.accent));
                    if menu {
                        button = button.child(txt(item.label.clone())).child(spacer()).child(
                            txt(item.detail.clone())
                                .text_color(p.sub)
                                .text_size(px(11.)),
                        );
                    } else {
                        button = button.child(
                            col()
                                .min_w_0()
                                .flex_1()
                                .child(txt(item.label.clone()))
                                .when(!item.detail.is_empty(), |b| {
                                    b.child(
                                        txt(item.detail.clone())
                                            .text_color(p.sub)
                                            .text_size(px(11.))
                                            .text_ellipsis_start(),
                                    )
                                }),
                        );
                    }
                    rows = rows.child(button)
                }
                content = content.child(rows);
            }
            Layer::Form {
                title: t,
                tip,
                form,
            } => {
                title = t.clone();
                if let Form::Create(parent, kind, _) = form
                    && kind != "notebook"
                    && let Some(lib) = &self.data.lib
                {
                    let dest = lib
                        .catalog
                        .get(parent)
                        .map_or("我的笔记", |n| n.path.as_str());
                    content = content.child(
                        self.button("form-parent", Cmd::CreateWhere, cx)
                            .w_full()
                            .px(px(9.))
                            .h(px(33.))
                            .bg(p.input)
                            .border_1()
                            .border_color(p.stroke)
                            .child(icon("folder", 15.))
                            .child(txt(dest.to_owned()))
                            .child(spacer())
                            .child(txt("更改位置").text_color(p.accent))
                            .child(icon("chevron-down", 14.)),
                    );
                }
                content = content
                    .child(txt(tip.clone()).text_color(p.sub))
                    .child(Input::new(&self.field));
                actions = actions.child(cancel()).child(accept("确定", Cmd::Submit));
            }
            Layer::Confirm {
                title: t, detail, ..
            } => {
                title = t.clone();
                content = content.child(div().line_height(px(22.)).child(detail.clone()));
                actions = actions.child(cancel()).child(accept("确定", Cmd::Submit));
            }
            Layer::Close { index, .. } => {
                title = "保存修改？".into();
                content = content.child(div().child(format!(
                        "关闭前是否保存「{}」的修改？",
                        self.docs
                            .get(*index)
                            .map_or("当前文档", |t| t.name.as_str())
                    )));
                actions = actions
                    .child(
                        self.text_button("discard", "放弃修改", Cmd::CloseChoice(false), false, cx)
                            .text_color(p.danger),
                    )
                    .child(spacer())
                    .child(cancel())
                    .child(accept("保存", Cmd::CloseChoice(true)));
            }
            Layer::Conflict {
                index,
                fingerprint,
                changes,
                left,
                right,
            } => {
                size = 1020.;
                title = "比较版本".into();
                let side = |name: &'static str, editor: &Entity<EditorState>| {
                    col()
                        .min_w_0()
                        .flex_1()
                        .h_full()
                        .gap_1()
                        .child(txt(name).text_color(p.accent))
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .bg(p.code)
                                .overflow_hidden()
                                .border_1()
                                .border_color(p.stroke)
                                .rounded(px(6.))
                                .child(
                                    Editor::new(editor)
                                        .readonly(true)
                                        .appearance(false)
                                        .bordered(false)
                                        .h(relative(1.))
                                        .text_size(px(13.))
                                        .line_height(px(21.)),
                                ),
                        )
                };
                content = content
                    .child(
                        row()
                            .gap_2()
                            .h(px((h * 0.40).min(430.)))
                            .child(side("磁盘版本", left))
                            .child(side("当前编辑", right)),
                    )
                    .child(
                        div()
                            .id("diff")
                            .max_h(px((h * 0.12).min(105.)))
                            .overflow_y_scroll()
                            .text_size(px(12.))
                            .child(changes[..changes.floor_char_boundary(20000)].to_owned()),
                    );
                if let Some(hash) = fingerprint {
                    actions = actions
                        .child(
                            self.text_button(
                                "overwrite",
                                "覆盖磁盘版本",
                                Cmd::Overwrite(*index, hash.clone()),
                                false,
                                cx,
                            )
                            .text_color(p.danger),
                        )
                        .child(self.text_button(
                            "reload",
                            "重新加载",
                            Cmd::Reload(*index),
                            false,
                            cx,
                        ));
                }
                actions = actions
                    .child(spacer())
                    .child(cancel())
                    .child(accept("另存为", Cmd::Save(true)));
            }
            Layer::Recovery(drafts) => {
                title = "恢复未保存的草稿".into();
                size = 600.;
                let mut rows = col().gap_2();
                for d in drafts {
                    rows =
                        rows.child(
                            row()
                                .gap_2()
                                .child(col().flex_1().min_w_0().child(txt(d.name.clone())).child(
                                    txt(d.path.clone()).text_color(p.sub).text_ellipsis_start(),
                                ))
                                .child(self.text_button(
                                    format!("discard-{}", d.id),
                                    "丢弃",
                                    Cmd::DropDraft(d.id.clone()),
                                    false,
                                    cx,
                                ))
                                .child(self.text_button(
                                    format!("restore-{}", d.id),
                                    "恢复",
                                    Cmd::RestoreDraft(d.id.clone()),
                                    true,
                                    cx,
                                )),
                        );
                }
                content = content.child(
                    div()
                        .id("drafts")
                        .max_h(px(h * 0.52))
                        .overflow_y_scroll()
                        .child(rows),
                );
                actions = actions.child(accept("稍后处理", Cmd::Cancel));
            }
            Layer::Preferences => {
                title = "设置".into();
                size = 530.;
                for (id, label, value) in [
                    (
                        "theme",
                        "外观模式",
                        match self.settings.theme {
                            ModeTheme::System => "跟随系统",
                            ModeTheme::Dark => "深色",
                            ModeTheme::Light => "浅色",
                        }
                        .to_string(),
                    ),
                    ("font", "正文字体", self.settings.reading_font.clone()),
                    (
                        "size",
                        "正文字号",
                        format!("{} px", self.settings.reading_size),
                    ),
                    ("line", "行距", format!("{:.1}", self.settings.line_height)),
                    (
                        "width",
                        "正文宽度",
                        format!("{} px", self.settings.reading_width),
                    ),
                    ("zoom", "文档缩放", format!("{}%", self.settings.zoom)),
                ] {
                    content = content.child(
                        row()
                            .gap_2()
                            .child(txt(label))
                            .child(spacer())
                            .child(self.glyph(
                                format!("-{id}"),
                                "chevron-left",
                                "上一项",
                                Cmd::Settings(id, -1),
                                cx,
                            ))
                            .child(txt(value).w(px(162.)).text_center().text_color(p.sub))
                            .child(self.glyph(
                                format!("+{id}"),
                                "chevron-right",
                                "下一项",
                                Cmd::Settings(id, 1),
                                cx,
                            )),
                    );
                }
                content = content
                    .child(edge(p))
                    .child(txt("Inkdown 1.0 RC · Rust + GPUI").text_color(p.sub));
                actions = actions
                    .child(self.text_button(
                        "import-state",
                        "导入旧版草稿与位置",
                        Cmd::ImportPreference,
                        false,
                        cx,
                    ))
                    .child(spacer())
                    .child(accept("完成", Cmd::Cancel));
            }
            Layer::Plan(_) | Layer::Rename(_) => {
                let (list, from, to, warnings) = match layer {
                    Layer::Plan(plan) => {
                        title = if plan.is_import() {
                            format!("导入 {} 篇笔记", plan.new_notes.len())
                        } else if plan.action == "trash" {
                            "移至回收站".into()
                        } else {
                            "检查笔记库操作".into()
                        };
                        (
                            &plan.changes,
                            plan.source.clone(),
                            plan.destination.clone(),
                            plan.warnings.join("\n"),
                        )
                    }
                    Layer::Rename(op) => {
                        title = "检查重命名引用".into();
                        (
                            &op.changes,
                            files::display(&op.from),
                            files::display(&op.to),
                            op.warnings.join("\n"),
                        )
                    }
                    _ => unreachable!(),
                };
                size = 710.;
                if !from.is_empty() {
                    content =
                        content.child(div().text_color(p.sub).child(format!("{from}  →  {to}")));
                }
                let mut rows = col().gap_1();
                if !warnings.is_empty() {
                    rows = rows.child(div().text_color(p.danger).child(warnings));
                }
                for (j, change) in list.iter().enumerate() {
                    rows = rows
                        .child(
                            self.button(format!("ref{j}"), Cmd::Review(j), cx)
                                .h(px(34.))
                                .px_2()
                                .child(icon(
                                    if change.selected {
                                        "square-check"
                                    } else {
                                        "square"
                                    },
                                    15.,
                                ))
                                .child(
                                    txt(format!(
                                        "{}  ·  {} 处{}",
                                        files::display(&change.path),
                                        change.count,
                                        if change.buffer_hash.is_some() {
                                            " · 仅更新编辑缓冲"
                                        } else {
                                            ""
                                        }
                                    ))
                                    .text_ellipsis_start(),
                                ),
                        )
                        .child(
                            div()
                                .p_2()
                                .bg(p.code)
                                .text_size(px(12.))
                                .child(change.preview.clone()),
                        );
                }
                if let Layer::Plan(plan) = layer {
                    for n in &plan.new_notes {
                        rows = rows.child(txt(n.clone()).py_1())
                    }
                }
                content = content.child(
                    div()
                        .id("refs")
                        .max_h(px(h * 0.5))
                        .overflow_y_scroll()
                        .child(rows),
                );
                actions = actions
                    .child(cancel())
                    .child(accept("确认执行", Cmd::Apply));
            }
            Layer::Export(pdf) => {
                size = 940.;
                title = "导出 PDF".into();
                content = content.child(self.pdf_panel(pdf, h, cx));
                actions = actions
                    .child(cancel())
                    .child(accept("保存 PDF", Cmd::WritePdf));
            }
            Layer::Report(t, text) => {
                size = 680.;
                title = t.clone();
                content = content.child(
                    div()
                        .id("details")
                        .max_h(px(h * 0.6))
                        .overflow_y_scroll()
                        .child(gpui_base::SelectableText::new("details-text", text.clone())),
                );
                actions = actions.child(accept("关闭", Cmd::Cancel));
            }
        }
        let mut panel = col()
            .occlude()
            .id("modal")
            .w(px(size.min(width - 40.)))
            .max_h(px(h - 72.))
            .bg(p.overlay)
            .border_1()
            .border_color(p.stroke)
            .rounded(px(10.))
            .shadow_lg()
            .p(px(if menu { 7. } else { 19. }))
            .gap(px(if menu { 4. } else { 14. }))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if !title.is_empty() {
            panel = panel.child(
                row()
                    .px_1()
                    .child(
                        txt(title)
                            .text_size(px(if menu { 13. } else { 17. }))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(spacer())
                    .child(self.glyph("close-layer", "x", "关闭", Cmd::Cancel, cx)),
            );
        }
        panel = panel.child(content);
        if let Some(e) = &self.error {
            panel = panel.child(
                div()
                    .id("modal-error")
                    .max_h(px(60.))
                    .overflow_y_scroll()
                    .text_color(p.danger)
                    .child(e.clone()),
            );
        }
        if !matches!(layer, Layer::Picker(_)) {
            panel = panel.child(actions);
        }
        Some(
            row()
                .absolute()
                .inset_0()
                .flex()
                .occlude()
                .when(!menu, |r| r.justify_center().bg(rgba(0x11182752)))
                .when(menu, |r| {
                    r.items_start()
                        .justify_start()
                        .pt(px(menu_y))
                        .pl(px(menu_x))
                        .bg(rgba(0x0405060b))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, w, cx| {
                        cx.stop_propagation();
                        s.act(Cmd::Cancel, w, cx)
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }
}
