//! Fixed offline fixtures only. Do not evaluate arbitrary Markdown as Typst code.
use std::{fs, path::PathBuf};

// Only the single-line flowchart labels in our test corpus. This is not a
// general Mermaid parser. In particular, quoted labels can contain brackets.
fn diagram_svg(source: &str) -> Result<String, String> {
    if source.trim_start().starts_with("flowchart ") {
        for line in source.lines() {
            let mut depth = 0;
            let mut quoted = false;
            for c in line.chars() {
                match c {
                    '"' => quoted = !quoted,
                    '[' if !quoted => depth += 1,
                    ']' if !quoted => depth -= 1,
                    _ => {}
                }
                if depth < 0 {
                    return Err("unmatched ]".into());
                }
            }
            if depth != 0 {
                return Err("missing ]".into());
            }
        }
    }
    mermaid_rs_renderer::render(source).map_err(|e| e.to_string())
}

#[test]
fn invalid_block_does_not_prevent_next_render() {
    let example = include_str!("../../../../examples/功能验证.md");
    let bad = example
        .split_once("```mermaid")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    assert!(diagram_svg(bad).is_err());
    assert!(mitex::convert_math(r"\notARealCommand{x}", None).is_err());
    assert!(
        diagram_svg("flowchart LR\n A[\"x[y\"] --> B[继续]")
            .unwrap()
            .contains("继续")
    );
}

fn main() {
    let dir = PathBuf::from("artifacts/phase1");
    fs::create_dir_all(&dir).unwrap();
    for (name, source, labels) in [
        (
            "flow",
            "flowchart LR\n A[打开笔记] --> B{有修改}\n B -->|是| C[保存草稿]\n B -->|否| D[继续阅读]",
            ["打开笔记", "保存草稿", "继续阅读"],
        ),
        (
            "sequence",
            "sequenceDiagram\n participant A as 墨页\n participant B as 笔记库\n A->>B: 读取文档\n B-->>A: 返回正文",
            ["墨页", "读取文档", "返回正文"],
        ),
    ] {
        let svg = diagram_svg(source).expect("diagram render");
        assert!(svg.contains("<svg") && svg.contains("<text") && !svg.contains("<script"));
        for label in labels {
            assert!(svg.contains(label), "{name}: missing {label}");
        }
        fs::write(dir.join(format!("{name}.svg")), svg).unwrap();
        println!("PASS {name}");
    }
    for (name, source) in [
        ("fraction", r"\frac{a^2+b^2}{1+x}"),
        ("matrix", r"\begin{pmatrix}1 & 2 \\ 3 & 4\end{pmatrix}"),
    ] {
        let math = mitex::convert_math(source, None).unwrap();
        println!("{name} => {math}");
        fs::write(dir.join(format!("{name}.math")), math).unwrap();
    }

    let welcome = include_str!("../../../../examples/欢迎使用.md");
    let diagram = welcome
        .split_once("```mermaid")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let svg = diagram_svg(diagram).unwrap();
    assert!(svg.contains("一个想法") && svg.contains("新的发现"));
    let integral = welcome.split("$$").nth(1).unwrap().trim();
    let converted = mitex::convert_math(integral, None).unwrap();
    fs::write(dir.join("integral.math"), &converted).unwrap();
    println!("welcome integral => {converted}");
    for (name, source) in [
        ("invalid-flow", "flowchart LR\n  A --> [broken"),
        ("invalid-type", "notADiagram\n  A --> B"),
        ("mindmap", "mindmap\n  root((Root))\n    Topic"),
        ("class", "classDiagram\n Reader --> Library"),
    ] {
        match mermaid_rs_renderer::render(source) {
            Ok(out) => println!("{name}: generated {} bytes", out.len()),
            Err(_) => println!("{name}: rejected"),
        }
    }
    println!(
        "invalid-macro: {:?}",
        mitex::convert_math(r"\notARealCommand{x}", None)
    );
    inkdown_probes::check_modules();
}
