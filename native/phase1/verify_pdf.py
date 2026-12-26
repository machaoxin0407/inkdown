"""Fixed fixture only. Never evaluate user-provided Typst, SVG or math here."""

import io
import json
import re
import sys
import ctypes
from pathlib import Path
import xml.etree.ElementTree as ET

import typst
import fitz
from pypdf import PdfReader

OUT = Path("artifacts/phase1").resolve()


def literal(s):
    return json.dumps(s, ensure_ascii=False)


def diagram(name):
    # Only single-line middle-anchored labels in the known Rust fixtures.
    # Keep the vector shapes but typeset each label exactly once as PDF text.
    ns = "{http://www.w3.org/2000/svg}"
    ET.register_namespace("", ns[1:-1])
    svg = ET.parse(OUT / (name + ".svg"))
    root = svg.getroot()
    x0, y0, width, height = map(float, root.attrib["viewBox"].split())
    scale = 375 / width
    graphics = name + "-paths.svg"
    parts = [f'#image("{graphics}", width:375pt)']
    for parent in root.iter():
        for node in list(parent):
            if node.tag != ns + "text":
                continue
            assert node.attrib["text-anchor"] == "middle" and len(node) == 1
            assert float(node[0].attrib["dy"]) == 0
            x = (float(node.attrib["x"]) - x0) * scale
            y = (float(node.attrib["y"]) - y0) * scale
            size = float(node.attrib["font-size"]) * scale
            label = literal("".join(node.itertext()))
            parts.append(
                f"#place(top+left, dx:{x - 42}pt, dy:{y - size * 0.81}pt, box(width:84pt, align(center, text(size:{size}pt,{label}))))"
            )
            parent.remove(node)
    svg.write(OUT / graphics, encoding="utf-8")
    return (
        f"#block(width:375pt, height:{height * scale}pt)[\n" + "\n".join(parts) + "\n]"
    )


def formula(name):
    source = (OUT / (name + ".math")).read_text(encoding="utf8")
    # Adapt only the three fixed MiTeX outputs. Unknown constructs must fail.
    if not re.fullmatch(r"[a-z0-9+^(),; _=-]+", source):
        raise ValueError(source)
    return (
        source.replace("pmatrix(", "mat(")
        .replace("zws", "")
        .replace("mitexsqrt", "sqrt")
    )


(OUT / "local.svg").write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 375 46">'
    '<rect width="375" height="46" rx="6" fill="#e5f1fc"/>'
    '<text x="187.5" y="28" text-anchor="middle" font-size="13">'
    '<tspan dy="0">本地资源测试</tspan></text></svg>',
    encoding="utf8",
)
preamble = """
#set page(paper:"a4", margin:30mm, numbering:"1")
#set text(font:("Microsoft YaHei","SimSun"),size:11pt,lang:"zh",fill:rgb("#18283d"))
#set par(leading:0.85em)
#let tag(body)=text(fill:rgb("#0067c0"),weight:"bold",size:10pt,body)
#let title(body)=block(above:9pt,below:14pt,text(size:22pt,weight:"bold",body))
"""
source = (
    preamble
    + """
#tag[墨页   /   原生渲染验证     01]
#title[公式与笔记保存流程]
分式与矩阵来自 LaTeX 源码，经 MiTeX 转换，再由 Typst 排版。
#v(10pt)
#set math.equation(numbering:none)
#text(size:17pt)[$ """
    + formula("fraction")
    + " quad quad "
    + formula("matrix")
    + """ $]
#text(size:15pt)[$ """
    + formula("integral")
    + """ $]
#v(24pt)
#tag[流程图]
#v(8pt)
"""
    + diagram("flow")
    + """
#v(12pt)
箭头表示判断后的分支。两种结果均可单独选中文字。
#pagebreak()
#tag[墨页   /   原生渲染验证     02]
#title[读取笔记的请求与响应]
#tag[时序图]
#v(8pt)
"""
    + diagram("sequence")
    + """
#v(14pt)
应用向本地存储请求内容，收到响应后显示最新版本。
#v(18pt)
#tag[本地 SVG]
#v(8pt)
"""
    + diagram("local")
)
(OUT / "probe.typ").write_text(source, encoding="utf8")
pdf = typst.compile(str(OUT / "probe.typ"), root=str(OUT), timestamp=0)
(OUT / "probe.pdf").write_bytes(pdf)
pages = PdfReader(io.BytesIO(pdf)).pages
assert len(pages) == 2
if sys.platform == "win32":
    module = ctypes.WinDLL("kernel32").GetModuleHandleW
    module.argtypes = [ctypes.c_wchar_p]
    module.restype = ctypes.c_void_p
    for dll in ["WebView2Loader.dll", "EmbeddedBrowserWebView.dll", "msedge.dll"]:
        assert not module(dll), dll
    print("PASS no known WebView2 module loaded in PDF probe")
doc = fitz.open(stream=pdf, filetype="pdf")
for i, expected in enumerate(
    [
        ["公式与笔记保存流程", "有修改", "保存草稿", "继续阅读"],
        ["读取笔记的请求与响应", "笔记库", "读取文档", "返回正文", "本地资源测试"],
    ]
):
    text = re.sub(r"\s+", "", pages[i].extract_text())
    print(i + 1, text)
    assert chr(0xFFFD) not in text
    for label in expected:
        assert label in text and doc[i].search_for(label), label
    doc[i].get_pixmap().save(OUT / f"page-{i + 1}.png")
print("PASS two pages, text extraction and text selection rectangles")
