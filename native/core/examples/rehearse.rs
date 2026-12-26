//! Read a 0.5 test fixture, verify a migration, change only its disposable
//! new copy, export it and prove that both rollback trees still match.
use anyhow::{Context, Result, ensure};
use inkdown_core::{
    files,
    library::{Catalog, Library},
    migrate,
    profile::{Profile, Session},
    read, rel, workspace,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn snapshot(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut entries = BTreeMap::new();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let e = entry?;
        ensure!(
            !e.file_type().is_symlink(),
            "Test fixture cannot contain symbolic links"
        );
        if e.file_type().is_file() {
            entries.insert(
                rel(root, e.path())?,
                files::file_hash(e.path()).map_err(anyhow::Error::msg)?,
            );
        }
    }
    Ok(entries)
}
fn main() -> Result<()> {
    let args = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    ensure!(
        args.len() == 2,
        "Usage: rehearse <test fixture containing library/ and data/> <output folder>"
    );
    let base = workspace::as_directory(&args[0])?;
    let source = base.join("library");
    let legacy_profile = base.join("data");
    let out = workspace::as_directory(&args[1])?;
    ensure!(
        !out.starts_with(&base),
        "Keep the outputs separate from the old fixture"
    );
    let temp = tempfile::Builder::new()
        .prefix("migration-run-")
        .tempdir_in(&out)?;
    let parent = temp.path();
    let original = snapshot(&source)?;
    let old_state = snapshot(&legacy_profile)?;
    let manifest: Catalog =
        serde_json::from_slice(&fs::read(source.join(".inkdown/library.json"))?)?;
    let report = migrate::migrate(&source, parent)?;
    let profile = Profile::acquire(&parent.join("测试配置"), &[])?.context("Profile busy")?;
    let mut session = Session::default();
    let warnings = migrate::profile_data(
        &profile,
        &mut session,
        &legacy_profile,
        &source,
        &report.destination,
    )?;
    let mut lib = Library::open(&report.destination)?;
    for item in &manifest.items {
        let current = lib.catalog.get(&item.id)?;
        ensure!(
            current.name == item.name
                && current.parent == item.parent
                && current.order == item.order
                && current.color == item.color
                && current.path == item.path,
            "Catalog mismatch: {}",
            item.name
        );
    }
    let mut verified = 0;
    for (name, hash) in &original {
        if name.starts_with(".inkdown/") && !name.starts_with(".inkdown/trash/") {
            continue;
        }
        ensure!(
            &files::file_hash(&report.destination.join(name)).map_err(anyhow::Error::msg)? == hash,
            "Body mismatch"
        );
        verified += 1;
    }
    let first = manifest
        .items
        .iter()
        .find(|item| item.note())
        .context("Need a sample note")?;
    let doc = read(&report.destination.join(&first.path))?;
    let updated = format!("{}\n\n临时回退演练", doc.content);
    lib.save_note(&first.id, &doc.fingerprint, &updated)?;
    let added = lib.create_item(&first.parent, "note", "新建演练", "仅存在于新库")?;
    lib.backup(&parent.join("metadata.db"))?;
    let export = migrate::export_copy(&report.destination, parent)?;
    ensure!(read(&export.join(&added.path))?.content == "仅存在于新库");
    ensure!(read(&export.join(&first.path))?.content == updated);
    ensure!(!export.join(".inkdown").exists());
    ensure!(
        snapshot(&source)? == original && snapshot(&report.backup)? == original,
        "Rollback mismatch"
    );
    ensure!(
        snapshot(&legacy_profile)? == old_state,
        "Old profile modified"
    );
    let in_library = session
        .positions
        .iter()
        .filter(|p| Path::new(&p.path).starts_with(&report.destination))
        .count();
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "sample":base.file_name().unwrap_or_default().to_string_lossy(),
            "notes":report.notes,"folders":report.folders,"trash":report.trash,"attachments":report.attachments,
            "files_in_backup":original.len(),"files_compared_in_new_library":verified,"original_intact":true,
            "backup_identical":true,"catalog_verified":manifest.items.len(),"mapping_warnings":report.warnings,
            "profile_warnings":warnings,"positions_in_new_library":in_library,
            "drafts":profile.drafts()?.0.len(),"profile_unchanged":true,"export_verified":true
        }))?
    );
    Ok(())
}
