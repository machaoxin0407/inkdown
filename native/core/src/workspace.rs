//! Local workspace operations. All reads are confined to the selected tree.
//! A document is not permission to read an unrelated absolute file.
use crate::*;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, UNIX_EPOCH};
use walkdir::WalkDir;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub folder: bool,
}
pub fn excluded(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "target" | "dist" | "node_modules")
}
pub fn list(path: &Path) -> Result<Vec<Entry>> {
    let mut result = vec![];
    for item in fs::read_dir(path)? {
        let item = item?;
        let name = item.file_name().to_string_lossy().to_string();
        if excluded(&name) {
            continue;
        }
        let ty = item.file_type()?;
        if ty.is_symlink() || (!ty.is_dir() && !files::markdown(&item.path())) {
            continue;
        }
        if ty.is_dir() && is_link(&fs::symlink_metadata(item.path())?) {
            continue;
        }
        result.push(Entry {
            path: item.path(),
            folder: ty.is_dir(),
            name,
        });
    }
    result.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase()));
    Ok(result)
}
pub fn documents(dir: &Path) -> impl Iterator<Item = PathBuf> {
    WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || (!excluded(&e.file_name().to_string_lossy())
                    && !e.file_type().is_symlink()
                    && (!e.file_type().is_dir() || e.metadata().is_ok_and(|m| !is_link(&m))))
        })
        .filter_map(|r| r.ok())
        .filter(|e| e.file_type().is_file() && files::markdown(e.path()))
        .map(|e| e.into_path())
}
pub fn stamp(p: &Path) -> Option<(u64, u64)> {
    let m = p.metadata().ok()?;
    Some((
        m.len(),
        m.modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos() as u64,
    ))
}
pub fn as_directory(root: &Path) -> Result<PathBuf> {
    let path = canonical(root)?;
    ensure!(path.is_dir(), "请选择文件夹");
    Ok(clean_path(&path))
}

pub fn allowed_image(path: &Path) -> bool {
    matches!(
        file_type(path).as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "ico"
    )
}
pub fn read_image(doc: &Path, href: &str, roots: &[PathBuf]) -> Result<(PathBuf, Vec<u8>)> {
    let parent = doc.parent().context("请先保存文档")?;
    ensure!(
        doc.is_absolute() && !parent.as_os_str().is_empty(),
        "本地图片需要文档路径"
    );
    let reference = links::path_part(href).context("外部图片不会自动加载")?;
    let document = canonical(parent)?.join(doc.file_name().context("无效文档路径")?);
    let allowed: HashSet<_> = roots
        .iter()
        .filter_map(|p| fs::canonicalize(p).ok())
        .collect();
    let target = files::image_path(&document, &reference, &allowed).map_err(|e| anyhow!(e))?;
    ensure!(allowed_image(&target), "不支持的图片格式");
    ensure!(
        fs::metadata(&target)?.len() <= files::MAX_IMAGE,
        "图片超过 16 MiB"
    );
    Ok((clean_path(&target), fs::read(&target)?))
}
pub fn attach(
    doc: &Path,
    library: Option<(&Path, &str)>,
    name: &str,
    bytes: &[u8],
) -> Result<String> {
    ensure!(
        bytes.len() <= files::MAX_IMAGE as usize && allowed_image(Path::new(name)),
        "请选择 16 MiB 以内的本地图片"
    );
    ensure!(doc.is_file() && doc.is_absolute(), "请先保存文档");
    let doc = clean_path(&canonical(doc)?);
    let dir = if let Some((root, id)) = library {
        ensure!(
            doc.starts_with(root) && profile::valid_id(id),
            "笔记路径或编号无效"
        );
        checked(root, format!("assets/{id}"))?
    } else {
        checked(doc.parent().context("请先保存文档")?, "assets")?
    };
    fs::create_dir_all(&dir)?;
    let path = unique_file(&dir, name)?;
    write_atomic(&path, bytes, false)?;
    Ok(links::encode(
        &links::relative(&doc, &path).context("无法生成相对路径")?,
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    pub path: PathBuf,
    pub expected: String,
    pub text: String,
    pub bom: bool,
    pub newline: String,
    pub count: usize,
    pub selected: bool,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub buffer_hash: Option<String>,
}
impl Change {
    pub(crate) fn revised(
        d: &files::Document,
        dest: &Path,
        body: &str,
        text: String,
        count: usize,
        buffered: bool,
    ) -> Self {
        let summary = diff(body, &text);
        Self {
            path: dest.to_owned(),
            expected: d.fingerprint.clone(),
            bom: d.bom,
            newline: d.newline.clone(),
            text,
            count,
            selected: true,
            preview: summary[..summary.floor_char_boundary(2000)].to_owned(),
            buffer_hash: buffered.then(|| files::fingerprint(body.as_bytes())),
        }
    }
    pub fn apply(&self) -> Result<()> {
        ensure!(self.buffer_hash.is_none(), "未保存编辑只能在缓冲区内更新");
        let disk = read(&self.path)?;
        if disk.content == self.text {
            return Ok(());
        }
        save(
            &self.path,
            &self.text,
            Some(&self.expected),
            self.bom,
            &self.newline,
        )?;
        Ok(())
    }
}
pub fn changes(
    paths: impl IntoIterator<Item = PathBuf>,
    from: &Path,
    to: &Path,
) -> Result<Vec<Change>> {
    let mut result = vec![];
    let mut map = HashMap::new();
    for file in if from.is_dir() {
        WalkDir::new(from)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .map(|e| e.into_path())
            .collect()
    } else {
        vec![from.to_owned()]
    } {
        let dst = if file == from {
            to.to_owned()
        } else {
            to.join(file.strip_prefix(from)?)
        };
        map.insert(links::key(&file), dst);
    }
    for path in paths {
        let destination = map.get(&links::key(&path)).unwrap_or(&path);
        let d = read(&path).with_context(|| format!("检查引用失败 {}", path.display()))?;
        if !d.content.contains(']') {
            continue;
        }
        let (text, count) = links::rewrite(&d.content, &path, destination, &map);
        if count > 0 {
            result.push(Change::revised(
                &d,
                destination,
                &d.content,
                text,
                count,
                false,
            ));
        }
    }
    Ok(result)
}
#[derive(Clone, Debug)]
pub struct Rename {
    pub from: PathBuf,
    pub to: PathBuf,
    pub version: String,
    pub warnings: Vec<String>,
    pub changes: Vec<Change>,
}
impl Rename {
    pub fn prepare(workspace: &Path, from: &Path, name: &str) -> Result<Self> {
        Self::prepare_buffered(workspace, from, name, &HashMap::new())
    }
    pub fn prepare_buffered(
        workspace: &Path,
        from: &Path,
        name: &str,
        overlays: &HashMap<PathBuf, String>,
    ) -> Result<Self> {
        ensure!(
            valid_name(name) && files::markdown(Path::new(name)),
            "请输入 Markdown 文件名"
        );
        let root = as_directory(workspace)?;
        let from = clean_path(&canonical(from)?);
        ensure!(from.starts_with(&root), "请选择工作区内文档");
        let to = from.with_file_name(name);
        ensure!(!to.try_exists()?, "目标已存在");
        let version = read(&from)?.fingerprint;
        let targets = HashMap::from([(links::key(&from), to.clone())]);
        let mut changes = vec![];
        let mut warnings = vec![];
        for path in documents(&root) {
            let dest = if path == from { &to } else { &path };
            let disk = read(&path).with_context(|| format!("检查引用失败 {}", path.display()))?;
            let current = overlays.get(&path);
            let body = current.unwrap_or(&disk.content);
            if !body.contains(']') {
                continue;
            }
            let (content, n, shared) = links::rewrite_checked(body, &path, dest, &targets, true);
            if shared > 0 {
                warnings.push(format!(
                    "{} · 跳过 {shared} 处链接和图片共用的引用定义",
                    path.display()
                ));
            }
            if n > 0 {
                changes.push(Change::revised(
                    &disk,
                    dest,
                    body,
                    content,
                    n,
                    current.is_some(),
                ));
            }
        }
        Ok(Self {
            warnings,
            from,
            to,
            version,
            changes,
        })
    }
    pub fn execute(&self) -> Result<Vec<String>> {
        ensure!(
            read(&self.from)?.fingerprint == self.version,
            "文件已改变，请重新预览"
        );
        for c in self.changes.iter().filter(|c| c.selected) {
            let src = if c.path == self.to {
                &self.from
            } else {
                &c.path
            };
            ensure!(
                read(src)?.fingerprint == c.expected,
                "{} 已变化，请重新预览",
                src.display()
            );
        }
        move_to(&self.from, &self.to)?;
        let mut skipped = vec![];
        for c in self
            .changes
            .iter()
            .filter(|c| c.selected && c.buffer_hash.is_none())
        {
            if let Err(e) = c.apply() {
                skipped.push(format!("{}：{e}", c.path.display()));
            }
        }
        Ok(skipped)
    }
}
pub fn diff(left: &str, right: &str) -> String {
    if left.len() + right.len() > 2 * 1024 * 1024 {
        return "大文档仅显示两侧正文，已跳过差异计算。".into();
    }
    similar::TextDiff::configure()
        .timeout(Duration::from_millis(200))
        .diff_lines(left, right)
        .unified_diff()
        .context_radius(2)
        .header("磁盘", "编辑")
        .to_string()
}

pub struct Watch {
    directories: HashMap<PathBuf, Option<String>>,
    _watch: RecommendedWatcher,
    rx: std::sync::mpsc::Receiver<notify::Result<notify::Event>>,
}
impl Watch {
    pub fn start(roots: &[PathBuf], files: &[PathBuf]) -> Result<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut w = notify::recommended_watcher(tx)?;
        let mut directories = HashMap::new();
        for p in roots {
            ensure!(p.is_dir(), "目录已移动或暂不可用 {}", p.display());
            if !directories.contains_key(p) {
                directories.insert(p.to_owned(), identity(p));
                w.watch(p, RecursiveMode::Recursive)?;
            }
        }
        for file in files {
            ensure!(
                file.parent().is_some_and(|p| p.is_dir()),
                "文档目录暂不可用 {}",
                file.display()
            );
            if let Some(dir) = file.parent()
                && !roots.iter().any(|root| dir.starts_with(root))
                && !directories.contains_key(dir)
            {
                directories.insert(dir.to_owned(), identity(dir));
                w.watch(dir, RecursiveMode::NonRecursive)?;
            }
        }
        Ok(Self {
            _watch: w,
            rx,
            directories,
        })
    }
    /// Windows watches the opened directory handle. Moving it away does not
    /// guarantee an error, even if a different directory now occupies the path.
    pub fn detached(&self) -> bool {
        self.directories
            .iter()
            .any(|(dir, old)| !dir.is_dir() || identity(dir) != *old)
    }
    pub fn drain(&self) -> Result<Vec<PathBuf>> {
        let mut paths = HashSet::new();
        for event in self.rx.try_iter() {
            let ev = event?;
            if matches!(ev.kind, notify::EventKind::Access(_)) {
                continue;
            }
            for p in ev.paths {
                if p.components().any(|c|matches!(c,Component::Normal(s) if s==".inkdown" || s==".git" || s=="node_modules")){continue}
                if p.file_name()
                    .is_some_and(|s| s.to_string_lossy().starts_with(".tmp"))
                {
                    continue;
                }
                paths.insert(p);
            }
        }
        Ok(paths.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_checks_link_versions_and_updates_only_when_selected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = root.join("a.md");
        let b = root.join("b.md");
        fs::write(&a, "[详情](b.md#section)").unwrap();
        fs::write(&b, "# B").unwrap();
        let op = Rename::prepare(root, &b, "c.md").unwrap();
        fs::write(&a, "[更新](b.md#section)").unwrap();
        assert!(op.execute().is_err());
        assert!(b.exists());
        Rename::prepare(root, &b, "c.md")
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(fs::read_to_string(a).unwrap(), "[更新](c.md#section)");
    }
    #[test]
    fn replacing_a_watch_root_invalidates_the_live_handle() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("tree");
        fs::create_dir(&dir).unwrap();
        let watcher = Watch::start(std::slice::from_ref(&dir), &[]).unwrap();
        assert!(!watcher.detached());
        fs::rename(&dir, d.path().join("old")).unwrap();
        assert!(watcher.detached());
        fs::create_dir(&dir).unwrap();
        assert!(watcher.detached());
        drop(watcher);
        assert!(!Watch::start(&[dir], &[]).unwrap().detached());
    }

    #[test]
    fn offline_images() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("note.md");
        fs::write(&p, "").unwrap();
        assert!(read_image(&p, "https://outside.invalid/test.png", &[]).is_err());
        let url = attach(&p, None, "中 文.png", &[0, 1]).unwrap();
        assert_eq!(read_image(&p, &url, &[]).unwrap().1, [0, 1]);
        assert!(attach(&p, None, "../../escape.png", &[1]).is_err());
    }

    #[test]
    fn rename_dirty_references_are_not_saved_to_disk() {
        let dir = tempfile::tempdir().unwrap();
        let root = as_directory(dir.path()).unwrap();
        let first = root.join("原名.md");
        let link = root.join("链接.md");
        let skipped = root.join("不改.md");
        fs::write(&first, "内容").unwrap();
        fs::write(&link, "磁盘").unwrap();
        fs::write(&skipped, "[原名](原名.md)").unwrap();
        let buffer = "浮动 [一](原名.md#标题)".to_owned();
        let mut op = Rename::prepare_buffered(
            &root,
            &first,
            "新名.md",
            &HashMap::from([(link.clone(), buffer)]),
        )
        .unwrap();
        for c in &mut op.changes {
            if c.path == skipped {
                c.selected = false
            }
        }
        let draft = op.changes.iter().find(|c| c.path == link).unwrap();
        assert!(draft.buffer_hash.is_some());
        assert_eq!(draft.text, "浮动 [一](新名.md#标题)");
        assert!(op.execute().unwrap().is_empty());
        assert_eq!(fs::read_to_string(link).unwrap(), "磁盘");
        assert_eq!(fs::read_to_string(skipped).unwrap(), "[原名](原名.md)");
    }
}
