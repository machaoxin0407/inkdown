//! User-selected image files, clipboard images and relative Markdown links.
use super::*;

impl Desk {
    /// Handle image clipboard payloads from both the keyboard and native edit menu.
    /// A page containing a selection of text must be pasted as plain text.
    pub fn paste_image(
        data: &ClipboardItem,
        window: &Window,
        cx: &mut App,
        view: &WeakEntity<Desk>,
        id: &str,
    ) -> bool {
        if data.text().is_some_and(|text| !text.is_empty()) {
            return false;
        }
        let Some(image) = data.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(image.clone()),
            _ => None,
        }) else {
            return false;
        };
        let id = id.to_string();
        let weak = view.clone();
        // Release the editor's mutable borrow before inserting the Markdown link.
        window.defer(cx, move |w, cx| {
            let _ = weak.update(cx, |s, cx| {
                if s.layer.is_some() || s.current().is_none_or(|t| t.id != id) {
                    return;
                }
                let name = format!(
                    "粘贴图片-{}.{}",
                    inkdown_core::now(),
                    image.format.extension()
                );
                if let Err(e) = s.attach(&name, &image.bytes, w, cx) {
                    s.fail(e, cx);
                }
            });
        });
        true
    }
    pub fn attach_path(&mut self, p: &Path, w: &mut Window, cx: &mut Cx) -> Result<()> {
        ensure!(
            workspace::allowed_image(p) && p.metadata()?.len() <= files::MAX_IMAGE,
            "请选择 16 MiB 以内的图片"
        );
        self.attach(
            &p.file_name().unwrap().to_string_lossy(),
            &fs::read(p)?,
            w,
            cx,
        )
    }
    fn attach(&mut self, name: &str, bytes: &[u8], w: &mut Window, cx: &mut Cx) -> Result<()> {
        if self.current().is_none() {
            self.new_doc(w, cx);
        }
        ensure!(
            !self.docs[self.active].composing(cx),
            "请先完成当前输入法组合"
        );
        if !self.docs[self.active].named() && !self.save_tab(self.active, true, None, w, cx)? {
            return Ok(());
        }
        let lib = self.current_note().map(|n| {
            (
                self.data.lib.as_ref().unwrap().root.as_path(),
                n.id.as_str(),
            )
        });
        if lib.is_some() {
            self.library()?.verify_location()?;
        }
        let url = workspace::attach(&self.docs[self.active].path, lib, name, bytes)?;
        self.insert_text(format!("![{}]({url})", name.replace(']', r"\]")), w, cx);
        Ok(())
    }
}
