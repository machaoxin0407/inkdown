//! A document is parsed once into an offset-aware, presentation-neutral block stream.
//! Raw HTML is deliberately shown as text. No DOM, scripting or remote resources.
pub mod links;
pub mod wire;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, ops::Range};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Body,
    Heading(u8),
    Code(String),
    Math,
    Diagram,
    Image(String),
    Table {
        header: bool,
        columns: usize,
    },
    Rule,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    pub math: bool,
    pub cell: usize,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub range: Range<usize>,
    pub style: Style,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Block {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub kind: Kind,
    pub quote: bool,
    pub indent: usize,
    pub bullet: String,
    pub task: Option<(usize, bool)>,
    pub text: String,
    pub runs: Vec<Run>,
}
impl Block {
    fn push(&mut self, text: &str, s: &Style, end: usize) {
        if text.is_empty() {
            return;
        }
        self.end = self.end.max(end);
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(last) = self.runs.last_mut()
            && last.style == *s
        {
            last.range.end = self.text.len();
            return;
        }
        self.runs.push(Run {
            range: start..self.text.len(),
            style: s.clone(),
        });
    }
    pub fn cells(&self) -> Vec<String> {
        let count = match self.kind {
            Kind::Table { columns, .. } => columns,
            _ => 1,
        };
        let mut cells = vec![String::new(); count.max(1)];
        for run in &self.runs {
            if let Some(s) = cells.get_mut(run.style.cell) {
                s.push_str(&self.text[run.range.clone()]);
            }
        }
        cells
    }
    /// Search may cross formatting boundaries but never math, diagrams or table cells.
    pub fn matches(&self, re: &regex::Regex, limit: usize) -> Vec<Range<usize>> {
        if matches!(self.kind, Kind::Math | Kind::Diagram | Kind::Image(_)) {
            return vec![];
        }
        let mut result = vec![];
        let mut from = 0;
        let mut cell = 0;
        let mut group = |r: Range<usize>| {
            if r.is_empty() {
                return;
            }
            let remaining = limit.saturating_sub(result.len());
            result.extend(
                re.find_iter(&self.text[r.clone()])
                    .take(remaining)
                    .map(|m| m.start() + r.start..m.end() + r.start),
            )
        };
        for run in &self.runs {
            if run.style.math || run.style.cell != cell {
                group(from..run.range.start);
                from = if run.style.math {
                    run.range.end
                } else {
                    run.range.start
                };
                cell = run.style.cell;
            }
        }
        group(from..self.text.len());
        result
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Heading {
    pub title: String,
    pub level: u8,
    pub block: usize,
    pub slug: String,
}
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Article {
    pub blocks: Vec<Block>,
    pub headings: Vec<Heading>,
}
impl Article {
    pub fn block_for_line(&self, line: usize) -> usize {
        self.blocks
            .partition_point(|b| b.line <= line)
            .saturating_sub(1)
    }
    pub fn search(&self, query: &str, sensitive: bool, cap: usize) -> Vec<(usize, Range<usize>)> {
        if query.is_empty() {
            return vec![];
        }
        let Ok(re) = regex::RegexBuilder::new(&regex::escape(query))
            .case_insensitive(!sensitive)
            .build()
        else {
            return vec![];
        };
        let mut out = vec![];
        for (i, b) in self.blocks.iter().enumerate() {
            out.extend(b.matches(&re, cap - out.len()).into_iter().map(|r| (i, r)));
            if out.len() >= cap {
                break;
            }
        }
        out
    }
}
pub fn slug(title: &str) -> String {
    title
        .split_whitespace()
        .map(|s| {
            s.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}
pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
}

struct Builder<'a> {
    source: &'a str,
    article: Article,
    block: Block,
    style: Style,
    levels: Vec<Option<u64>>,
    quote: usize,
    cur_offset: usize,
    line: usize,
    slug_counts: HashMap<String, usize>,
    heading_id: Option<String>,
}
impl Builder<'_> {
    fn flush(&mut self) {
        let mut block = std::mem::take(&mut self.block);
        if block.text.is_empty()
            && !matches!(block.kind, Kind::Image(_) | Kind::Table { .. } | Kind::Rule)
            && block.task.is_none()
        {
            return;
        }
        if matches!(block.kind, Kind::Code(_) | Kind::Diagram) && block.text.ends_with('\n') {
            block.text.pop();
            if let Some(run) = block.runs.last_mut() {
                run.range.end = block.text.len();
            }
        }
        // Some nested inline events point at an enclosing block's start.
        block.start = block.start.max(self.cur_offset);
        self.line += self.source[self.cur_offset..block.start]
            .bytes()
            .filter(|&b| b == b'\n')
            .count();
        self.cur_offset = block.start;
        block.line = self.line;
        if let Kind::Heading(level) = block.kind {
            let base = self.heading_id.take().unwrap_or_else(|| slug(&block.text));
            let count = self.slug_counts.entry(base.clone()).or_default();
            let id = if *count == 0 {
                base
            } else {
                format!("{base}-{count}")
            };
            *count += 1;
            self.article.headings.push(Heading {
                title: block.text.clone(),
                level,
                slug: id,
                block: self.article.blocks.len(),
            })
        }
        self.article.blocks.push(block);
    }
    fn start(&mut self, k: Kind, range: &Range<usize>) {
        self.flush();
        self.block = Block {
            kind: k,
            start: range.start,
            end: range.end,
            quote: self.quote > 0,
            indent: self.levels.len(),
            ..Default::default()
        };
    }
    fn add(&mut self, text: &str, r: &Range<usize>) {
        if self.block.text.is_empty() && self.block.end == 0 {
            self.block.start = r.start;
            self.block.indent = self.levels.len();
            self.block.quote = self.quote > 0;
        }
        // Bound the amount of text that has to be shaped in a single visible row.
        if matches!(self.block.kind, Kind::Body | Kind::Code(_))
            && self.block.text.len() + text.len() > 16384
        {
            let mut left = text;
            let mut offset = r.start;
            while !left.is_empty() {
                let mut len = left.len().min(16384 - self.block.text.len());
                while !left.is_char_boundary(len) {
                    len -= 1
                }
                if len != 0 {
                    self.block.push(&left[..len], &self.style, r.end)
                }
                left = &left[len..];
                if left.is_empty() {
                    break;
                }
                offset = self.source.floor_char_boundary((offset + len).min(r.end));
                let k = self.block.kind.clone();
                self.block.end = offset;
                self.start(k, &(offset..r.end));
            }
        } else {
            self.block.push(text, &self.style, r.end);
        }
    }
}

pub fn parse(source: &str) -> Article {
    parse_until(source, || false).unwrap_or_default()
}

pub fn parse_until(source: &str, cancel: impl Fn() -> bool) -> Option<Article> {
    let mut d = Builder {
        source,
        article: Article::default(),
        block: Block::default(),
        style: Style::default(),
        levels: vec![],
        quote: 0,
        cur_offset: 0,
        line: 0,
        slug_counts: HashMap::new(),
        heading_id: None,
    };
    let mut columns = 0;
    let mut styles = Vec::new();
    let mut image_depth = 0;
    if cancel() {
        return None;
    }
    for (index, (event, r)) in Parser::new_ext(source, options())
        .into_offset_iter()
        .enumerate()
    {
        if index % 128 == 0 && cancel() {
            return None;
        }
        match event {
            Event::Start(t) => match t {
                Tag::Heading { level, id, .. } => {
                    d.start(Kind::Heading(level as u8), &r);
                    d.heading_id = id.map(|i| i.to_string())
                }
                Tag::Paragraph if d.block.bullet.is_empty() && d.block.task.is_none() => {
                    d.start(Kind::Body, &r)
                }
                Tag::BlockQuote(_) => {
                    d.flush();
                    d.quote += 1;
                }
                Tag::List(n) => {
                    d.flush();
                    d.levels.push(n);
                }
                Tag::Item => {
                    d.start(Kind::Body, &r);
                    d.block.bullet = if let Some(Some(n)) = d.levels.last_mut() {
                        let text = format!("{}.", *n);
                        *n = n.saturating_add(1);
                        text
                    } else {
                        "•".into()
                    };
                }
                Tag::Table(a) => {
                    d.flush();
                    columns = a.len();
                }
                Tag::TableHead | Tag::TableRow => {
                    d.style.cell = 0;
                    d.start(
                        Kind::Table {
                            header: matches!(t, Tag::TableHead),
                            columns,
                        },
                        &r,
                    );
                }
                Tag::CodeBlock(c) => {
                    let lang = match c {
                        CodeBlockKind::Fenced(lang) => {
                            lang.split_whitespace().next().unwrap_or("").to_lowercase()
                        }
                        _ => String::new(),
                    };
                    d.start(
                        if lang == "mermaid" {
                            Kind::Diagram
                        } else {
                            Kind::Code(lang)
                        },
                        &r,
                    );
                }
                Tag::Image { dest_url, .. } => {
                    if image_depth == 0 {
                        d.start(Kind::Image(dest_url.to_string()), &r)
                    }
                    image_depth += 1;
                }
                Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } => {
                    styles.push(d.style.clone());
                    match t {
                        Tag::Emphasis => d.style.italic = true,
                        Tag::Strong => d.style.bold = true,
                        Tag::Strikethrough => d.style.strike = true,
                        Tag::Link {
                            dest_url,
                            link_type,
                            ..
                        } => {
                            d.style.link = Some(if link_type == pulldown_cmark::LinkType::Email {
                                format!("mailto:{dest_url}")
                            } else {
                                dest_url.to_string()
                            })
                        }
                        _ => {}
                    }
                }
                Tag::FootnoteDefinition(label) => {
                    d.start(Kind::Body, &r);
                    d.block.bullet = format!("[{label}]");
                }
                _ => {}
            },
            Event::End(t) => match t {
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                    d.style = styles.pop().unwrap_or_default()
                }
                TagEnd::Image => {
                    image_depth -= 1;
                    if image_depth == 0 {
                        d.flush()
                    }
                }
                TagEnd::BlockQuote(_) => {
                    d.flush();
                    d.quote = d.quote.saturating_sub(1)
                }
                TagEnd::List(_) => {
                    d.flush();
                    d.levels.pop();
                }
                TagEnd::TableCell => d.style.cell += 1,
                TagEnd::TableHead | TagEnd::TableRow | TagEnd::Table => {
                    d.flush();
                    d.style.cell = 0;
                }
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::FootnoteDefinition
                | TagEnd::HtmlBlock => d.flush(),
                TagEnd::CodeBlock => {
                    d.flush();
                }
                _ => {}
            },
            Event::Text(s) | Event::Html(s) | Event::InlineHtml(s) => d.add(&s, &r),
            Event::Code(s) => {
                d.style.code = true;
                d.add(&s, &r);
                d.style.code = false;
            }
            Event::InlineMath(s) => {
                d.style.math = true;
                d.add(&s, &r);
                d.style.math = false;
            }
            Event::DisplayMath(s) => {
                d.start(Kind::Math, &r);
                d.add(s.trim(), &r);
                d.flush();
            }
            Event::Rule => {
                d.start(Kind::Rule, &r);
                d.flush();
            }
            Event::TaskListMarker(checked) => {
                d.block.task = Some((r.start, checked));
                d.block.bullet.clear()
            }
            Event::SoftBreak | Event::HardBreak => d.add(
                if matches!(event, Event::SoftBreak) {
                    " "
                } else {
                    "\n"
                },
                &r,
            ),
            Event::FootnoteReference(name) => d.add(&format!("[{name}]"), &r),
        }
    }
    d.flush();
    Some(d.article)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn headings_tasks_and_search() {
        let source = "# 标题\n\n- [x] 甲**乙**[丙](note.md)\n\n# 标题\n\n| A | B |\n|---|---|\n|a|b|\n\n$h$ and `$code$`";
        let a = parse(source);
        assert_eq!(a.headings[1].slug, "标题-1");
        let b = &a.blocks[1];
        let (offset, yes) = b.task.unwrap();
        assert!(yes);
        assert_eq!(&source[offset..offset + 3], "[x]");
        assert_eq!(a.search("甲乙丙", true, 20).len(), 1);
        assert!(a.search("AB", false, 20).is_empty());
        assert_eq!(a.blocks[4].cells(), ["a", "b"]);
        assert!(a.search("h", false, 20).is_empty());
        assert_eq!(a.blocks[2].line, 4);
    }
    #[test]
    fn data_not_html() {
        let a =
            parse("<script>x</script>\n\n```mermaid\nflowchart LR\nA --> B\n```\n\n$$\nx+y\n$$");
        assert!(a.blocks[0].text.contains("<script>"));
        assert_eq!(a.blocks[1].kind, Kind::Diagram);
        assert_eq!(a.blocks[2].kind, Kind::Math);
    }
    #[test]
    fn bounded_unicode() {
        let s = "中文🎶".repeat(20000);
        let a = parse(&s);
        assert!(a.blocks.iter().all(|b| b.text.len() <= 16384));
        assert_eq!(
            a.blocks.iter().map(|b| b.text.as_str()).collect::<String>(),
            s
        );
        assert!(parse_until(&s, || true).is_none());
    }
}
