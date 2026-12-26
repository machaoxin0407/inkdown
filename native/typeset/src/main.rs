//! Short-lived Rust renderer. All inputs come from a private staging directory.
//! No file resolver, package registry, shell or JavaScript engine is installed.
use anyhow::{Context, Result, anyhow, ensure};
use inkdown_markdown::wire::{GraphicKind, Request, Response};
use std::{fs, io::Read, path::Path};
use typst_as_lib::TypstEngine;
use typst_layout::PagedDocument;
mod math;
mod pdf;
mod svg;

fn compile(source: String, assets: Vec<(String, Vec<u8>)>) -> Result<PagedDocument> {
    let engine = TypstEngine::builder()
        .main_file(source)
        .search_fonts_with(Default::default())
        .with_static_file_resolver(
            assets
                .iter()
                .map(|(name, data)| (name.as_str(), data.as_slice())),
        )
        .build();
    engine
        .compile::<PagedDocument>()
        .output
        .map_err(|e| anyhow!("排版失败：{e:?}"))
}
fn page_png(doc: &PagedDocument, n: usize, scale: f64, path: impl AsRef<Path>) -> Result<()> {
    let page = doc.pages().get(n).context("未生成页面")?;
    let sz = page.frame.size();
    ensure!(
        sz.x.to_pt() * scale < 10000.
            && sz.y.to_pt() * scale < 10000.
            && sz.x.to_pt() * sz.y.to_pt() * scale * scale < 20000000.,
        "图形尺寸超过限制"
    );
    let options = typst_render::RenderOptions {
        pixel_per_pt: typst_utils::Scalar::new(scale),
        ..Default::default()
    };
    let pix = typst_render::render(page, &options);
    pix.save_png(path)?;
    Ok(())
}
fn work(request: Request) -> Result<Response> {
    match request {
        Request::Graphics(items) => {
            ensure!(items.len() <= 32, "一次最多处理 32 个图形");
            let mut report = Response::default();
            for (i, item) in items.into_iter().enumerate() {
                let result=std::panic::catch_unwind(||->Result<()>{
                    let path=format!("graphic-{i}.png");
                    match item.kind{
                        GraphicKind::Formula=>{
                            let math=math::convert(&item.value)?;
                            let color=if item.dark{"#f1f2f6"}else{"#1b1c22"};
                            let src=format!("#set page(width:auto,height:auto,margin:2pt,fill:none)\n#set text(size:20pt,fill:rgb(\"{color}\"),font:(\"Libertinus Serif\",\"Microsoft YaHei\"))\n$ {math} $");
                            let doc=compile(src,vec![])?;
                            page_png(&doc,0,2.,path)
                        }
                        GraphicKind::Diagram=>svg::png(&svg::mermaid(&item.value,item.dark)?,&path),
                        GraphicKind::Svg=>svg::png(&item.value,&path),
                    }
                }).unwrap_or_else(|_|Err(anyhow!("图形处理失败，已隔离")));
                if let Err(e) = result {
                    report.errors.insert(i, concise(e));
                }
            }
            Ok(report)
        }
        Request::Export {
            markdown,
            paper,
            images,
            preview,
        } => pdf::export(&markdown, paper, images, preview),
    }
}
fn concise(e: anyhow::Error) -> String {
    format!("{e:#}").chars().take(250).collect()
}
fn process() -> Result<Response> {
    let mut input = [0u8; 1];
    std::io::stdin().read_exact(&mut input)?;
    ensure!(input[0] == b'\n', "需要由墨页启动排版任务");
    let file = fs::File::open("request.json")?;
    ensure!(file.metadata()?.len() <= 192 * 1024 * 1024, "文档过大");
    let request: Request = serde_json::from_reader(std::io::BufReader::new(file))?;
    work(request)
}
fn main() -> Result<()> {
    let result =
        std::panic::catch_unwind(process).unwrap_or_else(|_| Err(anyhow!("排版程序遇到无效内容")));
    let response = result.unwrap_or_else(|e| Response {
        error: Some(concise(e)),
        ..Default::default()
    });
    fs::write("response.json", serde_json::to_vec(&response)?)?;
    Ok(())
}
