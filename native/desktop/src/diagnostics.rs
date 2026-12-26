//! Self-checks are opt-in and use a freshly generated, isolated test profile.
//! The installer does not enable them. A command flag, an environment variable
//! and a marked test directory are required to enter any scenario.
mod benchmark;
mod features;
mod lifecycle;
mod workflow;
use super::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

#[derive(Default)]
pub struct Timing {
    started: Option<Instant>,
    input: Option<Instant>,
    pub opens: Vec<f64>,
    pub parsed: Vec<f64>,
    pub search: Vec<f64>,
    pub indexed: Option<f64>,
    pub search_start: Option<Instant>,
    pub latencies: Vec<f64>,
    pub frames: Vec<f64>,
    next: Option<Instant>,
}
pub struct Scenario {
    pub root: PathBuf,
    pub start: Instant,
    start_index: Option<Instant>,
    pub step: usize,
    pub kind: String,
    pub last: Instant,
    pub timing: Rc<RefCell<Timing>>,
    entered: Instant,
    once: bool,
    recorded: bool,
}
impl Scenario {
    pub fn from_env(dir: &Path) -> Option<Self> {
        if !std::env::args_os()
            .skip(1)
            .any(|s| s == "--inkdown-self-test")
        {
            return None;
        }
        let kind = std::env::var("INKDOWN_NATIVE_SCENARIO").ok()?;
        if !matches!(
            kind.as_str(),
            "ime"
                | "layout"
                | "events"
                | "launch"
                | "workflow"
                | "features"
                | "lifecycle"
                | "benchmark"
        ) {
            return None;
        }
        if !dir
            .file_name()?
            .to_str()?
            .starts_with(if kind == "lifecycle" {
                "restart-"
            } else {
                "test-"
            })
        {
            return None;
        }
        if !dir.join("test-profile").is_file() || std::env::var_os("INKDOWN_NATIVE_DATA").is_none()
        {
            return None;
        }
        Some(Self {
            root: dir.to_path_buf(),
            start: Instant::now(),
            start_index: None,
            step: 0,
            kind,
            last: Instant::now(),
            timing: Default::default(),
            entered: Instant::now(),
            once: false,
            recorded: false,
        })
    }
    pub fn input_frame(&self, w: &mut Window) {
        let metrics = self.timing.clone();
        let Some(t) = metrics.borrow_mut().input.take() else {
            return;
        };
        w.on_next_frame(move |_, _| {
            metrics
                .borrow_mut()
                .latencies
                .push(t.elapsed().as_secs_f64() * 1000.)
        });
    }
    pub fn frame(&self, w: &mut Window) {
        if self.step == 0 && matches!(self.kind.as_str(), "benchmark" | "launch") {
            let file = self.root.join("first-frame");
            if !file.is_file() {
                w.on_next_frame(move |_, _| {
                    let _ = fs::write(file, "ok");
                });
            }
        }
        let metrics = self.timing.clone();
        if let Some(t) = metrics.borrow_mut().started.take() {
            let copy = metrics.clone();
            w.on_next_frame(move |_, _| {
                copy.borrow_mut()
                    .opens
                    .push(t.elapsed().as_secs_f64() * 1000.)
            });
        }
    }
    pub fn parsing_complete(&self) {
        let mut timing = self.timing.borrow_mut();
        if let Some(start) = timing.started {
            timing.parsed.push(start.elapsed().as_secs_f64() * 1000.);
        }
    }
    pub fn search_complete(&self) {
        let mut timing = self.timing.borrow_mut();
        if let Some(start) = timing.search_start.take() {
            timing.search.push(start.elapsed().as_secs_f64() * 1000.);
        }
    }
    fn advance(&mut self) {
        self.step += 1;
        self.once = false;
        self.entered = Instant::now();
        self.recorded = false;
    }
    fn write(&self, s: &Desk, w: &Window, cx: &App) -> Result<()> {
        let mut state = serde_json::json!({"step":self.step,"scale":w.scale_factor(),"viewport":[f32::from(w.viewport_size().width),f32::from(w.viewport_size().height)],"title":s.header_title,"elapsedMs":self.start.elapsed().as_millis(),
            "error":s.error,"tabs":s.docs.len(),"blocks":s.current().map(|t|t.article.blocks.len()),"dark":s.dark,
            "mode":s.current().map(|t|t.mode),"dirty":s.current().is_some_and(|t|t.dirty),
            "cursor":s.current().map(|t|t.position(cx).cursor),"characters":s.current().map(|t|t.characters),
            "busy":s.current().is_some_and(|t|t.parsing),"hits":s.hit_list.len(),"query":s.sidebar_query,
            "overlay":s.layer.is_some(),"side":format!("{:?}",s.side),"drawer":s.drawer,"zoom":s.settings.zoom,
            "composing":s.current().is_some_and(|t|t.composing(cx)),
            "pdf":if let Some(Layer::Export(p))=&s.layer{Some((p.busy,p.count,p.warnings.clone()))}else{None},
            "graphics":s.graphics.diagnostics(),
            "changed":s.session_dirty,
            "find":s.find.as_ref().map(|f|f.hits.len()),
            "line":s.current().map(|t|t.line),"progress":s.current().map(|t|t.progress),"heading":s.current().and_then(|t|t.pinned_heading),
            "top":s.page_scroll.logical_scroll_top().item_ix});
        if self.kind == "events" {
            state["files"] = serde_json::json!(
                s.data
                    .workspace
                    .as_ref()
                    .and_then(|p| s.data.entries.get(p))
                    .map(|entries| entries
                        .iter()
                        .map(|item| item.name.as_str())
                        .collect::<Vec<_>>())
            );
        }
        if self.kind == "ime"
            && let Some(t) = s.current()
            && !t.named()
        {
            state["text"] = serde_json::json!(t.value(cx).chars().take(50).collect::<String>());
        }
        let timing = self.timing.borrow();
        if self.kind == "benchmark" {
            state["opens"] = serde_json::json!(timing.opens);
            state["parseMs"] = serde_json::json!(timing.parsed);
            state["searchMs"] = serde_json::json!(timing.search);
            state["indexMs"] = serde_json::json!(timing.indexed);
            state["latencies"] = serde_json::json!(timing.latencies);
            state["frames"] = serde_json::json!(timing.frames);
        }
        inkdown_core::write_atomic(
            &self.root.join("state.json"),
            &serde_json::to_vec(&state)?,
            true,
        )
    }
    pub fn tick(&mut self, s: &mut Desk, w: &mut Window, cx: &mut Cx) {
        if self.start.elapsed() > Duration::from_secs(480) {
            let _ = fs::write(self.root.join("timeout"), self.step.to_string());
            s.closing = true;
            w.remove_window();
            return;
        }
        if self.last.elapsed()
            < Duration::from_millis(if self.kind == "benchmark" { 107 } else { 150 })
        {
            return;
        }
        self.last = Instant::now();
        if self.step == 0 && s.current().is_some_and(|t| t.parsing) {
            return;
        }
        if self.root.join("done").exists() {
            s.closing = true;
            w.remove_window();
            return;
        }
        if !self.recorded || self.kind != "benchmark" {
            self.recorded = self.write(s, w, cx).is_ok();
        }
        if matches!(
            self.kind.as_str(),
            "workflow" | "benchmark" | "lifecycle" | "features"
        ) {
            let result = match self.kind.as_str() {
                "workflow" => self.workflow(s, w, cx),
                "benchmark" => self.benchmark(s, w, cx),
                "lifecycle" => self.lifecycle(s, w, cx),
                _ => self.features(s, w, cx),
            };
            match result {
                Ok(true) => {
                    self.advance();
                    cx.notify();
                }
                Ok(false) => {}
                Err(e) => {
                    let _ = fs::write(
                        self.root.join("failed.txt"),
                        format!("step {} {e:#}", self.step),
                    );
                    s.closing = true;
                    w.remove_window();
                }
            }
            return;
        }
        if self.kind == "ime" && self.step == 0 {
            s.new_doc(w, cx);
            s.act(Cmd::Insert("🙂 ".into()), w, cx);
            self.advance();
        }
        if self.kind == "layout" && self.root.join(format!("next-{}", self.step)).exists() {
            match self.step {
                0 => s.act(Cmd::Section(Side::Outline), w, cx),
                1 => s.act(Cmd::Mode(Mode::Split), w, cx),
                2 => {
                    s.settings.theme = ModeTheme::Dark;
                    s.apply_theme(w, cx);
                    s.act(Cmd::Mode(Mode::Read), w, cx);
                }
                3 => s.act(Cmd::Pdf, w, cx),
                4 => {
                    s.act(Cmd::Cancel, w, cx);
                    s.act(Cmd::Preferences, w, cx);
                }
                5 => {
                    s.act(Cmd::Cancel, w, cx);
                    w.resize(size(px(760.), px(600.)));
                    s.act(Cmd::Mode(Mode::Split), w, cx);
                }
                6 => {
                    w.resize(size(px(1200.), px(800.)));
                    s.act(Cmd::Mode(Mode::Read), w, cx);
                    let block = s.current().unwrap().article.headings[4].block;
                    s.act(Cmd::Goto(block), w, cx);
                }
                7 => s.act(Cmd::Quick, w, cx),
                8 => {
                    s.act(Cmd::Cancel, w, cx);
                    s.act(Cmd::Menu, w, cx);
                }
                9 => {
                    s.act(Cmd::Cancel, w, cx);
                    w.resize(size(px(760.), px(560.)));
                    s.drawer = true;
                }
                10 => {
                    s.drawer = false;
                    s.settings.theme = ModeTheme::Light;
                    s.apply_theme(w, cx);
                    s.act(Cmd::Goto(0), w, cx);
                    Self::dpi(w, 96);
                }
                11 => {
                    Self::dpi(w, 120);
                    s.act(Cmd::Mode(Mode::Split), w, cx);
                }
                12 => {
                    Self::dpi(w, 144);
                    s.act(Cmd::Mode(Mode::Read), w, cx);
                }
                13 => {
                    let root = self.root.join("知识笔记");
                    let result = (|| -> Result<()> {
                        fs::create_dir(&root)?;
                        s.open_library(root, true, w, cx)?;
                        let lib = s.library_mut()?;
                        let book = lib.create_item("", "notebook", "计算机网络", "")?;
                        let part = lib.create_item(&book.id, "chapter", "传输层", "")?;
                        let n=lib.create_item(&part.id,"note","TCP 三次握手","# TCP 三次握手\n\n建立连接前，双方要确认收发能力，并交换各自的初始序列号。\n\n```mermaid\nsequenceDiagram\n  participant A as 客户端\n  participant B as 服务端\n  A->>B: SYN\n  B-->>A: SYN + ACK\n  A->>B: ACK\n```\n\n## 复习清单\n\n- [x] 理解初始序列号\n- [ ] 对照一次抓包，标出三条消息")?;
                        lib.style(&n.id, None, Some(vec!["网络".into(), "复习".into()]), 0)?;
                        lib.create_item(&part.id, "note", "拥塞控制", "")?;
                        lib.create_item(&book.id, "chapter", "应用层", "")?;
                        let study = lib.create_item("", "notebook", "读书笔记", "")?;
                        lib.style(&study.id, Some("#bc885d"), None, 0)?;
                        lib.create_item(&study.id, "note", "阅读清单", "")?;
                        let path = lib.root.join(&n.path);
                        s.open(&path, w, cx)?;
                        Ok(())
                    })();
                    if let Err(e) = result {
                        s.fail(e, cx);
                    }
                }
                14 => {
                    s.act(Cmd::Theme, w, cx);
                }
                15 => {
                    s.act(Cmd::Search, w, cx);
                    s.sidebar_field
                        .update(cx, |f, cx| f.set_value("#复习", w, cx));
                    s.sidebar_query = "#复习".into();
                    s.queue_search();
                }
                16 => {
                    s.act(Cmd::Insert("本地的未保存编辑\n\n".into()), w, cx);
                    if let Some(t) = s.current()
                        && t.path.starts_with(&self.root)
                        && t.named()
                    {
                        let _ = fs::write(&t.path, format!("# 磁盘上的新版\n\n{}", t.original));
                        let _ = s.save_tab(s.active, false, None, w, cx);
                    }
                }
                17 => {
                    s.act(Cmd::Cancel, w, cx);
                    s.act(Cmd::FindReplace, w, cx);
                }
                _ => {
                    s.closing = true;
                    w.remove_window();
                }
            }
            self.advance();
        }
    }
}
