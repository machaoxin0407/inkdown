use super::*;
use resvg::{tiny_skia, usvg};
use roxmltree::{Document, Node};
use std::sync::{Arc, LazyLock};

pub fn mermaid(source: &str, dark: bool) -> Result<String> {
    ensure!(
        source.len() <= 96 * 1024 && source.lines().count() <= 800,
        "图表超出大小限制"
    );
    let lower = source.to_ascii_lowercase();
    ensure!(
        !lower.contains("%%{")
            && !lower.contains("javascript:")
            && !lower.contains("<script")
            && !lower.contains("<iframe")
            && !lower.contains("click "),
        "图表中不支持脚本或交互指令"
    );
    if lower.trim_start().starts_with("flowchart") || lower.trim_start().starts_with("graph ") {
        let mut quoted = false;
        let mut count = 0i32;
        for line in source
            .lines()
            .filter(|line| !line.trim_start().starts_with("%%"))
        {
            for c in line.chars() {
                match c {
                    '"' => quoted = !quoted,
                    '[' if !quoted => count += 1,
                    ']' if !quoted => count -= 1,
                    _ => {}
                }
                ensure!(count >= 0, "图表方括号不匹配");
            }
        }
        ensure!(count == 0 && !quoted, "图表缺少配对括号或引号");
    }
    let mut options = mermaid_rs_renderer::RenderOptions::default();
    if dark {
        options.theme = mermaid_rs_renderer::Theme::dark();
    }
    let svg = mermaid_rs_renderer::render_with_options(source, options)?;
    validate(&svg)?;
    Ok(svg)
}
fn validate(input: &str) -> Result<Document<'_>> {
    ensure!(input.len() <= 16 * 1024 * 1024, "SVG 超过 16 MiB");
    let tree = Document::parse(input)?;
    ensure!(tree.root_element().has_tag_name("svg"), "不是 SVG");
    for n in tree.descendants().filter(|n| n.is_element()) {
        ensure!(
            !matches!(
                n.tag_name().name().to_lowercase().as_str(),
                "script"
                    | "foreignobject"
                    | "image"
                    | "iframe"
                    | "animate"
                    | "set"
                    | "style"
                    | "audio"
                    | "video"
            ),
            "SVG 含外部资源或活动内容"
        );
        for attr in n.attributes() {
            let name = attr.name().to_ascii_lowercase();
            let value = attr.value().trim().to_lowercase();
            ensure!(
                !name.starts_with("on")
                    && (!matches!(name.as_str(), "href" | "src") || value.starts_with('#')),
                "禁止 SVG 事件或外部引用"
            );
            ensure!(
                !value.contains("javascript:")
                    && !value.contains("@import")
                    && (!value.contains("url(")
                        || value
                            .split("url(")
                            .skip(1)
                            .all(|s| s.trim().starts_with('#'))),
                "SVG 资源未通过安全检查"
            );
        }
    }
    Ok(tree)
}
pub fn png(svg: &str, target: &str) -> Result<()> {
    let tree = validate(svg)?;
    let mut edits = vec![];
    for n in tree
        .descendants()
        .filter(|n| n.has_tag_name("text") || n.has_tag_name("tspan"))
    {
        for a in n.attributes().filter(|a| a.name() == "font-family") {
            edits.push(a.range_value());
        }
    }
    let mut src = svg.to_string();
    for r in edits.into_iter().rev() {
        src.replace_range(r, "Microsoft YaHei");
    }
    static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
        let mut fonts = usvg::fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });
    let opts = usvg::Options {
        font_family: "Microsoft YaHei".into(),
        fontdb: FONTS.clone(),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(&src, &opts)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let zoom = 2f32.min(3200. / w.max(h));
    let mut pix = tiny_skia::Pixmap::new((w * zoom).ceil() as u32, (h * zoom).ceil() as u32)
        .context("SVG 尺寸无效")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(zoom, zoom),
        &mut pix.as_mut(),
    );
    pix.save_png(target)?;
    Ok(())
}
fn attr(n: Node, name: &str, fallback: f64) -> f64 {
    n.attribute(name)
        .and_then(|s| s.trim_end_matches("px").parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(fallback)
}
pub struct Vector {
    pub xml: Vec<u8>,
    pub overlay: String,
    pub width: f64,
    pub height: f64,
    pub unplaced: bool,
}
/// Preserve vector shapes but render simple labels as native PDF text. Leave
/// transformed or multi-style labels in the SVG rather than misplacing them.
pub fn for_pdf(svg: &str, maxw: f64, maxh: f64) -> Result<Vector> {
    let doc = validate(svg)?;
    let root = doc.root_element();
    let view = root
        .attribute("viewBox")
        .unwrap_or_default()
        .split([' ', ','])
        .filter_map(|s| s.parse::<f64>().ok())
        .collect::<Vec<_>>();
    let (x0, y0, width, height) = if let [x, y, w, h] = view.as_slice() {
        (*x, *y, *w, *h)
    } else {
        (0., 0., attr(root, "width", 0.), attr(root, "height", 0.))
    };
    ensure!(
        width > 0.
            && height > 0.
            && [x0, y0, width, height]
                .iter()
                .all(|v| v.is_finite() && v.abs() < 100000.),
        "SVG 缺少有效尺寸"
    );
    let scale = (maxw / width).min(maxh / height).min(1.15);
    let mut overlay = String::new();
    let mut ranges = vec![];
    let mut unplaced = false;
    for n in doc.descendants().filter(|n| n.has_tag_name("text")) {
        let spans: Vec<_> = n.children().filter(|n| n.is_element()).collect();
        if n.ancestors()
            .any(|p| p.attribute("transform").is_some() || p.has_tag_name("defs"))
            || spans.len() > 1
            || spans
                .iter()
                .any(|s| !s.has_tag_name("tspan") || s.attribute("transform").is_some())
        {
            unplaced = true;
            continue;
        }
        let label = n
            .descendants()
            .filter(|s| s.is_text())
            .filter_map(|x| x.text())
            .collect::<String>();
        let pos = spans.first().copied().unwrap_or(n);
        let fs = attr(n, "font-size", 14.) * scale;
        let x = (attr(pos, "x", attr(n, "x", 0.)) - x0) * scale;
        let y = (attr(pos, "y", attr(n, "y", 0.)) - y0 + attr(pos, "dy", 0.)) * scale - fs * 0.80;
        if fs < 1. || fs > 240. || x.abs() > maxw + 10. || y.abs() > maxh + 10. || label.len() > 800
        {
            unplaced = true;
            continue;
        }
        let anchor = n.attribute("text-anchor").unwrap_or("start");
        let width = (label.chars().count() as f64 + 2.) * fs * 1.1;
        let dx = x - match anchor {
            "middle" => width / 2.,
            "end" => width,
            _ => 0.,
        };
        let align = match anchor {
            "middle" => "center",
            "end" => "right",
            _ => "left",
        };
        overlay.push_str(&format!("#place(top+left, dx:{dx:.3}pt, dy:{y:.3}pt, box(width:{width:.3}pt, align({align}, text(size:{fs:.3}pt,{}))))\n",pdf::literal(label.trim())));
        ranges.push(n.range());
    }
    let mut xml = svg.to_string();
    for range in ranges.into_iter().rev() {
        xml.replace_range(range, "");
    }
    Ok(Vector {
        xml: xml.into_bytes(),
        overlay,
        width: width * scale,
        height: height * scale,
        unplaced,
    })
}
#[test]
fn isolates_invalid_and_external_svg() {
    for s in [
        r#"<svg><image href="file:///a.png"/></svg>"#,
        r#"<svg><script>alert()</script></svg>"#,
        r#"<svg onload="alert()"/>"#,
    ] {
        assert!(validate(s).is_err());
    }
    assert!(mermaid("flowchart LR\nA-->[broken", false).is_err());
    assert!(mermaid("flowchart LR\n A[输入] --> B[输出]", true).is_ok());
}
