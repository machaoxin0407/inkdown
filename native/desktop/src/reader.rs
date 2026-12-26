use super::*;
use gpui_base::SelectableText;
use std::sync::LazyLock;
use syntect::{
    easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet, util::LinesWithEndings,
};

fn syntax(text: &str, lang: &str, dark: bool) -> Vec<(Range<usize>, HighlightStyle)> {
    static SET: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
    static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);
    if lang.is_empty() || text.len() > 16_384 {
        return vec![];
    }
    let Some(syntax) = SET.find_syntax_by_token(lang) else {
        return vec![];
    };
    let mut highlighter = HighlightLines::new(
        syntax,
        &THEMES.themes[if dark {
            "base16-ocean.dark"
        } else {
            "InspiredGitHub"
        }],
    );
    let mut result = vec![];
    let mut start = 0;
    for line in LinesWithEndings::from(text) {
        if let Ok(spans) = highlighter.highlight_line(line, &SET) {
            for (s, part) in spans {
                let c = s.foreground;
                let end = start + part.len();
                result.push((
                    start..end,
                    HighlightStyle {
                        color: Some(rgb(u32::from_be_bytes([0, c.r, c.g, c.b])).into()),
                        ..Default::default()
                    },
                ));
                start = end;
            }
        } else {
            start += line.len();
        }
    }
    result
}
fn style(run: &inkdown_markdown::Style, p: Paint) -> HighlightStyle {
    let mut h = HighlightStyle::default();
    if run.bold {
        h.font_weight = Some(FontWeight::BOLD)
    }
    if run.italic {
        h.font_style = Some(FontStyle::Italic)
    }
    if run.strike {
        h.strikethrough = Some(StrikethroughStyle {
            color: None,
            thickness: px(1.),
        })
    }
    if run.code {
        h.background_color = Some(p.code);
        h.color = Some(p.accent);
    }
    if run.link.is_some() {
        h.color = Some(p.accent);
        h.underline = Some(UnderlineStyle {
            color: Some(p.accent),
            thickness: px(1.),
            wavy: false,
        })
    }
    h
}
impl Desk {
    fn rich(
        &self,
        index: usize,
        b: &Block,
        range: Range<usize>,
        view: &Entity<Self>,
    ) -> AnyElement {
        let p = self.colors();
        let id = format!("text-{index}-{}", range.start);
        let s = &b.text[range.clone()];
        let mut styles = vec![];
        let mut ranges = vec![];
        let mut links = vec![];
        let mut fonts = vec![];
        let finds: Vec<_> = self
            .find
            .iter()
            .flat_map(|f| {
                f.hits
                    .iter()
                    .enumerate()
                    .filter(|(_, (i, _))| *i == index)
                    .map(|(i, (_, r))| (r, i == f.selected))
            })
            .collect();
        for run in &b.runs {
            let start = run.range.start.max(range.start);
            let end = run.range.end.min(range.end);
            if start >= end {
                continue;
            }
            let plain = style(&run.style, p);
            let segment = start - range.start..end - range.start;
            if let Some(url) = &run.style.link {
                ranges.push(segment.clone());
                links.push(url.clone());
            }
            if run.style.code {
                fonts.push((segment.clone(), SharedString::from("Cascadia Mono")))
            }
            let mut at = start;
            for (r, selected) in &finds {
                let x = start.max(r.start);
                let y = end.min(r.end);
                if x >= y {
                    continue;
                }
                if at < x {
                    styles.push((at - range.start..x - range.start, plain));
                }
                styles.push((
                    x - range.start..y - range.start,
                    HighlightStyle {
                        background_color: Some(
                            rgb(if *selected { 0xf5b83a } else { 0xffec98 }).into(),
                        ),
                        color: Some(rgb(0x171922).into()),
                        ..plain
                    },
                ));
                at = y;
            }
            if at < end {
                styles.push((at - range.start..end - range.start, plain));
            }
        }
        if let Kind::Code(ref language) = b.kind
            && finds.is_empty()
        {
            styles = syntax(s, language, self.dark);
        }
        if !links.is_empty() {
            let text = StyledText::new(s.to_owned())
                .with_highlights(styles)
                .with_font_family_overrides(fonts);
            let handle = view.downgrade();
            InteractiveText::new(id, text)
                .on_click(ranges, move |i, w, cx| {
                    let _ = handle.update(cx, |s, cx| s.act(Cmd::Href(links[i].clone()), w, cx));
                })
                .into_any_element()
        } else {
            SelectableText::new(id, s.to_owned())
                .in_paint_order()
                .highlights(styles)
                .into_any_element()
        }
    }
    pub fn block_view(&self, i: usize, view: Entity<Self>, w: &mut Window) -> AnyElement {
        let Some(t) = self.current() else {
            return div().into_any_element();
        };
        let Some(b) = t.article.blocks.get(i) else {
            return div().into_any_element();
        };
        if i == 0
            && let Some(plan) = &self.scenario
        {
            plan.frame(w);
        }
        let p = self.colors();
        let scale = self.settings.zoom as f32 / 100.;
        let font = self.settings.reading_size * scale;
        let panel_width = (f32::from(w.viewport_size().width) - self.main_left - 15.)
            * if t.mode == Mode::Split {
                1. - self.settings.ratio
            } else {
                1.
            };
        let margin = if panel_width < 540. { 20. } else { 38. };
        let width = (panel_width - 2. * margin)
            .min(self.settings.reading_width * scale)
            .max(90.);
        let mut root = col()
            .w_full()
            .items_center()
            .when(i == 0, |b| b.pt(px(24.)))
            .when(i + 1 == t.article.blocks.len(), |b| b.pb(px(70.)));
        let mut body = col()
            .w(px(width))
            .min_w_0()
            .text_size(px(font))
            .line_height(px(font * self.settings.line_height))
            .text_color(p.ink)
            .font_family(self.settings.reading_font.clone());
        if b.indent > 0 {
            body = body.pl(px(18. * b.indent.saturating_sub(1).min(6) as f32));
        }
        if b.quote {
            body = body
                .bg(p.code)
                .text_color(p.sub)
                .border_l_3()
                .border_color(p.accent)
                .px(px(14.))
                .py(px(9.));
        }
        let gap = if b.indent > 0 { 5. } else { 13. } * scale;
        match &b.kind {
            Kind::Rule => body = body.py_3().child(edge(p)),
            Kind::Heading(level) => {
                let size = font
                    * match level {
                        1 => 1.73,
                        2 => 1.32,
                        3 => 1.16,
                        _ => 1.04,
                    };
                body = body
                    .pt(px(if i == 0 { 0. } else { 12. * scale }))
                    .pb(px(7. * scale))
                    .text_size(px(size))
                    .line_height(px(size * 1.46))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(*level == 2, |b| b.border_b_1().border_color(p.line))
                    .child(self.rich(i, b, 0..b.text.len(), &view));
            }
            Kind::Code(lang) => {
                let cmd = Cmd::Copy(b.text.clone());
                let handle = view.downgrade();
                body = body
                    .bg(p.code)
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.line)
                    .px(px(14.))
                    .pb(px(12.))
                    .child(
                        row()
                            .h(px(32.))
                            .text_size(px(11.))
                            .text_color(p.sub)
                            .child(lang.to_uppercase())
                            .child(spacer())
                            .child(
                                row()
                                    .id(format!("copy{i}"))
                                    .gap_1()
                                    .cursor_pointer()
                                    .child(icon("copy", 14.))
                                    .child("复制")
                                    .on_click(move |_, w, cx| {
                                        let _ =
                                            handle.update(cx, |s, cx| s.act(cmd.clone(), w, cx));
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .font_family("Cascadia Mono")
                            .text_size(px(font * 0.88))
                            .line_height(px(font * 1.52))
                            .child(self.rich(i, b, 0..b.text.len(), &view)),
                    );
            }
            Kind::Table { header, columns } => {
                let mut cells = row()
                    .w_full()
                    .items_stretch()
                    .border_b_1()
                    .border_color(p.stroke)
                    .text_size(px(font * 0.9))
                    .line_height(px(font * 1.52))
                    .when(*header, |b| {
                        b.bg(p.code)
                            .font_weight(FontWeight::SEMIBOLD)
                            .rounded_t(px(6.))
                    });
                for n in 0..*columns {
                    let mut runs = b.runs.iter().filter(|s| s.style.cell == n);
                    let mut cell = div().flex_1().min_w_0().py(px(7.)).px(px(10.));
                    if let Some(first) = runs.next() {
                        let end = runs.next_back().unwrap_or(first).range.end;
                        cell = cell.child(self.rich(i, b, first.range.start..end, &view));
                    }
                    cells = cells.child(cell);
                }
                body = body.child(cells);
                return root.child(body).into_any_element();
            }
            Kind::Image(href) => {
                body = body.child(self.graphic_view(
                    Graphic {
                        kind: GraphicKind::Svg,
                        value: href.clone(),
                        dark: self.dark,
                    },
                    width,
                    font,
                    false,
                ));
            }
            Kind::Math | Kind::Diagram => {
                let kind = if b.kind == Kind::Math {
                    GraphicKind::Formula
                } else {
                    GraphicKind::Diagram
                };
                body = body.child(self.graphic_view(
                    Graphic {
                        kind,
                        value: b.text.clone(),
                        dark: self.dark,
                    },
                    width,
                    font,
                    false,
                ));
            }
            Kind::Body => {
                let mut line = row().items_start().gap(px(7.)).w_full();
                if let Some((offset, checked)) = b.task {
                    let handle = view.downgrade();
                    line = line.child(
                        row()
                            .id(format!("task{i}"))
                            .cursor_pointer()
                            .h(px(font * self.settings.line_height))
                            .text_color(if checked { p.accent } else { p.sub })
                            .child(icon(if checked { "square-check" } else { "square" }, font))
                            .on_click(move |_, w, cx| {
                                let _ = handle
                                    .update(cx, |s, cx| s.act(Cmd::Task(offset, !checked), w, cx));
                            }),
                    );
                } else if !b.bullet.is_empty() {
                    line = line.child(txt(b.bullet.clone()).text_color(p.accent).min_w(px(15.)));
                }
                if b.runs.iter().any(|r| r.style.math) {
                    let mut content = row().flex_wrap().flex_1().min_w_0();
                    for r in &b.runs {
                        if r.style.math {
                            content = content.child(self.graphic_view(
                                Graphic {
                                    kind: GraphicKind::Formula,
                                    value: b.text[r.range.clone()].to_string(),
                                    dark: self.dark,
                                },
                                width,
                                font,
                                true,
                            ));
                        } else {
                            content = content.child(div().max_w_full().child(self.rich(
                                i,
                                b,
                                r.range.clone(),
                                &view,
                            )));
                        }
                    }
                    line = line.child(content);
                } else {
                    line = line.child(div().flex_1().min_w_0().child(self.rich(
                        i,
                        b,
                        0..b.text.len(),
                        &view,
                    )));
                }
                body = body.child(line);
            }
        }
        root = root.pb(px(gap)).child(body);

        root.into_any_element()
    }
}
