//! Single-line composition probe. No file access or autosave.
use gpui::{prelude::*, *};
use std::ops::Range;

#[derive(Default)]
struct Buffer {
    text: String,
    // Platform selections and marked ranges use UTF-16, Rust slices use bytes.
    selection: Range<usize>,
    marked: Option<Range<usize>>,
}
fn offset(text: &str, units: usize) -> usize {
    let mut n = 0;
    for (idx, ch) in text.char_indices() {
        if n >= units {
            return idx;
        }
        n += ch.len_utf16();
    }
    text.len()
}
impl Buffer {
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        offset(&self.text, r.start)..offset(&self.text, r.end.max(r.start))
    }
    fn units(&self, idx: usize) -> usize {
        self.text[..idx].encode_utf16().count()
    }
    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        composing: bool,
        relative: Option<Range<usize>>,
    ) {
        let target = self.bytes(
            range
                .or_else(|| self.marked.clone())
                .unwrap_or_else(|| self.selection.clone()),
        );
        let start = self.units(target.start);
        self.text.replace_range(target, text);
        let len = text.encode_utf16().count();
        self.marked = (composing && len > 0).then_some(start..start + len);
        let r = relative.unwrap_or(len..len);
        let normalized = |u| start + text[..offset(text, u)].encode_utf16().count();
        self.selection = normalized(r.start)..normalized(r.end.max(r.start));
    }
}

struct Probe {
    buf: Buffer,
    focus: FocusHandle,
    last: Option<(Bounds<Pixels>, ShapedLine)>,
}
fn shape(text: &str, window: &Window) -> ShapedLine {
    let style = window.text_style();
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.to_owned().into(), px(21.), &[run], None)
}
impl EntityInputHandler for Probe {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let b = self.buf.bytes(r);
        *actual = Some(self.buf.units(b.start)..self.buf.units(b.end));
        Some(self.buf.text[b].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.buf.selection.clone(),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.buf.marked.clone()
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.buf.marked = None;
        cx.notify()
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buf.replace(r, s, false, None);
        cx.notify()
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buf.replace(r, s, true, sel);
        cx.notify()
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        b: Bounds<Pixels>,
        w: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = shape(&self.buf.text, w);
        let bytes = self.buf.bytes(r);
        let x = line.x_for_index(bytes.start);
        Some(Bounds::new(
            point(b.left() + x, b.top()),
            size((line.x_for_index(bytes.end) - x).max(px(1.)), px(32.)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (b, line) = self.last.as_ref()?;
        Some(self.buf.units(line.closest_index_for_x(p.x - b.left())))
    }
}
impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focus = self.focus.clone();
        let text = self.buf.text.clone();
        let cursor = offset(&text, self.buf.selection.end);
        let label = if self.buf.marked.is_some() {
            "正在组合 · 暂停保存"
        } else {
            "已提交 · 本窗口不写入文件"
        };
        div()
            .size_full()
            .p_5()
            .bg(rgb(0xf2f6fa))
            .text_color(rgb(0x172638))
            .track_focus(&self.focus)
            .child("墨页  /  中文输入验证")
            .child(
                div().mt_4().bg(white()).p_3().child(
                    canvas(
                        move |_, w, _| shape(&text, w),
                        move |b, line, w, cx| {
                            w.handle_input(&focus, ElementInputHandler::new(b, entity.clone()), cx);
                            line.paint(b.origin, px(32.), w, cx).unwrap();
                            w.paint_quad(fill(
                                Bounds::new(
                                    point(b.left() + line.x_for_index(cursor), b.top()),
                                    size(px(1.), px(30.)),
                                ),
                                rgb(0x0067c0),
                            ));
                            entity.update(cx, |v, _| v.last = Some((b, line)));
                        },
                    )
                    .w_full()
                    .h(px(32.)),
                ),
            )
            .child(div().mt_3().text_sm().child(label))
    }
}

fn main() {
    let manual = std::env::args().any(|arg| arg == "--manual");
    Application::new().run(move |cx| {
        let bounds = Bounds::centered(None, size(px(580.), px(200.)), cx);
        let handle = cx
            .open_window(
                WindowOptions {
                    show: manual,
                    focus: manual,
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |w, cx| {
                    cx.new(|cx| {
                        let focus = cx.focus_handle();
                        focus.focus(w);
                        Probe {
                            buf: Buffer::default(),
                            focus,
                            last: None,
                        }
                    })
                },
            )
            .unwrap();
        if manual {
            cx.on_window_closed(|cx| cx.quit()).detach();
            return;
        }
        handle
            .update(cx, |v, w, cx| {
                v.replace_text_in_range(None, "A🙂Z", w, cx);
                v.replace_and_mark_text_in_range(Some(1..3), "zhong", Some(5..5), w, cx);
                assert_eq!(v.marked_text_range(w, cx), Some(1..6));
                v.replace_and_mark_text_in_range(None, "中文", Some(2..2), w, cx);
                assert_eq!(v.selected_text_range(false, w, cx).unwrap().range, 3..3);
                let b = v.bounds_for_range(3..3, bounds, w, cx).unwrap();
                assert!(b.left() > bounds.left() && b.right() < bounds.right());
                v.replace_text_in_range(None, "中文", w, cx);
                assert_eq!(v.buf.text, "A中文Z");
                assert_eq!(v.marked_text_range(w, cx), None);
                println!(
                    "PASS GPUI composition callback / UTF-16 / caret {:?} / commit",
                    b
                );
            })
            .unwrap();
        inkdown_probes::check_modules();
        cx.quit();
    });
}

#[cfg(test)]
mod tests {
    use super::Buffer;
    #[test]
    fn cancel_after_surrogate() {
        let mut b = Buffer::default();
        b.replace(None, "🙂", false, None);
        b.replace(None, "mo", true, Some(2..2));
        assert_eq!(b.selection, 4..4);
        b.replace(None, "", true, None);
        assert_eq!(b.text, "🙂");
        assert_eq!(b.selection, 2..2);
        assert_eq!(b.marked, None);
    }
    #[test]
    fn replace_marked_and_clamp() {
        let mut b = Buffer::default();
        b.replace(None, "前后", false, None);
        b.replace(Some(1..1), "ye", true, None);
        b.replace(None, "页", true, Some(1..9));
        assert_eq!(b.selection, 2..2);
        b.replace(None, "頁", false, None);
        assert_eq!(b.text, "前頁后");
    }
}
