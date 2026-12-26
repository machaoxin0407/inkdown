use super::*;
use gpui_component::tooltip::Tooltip;

#[derive(Clone, Copy)]
pub struct Paint {
    pub top: Hsla,
    pub bottom: Hsla,
    pub panel: Hsla,
    pub overlay: Hsla,
    pub input: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub line: Hsla,
    pub stroke: Hsla,
    pub ink: Hsla,
    pub sub: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub danger: Hsla,
    pub code: Hsla,
}
impl Paint {
    pub fn new(dark: bool) -> Self {
        let pick = |a, b| Hsla::from(rgb(if dark { b } else { a }));
        let layer = |a, b| Hsla::from(rgba(if dark { b } else { a }));
        Self {
            top: pick(0xf0f3f5, 0x212123),
            bottom: pick(0xebf4fb, 0x1d2328),
            panel: layer(0xffffff80, 0xffffff09),
            overlay: pick(0xfcfdff, 0x2a2b2f),
            input: layer(0xffffffb8, 0xffffff0f),
            hover: layer(0x2730400d, 0xffffff12),
            selected: layer(0x147ad51d, 0x49bcff21),
            line: layer(0x00000013, 0xffffff12),
            stroke: layer(0x00000024, 0xffffff1f),
            ink: pick(0x1b1c22, 0xf1f2f6),
            sub: pick(0x5b5f6d, 0xa9adbb),
            faint: pick(0x737e8e, 0x969cab),
            accent: pick(0x0067c0, 0x4cc2ff),
            on_accent: pick(0xffffff, 0x00213b),
            danger: pick(0xb93a30, 0xff9c91),
            code: pick(0xecf0f5, 0x30333a),
        }
    }
}
pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn spacer() -> Div {
    div().flex_1()
}
pub fn txt(label: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(label.into())
}
pub fn icon(name: &'static str, size: f32) -> gpui_component::Icon {
    gpui_component::Icon::default()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
}
pub fn pill(text: impl Into<SharedString>, p: Paint) -> Div {
    row()
        .flex_shrink_0()
        .justify_center()
        .text_size(px(11.))
        .text_color(p.sub)
        .px(px(8.))
        .h(px(21.))
        .border_1()
        .border_color(p.line)
        .rounded_full()
        .child(text.into())
}
pub fn divider(p: Paint) -> Div {
    div().w(px(1.)).h(px(18.)).mx(px(4.)).bg(p.line)
}
pub fn edge(p: Paint) -> Div {
    div().w_full().h(px(1.)).flex_shrink_0().bg(p.line)
}
pub fn normal_button(p: Paint) -> Div {
    row()
        .justify_center()
        .gap(px(7.))
        .h(px(32.))
        .border_1()
        .border_color(p.line)
        .bg(p.input)
        .rounded(px(5.))
        .flex_shrink_0()
}
impl Desk {
    pub fn colors(&self) -> Paint {
        Paint::new(self.dark)
    }
    pub fn button(&self, id: impl Into<SharedString>, cmd: Cmd, cx: &Cx) -> Stateful<Div> {
        let p = self.colors();
        row()
            .id(id.into())
            .rounded(px(5.))
            .min_w_0()
            .cursor_pointer()
            .gap(px(7.))
            .text_color(p.ink)
            .hover(move |s| s.bg(p.hover))
            .active(move |s| s.bg(p.selected))
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                s.act(cmd.clone(), w, cx)
            }))
    }
    pub fn glyph(
        &self,
        id: impl Into<SharedString>,
        name: &'static str,
        label: &'static str,
        cmd: Cmd,
        cx: &Cx,
    ) -> Stateful<Div> {
        self.button(id, cmd, cx)
            .flex_shrink_0()
            .size(px(28.))
            .justify_center()
            .child(icon(name, 16.))
            .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
    }
    pub fn control(
        &self,
        id: impl Into<SharedString>,
        name: &'static str,
        label: &'static str,
        cmd: Cmd,
        cx: &Cx,
    ) -> Stateful<Div> {
        let p = self.colors();
        self.glyph(id, name, label, cmd, cx)
            .size(px(32.))
            .border_1()
            .border_color(p.line)
            .bg(p.input)
    }
    pub fn text_button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        cmd: Cmd,
        primary: bool,
        cx: &Cx,
    ) -> Stateful<Div> {
        let p = self.colors();
        row()
            .id(id.into())
            .cursor_pointer()
            .rounded(px(5.))
            .hover(move |s| s.opacity(0.83))
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                s.act(cmd.clone(), w, cx)
            }))
            .h(px(32.))
            .px(px(13.))
            .justify_center()
            .bg(if primary { p.accent } else { p.input })
            .border_1()
            .border_color(if primary { p.accent } else { p.stroke })
            .text_color(if primary { p.on_accent } else { p.ink })
            .child(txt(label))
    }
    pub fn chrome(&self, w: &Window, cx: &Cx) -> TitleBar {
        let p = self.colors();
        let width = f32::from(w.viewport_size().width);
        let search = (width * 0.30).clamp(235., 480.);
        let theme_icon = match self.settings.theme {
            ModeTheme::Dark => "moon",
            ModeTheme::System => "monitor",
            ModeTheme::Light => "sun",
        };
        TitleBar::new()
            .h(px(48.))
            .border_b_0()
            .bg(transparent_black())
            .child(
                row()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        row()
                            .w(px(((width - search) / 2. - 20.).max(140.)))
                            .gap(px(10.))
                            .child(
                                row()
                                    .ml(px(3.))
                                    .size(px(23.))
                                    .justify_center()
                                    .bg(rgb(0x202a3a))
                                    .rounded(px(5.))
                                    .text_color(rgb(0x70ceff))
                                    .child(icon("feather", 17.)),
                            )
                            .child(
                                txt("墨页 Inkdown")
                                    .text_size(px(14.))
                                    .font_family("Segoe UI Variable Text"),
                            ),
                    )
                    .child(
                        self.button("quick", Cmd::Quick, cx)
                            .w(px(search))
                            .h(px(32.))
                            .px(px(9.))
                            .gap(px(9.))
                            .bg(p.input)
                            .border_1()
                            .border_color(p.line)
                            .text_color(p.sub)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(icon("search", 16.))
                            .child(txt("搜索文件名或路径").text_color(p.faint))
                            .child(spacer())
                            .child(
                                txt("Ctrl+P")
                                    .font_family("Segoe UI")
                                    .text_size(px(11.))
                                    .text_color(p.faint)
                                    .border_1()
                                    .border_color(p.line)
                                    .rounded(px(3.))
                                    .px_1(),
                            ),
                    )
                    .child(spacer())
                    .child(
                        self.glyph("theme", theme_icon, "切换主题", Cmd::Theme, cx)
                            .mr(px(10.))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                    ),
            )
    }
    pub fn toolbar(&self, cx: &Cx) -> Div {
        let p = self.colors();
        let mode = self.current().map(|t| t.mode);
        let mut nav = row().h(px(38.)).pb(px(6.)).flex_shrink_0();
        for (j, (title, cmd, active)) in [
            (
                "笔记本",
                Cmd::Section(Side::Books),
                self.side == Side::Books,
            ),
            ("文件", Cmd::Section(Side::Files), self.side == Side::Files),
            (
                "大纲",
                Cmd::Section(Side::Outline),
                self.side == Side::Outline,
            ),
            (
                "最近打开",
                Cmd::Section(Side::Recent),
                self.side == Side::Recent,
            ),
            ("设置", Cmd::Preferences, false),
            ("帮助", Cmd::Help, false),
        ]
        .into_iter()
        .enumerate()
        {
            nav = nav.child(
                self.button(format!("nav{j}"), cmd, cx)
                    .flex_shrink_0()
                    .px(px(if self.compact { 8. } else { 13. }))
                    .h(px(32.))
                    .justify_center()
                    .text_color(if active { p.ink } else { p.sub })
                    .child(title)
                    .when(active, |b| {
                        b.child(
                            div()
                                .absolute()
                                .bottom(px(1.))
                                .h(px(3.))
                                .w(px(16.))
                                .rounded_full()
                                .bg(p.accent),
                        )
                    }),
            );
        }
        let mut modes = normal_button(p).gap_0().p(px(2.)).bg(p.panel);
        for (j, (name, tip, m)) in [
            ("book-open", "阅读   Ctrl+1", Mode::Read),
            ("pencil", "编辑   Ctrl+2", Mode::Edit),
            ("columns-2", "分栏   Ctrl+3", Mode::Split),
        ]
        .into_iter()
        .enumerate()
        {
            modes = modes.child(
                self.glyph(format!("mode{j}"), name, tip, Cmd::Mode(m), cx)
                    .w(px(34.))
                    .h(px(27.))
                    .text_color(if mode == Some(m) { p.ink } else { p.sub })
                    .when(mode == Some(m), |b| {
                        b.bg(p.input).border_1().border_color(p.line).shadow_sm()
                    }),
            );
        }
        nav.child(spacer()).child(
            row()
                .gap(px(8.))
                .child(modes)
                .child(
                    self.control(
                        "side",
                        "panel-left",
                        "切换侧边栏   Ctrl+B",
                        Cmd::ToggleSide,
                        cx,
                    )
                    .when(self.side_visible(), |b| b.text_color(p.accent)),
                )
                .child(self.control("find", "search", "查找   Ctrl+F", Cmd::Find, cx))
                .child(self.control("save", "save", "保存   Ctrl+S", Cmd::Save(false), cx))
                .child(divider(p))
                .child(self.control("more", "ellipsis", "更多操作", Cmd::Menu, cx)),
        )
    }
    pub fn footer(&self, cx: &Cx) -> Div {
        let p = self.colors();
        let t = self.current();
        let note = self.current_note().is_some();
        let info = if let Some(task) = &self.active_task {
            task.as_str()
        } else if self.data.pending {
            "操作待恢复"
        } else if t.is_some_and(|t| t.external) {
            "磁盘版本已变化"
        } else if t.is_some_and(|t| t.failed) {
            "保存失败"
        } else if t.is_some_and(|t| t.parsing) {
            "正在排版"
        } else if t.is_some_and(|t| t.dirty) {
            if note {
                "等待自动保存"
            } else {
                "有未保存的修改"
            }
        } else if note {
            "已保存"
        } else {
            "一切就绪"
        };
        let mut f = row()
            .h(px(31.))
            .flex_shrink_0()
            .text_color(p.sub)
            .text_size(px(12.))
            .gap(px(14.))
            .px_1()
            .child(
                row()
                    .gap_1()
                    .h(px(21.))
                    .rounded_full()
                    .px(px(9.))
                    .border_1()
                    .border_color(p.line)
                    .child(div().size(px(6.)).rounded_full().bg(
                        if t.is_some_and(|t| t.external || t.failed) {
                            p.danger
                        } else {
                            p.accent
                        },
                    ))
                    .child(txt(info.to_owned())),
            );
        if self.data.indexing {
            f = f.child(txt("正在建立索引…"));
        }
        f = f.child(spacer());
        if let Some(t) = t {
            if t.mode != Mode::Read
                && let Some(e) = &t.editor
            {
                let pos = e.read(cx).cursor_position();
                f = f.child(txt(format!(
                    "行 {}，列 {}",
                    pos.line + 1,
                    pos.character + 1
                )))
            }
            f = f.child(txt(format!("{} 字符", t.characters)));
            if t.mode != Mode::Edit {
                let pct = (100. * t.progress).round() as usize;
                f = f.child(txt(format!("{pct}%")));
            }
            if !self.compact {
                f = f
                    .child(txt(if t.bom { "UTF-8 BOM" } else { "UTF-8" }))
                    .child(txt(t.newline.clone()))
                    .child(txt("Markdown"));
            }
        }
        f.child(
            row()
                .h(px(22.))
                .border_1()
                .border_color(p.line)
                .rounded_full()
                .child(
                    self.glyph("minus", "minus", "缩小", Cmd::Zoom(-10), cx)
                        .h(px(20.))
                        .text_color(p.sub),
                )
                .child(
                    self.button("reset", Cmd::Zoom(0), cx)
                        .h(px(20.))
                        .w(px(46.))
                        .justify_center()
                        .text_color(p.sub)
                        .child(format!("{}%", self.settings.zoom)),
                )
                .child(
                    self.glyph("plus", "plus", "放大", Cmd::Zoom(10), cx)
                        .h(px(20.))
                        .text_color(p.sub),
                ),
        )
    }
    pub fn tabs(&self, cx: &Cx) -> Div {
        let p = self.colors();
        let mut tabs = row().id("tabs").h_full().overflow_x_scroll().min_w_0();
        for (i, t) in self.docs.iter().enumerate() {
            tabs = tabs.child(
                row()
                    .flex_shrink_0()
                    .h_full()
                    .px_1()
                    .max_w(px(230.))
                    .border_b_2()
                    .border_color(if self.active == i {
                        p.accent
                    } else {
                        transparent_black()
                    })
                    .when(self.active == i, |b| b.bg(p.input))
                    .child(
                        self.button(format!("tab{i}"), Cmd::ChooseTab(i), cx)
                            .h_full()
                            .px_2()
                            .child(icon("file-text", 14.))
                            .child(txt(t.name.clone()))
                            .when(t.dirty, |v| {
                                v.child(div().size(px(5.)).bg(p.accent).rounded_full())
                            }),
                    )
                    .child(
                        self.glyph(format!("close{i}"), "x", "关闭文档", Cmd::Close(i), cx)
                            .size(px(22.))
                            .text_color(p.sub),
                    ),
            );
        }
        row()
            .h(px(36.))
            .border_b_1()
            .border_color(p.line)
            .flex_shrink_0()
            .child(tabs)
            .child(self.glyph("new-tab", "plus", "新建标签   Ctrl+T", Cmd::NewTab, cx))
    }
}
