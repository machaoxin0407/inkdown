//! Link targets are taken from the Markdown parser, not a document-wide regex.
//! Offsets delimit only the destination, leaving labels, titles and fences intact.
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use pulldown_cmark::{Event, LinkType, Parser, Tag};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
    path::{Component, Path, PathBuf},
};
const ESCAPE: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'#')
    .add(b'%')
    .add(b'?')
    .add(b'(')
    .add(b')')
    .add(b'<')
    .add(b'>')
    .add(b'"')
    .add(b'\\');

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub range: Range<usize>,
    pub href: String,
    pub image: bool,
    pub link: bool,
}
fn span(source: &str, r: Range<usize>, definition: bool) -> Option<Range<usize>> {
    let text = source.get(r.clone())?;
    let start = if definition {
        text.find("]:")? + 2
    } else {
        // An inline label may contain brackets or parentheses, and the title may as well.
        let mut depth = 0usize;
        let mut escaped = false;
        let mut pos = None;
        for (i, c) in text.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            match c {
                '\\' => escaped = true,
                '[' => depth += 1,
                ']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 && text[i + 1..].starts_with('(') {
                        pos = Some(i + 2);
                        break;
                    }
                }
                _ => {}
            }
        }
        pos?
    };
    let rest = text[start..].trim_start();
    let from = r.end - rest.len();
    if let Some(angle) = rest.strip_prefix('<') {
        return Some(from + 1..from + 1 + angle.find('>')?);
    }
    let mut depth = 0usize;
    let mut escaped = false;
    for (i, ch) in rest.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ')' | ' ' | '\r' | '\n' | '\t' => return (i > 0).then_some(from..from + i),
            _ => {}
        }
    }
    (!rest.is_empty()).then_some(from..r.end)
}

pub fn targets(source: &str) -> Vec<Target> {
    let parser = Parser::new_ext(source, super::options());
    let defs: HashMap<_, _> = parser
        .reference_definitions()
        .iter()
        .map(|(key, d)| (key.to_lowercase(), d.span.clone()))
        .collect();
    let mut result = BTreeMap::new();
    for (ev, r) in parser.into_offset_iter() {
        let (kind, id, href, image) = match ev {
            Event::Start(Tag::Link {
                link_type,
                id,
                dest_url,
                ..
            }) => (link_type, id, dest_url, false),
            Event::Start(Tag::Image {
                link_type,
                id,
                dest_url,
                ..
            }) => (link_type, id, dest_url, true),
            _ => continue,
        };
        let target = match kind {
            LinkType::Inline => span(source, r, false),
            LinkType::Reference | LinkType::Shortcut | LinkType::Collapsed => defs
                .get(&id.to_lowercase())
                .and_then(|d| span(source, d.clone(), true)),
            _ => None,
        };
        if let Some(range) = target {
            result
                .entry(range.start)
                .and_modify(|t: &mut Target| {
                    t.image |= image;
                    t.link |= !image;
                })
                .or_insert(Target {
                    range,
                    href: href.to_string(),
                    image,
                    link: !image,
                });
        }
    }
    result.into_values().collect()
}

pub fn path_part(href: &str) -> Option<String> {
    let s = percent_decode_str(href.split(['?', '#']).next()?)
        .decode_utf8()
        .ok()?
        .replace('\\', "/");
    if s.is_empty()
        || s.starts_with('/')
        || s.contains([':', '\0'])
        || s.chars().any(char::is_control)
    {
        return None;
    }
    Some(s)
}
pub fn encode(value: &str) -> String {
    utf8_percent_encode(value, ESCAPE).to_string()
}
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir
                if out.file_name().is_some() && out.file_name() != Some("..".as_ref()) =>
            {
                out.pop();
            }
            Component::CurDir => (),
            _ => out.push(c.as_os_str()),
        }
    }
    out
}
pub fn key(path: &Path) -> String {
    normalize(path)
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase()
}
pub fn resolve(document: &Path, href: &str) -> Option<PathBuf> {
    Some(normalize(&document.parent()?.join(path_part(href)?)))
}
pub fn relative(document: &Path, target: &Path) -> Option<String> {
    let from: Vec<_> = document.parent()?.components().collect();
    let to: Vec<_> = target.components().collect();
    let common = from
        .iter()
        .zip(to.iter())
        .take_while(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
        .count();
    if common == 0 && (document.is_absolute() || target.is_absolute()) {
        return None;
    }
    let mut parts = vec!["..".to_string(); from.len() - common];
    parts.extend(
        to[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    Some(parts.join("/"))
}
/// Plan a deterministic rewrite for a move (including outgoing resources).
pub fn rewrite(
    source: &str,
    document: &Path,
    destination: &Path,
    mapping: &HashMap<String, PathBuf>,
) -> (String, usize) {
    let (body, n, _) = rewrite_checked(source, document, destination, mapping, false);
    (body, n)
}
pub fn rewrite_checked(
    source: &str,
    document: &Path,
    destination: &Path,
    mapping: &HashMap<String, PathBuf>,
    links_only: bool,
) -> (String, usize, usize) {
    let mut output = source.to_owned();
    let mut count = 0;
    let mut shared = 0;
    for t in targets(source).into_iter().rev() {
        let Some(original) = resolve(document, &t.href) else {
            continue;
        };
        let target = mapping.get(&key(&original)).unwrap_or(&original);
        if target == &original && document.parent() == destination.parent() {
            continue;
        }
        if t.image && t.link {
            shared += 1;
            continue;
        }
        if t.image && links_only {
            continue;
        }
        let Some(mut url) = relative(destination, target) else {
            continue;
        };
        let old = &source[t.range.clone()];
        let suffix = &old[old.find(['?', '#']).unwrap_or(old.len())..];
        if old.contains('%') || url.contains([' ', '(', ')', '#', '?', '<', '>', '%']) {
            url = encode(&url);
        }
        url.push_str(suffix);
        if old != url {
            output.replace_range(t.range, &url);
            count += 1;
        }
    }
    (output, count, shared)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn references_titles_and_fences() {
        let text = "[说明](<a b.md#标题> \"a b.md\")\n\n[文][ref]\n\n[ref]: a%20b.md?q=1\n\n`[x](a%20b.md)`";
        let (result, n) = rewrite(
            text,
            Path::new("D/ok.md"),
            Path::new("D/ok.md"),
            &HashMap::from([("d/a b.md".into(), "D/new.md".into())]),
        );
        assert_eq!(n, 2);
        assert!(
            result.contains("<new.md#标题> \"a b.md\"")
                && result.contains("new.md?q=1")
                && result.ends_with("`[x](a%20b.md)`")
        );
    }
    #[test]
    fn moving_source_relocates_images() {
        let (s, n) = rewrite(
            "![图](../img/p.png) [链接](#a) [x](https://example.org)",
            Path::new("book/n.md"),
            Path::new("book/ch/n.md"),
            &HashMap::new(),
        );
        assert_eq!(n, 1);
        assert!(s.contains("../../img/p.png"));
        assert_eq!(path_part("%2f%2fserver/share"), None);
    }

    #[test]
    fn combined_image_definition_is_skipped() {
        let s = "[文档][r] ![图][r]\n\n[r]: file.md\n\n[真实链接](file.md#x) ![图片](file.md)";
        let (output, count, shared) = rewrite_checked(
            s,
            Path::new("D/start.md"),
            Path::new("D/start.md"),
            &HashMap::from([("d/file.md".into(), "D/rename.md".into())]),
            true,
        );
        assert_eq!((count, shared), (1, 1));
        assert!(output.contains("[r]: file.md"));
        assert!(output.contains("[真实链接](rename.md#x) ![图片](file.md)"));
    }
}
