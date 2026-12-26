use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use inkdown_files::{Document,canonical,display,err,fingerprint,image_path,markdown,read,save_bytes};
use std::{collections::HashSet, fs, path::{Path, PathBuf}, sync::Mutex};
use tauri::{Emitter, Manager, State};
mod pdf;
mod local_state;
mod workspace;
mod notebook;

#[derive(Default)]
struct Access { documents: Mutex<HashSet<PathBuf>>, roots: Mutex<HashSet<PathBuf>>, pending: Mutex<Vec<String>> }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry { name: String, path: String, directory: bool }
#[tauri::command]
fn read_document(path: String, access: State<Access>) -> Result<Document, String> {
    let path = canonical(&path)?;
    let doc = read(&path)?;
    access.documents.lock().map_err(err)?.insert(path);
    Ok(doc)
}
#[tauri::command]
fn open_workspace(path: String, access: State<Access>) -> Result<String, String> {
    let path = canonical(&path)?;
    if !path.is_dir() { return Err("请选择文件夹".into()); }
    access.roots.lock().map_err(err)?.insert(path.clone());
    Ok(display(&path))
}
#[tauri::command]
fn list_directory(path: String, access: State<Access>) -> Result<Vec<Entry>, String> {
    let path = canonical(&path)?;
    if !access.roots.lock().map_err(err)?.iter().any(|root| path.starts_with(root)) { return Err("请先打开此工作区".into()); }
    let mut entries = Vec::new();
    for item in fs::read_dir(path).map_err(err)? {
        let item = item.map_err(err)?;
        let kind = item.file_type().map_err(err)?;
        let name = item.file_name().to_string_lossy().into_owned();
        // Do not follow directory junctions/symlinks or enumerate generated trees.
        if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "target" | "dist") || kind.is_symlink() { continue; }
        if kind.is_dir() || markdown(&item.path()) { entries.push(Entry { name, path: display(&item.path()), directory: kind.is_dir() }); }
    }
    entries.sort_by(|a,b| b.directory.cmp(&a.directory).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(entries)
}
#[tauri::command]
fn save_document(path: String, content: String, expected: Option<String>, bom: bool, newline: String, access: State<Access>) -> Result<Document, String> {
    let raw = PathBuf::from(&path);
    let path = if raw.exists() { canonical(&path)? } else { fs::canonicalize(raw.parent().ok_or("无效路径")?).map_err(err)?.join(raw.file_name().ok_or("无效文件名")?) };
    let doc = save_bytes(&path, &content, expected.as_deref(), bom, &newline)?;
    access.documents.lock().map_err(err)?.insert(path);
    Ok(doc)
}
#[tauri::command]
fn document_fingerprint(path: String) -> Result<Option<String>, String> {
    let path = PathBuf::from(path);
    if !markdown(&path) { return Err("不支持此文件类型".into()); }
    match fs::read(path) { Ok(v) => Ok(Some(fingerprint(&v))), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(err(e)) }
}
#[tauri::command]
fn read_image(document: String, reference: String, access: State<Access>) -> Result<String, String> {
    let document = canonical(&document)?;
    if !access.documents.lock().map_err(err)?.contains(&document) { return Err("请先打开图片所在文档".into()); }
    let roots = access.roots.lock().map_err(err)?;
    let target = image_path(&document, &reference, &roots)?;
    let ext = target.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() { "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "gif" => "image/gif", "webp" => "image/webp", "bmp" => "image/bmp", "svg" => "image/svg+xml", "ico" => "image/x-icon", _ => return Err("不支持的图片格式".into()) };
    if fs::metadata(&target).map_err(err)?.len() > 16 * 1024 * 1024 { return Err("图片超过 16 MB".into()); }
    Ok(format!("data:{};base64,{}", mime, STANDARD.encode(fs::read(target).map_err(err)?)))
}
#[tauri::command]
fn take_open_paths(access: State<Access>) -> Result<Vec<String>, String> { Ok(std::mem::take(&mut *access.pending.lock().map_err(err)?)) }

pub fn run() {
    tauri::Builder::default()
        .manage(Access::default())
        .manage(workspace::WorkspaceState::default())
        .manage(notebook::NotebookState::default())
        .manage(local_state::LocalState::default())
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            let paths: Vec<String> = args.into_iter().skip(1).map(|p| PathBuf::from(&cwd).join(p)).filter(|p| p.is_file() && markdown(p)).map(|p| display(&p)).collect();
            if let Ok(mut pending) = app.state::<Access>().pending.lock() { pending.extend(paths); }
            let _ = app.emit("open-paths", ());
            if let Some(window) = app.get_webview_window("main") { let _ = window.unminimize(); let _ = window.set_focus(); }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let paths = std::env::args().skip(1).map(PathBuf::from).filter(|p| p.is_file() && markdown(p)).map(|p| display(&p)).collect();
            *app.state::<Access>().pending.lock().unwrap() = paths;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![notebook::notebook_open, notebook::notebook_refresh, notebook::notebook_create, notebook::notebook_style, notebook::notebook_prepare, notebook::notebook_execute, notebook::notebook_recover, notebook::notebook_attachment, notebook::notebook_import_prepare, notebook::notebook_probe_image, notebook::notebook_image_bytes, notebook::notebook_import_commit, workspace::watch_paths, workspace::search_workspace, workspace::search_document, workspace::cancel_search, workspace::create_entry, workspace::rename_document, workspace::reveal_document, workspace::write_attachment, workspace::import_attachment, read_document, open_workspace, list_directory, save_document, document_fingerprint, read_image, take_open_paths, pdf::export_pdf, local_state::list_drafts, local_state::write_draft, local_state::delete_draft, local_state::read_positions, local_state::write_position, local_state::relocate_position, local_state::index_workspace, local_state::cancel_index])
        .run(tauri::generate_context!()).expect("无法启动墨页");
}
