use super::*;
use inkdown_markdown::wire::{Request, Response};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io::Cursor,
    process::{Command, Stdio},
};
use tempfile::TempDir;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};

struct Job(HANDLE);
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
fn run(dir: &Path, request: &Request, cancel: impl Fn() -> bool) -> Result<Response> {
    ensure!(!cancel(), "排版已取消");
    let exe = std::env::current_exe()?.with_file_name("inkdown-typeset.exe");
    ensure!(exe.is_file(), "找不到原生排版程序 inkdown-typeset.exe");
    fs::write(dir.join("request.json"), serde_json::to_vec(request)?)?;
    // Start the worker behind a one-byte barrier so untrusted content cannot
    // execute before Windows has applied the memory and parent-lifetime limits.
    let mut child = Command::new(exe)
        .current_dir(dir)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(fs::File::create(dir.join("error.log"))?)
        .spawn()?;
    let attach = || -> Result<Job> {
        let job = Job(unsafe { CreateJobObjectW(None, None)? });
        let mut config = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        config.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        config.ProcessMemoryLimit = 1024 * 1024 * 1024;
        // SAFETY: valid handles and a fully initialized job structure, no borrowed buffers retained.
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &config as *const _ as _,
                std::mem::size_of_val(&config) as u32,
            )?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle()))?;
        }
        Ok(job)
    };
    let _job = match attach() {
        Ok(j) => j,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    std::io::Write::write_all(&mut child.stdin.take().context("排版进程未启动")?, b"\n")?;
    let limit = if matches!(request, Request::Graphics(_)) {
        25
    } else {
        120
    };
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "排版进程退出，未改动文档。{status}");
            break;
        }
        if cancel() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow!("排版已取消"));
        }
        if start.elapsed() > Duration::from_secs(limit) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow!("排版超时，请检查公式或图表"));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let result: Response = serde_json::from_slice(&fs::read(dir.join("response.json"))?)?;
    if let Some(e) = result.error {
        return Err(anyhow!(e));
    }
    Ok(result)
}
#[derive(Clone)]
pub struct Bitmap {
    image: Arc<gpui::Image>,
    width: f32,
    height: f32,
}
impl Bitmap {
    fn png(bytes: Vec<u8>) -> Result<Self> {
        let (width, height) = image::ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()?
            .into_dimensions()?;
        ensure!(
            width <= 10000 && height <= 10000 && width as u64 * height as u64 <= 24000000,
            "图片尺寸超出限制"
        );
        Ok(Self {
            image: Arc::new(gpui::Image::from_bytes(ImageFormat::Png, bytes)),
            width: width as f32,
            height: height as f32,
        })
    }
    fn view(&self, max_width: f32, scale: f32) -> impl IntoElement {
        let width = max_width.min(self.width * scale);
        img(self.image.clone())
            .w(px(width))
            .h(px(width * self.height / self.width))
            .object_fit(ObjectFit::Contain)
    }
}
#[derive(Default)]
pub struct Graphics {
    map: HashMap<Graphic, Result<Bitmap, String>>,
    queue: RefCell<Vec<Graphic>>,
    ticket: Arc<AtomicU64>,
    busy: bool,
    path: PathBuf,
    bytes: usize,
}
impl Graphics {
    pub fn diagnostics(&self) -> (bool, usize, Vec<String>) {
        (
            self.busy,
            self.map.len(),
            self.map
                .values()
                .filter_map(|v| v.as_ref().err().cloned())
                .collect(),
        )
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.queue.borrow_mut().clear();
        self.ticket.fetch_add(1, Ordering::Relaxed);
        self.bytes = 0;
    }
}
pub struct PdfView {
    pub text: Arc<String>,
    path: PathBuf,
    pub dir: Arc<TempDir>,
    pub page: usize,
    pub count: usize,
    pub bitmap: Option<Bitmap>,
    pub warnings: Vec<String>,
    pub busy: bool,
    pub version: u64,
    pub dirty: bool,
    images: Option<(BTreeMap<String, usize>, Vec<String>)>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}
impl Drop for PdfView {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl PdfView {
    fn load(&mut self) -> Result<()> {
        self.bitmap = Some(Bitmap::png(fs::read(
            self.dir.path().join(format!("page-{}.png", self.page)),
        )?)?);
        Ok(())
    }
}
fn bitmap_jobs(
    keys: Vec<Graphic>,
    doc: PathBuf,
    roots: Vec<PathBuf>,
    cancel: impl Fn() -> bool,
) -> Vec<(Graphic, Result<Bitmap, String>)> {
    let mut results = vec![];
    let mut jobs = vec![];
    let mut names = vec![];
    for k in keys {
        if cancel() {
            break;
        }
        if k.kind == GraphicKind::Svg {
            let local = workspace::read_image(&doc, &k.value, &roots).and_then(
                |(file, bytes)| -> Result<Option<Bitmap>> {
                    if inkdown_core::file_type(&file) == "svg" {
                        jobs.push(Graphic {
                            kind: GraphicKind::Svg,
                            value: String::from_utf8(bytes)?,
                            dark: false,
                        });
                        return Ok(None);
                    }
                    let mut reader =
                        image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
                    let mut lim = image::Limits::default();
                    lim.max_image_width = Some(10000);
                    lim.max_image_height = Some(10000);
                    lim.max_alloc = Some(96 * 1024 * 1024);
                    reader.limits(lim);
                    let decoded = reader.decode()?;
                    let mut png = Cursor::new(Vec::new());
                    let scaled = if decoded.width() > 2400 || decoded.height() > 2400 {
                        decoded.thumbnail(2400, 2400)
                    } else {
                        decoded
                    };
                    scaled.write_to(&mut png, image::ImageFormat::Png)?;
                    Ok(Some(Bitmap::png(png.into_inner())?))
                },
            );
            match local {
                Ok(Some(b)) => results.push((k, Ok(b))),
                Err(e) => results.push((k, Err(format!("{e:#}")))),
                Ok(None) => names.push(k),
            }
        } else {
            jobs.push(k.clone());
            names.push(k);
        }
    }
    if !jobs.is_empty() {
        let render = || -> Result<(TempDir, Response)> {
            let dir = tempfile::tempdir()?;
            let response = run(dir.path(), &Request::Graphics(jobs), &cancel)?;
            Ok((dir, response))
        };
        match render() {
            Ok((temp, r)) => {
                for (i, key) in names.into_iter().enumerate() {
                    let result = if let Some(message) = r.errors.get(&i) {
                        Err(message.clone())
                    } else {
                        fs::read(temp.path().join(format!("graphic-{i}.png")))
                            .map_err(|e| e.to_string())
                            .and_then(|data| Bitmap::png(data).map_err(|e| e.to_string()))
                    };
                    results.push((key, result));
                }
            }
            Err(e) => {
                for key in names {
                    results.push((key, Err(format!("{e:#}"))))
                }
            }
        }
    }
    results
}

impl Desk {
    pub fn prepare_graphics(&mut self, _w: &mut Window, cx: &mut Cx) {
        let path = self.current().map(|t| t.path.clone()).unwrap_or_default();
        if self.graphics.path != path {
            self.graphics.clear();
            self.graphics.path = path;
        }
        cx.notify()
    }
    pub fn graphic_view(&self, key: Graphic, width: f32, font: f32, inline: bool) -> AnyElement {
        let p = self.colors();
        match self.graphics.map.get(&key) {
            Some(Ok(bitmap)) => {
                let scale = match key.kind {
                    GraphicKind::Formula => font / 40.,
                    GraphicKind::Diagram => font / 32.,
                    GraphicKind::Svg => font / 16.,
                };
                row()
                    .justify_center()
                    .max_w(px(width))
                    .when(!inline, |b| b.w_full().py_2())
                    .child(bitmap.view(width, scale))
                    .into_any_element()
            }
            Some(Err(e)) => col()
                .p_2()
                .bg(p.code)
                .rounded(px(6.))
                .child(
                    txt(format!(
                        "{} · {}",
                        if key.kind == GraphicKind::Svg {
                            "图片无法显示"
                        } else {
                            "保留源码"
                        },
                        e
                    ))
                    .text_size(px(12.))
                    .text_color(p.danger),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .child(key.value[..key.value.floor_char_boundary(1024)].to_owned()),
                )
                .into_any_element(),
            None => {
                let mut q = self.graphics.queue.borrow_mut();
                if !q.contains(&key) && q.len() < 64 {
                    q.push(key);
                }
                txt("排版中…")
                    .text_color(p.sub)
                    .text_size(px(12.))
                    .into_any_element()
            }
        }
    }
    pub fn poll_graphics(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.graphics.busy || self.graphics.queue.borrow().is_empty() {
            return;
        }
        let keys = {
            let mut q = self.graphics.queue.borrow_mut();
            q.retain(|k| !self.graphics.map.contains_key(k));
            let count = q.len().min(16);
            q.drain(..count).collect::<Vec<_>>()
        };
        if keys.is_empty() {
            return;
        }
        let guard = self.graphics.ticket.clone();
        let ticket = guard.load(Ordering::Relaxed);
        let roots = self.root_paths();
        let doc = self.graphics.path.clone();
        self.graphics.busy = true;
        let job = cx.background_spawn(async move {
            bitmap_jobs(keys, doc, roots, || guard.load(Ordering::Relaxed) != ticket)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let output = job.await;
            let _ = weak.update_in(cx, |s, _, cx| {
                s.graphics.busy = false;
                if s.graphics.ticket.load(Ordering::Relaxed) != ticket {
                    return;
                }
                if s.graphics.bytes > 64 * 1024 * 1024 || s.graphics.map.len() > 300 {
                    s.graphics.clear();
                }
                for (k, v) in output {
                    if let Ok(b) = &v {
                        s.graphics.bytes += b.image.bytes.len();
                    }
                    s.graphics.map.insert(k, v);
                }
                s.reflow(true);
                cx.notify()
            });
        })
        .detach();
    }
    pub fn begin_pdf(&mut self, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let Some(t) = self.current() else {
            return Ok(());
        };
        ensure!(!t.composing(cx), "请先完成输入");
        w.focus(&self.focus, cx);
        self.layer = Some(Layer::Export(PdfView {
            text: Arc::new(t.value(cx)),
            path: t.path.clone(),
            dir: Arc::new(tempfile::tempdir()?),
            page: 1,
            count: 0,
            bitmap: None,
            warnings: vec![],
            busy: false,
            version: 0,
            dirty: t.dirty,
            images: None,
            cancel: Default::default(),
        }));
        self.render_pdf(w, cx)
    }
    fn render_pdf(&mut self, w: &mut Window, cx: &mut Cx) -> Result<()> {
        let roots = self.root_paths();
        let Some(Layer::Export(pdf)) = &mut self.layer else {
            return Ok(());
        };
        if pdf.busy {
            return Ok(());
        }
        pdf.busy = true;
        pdf.version += 1;
        let dir = pdf.dir.clone();
        let paper = self.settings.paper.clone();
        let text = pdf.text.clone();
        let doc = pdf.path.clone();
        let staged = pdf.images.clone();
        let cloned = dir.clone();
        let token = pdf.cancel.clone();
        let job = cx.background_spawn(async move {
            let first = staged.is_none();
            let (mut images, mut issues) = staged.unwrap_or_default();
            let cancel = || token.load(Ordering::Acquire);
            let work = || -> Result<Response> {
                if first {
                    let mut seen = HashSet::new();
                    let mut total = 0;
                    for target in links::targets(&text).into_iter().filter(|t| t.image) {
                        ensure!(!cancel(), "排版已取消");
                        if !seen.insert(target.href.clone()) {
                            continue;
                        }
                        match workspace::read_image(&doc, &target.href, &roots) {
                            Ok((_, bytes)) => {
                                total += bytes.len();
                                ensure!(
                                    total <= 256 * 1024 * 1024,
                                    "文档全部图片超过 256 MiB，请分批导出"
                                );
                                let i = images.len();
                                fs::write(cloned.path().join(format!("asset-{i}")), bytes)?;
                                images.insert(target.href, i);
                            }
                            Err(e) => issues.push(format!("{}：{e}", target.href)),
                        }
                    }
                }
                run(
                    cloned.path(),
                    &Request::Export {
                        markdown: (*text).clone(),
                        images: images.clone(),
                        paper,
                        preview: true,
                    },
                    cancel,
                )
            };
            let answer = work();
            (answer, issues, images)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (result, mut warnings, images) = job.await;
            let _ = weak.update_in(cx, |s, _, cx| {
                if let Some(Layer::Export(pdf)) = &mut s.layer
                    && Arc::ptr_eq(&pdf.dir, &dir)
                {
                    pdf.busy = false;
                    if result.is_ok() {
                        pdf.images = Some((images, warnings.clone()));
                    }
                    match result {
                        Ok(r) => {
                            pdf.bitmap = None;
                            warnings.extend(r.warnings);
                            pdf.count = r.pages;
                            pdf.page = pdf.page.min(r.pages).max(1);
                            if let Err(e) = pdf.load() {
                                warnings.push(e.to_string());
                            }
                        }
                        Err(e) => {
                            pdf.count = 0;
                            pdf.bitmap = None;
                            warnings.push(format!("{e:#}"));
                        }
                    }
                    pdf.warnings = warnings;
                    cx.notify();
                }
            });
        })
        .detach();
        Ok(())
    }
    pub fn pdf_page(&mut self, delta: i32) {
        if let Some(Layer::Export(pdf)) = &mut self.layer
            && !pdf.busy
            && pdf.count > 0
        {
            pdf.bitmap = None;
            pdf.page = (pdf.page as i32 + delta).clamp(1, pdf.count as i32) as usize;
            if let Err(e) = pdf.load() {
                pdf.warnings.push(e.to_string());
            }
        }
    }
    pub fn pdf_settings(
        &mut self,
        key: &str,
        delta: i32,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Result<()> {
        if !matches!(&self.layer,Some(Layer::Export(pdf)) if !pdf.busy) {
            return Ok(());
        }
        let p = &mut self.settings.paper;
        match key {
            "size" => p.letter = !p.letter,
            "layout" => p.landscape = !p.landscape,
            "page" => p.numbers = !p.numbers,
            _ => {
                let m = &mut p.margins[key.parse::<usize>()?];
                *m = (*m as i32 + delta).clamp(5, 50) as u8;
            }
        }
        self.session_dirty = true;
        self.render_pdf(w, cx)
    }
    pub fn write_pdf(&mut self, _: &mut Window, cx: &mut Cx) -> Result<()> {
        let Some(Layer::Export(pdf)) = &self.layer else {
            return Ok(());
        };
        ensure!(!pdf.busy && pdf.count > 0, "请等待预览完成");
        let name = pdf.path.file_stem().unwrap_or_default().to_string_lossy();
        let Some(mut dest) = rfd::FileDialog::new()
            .set_file_name(format!(
                "{}.pdf",
                if name.is_empty() { "墨页" } else { &name }
            ))
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return Ok(());
        };
        if dest.extension().is_none() {
            dest.set_extension("pdf");
        }
        ensure!(inkdown_core::file_type(&dest) == "pdf", "请使用 .pdf 文件");
        let bytes = fs::read(pdf.dir.path().join("document.pdf"))?;
        ensure!(bytes.starts_with(b"%PDF-"), "排版输出不可用");
        inkdown_core::write_atomic(&dest, &bytes, dest.exists())?;
        self.layer = None;
        self.notify("PDF 已保存", cx);
        Ok(())
    }
    pub fn pdf_panel(&self, pdf: &PdfView, h: f32, cx: &Cx) -> Div {
        let paper = &self.settings.paper;
        let p = self.colors();
        let mut options = col().w(px(226.)).gap_2().flex_shrink_0();
        for (id, name, value) in [
            ("size", "纸张", if paper.letter { "Letter" } else { "A4" }),
            (
                "layout",
                "方向",
                if paper.landscape { "横向" } else { "纵向" },
            ),
            ("page", "页码", if paper.numbers { "显示" } else { "隐藏" }),
        ] {
            options = options.child(
                row().child(name).child(spacer()).child(
                    self.text_button(id, value, Cmd::Paper(id, 1), false, cx)
                        .w(px(100.)),
                ),
            );
        }
        for (i, side) in ["上", "右", "下", "左"].into_iter().enumerate() {
            let k = ["0", "1", "2", "3"][i];
            options = options.child(
                row()
                    .child(format!("{side}边距"))
                    .child(spacer())
                    .child(self.glyph(format!("less{i}"), "minus", "减少", Cmd::Paper(k, -1), cx))
                    .child(
                        txt(format!("{} mm", paper.margins[i]))
                            .w(px(58.))
                            .text_center(),
                    )
                    .child(self.glyph(format!("more{i}"), "plus", "增加", Cmd::Paper(k, 1), cx)),
            );
        }
        if pdf.dirty {
            options = options.child(txt("包含未保存的修改").text_color(p.accent))
        }
        if !pdf.warnings.is_empty() {
            options = options.child(
                div()
                    .id("issues")
                    .overflow_y_scroll()
                    .max_h(px(130.))
                    .text_color(p.danger)
                    .child(pdf.warnings.join("\n")),
            );
        }
        let height = (h - 240.).clamp(220., 660.);
        let mut preview = col()
            .h_full()
            .flex_1()
            .items_center()
            .justify_center()
            .bg(p.code)
            .rounded(px(6.))
            .gap_2();
        if pdf.busy {
            preview = preview.child("正在生成 PDF 预览…");
        } else if let Some(bitmap) = &pdf.bitmap {
            preview = preview
                .child(bitmap.view(425., (height - 55.) / bitmap.height))
                .child(
                    row()
                        .gap_2()
                        .child(self.glyph("prev-page", "chevron-left", "上一页", Cmd::Page(-1), cx))
                        .child(format!("{} / {}", pdf.page, pdf.count))
                        .child(self.glyph(
                            "next-page",
                            "chevron-right",
                            "下一页",
                            Cmd::Page(1),
                            cx,
                        )),
                );
        } else {
            preview = preview.child("未生成预览");
        }
        row().gap_4().h(px(height)).child(preview).child(
            div()
                .id("paper-controls")
                .overflow_y_scroll()
                .max_h(px(height))
                .child(options),
        )
    }
}
