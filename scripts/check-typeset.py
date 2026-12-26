"""Exercise the compiled Rust worker, including offline graphics, PDF & malformed inputs."""

import json
import os
from pathlib import Path
import subprocess
import sys
import time
import re
import tempfile

import fitz
from pypdf import PdfReader
from PIL import Image

out = Path("artifacts/native").resolve()
out.mkdir(exist_ok=True, parents=True)
worker = Path(
    sys.argv[1]
    if len(sys.argv) > 1
    else "artifacts/native-target/debug/inkdown-typeset.exe"
).resolve()
svg = '<svg xmlns="http://www.w3.org/2000/svg" width="400" height="70"><rect width="400" height="70" fill="#e0ebda"/><text x="20" y="42" font-size="22">Local image / PDF</text></svg>'
flow = "flowchart LR\n A[开始阅读] --> B{有修改}\n B -->|是| C[导出文档]\n B -->|否| D[退出]"
sequence = "sequenceDiagram\n participant A as 墨页\n participant B as 笔记库\n A->>B: 读取文档\n B-->>A: 返回正文"
fraction = r"\frac{a^2+b^2}{1+x}"
matrix = r"\begin{pmatrix}1 & 2 \\ 3 & 4\end{pmatrix}"
integral = r"\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi}"


def invoke(name, request):
    work = Path(tempfile.mkdtemp(prefix=name + "-", dir=out))
    print(work, flush=True)
    (work / "request.json").write_text(
        json.dumps(request, ensure_ascii=False), encoding="utf8"
    )
    (work / "asset-0").write_text(svg, encoding="utf8")
    Image.new("RGB", (90, 55), (5, 91, 167)).save(work / "asset-1", format="PNG")
    started = time.monotonic()
    proc = subprocess.run(
        [str(worker)],
        cwd=work,
        input=b"\n",
        capture_output=True,
        timeout=120,
        env=dict(
            os.environ, WEBVIEW2_BROWSER_EXECUTABLE_FOLDER=str(work / "no-browser")
        ),
    )
    assert not proc.returncode, proc.stderr[:500]
    report = json.loads((work / "response.json").read_text(encoding="utf8"))
    print(round(time.monotonic() - started, 3), str(report)[:400], flush=True)
    assert report["error"] is None, report
    return work, report


fixtures = [
    ("Formula", fraction),
    ("Formula", matrix),
    ("Formula", integral),
    ("Diagram", flow),
    ("Diagram", sequence),
    ("Svg", svg),
    ("Diagram", "flowchart LR\n A --> [broken"),
    ("Formula", r"\notARealCommand{x}"),
    ("Svg", "<svg><script>bad</script></svg>"),
    ("Formula", r"\sqrt{\pi}"),
]
folder, r = invoke(
    "graphic",
    dict(
        Graphics=[
            dict(kind=k, value=s, dark=i == 4) for i, (k, s) in enumerate(fixtures)
        ]
    ),
)
assert set(r["errors"]) == {"6", "7", "8"}
for i in (0, 1, 2, 3, 4, 5, 9):
    assert (folder / f"graphic-{i}.png").stat().st_size > 80
text = f"""# PDF 导出验证

未保存编辑 · 本文档由墨页原生排版引擎生成。

行内公式 $E=mc^2$ 可以保留在段落中。

$$
{fraction} \\quad {matrix}
$$

$$
{integral}
$$

## 笔记工作流

```mermaid
{flow}
```

![图片](local.svg)

## 时序图

```mermaid
{sequence}
```

## 表格

| 操作 | 快捷键 |
| --- | --- |
| 导出 PDF | Ctrl+Shift+P |
| 保存 | Ctrl+S |

```rust
fn main() {{
    println!("Hello, Inkdown");
}}
```
"""
text += "\n\n".join(f"## 第 {n} 节\n\n" + "文档排版测试。" * 8 for n in range(1, 21))
for letter in [False, True]:
    paper = dict(
        letter=letter, landscape=letter, margins=[15, 15, 15, 15], numbers=True
    )
    folder, r = invoke(
        "letter" if letter else "a4",
        dict(
            Export=dict(
                markdown=text, paper=paper, images={"local.svg": 0}, preview=True
            )
        ),
    )
    assert not r["warnings"], r
    file = folder / "document.pdf"
    doc = fitz.open(file)
    assert r["pages"] == len(doc) > 1
    reader = PdfReader(file)
    extracted = re.sub(
        r"\s+", "", "".join(page.extract_text() for page in reader.pages)
    )
    for value in [
        "PDF导出验证",
        "未保存编辑",
        "开始阅读",
        "导出文档",
        "Localimage/PDF",
        "第20节",
        "读取文档",
        "返回正文",
    ]:
        assert value in extracted, (value, extracted[:460])
    assert "复制" not in extracted and "file:///" not in extracted
    W, H = (792, 612) if letter else (595, 842)
    for n, page in enumerate(doc):
        assert abs(page.rect.width - W) < 1 and abs(page.rect.height - H) < 1
        assert (folder / f"page-{n + 1}.png").is_file()
        words = page.get_text("words")
        footer = words[-1]
        assert footer[4] == str(n + 1) and footer[1] > H - 40, footer
        content = words[:-1]
        assert all(
            x >= 39 and y >= 38 and x2 <= W - 38 and y2 <= H - 37
            for x, y, x2, y2, *_ in content
        ), (n, [w for w in content if w[2] > W - 38 or w[3] > H - 37][:6])
        page.get_pixmap().save(str(folder / f"actual-{n + 1}.png"))
    if not letter:
        (out / "sample-native.pdf").write_bytes(file.read_bytes())
        (out / "last-a4.txt").write_text(str(folder), encoding="utf8")
custom = (
    "# 页边距验证\n\n![图片](bitmap.png)\n\n| 数学 | 说明 |\n| --- | --- |\n| $a+b$ | **加法** |\n\n"
    + "```text\n"
    + "x" * 800
    + "\n"
    + "```"
    + "\n\n"
    + ("正文段落。" * 50 + "\n\n") * 12
)
paper = dict(letter=False, landscape=False, margins=[26, 33, 44, 21], numbers=False)
folder, r = invoke(
    "margins",
    dict(
        Export=dict(
            markdown=custom, paper=paper, images={"bitmap.png": 1}, preview=True
        )
    ),
)
assert not r["warnings"], r
doc = fitz.open(folder / "document.pdf")
W, H = doc[0].rect.width, doc[0].rect.height
assert len(doc) > 1 and doc[0].get_images()
all_words = [word for page in doc for word in page.get_text("words")]
scale = 72 / 25.4
xmin = min(word[0] for word in all_words)
ymin = min(word[1] for word in all_words)
assert abs(xmin - 21 * scale) < 4 and abs(ymin - 26 * scale) < 4, (xmin, ymin)
assert max(word[2] for word in all_words) < W - 33 * scale + 3
assert max(word[3] for word in all_words) < H - 44 * scale + 6
assert "加法" in "".join(w[4] for w in all_words)
bad = Path("examples/功能验证.md").read_text(encoding="utf8")
folder, r = invoke(
    "broken", dict(Export=dict(markdown=bad, paper={}, images={}, preview=False))
)
assert len(r["warnings"]) >= 2
print("Native typesetting checks passed")
