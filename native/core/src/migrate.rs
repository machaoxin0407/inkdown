//! Migration never calls the old notebook_open or snapshot endpoints. They can
//! update the source manifest. Build a complete pair under a private temporary
//! directory and publish it in one non-replacing, same-volume rename.
use crate::{
    library::{Catalog, Library},
    profile::{Position, Profile, Session},
    *,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use walkdir::WalkDir;
mod recovery;
pub use recovery::{rebuild_copy, recover_copy};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Migration {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub backup: PathBuf,
    pub notes: usize,
    pub folders: usize,
    pub attachments: usize,
    pub trash: usize,
    pub files: usize,
    pub warnings: Vec<String>,
}
fn digest(p: &Path) -> Result<String> {
    files::file_hash(p).map_err(|e| anyhow!(e))
}
fn manifest(root: &Path) -> Result<(Catalog, BTreeMap<String, String>)> {
    let meta = checked(root, ".inkdown/library.json")?;
    ensure!(
        meta.is_file(),
        "请选中含 .inkdown/library.json 的旧库根目录"
    );
    ensure!(
        !root.join(".inkdown/library.db").try_exists()?,
        "请选择 0.5 版笔记库"
    );
    ensure!(
        meta.metadata()?.len() <= 64 * 1024 * 1024,
        "旧版目录过大，请先检查"
    );
    let data = fs::read(&meta)?;
    let value: serde_json::Value = serde_json::from_slice(&data)?;
    ensure!(
        value.get("version").and_then(|v| v.as_u64()) == Some(1),
        "旧库版本不受支持"
    );
    let catalog: Catalog = serde_json::from_value(value)?;
    let mut snapshot = BTreeMap::new();
    for entry in WalkDir::new(root).follow_links(false).min_depth(1) {
        let entry = entry?;
        let name = rel(root, entry.path())?;
        ensure!(
            !is_link(&entry.metadata()?) && !entry.file_type().is_symlink(),
            "请移出链接再迁移 {name}"
        );
        ensure!(
            !(name.starts_with(".inkdown/operations/") && name.ends_with(".json")),
            "旧库有未完成操作，请先在旧版中恢复"
        );
        if entry.file_type().is_file() {
            let hash = digest(entry.path())?;
            if name == ".inkdown/library.json" {
                ensure!(
                    hash == files::fingerprint(&data),
                    "旧库正在修改，请关闭旧版"
                );
            }
            snapshot.insert(name, hash);
        } else if entry.file_type().is_dir() {
            snapshot.insert(format!("{name}/"), String::new());
        }
    }
    Ok((catalog, snapshot))
}
fn duplicate(src: &Path, dst: &Path, expected: &str) -> Result<()> {
    let mut input = fs::File::open(src)?;
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dst)?;
    std::io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    drop(output);
    ensure!(
        digest(dst)? == expected,
        "原件变化或复制未通过校验 {}",
        src.display()
    );
    Ok(())
}
fn migrate_checked(
    source: &Path,
    parent: &Path,
    during: impl FnOnce(&Path) -> Result<()>,
) -> Result<Migration> {
    let source = workspace::as_directory(source)?;
    let parent = workspace::as_directory(parent)?;
    ensure!(!parent.starts_with(&source), "请在旧库之外选择目标文件夹");
    let label = source
        .file_name()
        .context("请勿选择磁盘根目录")?
        .to_string_lossy();
    let result_dir = checked(&parent, format!("{label} - 墨页迁移"))?;
    ensure!(
        !result_dir.try_exists()?,
        "已有同名迁移结果，未覆盖。请选择其他上级文件夹"
    );
    let (catalog, before) = manifest(&source)?;
    let mut report = Migration {
        source: source.clone(),
        destination: result_dir.join("原生笔记库"),
        backup: result_dir.join("原库备份"),
        trash: catalog.trash.len(),
        ..Default::default()
    };
    for n in &catalog.items {
        let path = checked(&source, &n.path)?;
        ensure!(
            if n.note() {
                path.is_file()
            } else {
                path.is_dir()
            },
            "清单与原库不符，缺少 {}",
            n.path
        );
        if n.note() {
            report.notes += 1;
            let d = read(&path)?;
            for target in links::targets(&d.content) {
                if let Some(p) = links::resolve(&path, &target.href)
                    && (!p.starts_with(&source) || !p.exists())
                {
                    report
                        .warnings
                        .push(format!("{}：需检查链接 {}", n.path, target.href));
                }
            }
        } else {
            report.folders += 1
        }
    }
    for t in &catalog.trash {
        ensure!(
            checked(&source, &t.stored_path)?.try_exists()?,
            "旧库回收站缺少 {}",
            t.original_path
        );
    }
    let tmp = tempfile::Builder::new()
        .prefix(".inkdown-migrate-")
        .tempdir_in(&parent)?;
    let backup = tmp.path().join("原库备份");
    let new = tmp.path().join("原生笔记库");
    fs::create_dir(&backup)?;
    fs::create_dir(&new)?;
    for (name, hash) in &before {
        let relname = name.trim_end_matches('/');
        let src = checked(&source, relname)?;
        let dst = checked(&backup, relname)?;
        let copy_new = !name.starts_with(".inkdown/") || name.starts_with(".inkdown/trash/");
        let path = checked(&new, relname)?;
        if name.ends_with('/') {
            fs::create_dir_all(&dst)?;
            if copy_new {
                fs::create_dir_all(path)?;
            }
            continue;
        }
        report.files += 1;
        duplicate(&src, &dst, hash)?;
        if copy_new {
            duplicate(&dst, &path, hash)?;
            if workspace::allowed_image(&path) {
                report.attachments += 1
            }
            if files::markdown(&path)
                && !name.starts_with(".inkdown/")
                && catalog.path(name).is_none()
            {
                report
                    .warnings
                    .push(format!("未列入旧清单，已原样复制：{name}"))
            }
        }
    }
    let lib = Library::initialize(&new, catalog.clone())?;
    for n in &catalog.items {
        let item = lib.catalog.get(&n.id)?;
        ensure!(
            n.parent == item.parent
                && n.order == item.order
                && n.path == item.path
                && n.color == item.color,
            "元数据不一致 {}",
            n.name
        );
    }
    ensure!(
        lib.catalog.trash.len() == catalog.trash.len(),
        "回收站数量不符"
    );
    drop(lib);
    during(&new)?;
    ensure!(before == manifest(&source)?.1, "迁移期间原库有变化，未发布");
    ensure!(before == manifest(&backup)?.1, "备份复核失败");
    for (name, hash) in &before {
        if !hash.is_empty()
            && (!name.starts_with(".inkdown/") || name.starts_with(".inkdown/trash/"))
        {
            ensure!(
                digest(&checked(&new, name)?)? == *hash,
                "新库复核失败 {name}"
            );
        }
    }
    write_atomic(
        &tmp.path().join("迁移报告.json"),
        &serde_json::to_vec_pretty(&report)?,
        false,
    )?;
    move_to(tmp.path(), &result_dir)?;
    // The temp path no longer exists. Disarm cleanup before another process
    // has any reason to create a directory at that old name.
    let _ = tmp.keep();
    Ok(report)
}
pub fn migrate(source: &Path, parent: &Path) -> Result<Migration> {
    migrate_checked(source, parent, |_| Ok(()))
}
pub fn export_copy(root: &Path, parent: &Path) -> Result<PathBuf> {
    let root = workspace::as_directory(root)?;
    let parent = workspace::as_directory(parent)?;
    ensure!(!parent.starts_with(&root), "请选择库外目录");
    let out = checked(&parent, format!("墨页导出-{}", now()))?;
    let temp = tempfile::Builder::new()
        .prefix(".inkdown-export-")
        .tempdir_in(&parent)?;
    for e in WalkDir::new(&root)
        .min_depth(1)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.file_name() != ".inkdown")
    {
        let e = e?;
        ensure!(!is_link(&e.metadata()?), "不支持导出链接");
        let dest = checked(temp.path(), e.path().strip_prefix(&root)?)?;
        if e.file_type().is_dir() {
            fs::create_dir(&dest)?
        } else {
            duplicate(e.path(), &dest, &digest(e.path())?)?
        }
    }
    move_to(temp.path(), &out)?;
    let _ = temp.keep();
    Ok(out)
}
fn mapped(s: &str, old: &Path, new: &Path) -> String {
    Path::new(s)
        .strip_prefix(old)
        .map(|p| files::display(&new.join(p)))
        .unwrap_or_else(|_| s.to_string())
}
fn byte_cursor(s: &str, utf16: usize) -> usize {
    let mut u = 0;
    for (i, c) in s.char_indices() {
        if u >= utf16 {
            return i;
        }
        u += c.len_utf16();
    }
    s.len()
}
/// Explicit legacy profile import. No live WebView storage is opened.
pub fn profile_data(
    profile: &Profile,
    session: &mut Session,
    legacy: &Path,
    old: &Path,
    new: &Path,
) -> Result<Vec<String>> {
    let legacy = workspace::as_directory(legacy)?;
    ensure!(legacy != profile.root, "请选择旧版配置目录");
    let (drafts, mut warnings) = profile::load_drafts(&legacy)?;
    let mut contents = HashMap::new();
    for mut d in drafts {
        d.path = mapped(&d.path, old, new);
        d.position.path = d.path.clone();
        if d.version == 1 {
            d.position.cursor = byte_cursor(&d.content, d.position.cursor);
        }
        d.version = 2;
        // Stable destination IDs make retries idempotent without clobbering a
        // recovery copy that the user has edited since a previous import.
        d.id = format!(
            "legacy-{}",
            &files::fingerprint(&serde_json::to_vec(&d)?)[..32]
        );
        if !profile
            .root
            .join("drafts")
            .join(format!("{}.json", d.id))
            .try_exists()?
        {
            profile.save_draft(&d)?;
        }
        contents.insert(d.path.clone(), d.content);
    }
    let path = checked(&legacy, "positions.json")?;
    if path.is_file() {
        #[derive(Deserialize)]
        struct Saved {
            version: u32,
            positions: Vec<Position>,
        }
        let saved: Saved = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(saved.version == 1, "位置记录的版本不支持");
        for mut pos in saved.positions.into_iter().rev() {
            pos.path = mapped(&pos.path, old, new);
            if session
                .positions
                .iter()
                .any(|p| p.path == pos.path && p.updated_at >= pos.updated_at)
            {
                continue;
            }
            if let Some(text) = contents.get(&pos.path) {
                pos.cursor = byte_cursor(text, pos.cursor)
            } else if let Ok(doc) = read(Path::new(&pos.path)) {
                pos.cursor = byte_cursor(&doc.content, pos.cursor)
            } else {
                warnings.push(format!("无法核对位置 {}", pos.path));
                continue;
            }
            if pos.edit {
                pos.mode = profile::Mode::Split;
            }
            session.remember_position(pos);
        }
    }
    profile.store(session)?;
    Ok(warnings)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("旧库");
        fs::create_dir_all(src.join(".inkdown/trash/123")).unwrap();
        fs::create_dir_all(src.join("网络")).unwrap();
        fs::create_dir_all(src.join("assets/n")).unwrap();
        fs::write(
            src.join("网络/草稿.md"),
            "\u{feff}---\r\ntitle: 示例\r\n---\r\n![图](../assets/n/1.png)",
        )
        .unwrap();
        fs::write(src.join("assets/n/1.png"), [1, 2, 3]).unwrap();
        fs::write(src.join(".inkdown/trash/123/删除.md"), "old").unwrap();
        let json = serde_json::json!({"version":1,"items":[
            {"id":"b","parent":"","name":"网络","path":"网络","kind":"notebook","order":9,"color":"#442233"},
            {"id":"n","parent":"b","name":"草稿","path":"网络/草稿.md","kind":"note","order":2,"color":"#335588"}],
            "trash":[{"id":"r","originalPath":"网络/删除.md","storedPath":".inkdown/trash/123/删除.md","deletedAt":7,"items":[{"id":"old","kind":"note","parent":"b","name":"删除","path":"网络/删除.md","order":1,"color":"#777777"}]}]});
        fs::write(src.join(".inkdown/library.json"), json.to_string()).unwrap();
        (dir, src)
    }
    #[test]
    fn staging_interruption_retry_and_no_overwrite() {
        let (dir, src) = fixture();
        let initial = manifest(&src).unwrap().1;
        assert!(migrate_checked(&src, dir.path(), |_| Err(anyhow!("cancel"))).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        let r = migrate(&src, dir.path()).unwrap();
        assert_eq!(r.notes, 1);
        assert_eq!(r.trash, 1);
        assert_eq!(r.attachments, 1);
        assert!(r.warnings.is_empty());
        assert_eq!(manifest(&r.backup).unwrap().1, initial);
        assert_eq!(manifest(&src).unwrap().1, initial);
        assert!(migrate(&src, dir.path()).is_err());
        let mut lib = Library::open(&r.destination).unwrap();
        assert_eq!(lib.catalog.get("b").unwrap().order, 9);
        lib.execute(lib.prepare_restore("r", None, None).unwrap())
            .unwrap();
        assert_eq!(read(&lib.root.join("网络/删除.md")).unwrap().content, "old");
        let copy = export_copy(&lib.root, dir.path()).unwrap();
        assert!(copy.join("网络/删除.md").is_file() && !copy.join(".inkdown").exists());
    }
    #[test]
    fn changed_input_and_legacy_operations_abort() {
        let (dir, src) = fixture();
        assert!(
            migrate_checked(&src, dir.path(), |_| {
                fs::write(src.join("网络/草稿.md"), "external")?;
                Ok(())
            })
            .is_err()
        );
        fs::create_dir_all(src.join(".inkdown/operations")).unwrap();
        fs::write(src.join(".inkdown/operations/x.json"), "{}").unwrap();
        assert!(migrate(&src, dir.path()).is_err());
    }

    #[test]
    fn legacy_utf16_cursors_and_draft_retry_preserve_source() {
        let (dir, src) = fixture();
        let r = migrate(&src, dir.path()).unwrap();
        let old = dir.path().join("legacy");
        fs::create_dir_all(old.join("drafts")).unwrap();
        let origin = files::display(&src.join("网络/草稿.md"));
        let pos = serde_json::json!({"path":origin,"cursor":3,"line":0.0,"progress":0.2,"edit":true,"atStart":false,"atEnd":false,"editorLine":0,"updatedAt":173});
        let draft = serde_json::json!({"version":1,"id":"old-123","name":"草稿.md","path":origin,"fingerprint":"stale","bom":true,"newline":"CRLF",
            "content":"A🙂中国","position":pos,"updatedAt":180});
        fs::write(old.join("drafts/old-123.json"), draft.to_string()).unwrap();
        fs::write(
            old.join("positions.json"),
            serde_json::json!({"version":1,"positions":[pos]}).to_string(),
        )
        .unwrap();
        let profile = Profile::acquire(&dir.path().join("native-data"), &[])
            .unwrap()
            .unwrap();
        let mut session = Session::default();
        for _ in 0..2 {
            assert!(
                profile_data(&profile, &mut session, &old, &src, &r.destination)
                    .unwrap()
                    .is_empty()
            );
        }
        let drafts = profile.drafts().unwrap().0;
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].content, "A🙂中国");
        assert_eq!(drafts[0].position.cursor, 5);
        assert_eq!(drafts[0].fingerprint, "stale");
        assert_eq!(
            drafts[0].path,
            files::display(&r.destination.join("网络/草稿.md"))
        );
        assert_eq!(session.positions.len(), 1);
        assert_eq!(session.positions[0].mode, profile::Mode::Split);
        assert_eq!(session.positions[0].cursor, 5);
        assert_eq!(
            fs::read_to_string(old.join("drafts/old-123.json")).unwrap(),
            draft.to_string()
        );
    }
}
