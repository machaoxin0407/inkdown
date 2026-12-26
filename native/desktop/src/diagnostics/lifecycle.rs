use super::*;

impl Scenario {
    pub(super) fn lifecycle(&mut self, s: &mut Desk, w: &mut Window, cx: &mut Cx) -> Result<bool> {
        if self.entered.elapsed() > Duration::from_secs(24) {
            return Err(anyhow!("等待文件监听或恢复超时"));
        }
        let old = self.root.join("资料库");
        let new = self.root.join("已移动的资料库");
        let folder = self.root.join("文件夹");
        let first = folder.join("有冲突.md");
        let lost = folder.join("已删除.md");
        let renamed = old.join("学习/重命名.md");
        let phase = fs::read_to_string(self.root.join("launch"))?;
        let current = phase.trim().parse::<u32>()?;
        let passed = self.root.join(format!("passed-{current}"));
        if s.current().is_some_and(|t| t.parsing) {
            return Ok(false);
        }
        if let Some(e) = &s.error {
            return Err(anyhow!("意外错误 {e}"));
        }
        match (current, self.step) {
            (1, 0) => {
                ensure!(s.docs.len() == 1 && !s.docs[0].named());
                fs::create_dir(&folder)?;
                fs::write(&first, "原文")?;
                fs::write(&lost, "暂存")?;
                fs::create_dir(&old)?;
                s.open_library(old.clone(), true, w, cx)?;
                s.complete_form(
                    Form::Create("".into(), "notebook".into(), None),
                    "学习",
                    w,
                    cx,
                )?;
                let parent = s.data.selected.clone();
                s.complete_form(
                    Form::Create(parent.clone(), "note".into(), Some("# 网络\n\nTCP".into())),
                    "协议",
                    w,
                    cx,
                )?;
                let id = s.current_note().unwrap().id.clone();
                s.complete_form(Form::Tags(id.clone()), "传输层, 测试", w, cx)?;
                let other = s
                    .library_mut()?
                    .create_item(&parent, "note", "参考", "参考内容")?;
                s.perform(Cmd::DropItem(other.id.clone(), id.clone()), w, cx)?;
                ensure!(s.library()?.catalog.children(&parent, "手动")[0].id == other.id);
                fs::write(self.root.join("note-id"), id)?;
                fs::rename(old.join("学习/协议.md"), &renamed)?;
            }
            (1, 1) => {
                if s.current().unwrap().path != renamed {
                    return Ok(false);
                }
                ensure!(
                    s.current_note().context("改名后笔记丢失")?.id
                        == fs::read_to_string(self.root.join("note-id"))?
                );
                ensure!(!s.current().unwrap().external);
                s.perform(Cmd::Search, w, cx)?;
                s.sidebar_field
                    .update(cx, |field, cx| field.set_value("#传输层", w, cx));
                s.sidebar_query = "#传输层".into();
                s.queue_search();
            }
            (1, 2) => {
                if s.data.indexing || s.data.searching || s.query_due.is_some() {
                    return Ok(false);
                }
                ensure!(
                    s.hit_list.len() == 1 && s.hit_list[0].path == renamed,
                    "标签搜索错误"
                );
                s.open(&first, w, cx)?;
                s.perform(Cmd::Insert("本地".into()), w, cx)?;
                s.open(&lost, w, cx)?;
                s.perform(Cmd::Insert("丢失".into()), w, cx)?;
                s.new_doc(w, cx);
                s.perform(Cmd::Insert("无标题🙂".into()), w, cx)?;
                s.switch_workspace(folder, w, cx)?;
                ensure!(
                    s.docs.iter().filter(|t| t.dirty).count() == 3,
                    "换工作区丢失编辑"
                );
                s.perform(Cmd::Zoom(10), w, cx)?;
                s.select_side(Side::Books, w, cx);
            }
            (1, 3) => {
                if s.profile.drafts()?.0.len() != 3 {
                    return Ok(false);
                }
                s.persist(w, cx)?;
                fs::write(passed, "ready to simulate interruption")?;
                return Ok(false);
            }
            (2, 0) => {
                ensure!(s.data.lib.is_none() && s.settings.library.is_empty());
                ensure!(s.settings.unavailable == files::display(&old) && s.settings.zoom == 110);
                ensure!(matches!(s.layer, Some(Layer::Recovery(_))));
                let drafts = s.profile.drafts()?.0;
                ensure!(drafts.len() == 3);
                for draft in drafts {
                    s.perform(Cmd::RestoreDraft(draft.id.clone()), w, cx)?;
                    let t = s.current().context("恢复未打开")?;
                    ensure!(t.dirty && t.value(cx) == draft.content, "草稿文本不一致");
                    if t.path == first {
                        ensure!(t.external && t.value(cx) == "本地原文");
                        ensure!(
                            s.save_tab(s.active, false, None, w, cx).is_err(),
                            "过期草稿覆盖了磁盘"
                        );
                        ensure!(matches!(s.layer, Some(Layer::Conflict { .. })));
                        s.perform(Cmd::Cancel, w, cx)?;
                    } else {
                        ensure!(!t.named() && !t.external, "原文缺失的草稿应另存");
                    }
                    s.perform(Cmd::Close(s.active), w, cx)?;
                    ensure!(matches!(s.layer, Some(Layer::Close { .. })));
                    s.perform(Cmd::Cancel, w, cx)?;
                    ensure!(s.current().unwrap().dirty);
                    s.perform(Cmd::Close(s.active), w, cx)?;
                    s.perform(Cmd::CloseChoice(false), w, cx)?;
                }
                ensure!(s.profile.drafts()?.0.is_empty());
                ensure!(fs::read_to_string(&first)? == "别处修改" && !lost.exists());
                s.persist(w, cx)?;
                fs::write(passed, "ok")?;
                s.closing = true;
                w.remove_window();
            }
            (3, 0) => {
                ensure!(
                    s.data.lib.is_none()
                        && s.settings.library.is_empty()
                        && s.settings.unavailable == files::display(&old)
                );
                ensure!(s.layer.is_none() && s.profile.drafts()?.0.is_empty());
                ensure!(
                    s.perform(Cmd::RetryLibrary, w, cx).is_err(),
                    "重试错误目录不应新建笔记库"
                );
                s.open_library(new.clone(), false, w, cx)?;
                ensure!(s.settings.unavailable.is_empty());
                let p = new.join("学习/重命名.md");
                ensure!(s.note_for(&p).unwrap().tags.iter().any(|t| t == "传输层"));
                ensure!(
                    s.note_for(&p).unwrap().id == fs::read_to_string(self.root.join("note-id"))?
                );
                s.open(&p, w, cx)?;
                s.persist(w, cx)?;
                fs::write(passed, "ok")?;
                s.closing = true;
                w.remove_window();
            }
            (4, 0) => {
                ensure!(
                    s.layer.is_none()
                        && s.settings.unavailable.is_empty()
                        && s.settings.library == files::display(&new)
                );
                ensure!(
                    s.current_note().context("重选笔记库未恢复")?.id
                        == fs::read_to_string(self.root.join("note-id"))?
                );
                ensure!(s.settings.zoom == 110 && s.profile.drafts()?.0.is_empty());
                fs::write(passed, "ok")?;
                s.closing = true;
                w.remove_window();
            }
            _ => {}
        }
        Ok(true)
    }
}
