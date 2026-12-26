//! Restore metadata beside the existing vault. Even a corrupt database and the
//! original Markdown remain untouched. A separate library ID prevents applying
//! a perfectly valid backup from a different vault of the same name.
use super::*;

fn body_snapshot(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut entries = BTreeMap::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| {
            let Ok(name) = rel(root, entry.path()) else {
                return true;
            };
            !name.starts_with(".inkdown/")
                || name == ".inkdown/library.id"
                || name == ".inkdown/trash"
                || name.starts_with(".inkdown/trash/")
        })
    {
        let entry = entry?;
        ensure!(
            !entry.file_type().is_symlink() && !is_link(&entry.metadata()?),
            "恢复时遇到链接 {}",
            entry.path().display()
        );
        let name = rel(root, entry.path())?;
        if entry.file_type().is_dir() {
            entries.insert(format!("{name}/"), String::new());
        } else {
            ensure!(entry.file_type().is_file(), "不支持的文件 {name}");
            entries.insert(name, digest(entry.path())?);
        }
    }
    Ok(entries)
}

/// Create a new, independently usable library with a verified SQLite backup,
/// the most recent body files, the attachments and the available trash.
pub fn recover_copy(source: &Path, backup: &Path, parent: &Path) -> Result<(PathBuf, Vec<String>)> {
    recover_or_rebuild(source, Some(backup), parent)
}
pub fn rebuild_copy(source: &Path, parent: &Path) -> Result<(PathBuf, Vec<String>)> {
    recover_or_rebuild(source, None, parent)
}
fn recover_or_rebuild(
    source: &Path,
    backup: Option<&Path>,
    parent: &Path,
) -> Result<(PathBuf, Vec<String>)> {
    let source = workspace::as_directory(source)?;
    let parent = workspace::as_directory(parent)?;
    ensure!(!parent.starts_with(&source), "请在待恢复的库外选择输出目录");
    ensure!(
        checked(&source, ".inkdown/library.db")?.is_file()
            || checked(&source, ".inkdown/library.id")?.is_file(),
        "请选择含有原生数据库或库编号的笔记库"
    );
    let metadata = if let Some(path) = backup {
        let path = clean_path(&canonical(path)?);
        ensure!(
            path.is_file() && path != source.join(".inkdown/library.db"),
            "请选择单独的 .db 备份"
        );
        Library::verify_backup(&path, &source)?;
        let hash = digest(&path)?;
        Some((path, hash))
    } else {
        None
    };
    let before = body_snapshot(&source)?;
    let dir = tempfile::Builder::new()
        .prefix(".inkdown-recover-")
        .tempdir_in(&parent)?;
    for (name, hash) in &before {
        if metadata.is_none() && name == ".inkdown/library.id" {
            continue;
        }
        let relative = name.trim_end_matches('/');
        let target = checked(dir.path(), relative)?;
        if name.ends_with('/') {
            fs::create_dir_all(target)?;
        } else {
            duplicate(&checked(&source, relative)?, &target, hash)?;
        }
    }
    let mut notes = vec![];
    let lib = if let Some((backup, db_hash)) = metadata {
        let meta = checked(dir.path(), ".inkdown/library.db")?;
        duplicate(&backup, &meta, &db_hash)?;
        Library::verify_backup(&meta, dir.path())?;
        for sub in [".inkdown/stage", ".inkdown/trash", "assets"] {
            fs::create_dir_all(checked(dir.path(), sub)?)?;
        }
        let lib = Library::open(dir.path())?;
        ensure!(!lib.pending()?, "备份中有未完成操作");
        lib
    } else {
        notes.push("已生成新的笔记编号。手动排序、颜色、标签和历史需从原数据库或备份中找回。回收站文件原样复制到 .inkdown/trash，未列入新回收站。".into());
        Library::initialize(dir.path(), Catalog::default())?
    };
    for item in &lib.catalog.missing {
        notes.push(format!("待核对旧路径 {}", item.path));
    }
    for item in &lib.catalog.trash {
        if !checked(dir.path(), &item.stored_path)?.try_exists()? {
            notes.push(format!("原库缺少回收站文件 {}", item.original_path));
        }
    }
    drop(lib);
    ensure!(
        body_snapshot(&source)? == before,
        "原库在恢复期间有变化，未生成副本"
    );
    for (name, hash) in &before {
        if !hash.is_empty() && !(backup.is_none() && name == ".inkdown/library.id") {
            ensure!(
                digest(&checked(dir.path(), name)?)? == *hash,
                "未通过正文复核 {name}"
            );
        }
    }
    let result = checked(
        &parent,
        format!(
            "{} - 恢复副本-{}",
            source
                .file_name()
                .context("请选择库目录")?
                .to_string_lossy(),
            now()
        ),
    )?;
    move_to(dir.path(), &result)?;
    let _ = dir.keep();
    Ok((result, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn damaged_catalog_recovered_to_copy_rejects_unrelated_metadata() {
        let d = tempfile::tempdir().unwrap();
        let source = d.path().join("资料");
        fs::create_dir(&source).unwrap();
        let mut db = Library::create(&source).unwrap();
        let book = db.create_item("", "notebook", "历史", "").unwrap();
        let note = db.create_item(&book.id, "note", "测试", "原稿").unwrap();
        db.style(&note.id, None, Some(vec!["心情".into()]), 0)
            .unwrap();
        let original = read(&source.join(&note.path)).unwrap();
        db.save_note(&note.id, &original.fingerprint, "第二稿")
            .unwrap();
        let backup = d.path().join("备份.db");
        db.backup(&backup).unwrap();
        drop(db);
        fs::write(source.join(&note.path), "最新正文").unwrap();
        let bad = source.join(".inkdown/library.db");
        fs::write(&bad, b"broken").unwrap();
        assert!(Library::open(&source).is_err());
        let other = d.path().join("另一个库");
        fs::create_dir(&other).unwrap();
        drop(Library::create(&other).unwrap());
        assert!(recover_copy(&other, &backup, d.path()).is_err());
        let (copy, warnings) = recover_copy(&source, &backup, d.path()).unwrap();
        assert!(warnings.is_empty());
        let db = Library::open(&copy).unwrap();
        assert_eq!(db.catalog.get(&note.id).unwrap().tags, ["心情"]);
        assert_eq!(
            db.version(&note.id, db.history(&note.id).unwrap()[0].0)
                .unwrap(),
            "原稿"
        );
        assert_eq!(
            fs::read_to_string(copy.join(&note.path)).unwrap(),
            "最新正文"
        );
        let (copy_b, notes) = rebuild_copy(&source, d.path()).unwrap();
        assert!(!notes.is_empty());
        let rebuilt = Library::open(&copy_b).unwrap();
        assert_eq!(
            read(&rebuilt.root.join(&note.path)).unwrap().content,
            "最新正文"
        );
        assert!(rebuilt.catalog.path(&note.path).unwrap().tags.is_empty());
        assert_eq!(fs::read_to_string(bad).unwrap(), "broken");
    }
}
