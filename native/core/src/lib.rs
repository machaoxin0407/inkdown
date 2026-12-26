//! Inkdown application services. No window, Tauri or WebView dependency.
pub mod library;
pub mod migrate;
pub mod profile;
pub mod search;
pub mod workspace;

use anyhow::{Context, Result, anyhow, ensure};
pub use inkdown_files as files;
pub use inkdown_markdown::links;
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
pub fn canonical(p: &Path) -> Result<PathBuf> {
    fs::canonicalize(p).with_context(|| format!("无法打开 {}", p.display()))
}
pub fn clean_path(p: &Path) -> PathBuf {
    PathBuf::from(files::display(p))
}
fn identity(p: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::*;
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(p)
            .ok()?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the borrowed OS handle and output buffer live for the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return None;
        }
        Some(format!(
            "{}-{}-{}",
            info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
        ))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::MetadataExt;
        let m = p.metadata().ok()?;
        Some(format!("{}-{}", m.dev(), m.ino()))
    }
}

pub fn path_key(p: &Path) -> String {
    links::key(&clean_path(p))
}
pub fn read(p: &Path) -> Result<files::Document> {
    files::read(p).map_err(|e| anyhow!(e))
}
pub fn save(
    p: &Path,
    text: &str,
    expected: Option<&str>,
    bom: bool,
    newline: &str,
) -> Result<files::Document> {
    files::save_bytes(p, text, expected, bom, newline).map_err(|e| anyhow!(e))
}
pub fn move_to(src: &Path, dst: &Path) -> Result<()> {
    files::rename_no_replace(src, dst)
        .map_err(|e| anyhow!(e))
        .with_context(|| format!("无法移至 {}", dst.display()))
}
pub fn write_atomic(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let parent = path.parent().context("目标没有父目录")?;
    let mut f = tempfile::NamedTempFile::new_in(parent)?;
    f.write_all(bytes)?;
    f.as_file().sync_all()?;
    if replace {
        persist_prepared(f, path)?;
    } else {
        f.persist_noclobber(path)?;
    }
    Ok(())
}
/// File watchers and virus scanners can briefly deny FILE_SHARE_DELETE.
/// Retry only the internal atomic publish, never overwrite a user edit here.
fn persist_prepared(mut file: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    let mut delays = [4, 12, 24, 48].into_iter();
    loop {
        match file.persist(path) {
            Ok(_) => return Ok(()),
            Err(e) if cfg!(windows) && matches!(e.error.raw_os_error(), Some(5 | 32 | 33)) => {
                if let Some(delay) = delays.next() {
                    file = e.file;
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                } else {
                    return Err(e.into());
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
}
pub fn valid_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim().to_uppercase();
    !name.is_empty()
        && name.encode_utf16().count() <= 220
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
}
pub fn is_link(md: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        md.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    md.file_type().is_symlink()
}
/// Never follow a symbolic link, junction, drive prefix, NTFS stream or parent
/// reference from a portable manifest, even when the final target is missing.
pub fn checked(root: &Path, relative: impl AsRef<Path>) -> Result<PathBuf> {
    let rel = relative.as_ref();
    ensure!(
        rel.components().next().is_some()
            && rel.components().all(|c| matches!(c, Component::Normal(_))),
        "无效相对路径"
    );
    let mut target = root.to_owned();
    for part in rel.components() {
        let name = part.as_os_str().to_str().context("无法表示文件名")?;
        ensure!(
            !name.contains([':', '\0']) && !name.ends_with([' ', '.']),
            "非法路径"
        );
        target.push(part);
        match fs::symlink_metadata(&target) {
            Ok(m) => ensure!(!is_link(&m), "不支持链接或重解析点 {}", target.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        };
    }
    Ok(target)
}
pub fn rel(root: &Path, file: &Path) -> Result<String> {
    Ok(file
        .strip_prefix(root)?
        .to_str()
        .context("文件名无法表示")?
        .replace('\\', "/"))
}
pub fn create_child(parent: &Path, name: &str, dir: bool) -> Result<PathBuf> {
    ensure!(valid_name(name), "文件名无效或为系统保留名");
    let folder = canonical(parent)?;
    let target = checked(&folder, name)?;
    if dir {
        fs::create_dir(&target)?
    } else {
        save(&target, "", None, false, "LF")?;
    }
    Ok(clean_path(&target))
}
pub fn unique_file(dir: &Path, name: &str) -> Result<PathBuf> {
    ensure!(valid_name(name), "文件名无效");
    let p = Path::new(name);
    let stem = p.file_stem().context("文件名无效")?.to_string_lossy();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for i in 0..10000 {
        let candidate = if i == 0 {
            name.to_string()
        } else {
            format!("{stem} ({i}){ext}")
        };
        let target = checked(dir, candidate)?;
        if !target.try_exists()? {
            return Ok(target);
        }
    }
    Err(anyhow!("同名项目过多"))
}
pub fn data_path() -> PathBuf {
    std::env::var_os("INKDOWN_NATIVE_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                std::env::var_os("LOCALAPPDATA")
                    .unwrap_or_else(|| std::env::temp_dir().into_os_string()),
            )
            .join("InkdownNative")
        })
}
pub fn file_type(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_and_atomic() {
        let root = tempfile::tempdir().unwrap();
        for bad in [
            "../../test",
            "bad.txt:alt",
            "C:\\private\\file",
            "./.inkdown/x",
        ] {
            assert!(checked(root.path(), bad).is_err(), "{bad}");
        }
        for bad in [
            "CON",
            "aux.md",
            "CONOUT$.md",
            ".inkdown",
            "a.",
            "x\\y",
            "xxx ",
        ] {
            assert!(!valid_name(bad));
        }
        let p = root.path().join("a.txt");
        write_atomic(&p, b"one", false).unwrap();
        assert!(write_atomic(&p, b"two", false).is_err());
        assert_eq!(fs::read(p).unwrap(), b"one");
    }
}
