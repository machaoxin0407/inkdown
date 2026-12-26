use super::*;

impl Scenario {
    fn scroll_again(
        weak: WeakEntity<Desk>,
        metrics: Rc<RefCell<Timing>>,
        w: &mut Window,
        n: usize,
    ) {
        w.on_next_frame(move |w, cx| {
            let now = Instant::now();
            {
                let mut timing = metrics.borrow_mut();
                if let Some(then) = timing.next.replace(now) {
                    timing.frames.push((now - then).as_secs_f64() * 1000.);
                }
                if n == 0 {
                    timing.next = None;
                    return;
                }
            }
            let _ = weak.update(cx, |s, cx| {
                s.scroll_clock.touch();
                s.page_scroll.scroll_by(px(8.));
                cx.notify();
            });
            Self::scroll_again(weak, metrics, w, n - 1);
        });
    }
    pub(super) fn benchmark(&mut self, s: &mut Desk, w: &mut Window, cx: &mut Cx) -> Result<bool> {
        if self.entered.elapsed() > Duration::from_secs(90) {
            return Err(anyhow!("测量超时"));
        }
        if let Some(e) = &s.error {
            return Err(anyhow!("测量停止 {e}"));
        }
        let mut done = true;
        match self.step {
            0 => {
                s.close(0, true, w, cx)?;
            }
            1 => done = self.root.join("measure").exists(),
            2..=6 | 9 | 15 | 19 | 23 => {
                let (name, count) = match self.step {
                    9 => ("large.md", 6),
                    15 => ("sample.md", 7),
                    19 => ("5.md", 8),
                    23 => ("32.md", 9),
                    _ => ("sample.md", self.step - 1),
                };
                if !self.once {
                    self.once = true;
                    self.timing.borrow_mut().started = Some(Instant::now());
                    s.open(&self.root.join(name), w, cx)?;
                }
                done = self.timing.borrow().opens.len() >= count;
                if done && self.step <= 6 {
                    s.close(0, true, w, cx)?;
                }
            }
            7 => s.open(&self.root.join("scroll.md"), w, cx)?,
            8 | 16 | 20 | 24 => {
                if s.current().is_none_or(|t| t.parsing) {
                    return Ok(false);
                }
                if !self.once {
                    self.once = true;
                    Self::scroll_again(cx.weak_entity(), self.timing.clone(), w, 180);
                    cx.notify();
                }
                let rounds = match self.step {
                    8 => 1,
                    16 => 3,
                    20 => 4,
                    _ => 5,
                };
                done = self.timing.borrow().frames.len() >= 180 * rounds;
                if done {
                    ensure!(s.page_scroll.logical_scroll_top().item_ix > 0, "预览未滚动");
                    if self.step == 8 {
                        s.close(0, true, w, cx)?;
                    }
                }
            }
            10 | 17 | 21 | 25 => {
                if self.step == 10 {
                    if !self.once {
                        self.once = true;
                        Self::scroll_again(cx.weak_entity(), self.timing.clone(), w, 180);
                        cx.notify();
                    }
                    if self.timing.borrow().frames.len() < 360 {
                        return Ok(false);
                    }
                    ensure!(
                        s.page_scroll.logical_scroll_top().item_ix > 0,
                        "10 MiB 预览未滚动"
                    );
                }
                let t = s.current().context("打开失败")?;
                ensure!(t.live == (self.step == 17), "预览模式不符");
                s.mode(Mode::Split, w, cx);
                s.current_mut().unwrap().scroll_editor = None;
                s.current()
                    .unwrap()
                    .editor
                    .as_ref()
                    .unwrap()
                    .update(cx, |e, cx| {
                        let p = e.text().len();
                        e.set_selected_range(p..p, cx);
                    });
            }
            11 | 13 | 18 | 22 | 26 => {
                let goal = match self.step {
                    11 => 50,
                    13 => 100,
                    18 => 150,
                    22 => 200,
                    _ => 250,
                };
                if self.entered.elapsed()
                    < Duration::from_millis(if self.step == 13 { 3000 } else { 900 })
                {
                    return Ok(false);
                }
                if self.timing.borrow().latencies.len() < goal {
                    let metrics = self.timing.clone();
                    let e = s.current().unwrap().editor.as_ref().unwrap();
                    if metrics.borrow().input.is_some() {
                        return Ok(false);
                    }
                    metrics.borrow_mut().input = Some(Instant::now());
                    e.update(cx, |ed, cx| ed.replace_text_in_range(None, "a", w, cx));
                    cx.notify();
                    return Ok(false);
                }
                let t = s.current().unwrap();
                ensure!(
                    t.dirty
                        && t.characters
                            == t.original.chars().count() + if self.step == 13 { 100 } else { 50 },
                    "输入数量不符"
                );
                let editor = t.editor.as_ref().unwrap().read(cx);
                ensure!(
                    editor.cursor() == editor.text().len(),
                    "输入光标没有停在文末"
                );
                if self.step >= 18 {
                    s.close(0, true, w, cx)?;
                }
            }
            12 => s.perform(Cmd::Preview(true), w, cx)?,
            14 => s.close(0, true, w, cx)?,
            27 => {
                s.open(&self.root.join("32.md"), w, cx)?;
                s.open(&self.root.join("scroll.md"), w, cx)?;
            }
            28 => {
                if s.current().unwrap().parsing {
                    return Ok(false);
                }
                ensure!(
                    !s.docs[0].parsing
                        && s.docs[0].parsed.is_none()
                        && s.current().unwrap().article.headings.len() == 101,
                    "排版取消异常"
                );
                s.close(1, true, w, cx)?;
                s.close(0, true, w, cx)?;
                let root = std::env::var_os("INKDOWN_NATIVE_BENCH_NOTES")
                    .map(PathBuf::from)
                    .context("缺少万文件目录")?;
                self.start_index = Some(Instant::now());
                s.switch_workspace(root, w, cx)?;
            }
            29 => {
                if s.data.indexing {
                    return Ok(false);
                }
                ensure!(
                    s.data.all.len() == 10000,
                    "索引文件数量错误 {}",
                    s.data.all.len()
                );
                self.timing.borrow_mut().indexed = s.data.last_scan.map(|time| {
                    time.duration_since(self.start_index.unwrap()).as_secs_f64() * 1000.
                });
            }
            30..=39 => {
                let expected = if self.step <= 34 { 20 } else { 0 };
                if !self.once {
                    self.once = true;
                    let query = if expected == 20 {
                        "目标词"
                    } else {
                        "无此单词"
                    };
                    self.timing.borrow_mut().search_start = Some(Instant::now());
                    s.sidebar_field
                        .update(cx, |f, cx| f.set_value(query, w, cx));
                    s.sidebar_query = query.into();
                    s.queue_search();
                    cx.notify();
                }
                if self.timing.borrow().search_start.is_some() {
                    return Ok(false);
                }
                ensure!(
                    s.hit_list.len() == expected,
                    "窗口搜索计数异常 {}",
                    s.hit_list.len()
                );
            }
            40 => {
                self.write(s, w, cx)?;
                fs::write(self.root.join("passed"), "ok")?;
                s.closing = true;
                w.remove_window();
            }
            _ => {}
        }
        Ok(done)
    }
}
