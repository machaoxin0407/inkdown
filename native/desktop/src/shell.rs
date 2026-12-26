//! Native frame, split editor and reading viewport.
mod sidebar;
use super::*;
impl Desk {
    fn separator(&self, drag: Drag, cx: &Cx) -> Stateful<Div> {
        let p = self.colors();
        let focus = if drag == Drag::Split {
            &self.split_focus
        } else {
            &self.rail_focus
        };
        div()
            .track_focus(focus)
            .id(if drag == Drag::Split {
                "splitter"
            } else {
                "rail"
            })
            .tab_index(0)
            .w(px(5.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .justify_center()
            .cursor_col_resize()
            .hover(move |b| b.bg(p.selected))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, w, cx| {
                    s.drag = Some(drag);
                    w.focus(
                        if drag == Drag::Split {
                            &s.split_focus
                        } else {
                            &s.rail_focus
                        },
                        cx,
                    );
                    cx.stop_propagation();
                }),
            )
            .child(div().w(px(1.)).h_full().bg(p.line))
            .focus(move |b| b.bg(p.selected))
    }
    fn content(&self, cx: &Cx) -> Div {
        let p = self.colors();
        let Some(t) = self.current() else {
            return col()
                .size_full()
                .justify_center()
                .items_center()
                .gap(px(16.))
                .child(div().text_color(p.accent).child(icon("feather", 45.)))
                .child(
                    txt("墨页")
                        .text_size(px(25.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    txt(if self.settings.show_library && self.data.lib.is_some() {
                        "选择一篇笔记，或按 Ctrl+N 新建。"
                    } else {
                        "选择一份 Markdown 文档，或将文件拖到这里。"
                    })
                    .text_color(p.sub),
                )
                .child(
                    row()
                        .gap_3()
                        .child(self.text_button("pick-empty", "打开文档", Cmd::PickFiles, true, cx))
                        .child(self.text_button("new-empty", "新建文档", Cmd::NewTab, false, cx)),
                );
        };
        let mut panel = col().flex_1().min_w_0().h_full().overflow_hidden();
        if self.docs.len() > 1 {
            panel = panel.child(self.tabs(cx));
        }
        let mut crumb = row()
            .h(px(42.))
            .flex_shrink_0()
            .px(px(11.))
            .gap_1()
            .border_b_1()
            .border_color(p.line)
            .child(
                self.glyph(
                    "back",
                    "arrow-left",
                    "后退   Alt+←",
                    Cmd::Navigate(false),
                    cx,
                )
                .text_color(if self.back.is_empty() { p.faint } else { p.ink })
                .when(self.back.is_empty(), |b| b.opacity(0.5)),
            )
            .child(
                self.glyph(
                    "forward",
                    "arrow-right",
                    "前进   Alt+→",
                    Cmd::Navigate(true),
                    cx,
                )
                .text_color(p.sub)
                .when(self.next.is_empty(), |b| b.opacity(0.5)),
            );
        if let Some(dir) = t.path.parent().filter(|p| p.file_name().is_some())
            && !self.compact
        {
            crumb = crumb
                .child(
                    self.button("crumb", Cmd::Locate, cx)
                        .max_w(px(175.))
                        .text_color(p.sub)
                        .child(txt(dir.file_name().unwrap().to_string_lossy().to_string())),
                )
                .child(icon("chevron-right", 13.));
        }
        crumb = crumb
            .child(
                txt(self
                    .current_note()
                    .map_or_else(|| t.name.clone(), |n| n.name.clone()))
                .min_w_0()
                .max_w(px(420.)),
            )
            .when(t.dirty, |b| {
                b.child(div().size(px(5.)).rounded_full().bg(p.accent))
            })
            .child(spacer());
        if !self.compact
            && self.main_left < 365.
            && let Some(n) = self.current_note()
        {
            for (j, tag) in n
                .tags
                .iter()
                .take(if t.mode == Mode::Read { 3 } else { 1 })
                .enumerate()
            {
                crumb = crumb.child(
                    self.button(format!("tag-{j}"), Cmd::TagSearch(format!("#{tag}")), cx)
                        .rounded_full()
                        .px(px(8.))
                        .h(px(22.))
                        .max_w(px(106.))
                        .text_color(p.accent)
                        .bg(p.selected)
                        .child(txt(format!("#{tag}")).text_size(px(12.))),
                );
            }
            crumb = crumb.child(
                self.glyph(
                    "edit-tags",
                    "tags",
                    "编辑标签",
                    Cmd::StartForm(Form::Tags(n.id.clone())),
                    cx,
                )
                .text_color(p.sub),
            );
        }
        if t.mode != Mode::Read {
            crumb = crumb
                .child(
                    self.button("insert", Cmd::InsertMenu, cx)
                        .h(px(28.))
                        .px_2()
                        .text_color(p.accent)
                        .child(icon("plus", 15.))
                        .child("插入")
                        .child(icon("chevron-down", 13.)),
                )
                .child(self.glyph("undo", "undo-2", "撤销   Ctrl+Z", Cmd::Undo(false), cx))
                .child(self.glyph("redo", "redo-2", "重做   Ctrl+Y", Cmd::Undo(true), cx));
        } else if t.named() {
            crumb = crumb.child(self.glyph("pdf-short", "file-down", "导出 PDF", Cmd::Pdf, cx));
        }
        panel = panel.child(crumb);
        if t.external {
            panel = panel.child(
                row()
                    .px_3()
                    .h(px(39.))
                    .gap_2()
                    .flex_shrink_0()
                    .bg(p.selected)
                    .child(txt("文件已被外部修改或移动，保存前请核对版本。").flex_1())
                    .child(self.text_button(
                        "compare",
                        "比较版本",
                        Cmd::Compare(self.active),
                        false,
                        cx,
                    )),
            );
        }
        if t.manual {
            panel = panel.child(
                row()
                    .gap(px(9.))
                    .h(px(38.))
                    .flex_shrink_0()
                    .px_3()
                    .bg(p.hover)
                    .child(txt(if t.live {
                        "大文档 · 实时预览"
                    } else if t.parsed != Some(t.revision) {
                        "大文档 · 预览待刷新"
                    } else {
                        "大文档 · 手动预览"
                    }))
                    .child(spacer())
                    .child(
                        self.button("refresh-preview", Cmd::Preview(false), cx)
                            .child("刷新预览")
                            .text_color(p.accent),
                    )
                    .child(
                        self.button("live", Cmd::Preview(true), cx)
                            .child(if t.live {
                                "改为手动预览"
                            } else {
                                "启用实时预览"
                            })
                            .text_color(p.accent),
                    ),
            );
        }
        if let Some(f) = &self.find {
            panel = panel.child(
                row()
                    .justify_end()
                    .flex_shrink_0()
                    .px_3()
                    .py_1()
                    .gap_1()
                    .bg(p.hover)
                    .child(div().w(px(280.)).child(Input::new(&self.find_field)))
                    .child(
                        txt(if f.hits.is_empty() {
                            "0 / 0".into()
                        } else {
                            format!("{} / {}", f.selected + 1, f.hits.len())
                        })
                        .px_2()
                        .text_color(p.sub),
                    )
                    .child(
                        self.button("case", Cmd::ToggleCase, cx)
                            .px_1()
                            .child("Aa")
                            .when(f.sensitive, |b| b.bg(p.selected).text_color(p.accent)),
                    )
                    .child(self.glyph("prev", "chevron-up", "上一个", Cmd::NextMatch(-1), cx))
                    .child(self.glyph("next", "chevron-down", "下一个", Cmd::NextMatch(1), cx))
                    .child(self.glyph("hide-find", "x", "关闭查找", Cmd::Cancel, cx)),
            );
        }
        let mut body = row().min_h_0().flex_1().overflow_hidden();
        if t.mode != Mode::Read
            && let Some(e) = &t.editor
        {
            let font_size = 14. * self.settings.zoom as f32 / 100.;
            let owner = cx.weak_entity();
            let id = t.id.clone();
            body = body.child(
                div()
                    .h_full()
                    .min_w_0()
                    .w(relative(if t.mode == Mode::Edit {
                        1.
                    } else {
                        self.settings.ratio
                    }))
                    .child(
                        Editor::new(e)
                            .on_paste(move |item, w, cx| {
                                Self::paste_image(item, w, cx, &owner, &id)
                            })
                            .appearance(false)
                            .bordered(false)
                            .h(relative(1.))
                            .text_size(px(font_size))
                            .line_height(px(font_size * 1.65))
                            .font_family("Cascadia Mono"),
                    ),
            );
        }
        if t.mode == Mode::Split {
            body = body.child(self.separator(Drag::Split, cx));
        }
        if t.mode != Mode::Edit {
            let weak = cx.weak_entity();
            body = body.child(
                div()
                    .id("preview")
                    .relative()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, _, w, cx| w.focus(&s.focus, cx)),
                    )
                    .child(
                        list(self.page_scroll.clone(), move |i, w, cx| {
                            let Some(view) = weak.upgrade() else {
                                return div().into_any_element();
                            };
                            view.read(cx).block_view(i, view.clone(), w)
                        })
                        .size_full(),
                    )
                    .child(gpui_base::Scrollbar::vertical(&self.page_scroll)),
            );
        }
        panel.child(body)
    }
}
impl Render for Desk {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let p = self.colors();
        if let Some(plan) = &self.scenario {
            plan.input_frame(w);
        }
        let sz = w.viewport_size();
        let width = f32::from(sz.width);
        self.compact = width <= 920.;
        self.main_left = 13.
            + if !self.compact && self.side_visible() {
                self.settings.side_width + 5.
            } else {
                0.
            };
        let mut frame = row()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .rounded(px(9.))
            .border_1()
            .border_color(p.line)
            .bg(p.panel);
        if !self.compact && self.side_visible() {
            frame = frame
                .child(self.side_panel(cx))
                .child(self.separator(Drag::Sidebar, cx))
        }
        frame = frame.child(self.content(cx));
        if self.compact && self.drawer {
            frame = frame
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x00000045))
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, w, cx| s.act(Cmd::ToggleSide, w, cx)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .h_full()
                        .bg(p.overlay)
                        .shadow_lg()
                        .occlude()
                        .child(self.side_panel(cx)),
                );
        }
        if let Some(e) = &self.error {
            frame = frame.child(
                row()
                    .absolute()
                    .top(px(8.))
                    .right(px(10.))
                    .max_w(px((width - 74.).min(620.)))
                    .rounded(px(8.))
                    .bg(p.overlay)
                    .border_1()
                    .border_color(p.line)
                    .pl_3()
                    .py_2()
                    .pr_1()
                    .gap_2()
                    .shadow_md()
                    .occlude()
                    .child(div().text_color(p.danger).child(icon("circle-alert", 17.)))
                    .child(div().min_w_0().child(e.clone()))
                    .child(self.glyph("clear", "x", "关闭提示", Cmd::Clear, cx)),
            );
        } else if let Some((msg, _)) = &self.msg {
            frame = frame.child(
                row()
                    .absolute()
                    .bottom(px(20.))
                    .right(px(20.))
                    .rounded(px(8.))
                    .bg(p.overlay)
                    .border_1()
                    .border_color(p.line)
                    .p_3()
                    .gap_2()
                    .shadow_md()
                    .occlude()
                    .child(icon("check", 16.))
                    .child(msg.clone()),
            );
        }
        if let Some(t) = self.current()
            && t.progress > 0.
            && t.mode != Mode::Edit
        {
            frame = frame.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w(relative(t.progress))
                    .h(px(2.))
                    .bg(p.accent),
            );
        }
        let overlay = self.overlay(w, cx);
        let weak = cx.weak_entity();
        col()
            .id("inkdown")
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .bg(linear_gradient(
                115.,
                linear_color_stop(p.top, 0.),
                linear_color_stop(p.bottom, 1.),
            ))
            .font_family("Microsoft YaHei UI")
            .text_size(px(13.))
            .text_color(p.ink)
            .capture_key_down(cx.listener(Self::on_key))
            .on_mouse_move(cx.listener(|s, ev: &MouseMoveEvent, w, cx| {
                if ev.pressed_button != Some(MouseButton::Left) {
                    s.drag = None;
                    return;
                }
                let x = f32::from(ev.position.x);
                match s.drag {
                    Some(Drag::Split) => {
                        s.settings.ratio = ((x - s.main_left)
                            / (f32::from(w.viewport_size().width) - s.main_left - 13.))
                            .clamp(0.28, 0.72)
                    }
                    Some(Drag::Sidebar) => s.settings.side_width = (x - 13.).clamp(218., 420.),
                    None => return,
                }
                s.reflow(true);
                s.session_dirty = true;
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, _| s.drag = None))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        // GPUI 0.3 translates FileDrop::Entered into a mouse move after
                        // input-modality tracking. Reconcile the hover hit test when the
                        // previous event was a keyboard shortcut, entirely within GPUI.
                        w.on_mouse_event(|event: &MouseMoveEvent, phase, w, cx| {
                            if phase == DispatchPhase::Capture
                                && w.last_input_was_keyboard()
                                && cx.has_active_drag()
                            {
                                let motion = event.clone();
                                w.defer(cx, move |w, cx| {
                                    if w.last_input_was_keyboard() && cx.has_active_drag() {
                                        w.dispatch_event(PlatformInput::MouseMove(motion), cx);
                                    }
                                });
                            }
                        });
                        w.on_mouse_event(move |event: &ScrollEvent, phase, w, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let _ = weak.update(cx, |s, cx| {
                                s.scroll_clock.touch();
                                if !event.modifiers.control
                                    && s.page_scroll.viewport_bounds().contains(&event.position)
                                    && let Some(t) = s.current_mut()
                                {
                                    t.pinned_heading = None;
                                }
                                if event.modifiers.control && s.layer.is_none() {
                                    let dy = event.delta.pixel_delta(px(20.)).y;
                                    if dy != px(0.) {
                                        s.act(Cmd::Zoom(if dy > px(0.) { 10 } else { -10 }), w, cx);
                                    }
                                    cx.stop_propagation();
                                }
                            });
                        });
                    },
                )
                .absolute(),
            )
            .on_drop(cx.listener(|s, files: &ExternalPaths, w, cx| {
                if s.layer.is_some() || s.active_task.is_some() {
                    return;
                }
                for path in files.paths() {
                    if path.is_dir() {
                        s.act(Cmd::Workspace(path.clone()), w, cx)
                    } else if workspace::allowed_image(path) {
                        if let Err(e) = s.attach_path(path, w, cx) {
                            s.fail(e, cx)
                        }
                    } else {
                        s.act(Cmd::Open(path.clone()), w, cx)
                    }
                }
            }))
            .child(self.chrome(w, cx))
            .child(
                col()
                    .flex_1()
                    .min_h_0()
                    .px(px(13.))
                    .child(self.toolbar(cx))
                    .child(frame)
                    .child(self.footer(cx)),
            )
            .children(overlay)
    }
}
