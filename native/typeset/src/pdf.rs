use super::*;
use inkdown_markdown::{Block, Kind, wire::Paper};
use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write as _,
    io::Cursor,
};

// Typst data is passed as quoted strings, never as raw markup.
pub fn literal(s: &str) -> String {
    let mut text = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => text.push_str("\\\""),
            '\\' => text.push_str("\\\\"),
            '\n' => text.push_str("\\n"),
            '\t' => text.push_str("\\t"),
            '\r' => {}
            c if c.is_control() => text.push(' '),
            _ => text.push(ch),
        }
    }
    text.push('"');
    text
}
struct Layout {
    content: String,
    assets: Vec<(String, Vec<u8>)>,
    warnings: Vec<String>,
    width: f64,
    height: f64,
    bad: HashSet<String>,
}
impl Layout {
    fn new(paper: &Paper) -> Self {
        let [top, right, bottom, left] = paper.margins.map(|m| m.clamp(5, 50));
        let mut dimensions = if paper.letter {
            (215.9, 279.4)
        } else {
            (210., 297.)
        };
        if paper.landscape {
            dimensions = (dimensions.1, dimensions.0)
        }
        let width = (dimensions.0 - left as f64 - right as f64) * 72. / 25.4;
        let height = (dimensions.1 - top as f64 - bottom as f64) * 72. / 25.4;
        let paper_name = if paper.letter { "us-letter" } else { "a4" };
        let numbering = if paper.numbers { r#""1""# } else { "none" };
        let content = format!(
            r##"#set page(paper:"{paper_name}",flipped:{},margin:(top:{top}mm,right:{right}mm,bottom:{bottom}mm,left:{left}mm),numbering:{numbering})
#set text(font:("Microsoft YaHei","SimSun","Libertinus Serif"),size:11pt,lang:"zh",fill:rgb("#192335"))
#set par(leading:0.72em,spacing:0.92em)
#set heading(numbering:none)
#set table(stroke:0.45pt+rgb("#cfd8e1"),inset:5pt)
#let mono(s)=text(font:("DejaVu Sans Mono","Microsoft YaHei"),size:9pt,s)
"##,
            paper.landscape
        );
        Self {
            content,
            assets: vec![],
            warnings: vec![],
            width,
            height,
            bad: HashSet::new(),
        }
    }
    fn warn(&mut self, line: usize, reason: &str) {
        if self.warnings.len() < 100 {
            self.warnings.push(format!(
                "第 {} 行：{}",
                line + 1,
                reason.chars().take(180).collect::<String>()
            ));
        }
    }
    fn formula(&mut self, raw: &str, block: bool, line: usize) -> String {
        if !self.bad.contains(raw) {
            match math::convert(raw) {
                Ok(src) => {
                    return if block {
                        format!("$ {src} $")
                    } else {
                        format!("${src}$")
                    };
                }
                Err(e) => self.warn(line, &e.to_string()),
            }
        }
        format!("#mono({})", literal(raw))
    }
    fn inline(&mut self, b: &Block) -> String {
        self.inline_part(b, None)
    }
    fn inline_part(&mut self, b: &Block, cell: Option<usize>) -> String {
        let mut result = String::new();
        if let Some((_, done)) = b.task {
            result.push_str(if done { "☑  " } else { "☐  " });
        } else if !b.bullet.is_empty() {
            let _ = write!(result, "#text({}) ", literal(&b.bullet));
        }
        for r in &b.runs {
            let s = &r.style;
            if cell.is_some_and(|c| s.cell != c) {
                continue;
            }
            let part = &b.text[r.range.clone()];
            let mut code = if s.math {
                self.formula(part, false, b.line)
            } else if s.code {
                format!("#mono({})", literal(part))
            } else {
                format!("#text({})", literal(part))
            };
            if s.bold {
                code = format!("#strong[{code}]");
            }
            if s.italic {
                code = format!("#emph[{code}]");
            }
            if s.strike {
                code = format!("#strike[{code}]");
            }
            if let Some(link) = &s.link {
                if link.starts_with("https://")
                    || link.starts_with("http://")
                    || link.starts_with("mailto:")
                {
                    code = format!(
                        "#link({})[#text(fill:rgb(\"#0067c0\"))[{code}]]",
                        literal(link)
                    );
                } else {
                    code = format!("#text(fill:rgb(\"#0067c0\"))[{code}]");
                }
            }
            result.push_str(&code);
        }
        if cell.is_some() {
            return result;
        }
        if b.quote {
            result = format!(
                "#block(width:100%,inset:8pt,fill:rgb(\"#f1f4f8\"),stroke:(left:2pt+rgb(\"#0067c0\")))[{result}]"
            );
        }
        if b.indent > 1 {
            result = format!("#pad(left:{}pt)[{result}]", 12 * b.indent.min(5));
        }
        result
    }
    fn vector(&mut self, xml: &str, line: usize) -> Result<()> {
        let v = svg::for_pdf(xml, self.width - 2., self.height - 16.)?;
        if v.unplaced {
            self.warn(line, "部分复杂 SVG 标签保留为矢量路径，无法复制文字。")
        }
        let file = format!("g{}.svg", self.assets.len());
        self.assets.push((file.clone(), v.xml));
        writeln!(
            self.content,
            "#align(center)[#block(width:{:.3}pt,height:{:.3}pt,breakable:false)[\n#image(\"{file}\",width:{:.3}pt)\n{}]]\n",
            v.width, v.height, v.width, v.overlay
        )?;
        Ok(())
    }
    fn image(&mut self, index: usize, line: usize) -> Result<()> {
        let bytes = fs::read(format!("asset-{index}"))?;
        ensure!(bytes.len() <= 16 * 1024 * 1024, "图片超出大小限制");
        if let Ok(s) = std::str::from_utf8(&bytes)
            && s.contains("<svg")
        {
            return self.vector(s, line);
        }
        let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(10000);
        limits.max_image_height = Some(10000);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode()?;
        let width = image.width() as f64;
        let height = image.height() as f64;
        let scale = (self.width / width)
            .min((self.height - 20.) / height)
            .min(0.75);
        let mut data = Cursor::new(Vec::new());
        image.write_to(&mut data, image::ImageFormat::Png)?;
        let file = format!("g{}.png", self.assets.len());
        self.assets.push((file.clone(), data.into_inner()));
        writeln!(
            self.content,
            "#align(center)[#image(\"{file}\", width:{:.3}pt)]\n",
            width * scale
        )?;
        Ok(())
    }
    fn build(
        &mut self,
        article: &inkdown_markdown::Article,
        images: &BTreeMap<String, usize>,
    ) -> Result<()> {
        let mut tabular = false;
        for b in &article.blocks {
            if let Kind::Table { header, columns } = b.kind {
                if header && tabular {
                    self.content.push_str(")\n\n");
                    tabular = false;
                }
                if !tabular {
                    write!(self.content, "#table(columns:{},", columns.max(1))?;
                    tabular = true;
                }
                if header {
                    self.content.push_str("table.header(");
                }
                for col in 0..columns.max(1) {
                    let text = self.inline_part(b, Some(col));
                    if header {
                        write!(
                            self.content,
                            "table.cell(fill:rgb(\"#eff4f8\"),strong[{text}]),"
                        )?;
                    } else {
                        write!(self.content, "[{text}],")?;
                    }
                }
                if header {
                    self.content.push_str("),");
                }
                continue;
            }
            if tabular {
                tabular = false;
                self.content.push_str(")\n\n");
            }
            match &b.kind {
                Kind::Heading(n) => {
                    let body = self.inline(b);
                    writeln!(self.content, "#heading(level:{n})[{body}]\n")?;
                }
                Kind::Body => {
                    let body = self.inline(b);
                    writeln!(self.content, "{body}\n")?;
                }
                Kind::Rule => self
                    .content
                    .push_str("#line(length:100%,stroke:0.5pt+gray)\n\n"),
                Kind::Code(_) => {
                    self.content.push_str("#block(width:100%,fill:rgb(\"#f2f5f9\"),inset:9pt,radius:5pt,breakable:true)[");
                    // Bound the visual line width even for a long, unbroken identifier.
                    // The source and copyable Markdown remain untouched.
                    let columns = ((self.width - 20.) / 5.5).floor() as usize;
                    for line in b.text.split('\n') {
                        let mut visual = String::new();
                        let mut used = 0;
                        for ch in line.chars() {
                            let width = if ch == '\t' {
                                4 - used % 4
                            } else {
                                unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0)
                            };
                            if used > 0 && used + width > columns {
                                writeln!(self.content, "#mono({})#linebreak()", literal(&visual))?;
                                visual.clear();
                                used = 0;
                            }
                            if ch == '\t' {
                                visual.push_str(&" ".repeat(width));
                            } else {
                                visual.push(ch);
                            }
                            used += width;
                        }
                        writeln!(self.content, "#mono({})#linebreak()", literal(&visual))?;
                    }
                    self.content.push_str("]\n\n");
                }
                Kind::Math => {
                    let math = self.formula(&b.text, true, b.line);
                    writeln!(self.content, "{math}\n")?;
                }
                Kind::Diagram => {
                    if let Err(e) =
                        svg::mermaid(&b.text, false).and_then(|s| self.vector(&s, b.line))
                    {
                        self.warn(b.line, &e.to_string());
                        writeln!(self.content, "#mono({})\n", literal(&b.text))?;
                    }
                }
                Kind::Image(href) => {
                    if let Err(e) = images
                        .get(href)
                        .context("图片不可用")
                        .and_then(|i| self.image(*i, b.line))
                    {
                        self.warn(b.line, &e.to_string());
                        writeln!(
                            self.content,
                            "#text({})\n",
                            literal(&format!("图片 · {}", b.text))
                        )?;
                    }
                }
                Kind::Table { .. } => unreachable!(),
            }
        }
        if tabular {
            self.content.push_str(")\n\n");
        }
        Ok(())
    }
}
pub fn export(
    text: &str,
    paper: Paper,
    images: BTreeMap<String, usize>,
    preview: bool,
) -> Result<Response> {
    ensure!(text.len() <= 32 * 1024 * 1024, "正文过长");
    let article = inkdown_markdown::parse(text);
    let mut layout = Layout::new(&paper);
    layout.build(&article, &images)?;
    let document = match compile(layout.content, layout.assets) {
        Ok(doc) => doc,
        Err(first) => {
            let mut formulas = HashSet::new();
            for b in &article.blocks {
                if b.kind == Kind::Math {
                    formulas.insert(&*b.text);
                }
                for r in &b.runs {
                    if r.style.math {
                        formulas.insert(&b.text[r.range.clone()]);
                    }
                }
            }
            layout = Layout::new(&paper);
            for raw in formulas.into_iter().take(24) {
                if let Ok(body) = math::convert(raw)
                    && compile(format!("$ {body} $"), vec![]).is_err()
                {
                    layout.bad.insert(raw.to_owned());
                    layout.warnings.push(format!(
                        "保留无法排版的公式：{}",
                        raw.chars().take(50).collect::<String>()
                    ));
                }
            }
            if layout.bad.is_empty() {
                return Err(first);
            }
            layout.build(&article, &images)?;
            compile(layout.content, layout.assets)?
        }
    };
    let count = document.pages().len();
    ensure!(count > 0 && count <= 2000, "PDF 页数超出范围");
    let pdf = typst_pdf::pdf(&document, &Default::default()).map_err(|e| anyhow!("{e:?}"))?;
    fs::write("document.pdf", pdf)?;
    if preview {
        for i in 0..count {
            page_png(&document, i, 1.15, format!("page-{}.png", i + 1))?;
        }
    }
    Ok(Response {
        pages: count,
        warnings: layout.warnings,
        ..Default::default()
    })
}

#[test]
fn markdown_is_data() {
    let mut doc = Layout::new(&Paper::default());
    doc.build(&inkdown_markdown::parse("# 章节\n\n`#read(\\\"x\\\")`\n\n<script>body</script>\n\n**内容** [链接](https://example.org)\n\n| A | B |\n|---|---|\n|1|2|"),&Default::default()).unwrap();
    let outcome = compile(doc.content, doc.assets).unwrap();
    assert!(!outcome.pages().is_empty());
}
