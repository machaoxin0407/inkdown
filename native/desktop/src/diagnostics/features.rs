use super::*;

impl Scenario {
    /// Exercise the application's own WM_DPICHANGED handling without changing a
    /// monitor, system preference, another process, or the user's input focus.
    pub(super) fn dpi(w: &Window, dpi: i32) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::{
            Foundation::{HWND, LPARAM, RECT, WPARAM},
            UI::WindowsAndMessaging::{
                GetWindowRect, GetWindowThreadProcessId, SendMessageW, WM_DPICHANGED,
            },
        };
        let Ok(handle) = HasWindowHandle::window_handle(w) else {
            return;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return;
        };
        let hwnd = raw.hwnd.get();
        std::thread::spawn(move || {
            let handle = HWND(hwnd as *mut _);
            let mut rect = RECT::default();
            let mut owner = 0;
            // SAFETY: use the live test window only. SendMessage is synchronous
            // so the rectangle stays valid for the entire DPI notification.
            unsafe {
                GetWindowThreadProcessId(handle, Some(&mut owner));
                if owner != std::process::id() || GetWindowRect(handle, &mut rect).is_err() {
                    return;
                }
                rect.right = rect.left + 1180 * dpi / 96;
                rect.bottom = rect.top + 780 * dpi / 96;
                let dpi = dpi as usize;
                SendMessageW(
                    handle,
                    WM_DPICHANGED,
                    Some(WPARAM(dpi | (dpi << 16))),
                    Some(LPARAM(&rect as *const _ as isize)),
                );
            }
        });
    }
    fn press(w: &mut Window, key: &'static str) {
        w.on_next_frame(move |w, cx| {
            w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
        });
    }
    pub(super) fn features(&mut self, s: &mut Desk, w: &mut Window, cx: &mut Cx) -> Result<bool> {
        if self.entered.elapsed() > Duration::from_secs(58) {
            return Err(anyhow!("功能验证超时"));
        }
        if let Some(e) = &s.error {
            return Err(anyhow!("页面错误 {e}"));
        }
        if s.current().is_some_and(|t| t.parsing) {
            return Ok(false);
        }
        let ws = self.root.join("示例工作区");
        let main = ws.join("功能核验.md");
        let second = ws.join("目标 文档.md");
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="60"><text x="24" y="33" font-size="19">PDF snapshot</text></svg>"##;
        match self.step {
            0 => {
                fs::create_dir(&ws)?;
                for i in 0..160 {
                    fs::write(
                        ws.join(format!("示例-{i:03}.md")),
                        format!("# 笔记 {i}\n\n用于分页"),
                    )?;
                }
                fs::write(
                    &main,
                    format!(
                        "# 中文检索\n\n**一段**[链接](目标%20文档.md#二级)\n\n| 左 | 右 |\n|---|---|\n| 甲 | 乙 |\n\n## 清单\n\n- [ ] 完成\n\n```rust\nfn test() {{\n    let a = true;\n}}\n```\n\n{}\n\n## 文末\n\n结尾正文",
                        "测试文本\n\n".repeat(65)
                    ),
                )?;
                fs::write(&second, "# 标题\n\n## 二级\n\n内容")?;
                fs::create_dir_all(ws.join("node_modules"))?;
                fs::write(ws.join("node_modules/不可见.md"), "hidden")?;
                s.switch_workspace(ws.clone(), w, cx)?;
                let entries = s.data.entries.get(&ws).context("文件夹未列出")?;
                ensure!(entries.len() == 162, "目录筛选不正确");
                s.perform(Cmd::More(ws.clone()), w, cx)?;
                ensure!(s.data.limits[&ws] == 300);
                s.open(&main, w, cx)?;
            }
            1 => {
                ensure!(
                    s.current()
                        .unwrap()
                        .article
                        .search("甲乙", false, 100)
                        .is_empty(),
                    "跨单元格匹配"
                );
                Self::press(w, "ctrl-f");
            }
            2 => {
                ensure!(s.find.is_some(), "Ctrl+F 没有生效");
                s.find_field
                    .update(cx, |input, cx| input.set_value("一段链接", w, cx));
                s.update_find(w, cx);
                ensure!(s.find.as_ref().unwrap().hits.len() == 1, "查找无法跨越格式");
                s.perform(Cmd::Cancel, w, cx)?;
                s.perform(Cmd::Href("目标%20文档.md#二级".to_string()), w, cx)?;
            }
            3 => {
                ensure!(s.current().unwrap().path == second, "含空格的链接不可用");
                s.perform(Cmd::Navigate(false), w, cx)?;
                ensure!(s.current().unwrap().path == main);
                s.perform(Cmd::Navigate(true), w, cx)?;
                ensure!(s.current().unwrap().path == second);
                s.close(s.active, false, w, cx)?;
                s.perform(Cmd::RecentClosed, w, cx)?;
                ensure!(s.current().unwrap().path == second);
                s.open(&main, w, cx)?;
                s.perform(Cmd::Section(Side::Outline), w, cx)?;
                s.perform(Cmd::ToggleHeading(0), w, cx)?;
                ensure!(s.data.folded.contains(&0));
                s.perform(Cmd::ToggleHeading(0), w, cx)?;
                s.perform(
                    Cmd::Goto(s.current().unwrap().article.headings[2].block),
                    w,
                    cx,
                )?;
            }
            4 => {
                let t = s.current().unwrap();
                ensure!(t.progress > 0.99, "滚到底部进度错误 {}", t.progress);
                ensure!(
                    t.pinned_heading == Some(t.article.headings[2].block),
                    "末章选择错误"
                );
                w.on_next_frame(|w, cx| {
                    w.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position: point(px(670.), px(450.)),
                            modifiers: Modifiers {
                                control: true,
                                ..Default::default()
                            },
                            delta: ScrollDelta::Lines(point(0., 1.)),
                            ..Default::default()
                        }),
                        cx,
                    );
                });
            }
            5 => {
                ensure!(s.settings.zoom == 110, "Ctrl + 滚轮未生效");
                for _ in 0..20 {
                    s.perform(Cmd::Zoom(10), w, cx)?;
                }
                ensure!(s.settings.zoom == 200);
                for _ in 0..20 {
                    s.perform(Cmd::Zoom(-10), w, cx)?;
                }
                ensure!(s.settings.zoom == 50);
                Self::press(w, "ctrl-0");
            }
            6 => {
                ensure!(s.settings.zoom == 100, "Ctrl+0 无法恢复缩放");
                s.perform(Cmd::Section(Side::Files), w, cx)?;
                s.perform(Cmd::Goto(0), w, cx)?;
                Self::press(w, "ctrl-3");
            }
            7 => {
                let t = s.current().unwrap();
                ensure!(t.mode == Mode::Split, "未进入分栏");
                let editor = t.editor.as_ref().unwrap();
                editor.update(cx, |v, cx| {
                    let len = v.text().len();
                    v.set_selected_range(len..len, cx);
                    v.focus(w, cx);
                });
            }
            8 => {
                if self.entered.elapsed() < Duration::from_millis(510) {
                    return Ok(false);
                }
                let t = s.current().unwrap();
                ensure!(t.line > 40, "分栏预览未跟随编辑器，当前行 {}", t.line);
                let image = ws.join("本地图片.svg");
                fs::write(&image, svg)?;
                s.attach_path(&image, w, cx)?;
                let text = s.current().unwrap().value(cx);
                ensure!(text.contains("](assets/"), "未插入正确附件链接");
                ensure!(fs::read_dir(ws.join("assets"))?.count() == 1);
                s.perform(Cmd::Undo(false), w, cx)?;
            }
            9 => {
                ensure!(
                    fs::read_dir(ws.join("assets"))?.count() == 1,
                    "撤销时误删附件"
                );
                ensure!(
                    !s.current().unwrap().value(cx).contains("](assets/"),
                    "附件引用撤销失败"
                );
                s.open(&second, w, cx)?;
                fs::write(
                    &second,
                    "# 外部更新\n\n![原图](本地图片.svg)\n\n![缺失](未找到.svg)",
                )?;
                fs::write(ws.join("监听新增.md"), "外部新文件")?;
            }
            10 => {
                if !s.current().unwrap().value(cx).contains("外部更新")
                    || !s.data.entries[&ws].iter().any(|n| n.name == "监听新增.md")
                {
                    return Ok(false);
                }
                let t = s.current().unwrap();
                ensure!(!t.dirty && !t.external);
                s.perform(Cmd::Insert("未保存内容\n\n".into()), w, cx)?;
                s.begin_pdf(w, cx)?;
            }
            11 => {
                let Some(Layer::Export(pdf)) = &s.layer else {
                    return Err(anyhow!("PDF 预览关闭"));
                };
                if pdf.busy {
                    return Ok(false);
                }
                ensure!(
                    pdf.count > 0 && pdf.warnings.iter().any(|e| e.contains("未找到.svg")),
                    "图片预检失败 {:?}",
                    pdf.warnings
                );
                fs::write(
                    ws.join("本地图片.svg"),
                    svg.replace("PDF snapshot", "MODIFIED"),
                )?;
                fs::write(ws.join("未找到.svg"), svg.replace("PDF snapshot", "LATE"))?;
                s.pdf_settings("layout", 1, w, cx)?;
            }
            12 => {
                let Some(Layer::Export(pdf)) = &s.layer else {
                    return Err(anyhow!("PDF 预览关闭"));
                };
                if pdf.busy {
                    return Ok(false);
                }
                ensure!(
                    pdf.count > 0 && pdf.warnings.iter().any(|e| e.contains("未找到.svg")),
                    "调节纸张后资源发生变化 {:?}",
                    pdf.warnings
                );
                fs::copy(
                    pdf.dir.path().join("document.pdf"),
                    self.root.join("snapshot.pdf"),
                )?;
                s.perform(Cmd::Cancel, w, cx)?;
                let path = ws.join("5m.md");
                fs::write(
                    &path,
                    format!(
                        "- [ ] 大文档\n\n[链接](功能核验.md)\n\n{}",
                        ("普通文本".repeat(50) + "\n\n").repeat(9000)
                    ),
                )?;
                s.open(&path, w, cx)?;
            }
            13 => {
                let t = s.current().unwrap();
                ensure!(t.manual && !t.live, "边界预览模式错误");
                s.perform(Cmd::Insert("修改大文档".into()), w, cx)?;
                s.mode(Mode::Split, w, cx);
            }
            14 => {
                let t = s.current().unwrap();
                ensure!(t.parsed != Some(t.revision) && !t.parsing);
                ensure!(s.perform(Cmd::Task(2, true), w, cx).is_err());
                ensure!(s.perform(Cmd::Href("功能核验.md".into()), w, cx).is_err());
                s.perform(Cmd::Preview(false), w, cx)?;
            }
            15 => {
                let t = s.current().unwrap();
                ensure!(t.parsed == Some(t.revision));
                s.close(s.active, true, w, cx)?;
                s.open(&main, w, cx)?;
                s.mode(Mode::Edit, w, cx);
                Self::press(w, "ctrl-h");
            }
            16 => {
                let editor = s.current().unwrap().editor.clone().unwrap();
                ensure!(
                    editor.read(cx).search_session().replace_mode,
                    "替换面板未打开"
                );
                let changes = editor.update(cx, |ed, cx| {
                    ed.set_search_query("测试文本", true, cx);
                    let changes = ed.replace_all_search_matches("演示正文", w, cx);
                    ed.close_search(cx);
                    changes
                });
                ensure!(changes == 65, "全部替换数量错误 {changes}");
            }
            17 => {
                let t = s.current().unwrap();
                ensure!(t.dirty && t.value(cx).contains("演示正文"));
                s.perform(Cmd::Undo(false), w, cx)?;
            }
            18 => {
                let t = s.current().unwrap();
                ensure!(
                    !t.dirty && t.value(cx).contains("测试文本"),
                    "全部替换后无法撤销"
                );
                s.perform(Cmd::Insert("本地草稿".into()), w, cx)?;
                s.complete_form(Form::Rename(second.clone()), "新目标", w, cx)?;
            }
            19 => {
                if s.active_task.is_some() {
                    return Ok(false);
                }
                ensure!(
                    matches!(&s.layer,Some(Layer::Rename(plan)) if plan.changes.iter().any(|c|c.buffer_hash.is_some()))
                );
                s.perform(Cmd::Apply, w, cx)?;
                ensure!(
                    percent_encoding::percent_decode_str(&s.current().unwrap().value(cx))
                        .decode_utf8_lossy()
                        .contains("新目标.md#二级")
                );
                ensure!(fs::read_to_string(&main)?.contains("目标%20文档.md#二级"));
                ensure!(fs::read_to_string(ws.join("新目标.md"))?.contains("外部更新"));
                ensure!(s.docs.iter().any(|t| t.path.ends_with("新目标.md")
                    && t.dirty
                    && t.value(cx).contains("未保存内容")));
                Self::press(w, "ctrl-e");
            }
            20 => {
                ensure!(s.current().unwrap().mode == Mode::Read);
                let location = ws.join("拖放目标");
                fs::create_dir(&location)?;
                let doc = location.join("新文件.md");
                fs::write(&doc, "图像测试")?;
                Self::drop_file(w, location);
            }
            21 => {
                ensure!(
                    s.data.workspace == Some(ws.join("拖放目标")),
                    "拖放文件夹失败"
                );
                let doc = ws.join("拖放目标/新文件.md");
                Self::drop_file(w, doc);
            }
            22 => {
                ensure!(
                    s.current().unwrap().path == ws.join("拖放目标/新文件.md"),
                    "拖放文件失败"
                );
                Self::drop_file(w, ws.join("本地图片.svg"));
            }
            23 => {
                let t = s.current().unwrap();
                ensure!(
                    t.dirty && t.value(cx).contains("assets/"),
                    "拖入图片未更新编辑器"
                );
                let weak = cx.weak_entity();
                let plain = ClipboardItem::new_string("文字".into());
                ensure!(!Desk::paste_image(&plain, w, cx, &weak, &t.id));
                let image = gpui::Image::from_bytes(ImageFormat::Svg, svg.as_bytes().to_vec());
                ensure!(Desk::paste_image(
                    &ClipboardItem::new_image(&image),
                    w,
                    cx,
                    &weak,
                    &t.id
                ));
            }
            24 => {
                ensure!(s.current().unwrap().value(cx).contains("粘贴图片-"));
                ensure!(fs::read_dir(ws.join("拖放目标/assets"))?.count() == 2);
                s.perform(Cmd::Reindex, w, cx)?;
            }
            25 => {
                if s.data.indexing {
                    return Ok(false);
                }
                ensure!(
                    s.data.all == [ws.join("拖放目标/新文件.md")],
                    "重建索引结果有误"
                );
                fs::write(self.root.join("passed"), "ok")?;
                s.closing = true;
                w.remove_window();
            }
            _ => {}
        }
        Ok(true)
    }
    fn drop_file(w: &Window, path: PathBuf) {
        w.on_next_frame(move |w, cx| {
            let position = point(px(660.), px(345.));
            let paths = ExternalPaths(std::iter::once(path).collect());
            w.dispatch_event(
                PlatformInput::FileDrop(FileDropEvent::Entered { position, paths }),
                cx,
            );
            w.on_next_frame(move |w, cx| {
                w.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Submit { position }),
                    cx,
                );
            });
        });
    }
}
