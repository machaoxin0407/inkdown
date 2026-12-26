//! File browser, notebook hierarchy, outline, recent documents and search results.
use super::*;

#[derive(Clone)]
pub struct MoveItem {
    pub id: String,
    pub name: String,
}
impl Render for MoveItem {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .p_2()
            .rounded_md()
            .bg(rgb(0x226abe))
            .text_color(white())
            .child(self.name.clone())
    }
}
impl Desk {
    fn node(
        &self,
        id: String,
        level: usize,
        (glyph, label): (&'static str, String),
        cmd: Cmd,
        active: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        let p = self.colors();
        self.button(id, cmd, cx)
            .w_full()
            .h(px(32.))
            .px(px(7.))
            .pl(px(9. + level.min(10) as f32 * 15.))
            .flex_shrink_0()
            .child(icon(glyph, 15.))
            .child(txt(label))
            .when(active, |b| {
                b.bg(p.selected).text_color(p.accent).child(
                    div()
                        .absolute()
                        .left_0()
                        .w(px(3.))
                        .h(px(16.))
                        .bg(p.accent)
                        .rounded_full(),
                )
            })
    }
    fn file_nodes(&self, folder: &Path, level: usize, mut tree: Div, cx: &Cx) -> Div {
        let Some(nodes) = self.data.entries.get(folder) else {
            return tree;
        };
        let limit = *self.data.limits.get(folder).unwrap_or(&150);
        for entry in nodes.iter().take(limit) {
            let path = &entry.path;
            let open = self.settings.expanded.contains(&files::display(path));
            let active = self.current().is_some_and(|t| t.path == *path);
            let command = if entry.folder {
                Cmd::ToggleDir(path.clone())
            } else {
                Cmd::Open(path.clone())
            };
            let glyph = if entry.folder {
                if open { "folder-open" } else { "folder" }
            } else {
                "file-text"
            };
            let id = files::display(path);
            tree = tree.child(
                row()
                    .w_full()
                    .flex_shrink_0()
                    .child(
                        self.node(
                            id.clone(),
                            level,
                            (glyph, entry.name.clone()),
                            command,
                            active,
                            cx,
                        )
                        .flex_1()
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener({
                                let path = path.clone();
                                move |s, _, w, cx| s.act(Cmd::FileActions(path.clone()), w, cx)
                            }),
                        ),
                    )
                    .when(entry.folder && open, |r| {
                        r.child(
                            self.glyph(
                                format!("new-{id}"),
                                "plus",
                                "在此目录新建文档",
                                Cmd::StartForm(Form::Directory(path.clone(), false)),
                                cx,
                            )
                            .text_color(self.colors().sub)
                            .w(px(23.)),
                        )
                    })
                    .when(active || self.data.target.as_ref() == Some(path), |r| {
                        r.child(
                            self.glyph(
                                format!("more-{id}"),
                                "ellipsis",
                                "文件操作",
                                Cmd::FileActions(path.clone()),
                                cx,
                            )
                            .text_color(self.colors().sub),
                        )
                    }),
            );
            if entry.folder && open {
                tree = self.file_nodes(path, level + 1, tree, cx);
            }
        }
        if nodes.len() > limit {
            tree = tree.child(
                self.button(
                    format!("more-{}", files::display(folder)),
                    Cmd::More(folder.to_owned()),
                    cx,
                )
                .p_2()
                .text_color(self.colors().accent)
                .child(format!("显示更多 · 还剩 {} 项", nodes.len() - limit)),
            );
        }
        tree
    }
    fn books(&self, parent: &str, level: usize, mut tree: Div, cx: &Cx) -> Div {
        let Some(lib) = &self.data.lib else {
            return tree;
        };
        let p = self.colors();
        let limit = *self.data.limits.get(&lib.root.join(parent)).unwrap_or(&150);
        let items = lib.catalog.children(parent, &self.settings.sort);
        let current_parent = self.current_note().map(|note| note.parent.as_str());
        for n in items.iter().take(limit) {
            let active = if n.note() {
                self.current()
                    .is_some_and(|t| t.path == lib.root.join(&n.path))
            } else {
                self.data.selected == n.id && current_parent != Some(n.id.as_str())
            };
            let folded = self.settings.collapsed.contains(&n.id);
            let glyph = if n.note() {
                "file-text"
            } else if n.book() {
                "book-marked"
            } else if folded {
                "folder"
            } else {
                "folder-open"
            };
            let cmd = if n.note() {
                Cmd::Open(lib.root.join(&n.path))
            } else {
                Cmd::SelectItem(n.id.clone())
            };
            let transfer = MoveItem {
                id: n.id.clone(),
                name: n.name.clone(),
            };
            let target = n.id.clone();
            let context_id = n.id.clone();
            let line = self
                .node(
                    format!("item-{}", n.id),
                    level,
                    (glyph, n.name.clone()),
                    cmd,
                    active,
                    cx,
                )
                .flex_1()
                .on_drag(transfer, |item, _, _, cx| cx.new(|_| item.clone()))
                .on_drop(cx.listener(move |s, d: &MoveItem, w, cx| {
                    s.act(Cmd::DropItem(d.id.clone(), target.clone()), w, cx)
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, _, w, cx| s.act(Cmd::ItemMenu(context_id.clone()), w, cx)),
                )
                .when(!n.note(), |b| {
                    let color = u32::from_str_radix(n.color.trim_start_matches('#'), 16)
                        .unwrap_or(0x3987c8);
                    b.font_weight(FontWeight::MEDIUM)
                        .child(
                            div()
                                .flex_shrink_0()
                                .size(px(6.))
                                .rounded_full()
                                .bg(rgb(color)),
                        )
                        .child(spacer())
                        .child(icon(
                            if folded {
                                "chevron-right"
                            } else {
                                "chevron-down"
                            },
                            13.,
                        ))
                });
            tree = tree.child(
                row()
                    .flex_shrink_0()
                    .child(line)
                    .when(!n.note(), |r| {
                        r.child(
                            self.glyph(
                                format!("new-{}", n.id),
                                "plus",
                                "在此处新建笔记",
                                Cmd::StartForm(Form::Create(n.id.clone(), "note".into(), None)),
                                cx,
                            )
                            .text_color(p.sub)
                            .w(px(22.)),
                        )
                    })
                    .child(
                        self.glyph(
                            format!("more-{}", n.id),
                            "ellipsis",
                            "笔记操作",
                            Cmd::ItemMenu(n.id.clone()),
                            cx,
                        )
                        .text_color(p.sub)
                        .w(px(22.)),
                    ),
            );
            if !folded && !n.note() {
                tree = self.books(&n.id, level + 1, tree, cx);
            }
        }
        if items.len() > limit {
            tree = tree.child(
                self.button(
                    format!("next-book-{parent}"),
                    Cmd::More(lib.root.join(parent)),
                    cx,
                )
                .p_2()
                .text_color(p.accent)
                .child("显示更多"),
            );
        }
        tree
    }
    pub(super) fn side_panel(&self, cx: &Cx) -> Div {
        let p = self.colors();
        let searching = !self.sidebar_query.trim().is_empty();
        let title = match self.side {
            Side::Books => "笔记本",
            Side::Files => "文件",
            Side::Outline => "文档大纲",
            Side::Recent => "最近打开",
        };
        let mut head = row()
            .h(px(44.))
            .flex_shrink_0()
            .px(px(6.))
            .gap(px(8.))
            .child(icon(
                match self.side {
                    Side::Books => "notebook-tabs",
                    Side::Files => "folder",
                    Side::Outline => "list-tree",
                    Side::Recent => "clock-arrow-left",
                },
                18.,
            ))
            .child(
                txt(title)
                    .text_size(px(16.))
                    .font_weight(FontWeight::MEDIUM),
            );
        if self.side == Side::Outline {
            head = head.child(pill(
                self.current()
                    .map_or(0, |t| t.article.headings.len())
                    .to_string(),
                p,
            ))
        }
        head = head.child(spacer());
        if self.side == Side::Files {
            head = head
                .child(self.glyph("open", "file-plus", "打开文档   Ctrl+O", Cmd::PickFiles, cx))
                .child(self.glyph("workspace", "folder-open", "选择文件夹", Cmd::Folder, cx));
        }
        if self.side == Side::Books {
            head =
                head.child(self.glyph("books-menu", "ellipsis", "笔记库操作", Cmd::LibraryMenu, cx))
        }
        if self.compact {
            head = head.child(self.glyph("drawer-close", "x", "关闭侧边栏", Cmd::ToggleSide, cx));
        }
        let mut view = col()
            .w(px(self.settings.side_width))
            .h_full()
            .flex_shrink_0()
            .px(px(9.))
            .child(head);
        let mut tree = col().w_full().gap(px(2.)).pb(px(18.));
        let can_create =
            self.side == Side::Files || (self.side == Side::Books && self.data.lib.is_some());
        if self.side != Side::Books || self.data.lib.is_some() {
            view = view.child(
                row()
                    .gap(px(6.))
                    .flex_shrink_0()
                    .mb(px(9.))
                    .child(
                        row()
                            .flex_1()
                            .min_w_0()
                            .bg(p.input)
                            .h(px(32.))
                            .border_1()
                            .border_color(p.stroke)
                            .rounded(px(5.))
                            .px_2()
                            .gap(px(6.))
                            .text_color(p.sub)
                            .child(icon("search", 14.))
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&self.sidebar_field)
                                        .appearance(false)
                                        .bordered(false),
                                ),
                            ),
                    )
                    .when(can_create, |b| {
                        b.child(
                            self.control("new", "plus", "新建   Ctrl+N", Cmd::New, cx)
                                .text_color(p.accent),
                        )
                    }),
            );
        }
        let filter = self.sidebar_query.to_lowercase();
        if searching && matches!(self.side, Side::Files | Side::Books) {
            if self.side == Side::Books && self.current_book().is_some() {
                tree = tree.child(
                    self.button("book-scope", Cmd::LimitBook, cx)
                        .h(px(30.))
                        .px_2()
                        .child(icon(
                            if self.data.limit_book.is_some() {
                                "square-check"
                            } else {
                                "square"
                            },
                            14.,
                        ))
                        .child("仅当前笔记本"),
                );
            }
            tree = tree.child(
                txt(if self.data.searching || self.data.indexing {
                    "搜索中…".into()
                } else {
                    format!("{} 条结果", self.hit_list.len())
                })
                .p_2()
                .text_color(p.sub),
            );
            for (i, h) in self.hit_list.iter().enumerate() {
                let local = self
                    .active_root()
                    .and_then(|root| h.path.strip_prefix(root).ok())
                    .unwrap_or(&h.path);
                tree = tree.child(
                    self.button(format!("hit{i}"), Cmd::Hit(h.clone()), cx)
                        .flex_col()
                        .items_start()
                        .gap_1()
                        .p_2()
                        .flex_shrink_0()
                        .child(
                            txt(format!("{}  ·  {}", local.to_string_lossy(), h.line + 1))
                                .w_full()
                                .text_ellipsis_start()
                                .text_color(p.accent),
                        )
                        .child(
                            txt(h.excerpt.clone())
                                .w_full()
                                .text_size(px(12.))
                                .text_color(p.sub),
                        ),
                );
            }
        } else {
            match self.side {
                Side::Outline => {
                    if let Some(t) = self.current() {
                        let anchor = t.pinned_heading.unwrap_or_else(|| {
                            if t.progress >= 1. {
                                t.article.blocks.len()
                            } else {
                                t.top
                            }
                        });
                        let current = t.article.headings.iter().rposition(|h| h.block <= anchor);
                        let mut folded = None;
                        for (i, h) in t.article.headings.iter().enumerate() {
                            if !searching && folded.is_some_and(|n| h.level > n) {
                                continue;
                            }
                            folded = None;
                            if !h.title.to_lowercase().contains(&filter) {
                                continue;
                            }
                            let children = t
                                .article
                                .headings
                                .get(i + 1)
                                .is_some_and(|next| next.level > h.level);
                            let hidden = self.data.folded.contains(&i);
                            if children && hidden {
                                folded = Some(h.level)
                            }
                            let selected = Some(i) == current;
                            tree = tree.child(
                                row()
                                    .h(px(32.))
                                    .flex_shrink_0()
                                    .pl(px(5. + (h.level - 1) as f32 * 12.))
                                    .rounded(px(5.))
                                    .when(selected, |b| {
                                        b.bg(p.selected).child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .h(px(16.))
                                                .w(px(3.))
                                                .bg(p.accent)
                                                .rounded_full(),
                                        )
                                    })
                                    .when(children, |b| {
                                        b.child(
                                            self.glyph(
                                                format!("fold{i}"),
                                                if hidden {
                                                    "chevron-right"
                                                } else {
                                                    "chevron-down"
                                                },
                                                "折叠或展开",
                                                Cmd::ToggleHeading(i),
                                                cx,
                                            )
                                            .size(px(20.))
                                            .text_color(p.sub),
                                        )
                                    })
                                    .when(!children, |b| b.child(div().w(px(20.))))
                                    .child(
                                        self.button(format!("heading{i}"), Cmd::Goto(h.block), cx)
                                            .flex_1()
                                            .px_1()
                                            .h_full()
                                            .child(txt(h.title.clone()).text_color(if selected {
                                                p.accent
                                            } else {
                                                p.ink
                                            })),
                                    ),
                            );
                        }
                        if t.article.headings.is_empty() {
                            tree = tree.child(txt("当前文档没有标题").text_color(p.faint).p_2())
                        }
                    }
                }
                Side::Files => {
                    if let Some(root) = &self.data.workspace {
                        tree = tree.child(
                            row()
                                .h(px(30.))
                                .px_1()
                                .flex_shrink_0()
                                .child(
                                    txt(root
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string())
                                    .text_color(p.sub),
                                )
                                .child(spacer())
                                .child(self.glyph(
                                    "root-actions",
                                    "ellipsis",
                                    "文件夹操作",
                                    Cmd::FileActions(root.clone()),
                                    cx,
                                )),
                        );
                        tree = self.file_nodes(root, 0, tree, cx);
                    } else {
                        tree = tree.child(
                            self.button("folder-empty", Cmd::Folder, cx)
                                .p_3()
                                .w_full()
                                .bg(p.input)
                                .border_1()
                                .border_color(p.line)
                                .child(icon("folder-open", 17.))
                                .child("打开文件夹")
                                .child(spacer())
                                .child(icon("chevron-right", 14.)),
                        );
                    }
                    let extra: Vec<_> = self
                        .docs
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| {
                            !t.named()
                                || self
                                    .data
                                    .workspace
                                    .as_ref()
                                    .is_none_or(|root| !t.path.starts_with(root))
                        })
                        .collect();
                    if !extra.is_empty() {
                        tree = tree.child(
                            txt("已打开")
                                .text_color(p.sub)
                                .text_size(px(12.))
                                .mt_3()
                                .mx_2()
                                .mb_1(),
                        );
                    }
                    for (i, t) in extra {
                        tree = tree.child(self.node(
                            format!("outside{i}"),
                            0,
                            ("file-text", t.name.clone()),
                            Cmd::ChooseTab(i),
                            i == self.active,
                            cx,
                        ));
                    }
                    if self.data.workspace.is_none() && !self.settings.recent.is_empty() {
                        tree = tree.child(
                            txt("最近访问")
                                .text_color(p.sub)
                                .text_size(px(12.))
                                .mt_3()
                                .mx_2()
                                .mb_1(),
                        );
                        for (i, path) in self.settings.recent.iter().take(8).enumerate() {
                            let f = PathBuf::from(path);
                            tree = tree.child(
                                self.node(
                                    format!("visited{i}"),
                                    0,
                                    (
                                        "file",
                                        f.file_name()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .to_string(),
                                    ),
                                    Cmd::Open(f),
                                    false,
                                    cx,
                                ),
                            );
                        }
                    }
                }
                Side::Recent => {
                    for (i, path) in self
                        .settings
                        .recent
                        .iter()
                        .enumerate()
                        .filter(|(_, path)| path.to_lowercase().contains(&filter))
                    {
                        let f = PathBuf::from(path);
                        tree = tree.child(
                            self.button(format!("recent{i}"), Cmd::Open(f.clone()), cx)
                                .flex_col()
                                .items_start()
                                .flex_shrink_0()
                                .p_2()
                                .gap(px(3.))
                                .child(
                                    txt(f
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string())
                                    .w_full(),
                                )
                                .child(
                                    txt(path.clone())
                                        .text_size(px(11.))
                                        .text_color(p.sub)
                                        .w_full()
                                        .text_ellipsis_start(),
                                ),
                        );
                    }
                    if self.settings.recent.is_empty() {
                        tree = tree.child(txt("暂无最近打开的文档").p_2().text_color(p.sub));
                    }
                }
                Side::Books => {
                    if let Some(lib) = &self.data.lib {
                        if self.data.pending {
                            tree = tree.child(self.text_button(
                                "recover",
                                "恢复未完成的操作",
                                Cmd::Recover(false),
                                true,
                                cx,
                            ));
                        }
                        if !lib.catalog.missing.is_empty() {
                            tree = tree.child(self.text_button(
                                "identity",
                                "核对外部移动的笔记",
                                Cmd::Association,
                                false,
                                cx,
                            ));
                        }
                        tree = tree.child(
                            self.button("library", Cmd::LibraryMenu, cx)
                                .h(px(30.))
                                .px_2()
                                .child(
                                    txt(lib
                                        .root
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string())
                                    .text_color(p.sub),
                                )
                                .child(spacer())
                                .child(icon("chevron-down", 14.)),
                        );
                        tree = self.books("", 0, tree, cx);
                        tree = tree.child(
                            self.button(
                                "book-add",
                                Cmd::StartForm(Form::Create("".into(), "notebook".into(), None)),
                                cx,
                            )
                            .h(px(34.))
                            .px_2()
                            .text_color(p.accent)
                            .child(icon("plus", 15.))
                            .child("新建笔记本"),
                        );
                    } else {
                        tree = tree.gap(px(10.)).px_2().pt_2();
                        if !self.settings.unavailable.is_empty() {
                            tree = tree
                                .child(txt("找不到上次的笔记库"))
                                .child(
                                    div()
                                        .text_color(p.sub)
                                        .child(self.settings.unavailable.clone()),
                                )
                                .child(self.text_button(
                                    "retry",
                                    "重试原路径",
                                    Cmd::RetryLibrary,
                                    false,
                                    cx,
                                ))
                                .child(self.text_button(
                                    "forget",
                                    "忘记此路径",
                                    Cmd::ForgetLibrary,
                                    false,
                                    cx,
                                ));
                        }
                        tree = tree
                            .child(self.text_button(
                                "newlib",
                                "创建笔记库",
                                Cmd::OpenLibrary(true),
                                true,
                                cx,
                            ))
                            .child(self.text_button(
                                "openlib",
                                "打开原生笔记库",
                                Cmd::OpenLibrary(false),
                                false,
                                cx,
                            ))
                            .child(self.text_button(
                                "migrate",
                                "迁移 0.5 版笔记库",
                                Cmd::Migrate,
                                false,
                                cx,
                            ))
                            .child(self.text_button(
                                "recover-db",
                                "从备份恢复到副本",
                                Cmd::RestoreLibrary(false),
                                false,
                                cx,
                            ))
                            .child(self.text_button(
                                "recover-tree",
                                "按文件夹重建副本",
                                Cmd::RestoreLibrary(true),
                                false,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.sub)
                                    .line_height(px(21.))
                                    .child(
                                        "新库请选择空文件夹。迁移会创建独立副本并保留旧库备份。",
                                    ),
                            );
                    }
                }
            }
        }
        view.child(
            div()
                .id(format!("sidebar-{:?}", self.side))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(tree),
        )
    }
}
