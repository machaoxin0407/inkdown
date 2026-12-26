use super::*;
use crate::workspace::Change;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Transfer {
    from: String,
    to: String,
    signature: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Update {
    file: String,
    expected: String,
    content: String,
    bom: bool,
    newline: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Journal {
    revision: i64,
    transfers: Vec<Transfer>,
    edits: Vec<Update>,
    next: Catalog,
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub action: String,
    pub source: String,
    pub destination: String,
    pub changes: Vec<Change>,
    pub warnings: Vec<String>,
    pub new_notes: Vec<String>,
    journal: Journal,
    added: Vec<(String, Option<Vec<u8>>)>,
}
impl Plan {
    pub fn is_import(&self) -> bool {
        self.action == "import"
    }
    pub fn changed_count(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| c.selected)
            .map(|c| c.count)
            .sum()
    }
}
fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}
fn name_of(path: &str, note: bool) -> String {
    let p = Path::new(path);
    if note { p.file_stem() } else { p.file_name() }
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn falls_in(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}
fn children_retarget(n: &mut Item, from: &str, to: &str) {
    if let Some(suffix) = n.path.strip_prefix(from) {
        n.path = format!("{to}{suffix}");
    }
}
fn slot(c: &Catalog, root: &Path, folder: &str, name: &str, kind: &str) -> Result<String> {
    ensure!(
        valid_name(name) && !name.eq_ignore_ascii_case("assets"),
        "名称无效或为保留名"
    );
    let ext = if kind == "note" { ".md" } else { "" };
    for i in 0..10000 {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!(" ({i})")
        };
        let path = join(folder, &format!("{name}{suffix}{ext}"));
        if c.path(&path).is_none() && !checked(root, &path)?.try_exists()? {
            return Ok(path);
        }
    }
    Err(anyhow!("同名项目过多"))
}
impl Library {
    fn plan(&self, action: &str) -> Result<Plan> {
        self.idle()?;
        Ok(Plan {
            action: action.into(),
            source: String::new(),
            destination: String::new(),
            changes: vec![],
            warnings: vec![],
            new_notes: vec![],
            added: vec![],
            journal: Journal {
                revision: self.revision,
                transfers: vec![],
                edits: vec![],
                next: self.catalog.clone(),
            },
        })
    }
    pub fn create_item(
        &mut self,
        parent: &str,
        kind: &str,
        name: &str,
        content: &str,
    ) -> Result<Item> {
        let mut plan = self.plan("create")?;
        let c = &mut plan.journal.next;
        let folder = c.parent_path(parent, kind)?;
        let path = slot(c, &self.root, &folder, name, kind)?;
        let n = Item::fresh(
            kind,
            name_of(&path, kind == "note"),
            parent,
            path.clone(),
            c.next(parent, kind),
        );
        ensure!(content.len() <= files::MAX_DOCUMENT, "正文超过 32 MiB");
        plan.added
            .push((path, n.note().then(|| content.as_bytes().to_vec())));
        c.items.push(n.clone());
        self.execute(plan)?;
        Ok(n)
    }
    pub fn prepare_move(&self, item: &str, parent: &str, name: &str) -> Result<Plan> {
        let mut plan = self.plan("move")?;
        let c = &mut plan.journal.next;
        let origin = c.get(item)?.clone();
        let name = if name.is_empty() { &origin.name } else { name };
        ensure!(
            valid_name(name) && !name.eq_ignore_ascii_case("assets"),
            "名称无效或为保留名"
        );
        let parent_path = c.parent_path(parent, &origin.kind)?;
        let filename = if origin.note() {
            format!("{}.{}", name, file_type(Path::new(&origin.path)))
        } else {
            name.to_owned()
        };
        let target = join(&parent_path, &filename);
        ensure!(
            !checked(&self.root, &target)?.try_exists()?,
            "位置未变化或目标重名"
        );
        let src = checked(&self.root, &origin.path)?;
        let dst = checked(&self.root, &target)?;
        let order = if origin.parent == parent {
            origin.order
        } else {
            c.next(parent, &origin.kind)
        };
        let paths = c
            .items
            .iter()
            .filter(|e| e.note())
            .map(|e| self.root.join(&e.path));
        plan.changes = workspace::changes(paths, &src, &dst)?;
        for n in &mut c.items {
            if falls_in(&n.path, &origin.path) {
                children_retarget(n, &origin.path, &target);
            }
            if n.id == origin.id {
                n.name = name.into();
                n.parent = parent.into();
                n.order = order;
            }
        }
        plan.source = origin.path.clone();
        plan.destination = target.clone();
        plan.journal.transfers.push(Transfer {
            from: origin.path,
            to: target,
            signature: if src.is_file() {
                Some(fingerprint_of(&src)?)
            } else {
                None
            },
        });
        Ok(plan)
    }
    pub fn prepare_trash(&self, item: &str) -> Result<Plan> {
        let mut plan = self.plan("trash")?;
        let c = &mut plan.journal.next;
        let n = c.get(item)?.clone();
        plan.source = n.path.clone();
        plan.destination = format!(
            ".inkdown/trash/{}/{}",
            id(),
            Path::new(&n.path).file_name().unwrap().to_string_lossy()
        );
        let mut items = vec![n.clone()];
        items.extend(
            c.items
                .iter()
                .filter(|e| e.id != n.id && falls_in(&e.path, &n.path))
                .cloned(),
        );
        c.items.retain(|e| !falls_in(&e.path, &n.path));
        c.trash.push(Trash {
            id: id(),
            original_path: n.path,
            stored_path: plan.destination.clone(),
            deleted_at: now(),
            items,
        });
        let src = checked(&self.root, &plan.source)?;
        plan.journal.transfers.push(Transfer {
            from: plan.source.clone(),
            to: plan.destination.clone(),
            signature: if src.is_file() {
                Some(fingerprint_of(&src)?)
            } else {
                None
            },
        });
        Ok(plan)
    }
    pub fn prepare_restore(
        &self,
        trash: &str,
        parent: Option<&str>,
        name: Option<&str>,
    ) -> Result<Plan> {
        let mut plan = self.plan("restore")?;
        let c = &mut plan.journal.next;
        let t = c.trash.remove(
            c.trash
                .iter()
                .position(|n| n.id == trash)
                .context("回收站条目缺失")?,
        );
        let base = &t.items[0];
        let parent = if let Some(p) = parent {
            p.to_owned()
        } else if base.book() {
            String::new()
        } else {
            let folder = t.original_path.rsplit_once('/').context("旧目录不可用")?.0;
            c.path(folder)
                .context("原目录已不存在，请指定恢复位置")?
                .id
                .clone()
        };
        let folder = c.parent_path(&parent, &base.kind)?;
        let filename = if let Some(name) = name.filter(|s| !s.is_empty()) {
            ensure!(valid_name(name), "名称无效");
            if base.note() {
                format!("{name}.md")
            } else {
                name.to_string()
            }
        } else {
            Path::new(&t.original_path)
                .file_name()
                .context("旧名称无效")?
                .to_string_lossy()
                .into_owned()
        };
        let target = join(&folder, &filename);
        ensure!(
            !checked(&self.root, &target)?.try_exists()?,
            "目标已存在，请更改恢复名称"
        );
        plan.source = t.stored_path.clone();
        plan.destination = target.clone();
        let src = checked(&self.root, &plan.source)?;
        if target != t.original_path {
            let mut mapping = HashMap::new();
            for item in &t.items {
                ensure!(falls_in(&item.path, &t.original_path), "回收站层级异常");
                let dest = format!("{}{}", target, &item.path[t.original_path.len()..]);
                mapping.insert(
                    links::key(&self.root.join(&item.path)),
                    self.root.join(dest),
                );
            }
            // Outgoing links are relative to their *original* file locations,
            // not to the temporary paths under .inkdown/trash.
            for item in t.items.iter().filter(|n| n.note()) {
                let storage = format!("{}{}", t.stored_path, &item.path[t.original_path.len()..]);
                let document = read(&checked(&self.root, &storage)?)?;
                let old = self.root.join(&item.path);
                let dest = &mapping[&links::key(&old)];
                let (text, count) = links::rewrite(&document.content, &old, dest, &mapping);
                if count > 0 {
                    plan.changes.push(Change::revised(
                        &document,
                        dest,
                        &document.content,
                        text,
                        count,
                        false,
                    ));
                }
            }
            // An occupied original name belongs to a different new entry.
            // Its incoming references must not follow a restored item.
            if !checked(&self.root, &t.original_path)?.try_exists()? {
                for item in c.items.iter().filter(|n| n.note()) {
                    let path = checked(&self.root, &item.path)?;
                    let d = read(&path)?;
                    let (text, count) = links::rewrite(&d.content, &path, &path, &mapping);
                    if count > 0 {
                        plan.changes
                            .push(Change::revised(&d, &path, &d.content, text, count, false));
                    }
                }
            } else {
                plan.warnings
                    .push("原位置已被占用，现有文档中指向该位置的链接保持原样。".into());
            }
        }
        plan.journal.transfers.push(Transfer {
            from: t.stored_path,
            to: target.clone(),
            signature: if src.is_file() {
                Some(fingerprint_of(&src)?)
            } else {
                None
            },
        });
        for mut item in t.items {
            ensure!(falls_in(&item.path, &t.original_path), "回收站层级异常");
            if item.path == t.original_path {
                item.name = name_of(&target, item.note());
                item.parent = parent.clone();
                item.order = c.next(&parent, &item.kind);
            }
            children_retarget(&mut item, &t.original_path, &target);
            c.items.push(item);
        }
        Ok(plan)
    }
    pub fn prepare_import(&self, parent: &str, sources: &[PathBuf]) -> Result<Plan> {
        ensure!(!sources.is_empty(), "未选择文档");
        let mut plan = self.plan("import")?;
        let c = &mut plan.journal.next;
        let folder = c.parent_path(parent, "note")?;
        let mut map = HashMap::new();
        let mut docs = vec![];
        for p in sources {
            let p = clean_path(&canonical(p)?);
            if map.contains_key(&links::key(&p)) {
                continue;
            }
            let d = read(&p)?;
            let path = slot(c, &self.root, &folder, &name_of(&d.path, true), "note")?;
            let note = Item::fresh(
                "note",
                name_of(&path, true),
                parent,
                path.clone(),
                c.next(parent, "note"),
            );
            map.insert(links::key(&p), self.root.join(&path));
            plan.new_notes.push(path);
            docs.push((p, d, note.clone()));
            c.items.push(note);
        }
        let mut total = 0;
        for (p, d, note) in docs {
            let mut targets = map.clone();
            let mut attachments = HashSet::new();
            for t in links::targets(&d.content) {
                let original = links::resolve(&p, &t.href);
                if !t.image {
                    if let Some(src) = original
                        && !map.contains_key(&links::key(&src))
                    {
                        plan.warnings.push(format!("未导入的链接：{}", t.href));
                    }
                    continue;
                }
                match workspace::read_image(&p, &t.href, &[]) {
                    Ok((source, bytes)) => {
                        let Some(target) = original else { continue };
                        let key = links::key(&target);
                        if targets.contains_key(&key) {
                            continue;
                        }
                        let filename = source.file_name().unwrap().to_string_lossy();
                        ensure!(valid_name(&filename), "附件名称无效");
                        let mut local = format!("assets/{}/{}", note.id, filename);
                        if !attachments.insert(local.to_lowercase()) {
                            local = format!("assets/{}/{}-{}", note.id, id(), filename);
                        }
                        targets.insert(key, self.root.join(&local));
                        total += bytes.len();
                        plan.added.push((local, Some(bytes)));
                    }
                    Err(e) => plan.warnings.push(format!("{}：{e}", t.href)),
                }
            }
            let dest = self.root.join(&note.path);
            let (text, _) = links::rewrite(&d.content, &p, &dest, &targets);
            let mut bytes = if d.bom { vec![239, 187, 191] } else { vec![] };
            if d.newline == "CRLF" {
                bytes.extend_from_slice(text.replace('\n', "\r\n").as_bytes())
            } else {
                bytes.extend_from_slice(text.as_bytes())
            }
            ensure!(bytes.len() <= files::MAX_DOCUMENT, "导入后文档过大");
            total += bytes.len();
            ensure!(
                total <= 256 * 1024 * 1024,
                "本次导入超过 256 MiB，请分批操作"
            );
            plan.added.push((note.path, Some(bytes)));
        }
        Ok(plan)
    }
    pub fn execute(&mut self, mut plan: Plan) -> Result<()> {
        self.idle()?;
        let j = &mut plan.journal;
        ensure!(j.revision == self.revision, "目录发生变化，请重新预览");
        j.next.validate(&self.root)?;
        for c in plan.changes.iter().filter(|e| e.selected) {
            ensure!(c.buffer_hash.is_none(), "笔记库操作不能提交未保存的编辑");
            let relative = rel(&self.root, &c.path)?;
            normal(&relative)?;
            let before = if !plan.destination.is_empty() && falls_in(&relative, &plan.destination) {
                format!("{}{}", plan.source, &relative[plan.destination.len()..])
            } else {
                relative.clone()
            };
            ensure!(
                fingerprint_of(&checked(&self.root, &before)?)? == c.expected,
                "{} 已被修改，请重新预览",
                before
            );
            j.edits.push(Update {
                file: relative,
                expected: c.expected.clone(),
                content: c.text.clone(),
                bom: c.bom,
                newline: c.newline.clone(),
            });
        }
        for (to, bytes) in plan.added {
            ensure!(!checked(&self.root, &to)?.try_exists()?, "目标已存在 {to}");
            let from = format!(".inkdown/stage/{}", id());
            let staged = checked(&self.root, &from)?;
            fs::create_dir_all(staged.parent().unwrap())?;
            let signature = if let Some(data) = bytes {
                write_atomic(&staged, &data, false)?;
                Some(files::fingerprint(&data))
            } else {
                fs::create_dir(&staged)?;
                None
            };
            j.transfers.push(Transfer {
                from,
                to,
                signature,
            });
        }
        for m in &j.transfers {
            ensure!(
                !checked(&self.root, &m.to)?.try_exists()?,
                "目标已存在 {}",
                m.to
            );
            let src = checked(&self.root, &m.from)?;
            ensure!(src.exists(), "原始文件已移动");
            if let Some(sig) = &m.signature {
                ensure!(&fingerprint_of(&src)? == sig, "内容已变化，请重新预览");
            }
        }
        self.db.execute(
            "INSERT INTO pending(id,value) VALUES(1,?)",
            [serde_json::to_string(j)?],
        )?;
        self.recover(false)
    }
    /// Resume idempotently. Never overwrite a newer edit, even if the original
    /// rename already happened when the previous process ended.
    pub fn recover(&mut self, keep_external: bool) -> Result<()> {
        self.verify_location()?;
        let raw: String = self
            .db
            .query_row("SELECT value FROM pending WHERE id=1", [], |r| r.get(0))?;
        let j: Journal = serde_json::from_str(&raw)?;
        ensure!(j.revision == self.revision, "版本不一致，操作暂停");
        j.next.validate(&self.root)?;
        for m in &j.transfers {
            ensure!(
                !m.from.starts_with('.')
                    || m.from.starts_with(".inkdown/trash/")
                    || m.from.starts_with(".inkdown/stage/"),
                "源路径无效"
            );
            ensure!(
                !m.to.starts_with('.') || m.to.starts_with(".inkdown/trash/"),
                "目标路径无效"
            );
            let src = checked(&self.root, &m.from)?;
            let dst = checked(&self.root, &m.to)?;
            if src.try_exists()? {
                ensure!(!dst.try_exists()?, "目标已存在，操作暂停 {}", m.to);
                if let Some(hash) = &m.signature {
                    ensure!(
                        fingerprint_of(&src)? == *hash,
                        "{} 已改变，请检查原文件",
                        m.from
                    );
                }
                fs::create_dir_all(dst.parent().unwrap())?;
                move_to(&src, &dst)?;
            } else {
                ensure!(dst.try_exists()?, "恢复时缺少原件和目标 {}", m.to);
            }
        }
        for e in j.edits {
            normal(&e.file)?;
            let target = checked(&self.root, &e.file)?;
            let disk = read(&target)?;
            if disk.content == e.content {
                continue;
            }
            if disk.fingerprint != e.expected && keep_external {
                continue;
            }
            save(&target, &e.content, Some(&e.expected), e.bom, &e.newline)
                .with_context(|| format!("{} 已变化，未覆盖。可以选择保留外部修改。", e.file))?;
        }
        self.commit(j.next, true)?;
        self.sync()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (tempfile::TempDir, Library, Item, Item) {
        let d = tempfile::tempdir().unwrap();
        let mut lib = Library::create(d.path()).unwrap();
        let book = lib.create_item("", "notebook", "工作", "").unwrap();
        let note = lib
            .create_item(&book.id, "note", "笔记", "---\nowner: 原作者\n---\n\n中文")
            .unwrap();
        (d, lib, book, note)
    }
    #[test]
    fn changed_library_marker_cannot_redirect_live_writes() {
        let temp = tempfile::tempdir().unwrap();
        let mut library = Library::create(temp.path()).unwrap();
        let marker = temp.path().join(".inkdown/library.id");
        let original = fs::read(&marker).unwrap();
        fs::write(&marker, id()).unwrap();
        assert!(library.sync().is_err());
        assert!(library.create_item("", "notebook", "新建", "").is_err());
        assert!(!temp.path().join("新建").exists());
        fs::write(&marker, original).unwrap();
        library.sync().unwrap();
    }
    #[test]
    fn source_remains_clean_and_copy_keeps_own_identity() {
        let (_d, mut lib, _b, n) = setup();
        let original = lib.root.join(&n.path);
        let before = fs::read(&original).unwrap();
        lib.style(&n.id, Some("#338822"), Some(vec!["阅读".into()]), 0)
            .unwrap();
        let renamed = original.with_file_name("外部重命名.md");
        fs::rename(&original, &renamed).unwrap();
        lib.sync().unwrap();
        let moved = lib.identify(&renamed).unwrap();
        assert_eq!(moved.id, n.id);
        assert_eq!(moved.tags, ["阅读"]);
        fs::copy(&renamed, &original).unwrap();
        lib.sync().unwrap();
        assert_ne!(lib.identify(&original).unwrap().id, n.id);
        assert_eq!(fs::read(&renamed).unwrap(), before);
        let doc = read(&renamed).unwrap();
        let updated = lib.save_note(&n.id, &doc.fingerprint, "新正文").unwrap();
        lib.sync().unwrap();
        assert_eq!(lib.identify(&renamed).unwrap().id, n.id);
        assert_eq!(lib.history(&n.id).unwrap().len(), 1);
        assert_eq!(
            lib.version(&n.id, lib.history(&n.id).unwrap()[0].0)
                .unwrap(),
            doc.content
        );
        assert!(lib.save_note(&n.id, &doc.fingerprint, "过期").is_err());
        assert_eq!(read(&renamed).unwrap().fingerprint, updated.fingerprint);
        assert!(
            lib.history(&lib.identify(&original).unwrap().id)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn observed_atomic_replacement_preserving_stamp_updates_identity() {
        let (_d, mut lib, _b, note) = setup();
        let path = lib.root.join(&note.path);
        let stamp = path.metadata().unwrap().modified().unwrap();
        let updated = read(&path).unwrap().content.replace("中文", "正本");
        write_atomic(&path, updated.as_bytes(), true).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        assert_eq!(
            workspace::stamp(&path).unwrap(),
            lib.catalog.get(&note.id).unwrap().stamp
        );
        lib.sync_observed(&HashSet::from([path.clone()])).unwrap();
        let current = lib.identify(&path).unwrap();
        assert_eq!(note.id, current.id);
        assert_eq!(current.signature, fingerprint_of(&path).unwrap());
        let target = path.with_file_name("原子替换后改名.md");
        fs::rename(&path, &target).unwrap();
        lib.sync().unwrap();
        assert_eq!(lib.identify(&target).unwrap().id, note.id);
    }
    #[test]
    fn association_rechecks_new_and_reappearing_files() {
        let (_d, mut lib, _b, note) = setup();
        let path = lib.root.join(&note.path);
        let target = path.with_file_name("新位置.md");
        let body = fs::read(&path).unwrap();
        fs::copy(&path, &target).unwrap();
        fs::remove_file(&path).unwrap();
        lib.sync().unwrap();
        let target_id = lib.identify(&target).unwrap().id.clone();
        fs::write(&target, "另一份内容").unwrap();
        assert!(lib.associate(&note.id, &target_id).is_err());
        fs::write(&target, &body).unwrap();
        fs::write(&path, &body).unwrap();
        assert!(lib.associate(&note.id, &target_id).is_err());
        assert_eq!(lib.identify(&target).unwrap().id, target_id);
    }
    #[test]
    fn ambiguous_moves_need_confirmation() {
        let (_d, mut lib, _b, n) = setup();
        let original = lib.root.join(&n.path);
        let x = original.with_file_name("a.md");
        let y = original.with_file_name("b.md");
        fs::rename(&original, &x).unwrap();
        fs::copy(&x, &y).unwrap();
        lib.sync().unwrap();
        let target = lib.identify(&x).unwrap().id.clone();
        assert_ne!(target, n.id);
        assert_eq!(lib.catalog.missing[0].id, n.id);
        lib.associate(&n.id, &target).unwrap();
        assert_eq!(lib.identify(&x).unwrap().id, n.id);
    }
    #[test]
    fn same_name_restore_and_backup() {
        let (_d, mut lib, b, n) = setup();
        lib.execute(lib.prepare_trash(&n.id).unwrap()).unwrap();
        let t = lib.catalog.trash[0].id.clone();
        let replacement = lib.create_item(&b.id, "note", "笔记", "占位").unwrap();
        assert!(lib.prepare_restore(&t, None, None).is_err());
        lib.execute(lib.prepare_restore(&t, None, Some("恢复稿")).unwrap())
            .unwrap();
        assert_eq!(lib.catalog.get(&n.id).unwrap().path, "工作/恢复稿.md");
        assert_eq!(
            read(&lib.root.join(&replacement.path)).unwrap().content,
            "占位"
        );
        let backup = lib.root.join("metadata.bak");
        lib.backup(&backup).unwrap();
        assert_eq!(
            Connection::open(backup)
                .unwrap()
                .query_row("SELECT count(*) FROM items", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3
        );
    }
    #[test]
    fn crash_after_move_never_overwrites_later_changes() {
        let (_d, mut lib, b, n) = setup();
        let link = lib
            .create_item(&b.id, "note", "参考", "[原文](笔记.md)")
            .unwrap();
        let plan = lib.prepare_move(&n.id, &b.id, "新版").unwrap();
        assert_eq!(plan.changed_count(), 1);
        let mut j = plan.journal;
        let c = &plan.changes[0];
        j.edits.push(Update {
            file: link.path.clone(),
            expected: c.expected.clone(),
            content: c.text.clone(),
            bom: false,
            newline: "LF".into(),
        });
        lib.db
            .execute(
                "INSERT INTO pending VALUES(1,?)",
                [serde_json::to_string(&j).unwrap()],
            )
            .unwrap();
        let root = lib.root.clone();
        move_to(&root.join(&n.path), &root.join(&plan.destination)).unwrap();
        drop(lib);
        fs::write(root.join(&link.path), "外部编辑").unwrap();
        let mut lib = Library::open(&root).unwrap();
        assert!(lib.pending().unwrap());
        assert!(lib.recover(false).is_err());
        assert!(lib.pending().unwrap());
        lib.recover(true).unwrap();
        assert_eq!(read(&root.join(link.path)).unwrap().content, "外部编辑");
        assert_eq!(lib.catalog.get(&n.id).unwrap().path, plan.destination);
    }
    #[test]
    fn import_keeps_sources_and_rewrites_local_resources() {
        let (_d, mut lib, b, _) = setup();
        let source = tempfile::tempdir().unwrap();
        let a = source.path().join("引用.md");
        let t = source.path().join("笔记.md");
        fs::write(&a, "[文](笔记.md) ![图](x.png) ![缺](gone.png)").unwrap();
        fs::write(&t, "内容").unwrap();
        fs::write(source.path().join("x.png"), [1, 2]).unwrap();
        let p = lib.prepare_import(&b.id, &[a.clone(), t.clone()]).unwrap();
        assert_eq!(p.warnings.len(), 1);
        lib.execute(p).unwrap();
        assert_eq!(fs::read_to_string(t).unwrap(), "内容");
        let d = read(&lib.root.join("工作/引用.md")).unwrap();
        assert!(d.content.contains("assets/"));
        assert!(d.content.contains("%20"));
    }

    #[test]
    fn restore_elsewhere_preserves_reused_name_and_relativizes_images() {
        let (_dir, mut lib, book, n) = setup();
        let source = lib.root.join(&n.path);
        let first = read(&source).unwrap();
        lib.save_note(&n.id, &first.fingerprint, "![图](../assets/image.png)")
            .unwrap();
        let link = lib
            .create_item(&book.id, "note", "引用", "[文字](笔记.md)")
            .unwrap();
        let chapter = lib.create_item(&book.id, "chapter", "章节", "").unwrap();
        lib.execute(lib.prepare_trash(&n.id).unwrap()).unwrap();
        let id = lib.catalog.trash[0].id.clone();
        lib.create_item(&book.id, "note", "笔记", "占用原位置")
            .unwrap();
        let plan = lib.prepare_restore(&id, Some(&chapter.id), None).unwrap();
        assert!(!plan.warnings.is_empty());
        assert_eq!(plan.changes.len(), 1);
        lib.execute(plan).unwrap();
        assert_eq!(read(&source).unwrap().content, "占用原位置");
        assert_eq!(
            read(&lib.root.join(link.path)).unwrap().content,
            "[文字](笔记.md)"
        );
        assert_eq!(
            read(&lib.root.join("工作/章节/笔记.md")).unwrap().content,
            "![图](../../assets/image.png)"
        );
    }
    #[test]
    fn observed_deletion_is_not_an_atomic_save() {
        let (_dir, mut lib, _, n) = setup();
        let source = lib.root.join(&n.path);
        lib.style(&n.id, None, Some(vec!["旧标签".into()]), 0)
            .unwrap();
        fs::remove_file(&source).unwrap();
        lib.sync().unwrap();
        fs::write(&source, "完全不同的内容").unwrap();
        lib.sync().unwrap();
        let new = lib.identify(&source).unwrap();
        assert_ne!(new.id, n.id);
        assert!(new.tags.is_empty());
        assert!(lib.catalog.missing.iter().any(|m| m.id == n.id));
    }
    #[test]
    fn interrupted_content_commit_and_folder_rename() {
        let (dir, mut lib, b, n) = setup();
        let source = lib.root.join(&n.path);
        let root = lib.root.clone();
        let note = read(&source).unwrap();
        lib.style(&n.id, None, Some(vec!["传输层".into()]), 0)
            .unwrap();
        drop(lib);
        let disk = save(
            &source,
            "独立保存",
            Some(note.fingerprint.as_str()),
            false,
            "LF",
        )
        .unwrap();
        let mut lib = Library::open(&root).unwrap();
        let record = lib.catalog.get(&n.id).unwrap();
        assert_eq!(record.signature, disk.fingerprint);
        fs::rename(root.join(&b.path), root.join("新工作")).unwrap();
        lib.sync().unwrap();
        assert_eq!(lib.catalog.get(&b.id).unwrap().path, "新工作");
        assert_eq!(lib.catalog.get(&n.id).unwrap().path, "新工作/笔记.md");
        let before = fs::read(root.join("新工作/笔记.md")).unwrap();
        let mut index = search::Index::open(&dir.path().join(".index"), &root).unwrap();
        index.scan(|| false).unwrap();
        assert_eq!(
            index
                .search("独立保存", false, &HashMap::new(), || false)
                .unwrap()
                .hits
                .len(),
            1
        );
        assert_eq!(fs::read(root.join("新工作/笔记.md")).unwrap(), before);
    }
}
