use super::*;

impl Scenario {
    pub(super) fn workflow(&mut self, s: &mut Desk, w: &mut Window, cx: &mut Cx) -> Result<bool> {
        if self.entered.elapsed() > Duration::from_secs(45) {
            return Err(anyhow!("操作超时"));
        }
        let doc = self.root.join("workspace/示例 文档.md");
        let library = self.root.join("笔记库");
        if s.current().is_some_and(|t| t.parsing) {
            return Ok(false);
        }
        match self.step {
            0 => {
                ensure!(s.current().is_some_and(|t| !t.named()), "需要新配置");
                fs::create_dir(self.root.join("workspace"))?;
                fs::write(
                    &doc,
                    "\u{feff}# 示例文档\r\n\r\n- [ ] 完成**工作**\r\n\r\n## 最后\r\n\r\n20%\r\n",
                )?;
                s.switch_workspace(doc.parent().unwrap().to_owned(), w, cx)?;
                s.open(&doc, w, cx)?;
            }
            1 => {
                let t = s.current().unwrap();
                ensure!(t.bom && t.newline == "CRLF" && t.article.headings.len() == 2);
                ensure!(t.article.search("完成工作", true, 5).len() == 1);
                let at = t
                    .article
                    .blocks
                    .iter()
                    .find_map(|b| b.task)
                    .context("任务缺失")?
                    .0;
                s.perform(Cmd::Task(at, true), w, cx)?;
            }
            2 => {
                ensure!(s.current().unwrap().value(cx).contains("[x]"));
                ensure!(s.current().unwrap().dirty);
                s.perform(Cmd::Undo(false), w, cx)?;
            }
            3 => {
                ensure!(s.current().unwrap().value(cx).contains("[ ]"));
                s.perform(Cmd::Undo(true), w, cx)?;
            }
            4 => {
                ensure!(s.save_tab(s.active, false, None, w, cx)?);
                ensure!(fs::read_to_string(&doc)?.starts_with("\u{feff}# 示例文档\r\n\r\n- [x]"));
                s.mode(Mode::Split, w, cx);
            }
            5 => {
                let ed = s.current().unwrap().editor.clone().unwrap();
                ed.update(cx, |e, cx| {
                    e.replace_text_in_range(Some(0..0), "# 新的内容\n\n", w, cx)
                });
            }
            6 => {
                ensure!(
                    s.current().unwrap().dirty
                        && s.current().unwrap().value(cx).contains("新的内容"),
                    "输入事件未生效"
                );
                if s.current().unwrap().parsed != Some(s.current().unwrap().revision) {
                    return Ok(false);
                }
                ensure!(s.current().unwrap().article.headings[0].title == "新的内容");
                s.new_doc(w, cx);
                s.perform(Cmd::Insert("# 第二标签".into()), w, cx)?;
                s.select(1, true, w, cx);
                s.perform(Cmd::Undo(false), w, cx)?;
            }
            7 => {
                ensure!(
                    !s.current().unwrap().value(cx).contains("新的内容"),
                    "切换标签后撤销失败"
                );
                s.perform(Cmd::Undo(true), w, cx)?;
            }
            8 => {
                ensure!(
                    s.current().unwrap().value(cx).contains("新的内容"),
                    "重做失败"
                );
                fs::write(&doc, "外部内容")?;
                ensure!(s.save_tab(1, false, None, w, cx).is_err());
                ensure!(fs::read_to_string(&doc)? == "外部内容" && s.docs[1].external);
                ensure!(!s.profile.drafts()?.0.is_empty());
                let preview = inkdown_core::read(&doc)?.fingerprint;
                fs::write(&doc, "再次外部修改")?;
                ensure!(s.perform(Cmd::Overwrite(1, preview), w, cx).is_err());
                ensure!(fs::read_to_string(&doc)? == "再次外部修改");
                fs::write(&doc, "外部内容")?;
                s.perform(Cmd::Cancel, w, cx)?;
                s.reload(1, w, cx)?;
                s.close(2, true, w, cx)?;
                fs::create_dir(&library)?;
                s.open_library(library, true, w, cx)?;
                s.complete_form(
                    Form::Create("".into(), "notebook".into(), None),
                    "初次体验",
                    w,
                    cx,
                )?;
                let parent = s.data.selected.clone();
                s.complete_form(
                    Form::Create(parent, "note".into(), None),
                    "输入法测试",
                    w,
                    cx,
                )?;
            }
            9 => {
                let e = s.current().unwrap().editor.clone().unwrap();
                e.update(cx, |ed, cx| {
                    ed.replace_text_in_range(None, "A🙂Z", w, cx);
                    ed.replace_and_mark_text_in_range(Some(1..3), "zhong", Some(5..5), w, cx);
                });
            }
            10 => {
                if self.entered.elapsed() < Duration::from_millis(2600) {
                    return Ok(false);
                }
                let t = s.current().unwrap();
                ensure!(
                    t.composing(cx) && fs::read(&t.path)?.is_empty(),
                    "输入法组合未隔离"
                );
                let e = t.editor.clone().unwrap();
                let (left, right, height) = e.update(cx, |ed, cx| -> Result<(f32, f32, f32)> {
                    let bounds = ed.text_bounds().context("编辑器未布局")?;
                    let a = ed
                        .bounds_for_range(1..1, bounds, w, cx)
                        .context("缺少组合起点")?;
                    let b = ed
                        .bounds_for_range(6..6, bounds, w, cx)
                        .context("缺少组合终点")?;
                    ensure!(
                        a.origin.x < b.origin.x
                            && b.size.height > px(0.)
                            && bounds.contains(&b.origin),
                        "候选位置超出可见编辑器"
                    );
                    ed.replace_text_in_range(None, "中文", w, cx);
                    ed.replace_and_mark_text_in_range(Some(3..3), "cancel", Some(6..6), w, cx);
                    ed.replace_text_in_range(None, "", w, cx);
                    Ok((a.origin.x.into(), b.origin.x.into(), b.size.height.into()))
                })?;
                fs::write(
                    self.root.join("ime-bounds.json"),
                    serde_json::to_vec(
                        &serde_json::json!({"start":left,"end":right,"height":height,"scale":w.scale_factor()}),
                    )?,
                )?;
            }
            11 => {
                let t = s.current().unwrap();
                ensure!(t.value(cx) == "A中文Z", "输入法提交内容不符");
                if t.dirty {
                    return Ok(false);
                }
                ensure!(fs::read_to_string(&t.path)? == "A中文Z");
                let id = s.current_note().unwrap().id.clone();
                ensure!(s.library()?.history(&id)?.len() == 1);
                let parent = s.current_note().unwrap().parent.clone();
                s.apply_plan(s.library()?.prepare_move(&id, &parent, "重命名")?, w, cx)?;
                ensure!(s.current().unwrap().path.ends_with("重命名.md"));
                s.perform(Cmd::Search, w, cx)?;
                s.sidebar_field
                    .update(cx, |f, cx| f.set_value("中文", w, cx));
                s.sidebar_query = "中文".to_string();
                s.queue_search();
            }
            12 => {
                if s.data.searching || s.data.indexing || s.query_due.is_some() {
                    return Ok(false);
                }
                ensure!(s.hit_list.len() == 1, "工作区查询结果 {}", s.hit_list.len());
                s.perform(Cmd::Hit(s.hit_list[0].clone()), w, cx)?;
                s.perform(Cmd::Zoom(10), w, cx)?;
                s.persist(w, cx)?;
                ensure!(s.profile.session()?.zoom == 110);
                s.perform(Cmd::Insert("\n未保存快照".into()), w, cx)?;
                s.begin_pdf(w, cx)?;
            }
            13 => {
                let Some(Layer::Export(pdf)) = &s.layer else {
                    return Err(anyhow!("没有导出预览"));
                };
                if pdf.busy {
                    return Ok(false);
                }
                ensure!(
                    pdf.count > 0 && pdf.warnings.is_empty(),
                    "排版失败 {:?}",
                    pdf.warnings
                );
                fs::copy(
                    pdf.dir.path().join("document.pdf"),
                    self.root.join("export.pdf"),
                )?;
                s.perform(Cmd::Cancel, w, cx)?;
                s.check_clean(w, cx)?;
                let id = s.current_note().unwrap().id.clone();
                let op = s.library()?.prepare_trash(&id)?;
                s.apply_plan(op, w, cx)?;
                ensure!(s.library()?.catalog.trash.len() == 1);
                let trash = s.library()?.catalog.trash[0].id.clone();
                s.apply_plan(s.library()?.prepare_restore(&trash, None, None)?, w, cx)?;
                ensure!(s.library()?.catalog.get(&id).is_ok());
            }
            14 => {
                s.persist(w, cx)?;
                fs::write(self.root.join("passed"), "ok")?;
                s.closing = true;
                w.remove_window();
            }
            _ => {}
        }
        Ok(true)
    }
}
