//! File semantics shared by the legacy Tauri adapter and the native application.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
pub const MAX_DOCUMENT: usize = 32 * 1024 * 1024;
pub const MAX_IMAGE: u64 = 16 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub path: String,
    pub content: String,
    pub fingerprint: String,
    pub bom: bool,
    pub newline: String,
    pub byte_length: usize,
}
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| matches!(s.to_ascii_lowercase().as_str(), "md" | "markdown" | "mdown"))
        .unwrap_or(false)
}
pub fn canonical(path: &str) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(err)
}
pub fn display(path: &Path) -> String {
    let path = path.to_string_lossy();
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else {
        path.trim_start_matches(r"\\?\").to_owned()
    }
}
pub fn decode(path: &Path, bytes: Vec<u8>) -> Result<Document, String> {
    if bytes.len() > MAX_DOCUMENT {
        return Err("文件超过 32 MiB，请拆分后打开。".into());
    }
    let bom = bytes.starts_with(&[239, 187, 191]);
    let text = std::str::from_utf8(if bom { &bytes[3..] } else { &bytes })
        .map_err(|_| "此文件不是有效 UTF-8。请先转换编码，原文件未被修改。".to_string())?;
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count();
    Ok(Document {
        path: display(path),
        content: text.replace("\r\n", "\n"),
        fingerprint: fingerprint(&bytes),
        byte_length: bytes.len(),
        bom,
        newline: if crlf > 0 && crlf * 2 >= lf {
            "CRLF"
        } else {
            "LF"
        }
        .into(),
    })
}
pub fn read(path: &Path) -> Result<Document, String> {
    if !markdown(path) {
        return Err("仅支持 .md、.markdown 和 .mdown 文件".into());
    }
    if fs::metadata(path).map_err(err)?.len() > MAX_DOCUMENT as u64 {
        return Err("文件超过 32 MiB，请拆分后打开。".into());
    }
    decode(path, fs::read(path).map_err(err)?)
}
fn check_save_target(path: &Path, expected: Option<&str>) -> Result<(), String> {
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_DOCUMENT as u64) {
        return Err("CONFLICT".into());
    }
    match fs::read(path) {
        Ok(bytes) => {
            if expected != Some(fingerprint(&bytes).as_str()) {
                return Err("CONFLICT".into());
            }
            if fs::metadata(path).map_err(err)?.permissions().readonly() {
                return Err("文件为只读，无法保存。请另存为。".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if expected.is_some() {
                return Err("CONFLICT".into());
            }
        }
        Err(e) => return Err(err(e)),
    }
    Ok(())
}
pub fn save_bytes(
    path: &Path,
    content: &str,
    expected: Option<&str>,
    bom: bool,
    newline: &str,
) -> Result<Document, String> {
    if !markdown(path) {
        return Err("请使用 .md、.markdown 或 .mdown 扩展名".into());
    }
    check_save_target(path, expected)?;
    let normalized = content.replace("\r\n", "\n");
    let text = if newline == "CRLF" {
        normalized.replace('\n', "\r\n")
    } else {
        normalized
    };
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if bom {
        bytes.extend_from_slice(&[239, 187, 191]);
    }
    bytes.extend_from_slice(text.as_bytes());
    if bytes.len() > MAX_DOCUMENT {
        return Err("文档编码后超过 32 MiB，未写入磁盘。".into());
    }
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("无效保存路径")?).map_err(err)?;
    tmp.write_all(&bytes).map_err(err)?;
    tmp.as_file().sync_all().map_err(err)?;
    // A Windows reader can briefly deny replacement. Revalidate the target
    // on every attempt, and never replace a file created by another writer.
    let mut delays = [20, 50, 100, 200].into_iter();
    loop {
        check_save_target(path, expected)?;
        let persisted = if expected.is_none() {
            tmp.persist_noclobber(path)
        } else {
            tmp.persist(path)
        };
        let Err(failure) = persisted else { break };
        if failure.error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err("CONFLICT".into());
        }
        if cfg!(windows)
            && matches!(failure.error.raw_os_error(), Some(5 | 32 | 33))
            && let Some(ms) = delays.next()
        {
            tmp = failure.file;
            std::thread::sleep(std::time::Duration::from_millis(ms));
            continue;
        }
        return Err(err(failure));
    }
    decode(path, bytes)
}
pub fn image_path(
    document: &Path,
    reference: &str,
    roots: &HashSet<PathBuf>,
) -> Result<PathBuf, String> {
    if reference.contains(':') || reference.starts_with('/') || reference.starts_with('\\') {
        return Err("仅支持相对路径图片".into());
    }
    let parent = document.parent().ok_or("无效文档路径")?;
    let target = fs::canonicalize(parent.join(reference)).map_err(err)?;
    let allowed = target.starts_with(parent)
        || roots
            .iter()
            .any(|root| document.starts_with(root) && target.starts_with(root));
    if !allowed {
        return Err("图片超出文档目录或已打开的工作区".into());
    }
    Ok(target)
}
pub fn rename_no_replace(source: &Path, target: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileW(source: *const u16, target: *const u16) -> i32;
        }
        let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        // Unlike std::fs::rename / MoveFileEx(REPLACE_EXISTING), this also
        // rejects a destination created after the caller's existence check.
        if unsafe { MoveFileW(source.as_ptr(), target.as_ptr()) } == 0 {
            return Err(err(std::io::Error::last_os_error()));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (source, target);
        Err("重命名目前仅支持 Windows".into())
    }
}

pub fn file_hash(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut f = fs::File::open(path).map_err(err)?;
    let mut hash = Sha256::new();
    let mut bytes = [0u8; 65536];
    loop {
        let n = f.read(&mut bytes).map_err(err)?;
        if n == 0 {
            break;
        }
        hash.update(&bytes[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn brief_read_lock_allows_save_but_later_edits_win() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        for edit in [false, true] {
            let path = dir.path().join("lock.md");
            fs::write(&path, "before").unwrap();
            let version = read(&path).unwrap().fingerprint;
            let locked = fs::OpenOptions::new()
                .read(true)
                .share_mode(3)
                .open(&path)
                .unwrap();
            let other = path.clone();
            let reader = std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(35));
                if edit {
                    fs::write(other, "external").unwrap();
                }
                drop(locked);
            });
            let result = save_bytes(&path, "mine", Some(&version), false, "LF");
            reader.join().unwrap();
            if edit {
                assert_eq!(result.unwrap_err(), "CONFLICT");
            } else {
                result.unwrap();
            }
            assert_eq!(
                fs::read_to_string(path).unwrap(),
                if edit { "external" } else { "mine" }
            );
        }
    }
    #[test]
    fn utf8_bom_and_crlf_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("中文 空格.md");
        fs::write(&path, b"\xef\xbb\xbf# hello\r\nworld\r\n").unwrap();
        let doc = read(&path).unwrap();
        assert!(doc.bom);
        assert_eq!(doc.newline, "CRLF");
        save_bytes(
            &path,
            &(doc.content + "ok\n"),
            Some(&doc.fingerprint),
            doc.bom,
            &doc.newline,
        )
        .unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            b"\xef\xbb\xbf# hello\r\nworld\r\nok\r\n"
        );
    }
    #[test]
    fn conflict_does_not_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "old").unwrap();
        let doc = read(&path).unwrap();
        fs::write(&path, "external").unwrap();
        assert_eq!(
            save_bytes(&path, "mine", Some(&doc.fingerprint), false, "LF").unwrap_err(),
            "CONFLICT"
        );
        assert_eq!(fs::read_to_string(path).unwrap(), "external");
    }
    #[test]
    fn invalid_utf8_and_deleted_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, [255, 254]).unwrap();
        assert!(read(&path).is_err());
        fs::remove_file(&path).unwrap();
        assert_eq!(
            save_bytes(&path, "mine", Some("stale"), false, "LF").unwrap_err(),
            "CONFLICT"
        );
        assert!(save_bytes(&path, "new", None, false, "LF").is_ok());
    }
    #[test]
    fn image_scope_blocks_escape() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("docs");
        fs::create_dir(&sub).unwrap();
        let doc = sub.join("a.md");
        fs::write(&doc, "").unwrap();
        fs::write(dir.path().join("secret.png"), "x").unwrap();
        let doc = fs::canonicalize(doc).unwrap();
        assert!(image_path(&doc, "../secret.png", &HashSet::new()).is_err());
        let roots = HashSet::from([fs::canonicalize(dir.path()).unwrap()]);
        assert!(image_path(&doc, "../secret.png", &roots).is_ok());
        assert!(image_path(&doc, "https://evil/image.png", &roots).is_err());
    }

    #[test]
    fn reject_oversized_and_readonly_preserve_contents() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("只读.md");
        fs::write(&p, "仍是原文").unwrap();
        let original = read(&p).unwrap();
        let permissions = p.metadata().unwrap().permissions();
        let mut locked = permissions.clone();
        locked.set_readonly(true);
        fs::set_permissions(&p, locked).unwrap();
        assert!(
            save_bytes(&p, "替换", Some(&original.fingerprint), false, "LF")
                .unwrap_err()
                .contains("只读")
        );
        fs::set_permissions(&p, permissions).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "仍是原文");
        let big = dir.path().join("太大.md");
        fs::File::create(&big)
            .unwrap()
            .set_len(MAX_DOCUMENT as u64 + 1)
            .unwrap();
        assert!(read(&big).unwrap_err().contains("32 MiB"));
    }
}
