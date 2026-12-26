# 墨页原生重构 · 第一阶段验证报告

**结论：原生技术路线已跑通代表性样例，整体验收仍有缺口。** GPUI 能在本机创建 Windows 窗口并处理中文组合输入回调。Rust 生成的中文图表和数学表达式可以通过 Typst 输出到两页、可提取文字的 PDF。真实输入法候选窗、无 WebView2 的断网系统和重启冷启动尚未验收。当前成果是独立实验，未替换现有程序，未迁移个人笔记库。

- [28 项功能与验收场景](acceptance.md)涵盖窗口、文件安全、阅读、编辑、搜索、笔记库、离线渲染与回退。
- [0.5.0 原始数据](baseline-0.5.0.json)保留构建摘要和逐次计时。[基准脚本](../../scripts/phase1-baseline.mjs)为每次测试创建独立文档、应用数据和 WebView2 配置目录。
- [Rust 中文输入探针](src/main.rs)、[图表和数学转换](src/bin/render.rs)、[PDF 生成与提取检查](verify_pdf.py)均位于独立工程。测试输出在项目根目录的 artifacts/phase1。

## 旧版性能基线

本机为 Windows 10 IoT 企业版 LTSC 19044，Ryzen 7 4800U，约 15.4 GiB 可用物理内存总量，AMD Radeon 核显。旧版使用修复了笔记库路径的 Inkdown-fixed.exe 0.5.0 发布构建，WebView2 159.0.4402.78，内容视口 1200 × 821，设备比例 1.75。以下采用第二轮完整脚本成绩，计时受机器负载、显示器及调试连接影响。原生探针尚无完整编辑器，不能据此推断新版更快。

| 项目 | 0.5.0 实测 | 原生目标 | 方法与解释 |
|---|---:|---:|---|
| 启动观测 | 1113 ms | 冷启动 ≤ 1000 ms | 启动进程至接入 CDP 并检测到欢迎标题，单次新配置，不能判定冷启动是否达标 |
| 空闲内存 | 114.11 MiB | ≤ 100 MiB | 关闭欢迎页等待 30 秒，进程树 7 个进程的私有工作集之和 |
| 1 MiB 打开 | 122.1 ms | ≤ 200 ms | Ctrl+O 到正文标题出现且排版提示消失，模拟选取路径，连续 5 次中位数 |
| 普通文档滚动 | 56.45 FPS | 60 FPS | 100 个章节，180 次逐帧滚动，最长 18.6 ms，无超过 25 ms 的帧。回调频率不能代替实际呈现帧率 |
| 10 MiB 输入 P95 | 手动 25.9 ms，实时 28.1 ms | ≤ 100 ms | 分栏末尾输入，每种模式各 50 次，从 beforeinput 到下次动画帧，非物理按键到上屏 |
| 万文件建索引 | 191.3 ms | 单列 | 一次旧版文件路径索引，不含全文索引 |
| 万文件正文命中 | 1036.7 ms | ≤ 500 ms | 1 万份短文档，20 条中文匹配，5 次中位数 |
| 万文件正文无结果 | 1134.6 ms | ≤ 500 ms | 0 条匹配，5 次中位数 |

**优先优化搜索和常驻内存。** 旧版正文查询会遍历工作区。第二轮查询约为目标耗时的两倍，首轮也在 0.9 秒以上。新库阶段优先验证 SQLite 全文索引在中文短词、子串和未保存内容上的准确性。要区分普通文件夹和已建索引的笔记库，分别记录首次建库、增量更新和检索，不用文件名搜索代替正文搜索。

**对照限制。** 搜索计时从发送后端命令到完整响应，不包含输入防抖或结果列表绘制。新版需同时记录后端与界面时间。冷启动需在同一基准机进行 5 次系统重启，每次首次启动记录到可操作的时间，另报预热值。本轮未重启用户电脑。历史记录见 [VALIDATION.md](../../VALIDATION.md)，不能代替本轮数据。

## 渲染路线与剩余风险

| 领域 | 验证路线与证据 | 未覆盖与下一步 |
|---|---|---|
| 中文输入 | GPUI 0.2.2 创建隐藏原生窗口，调用 EntityInputHandler，在 A🙂Z 中替换代理对，验证拼音组合、汉字提交、光标范围及取消 | 回调测试没有驱动系统候选窗。需用微软拼音实测跨屏缩放、候选位置、取消和长文输入。单行探针按全文换算 UTF-16，不能照搬到大文件 |
| 数学 | MiTeX 0.2.4 将 LaTeX 分式、圆括号矩阵和欢迎文档的高斯积分转换为 Typst 数学表达式。未知命令返回错误 | pmatrix、zws 和 mitexsqrt 需要适配。当前仅处理三个固定样例，不支持任意宏、复杂对齐或嵌套环境的等价保证 |
| 图表 | mermaid-rs-renderer 0.3.1 输出中文分支流程图、欢迎页流程图和中文时序图 SVG。类图及思维导图仅确认生成数据 | 原库会接受缺少右方括号的错误示例并生成 1965 字节 SVG。已测试简单单行括号检查与后续合法图表隔离，尚缺通用语法诊断、多行标签、主题和复杂布局回归 |
| PDF | 用 Typst 0.15.2 原生引擎的 Python 绑定排两页 A4，分离 SVG 路径与标签，标签在原坐标以真实文字排版。pypdf 与 PyMuPDF 分别验证提取及文字定位，已逐页检查渲染图 | 只覆盖固定单行居中标签，未支持一般 SVG 变换、复杂字体及多行。生产版需用 Rust 集成、受限排版输入、字体策略、自动分页及导出快照验收。Python 仅用于本阶段实验 |
| WebView2 | Cargo 锁定依赖离线编译，核查依赖树和两个 EXE 的 PE 导入，进程内分别检查 WebView2Loader.dll、EmbeddedBrowserWebView.dll 和 msedge.dll 均未加载 | 当前 Windows 已安装 WebView2。离线 Cargo、无效浏览器目录和模块抽查不能证明机器未安装运行时或系统完全断网。需在隔离系统复验 |

**当前选择。** 保留 GPUI、MiTeX、Rust Mermaid 和 Typst 作为候选组合。固定样例验证了可行性。尚不能承诺覆盖 KaTeX 或 Mermaid 11 全部语法。正式选型前对齐错误行为和代表性语料，保留错误块原文，限制复杂输入的时间和内存。禁止把用户 Markdown 当作 Typst 程序执行，或未经资源校验直接载入外部 SVG。

## 复验

从项目根目录在 PowerShell 中执行。准备环境需要 Windows x64、Rust stable MSVC、Windows SDK 的 fxc、Python、中文字体，以及旧版基准使用的 Node.js 和 Playwright。首次获取依赖需要网络，之后原生检查脚本使用锁文件和离线 Cargo。仓库已有 .tools 工具链时优先使用该目录。

~~~powershell
if (Test-Path .tools/cargo/bin/cargo.exe) {
    $env:RUSTUP_HOME = "$PWD\.tools\rustup"
    $env:CARGO_HOME = "$PWD\.tools\cargo"
    $env:Path = "$env:CARGO_HOME\bin;$env:Path"
}
cargo fetch --locked --manifest-path native/phase1/Cargo.toml --target x86_64-pc-windows-msvc
python -m pip install --target artifacts/phase1/python -r native/phase1/requirements.txt
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/check-phase1.ps1
~~~

检查脚本输出 probe.pdf、page-1.png、page-2.png、SVG、转换表达式和进程检查结果。第三方 proc-macro-error2 2.0.1 在当前工具链发出未来兼容警告，后续升级前复查。旧版基线单独运行，先关闭其他墨页实例，设置 INKDOWN_TEST_BINARY 指向相同的 0.5.0 可执行文件，再运行 node scripts/phase1-baseline.mjs。每次使用独立测试目录，不清理用户目录。

### 待完成的系统验收

1. 在未安装 WebView2 的 Windows 测试镜像预置 VC 运行库、中文字体、Python 和验证依赖。复制项目相对路径下的 scripts/check-phase1.ps1、native/phase1/verify_pdf.py、artifacts/phase1-target/debug 中两个 EXE 和 artifacts/phase1/python。断开测试镜像网络，运行同一脚本并附加 -SkipBuild，复核两页 PDF。此模式不重跑编译和单元测试。
2. 在该镜像运行 artifacts/phase1-target/debug/inkdown-probes.exe --manual。用微软拼音键入 zhongwen，检查候选窗跟随光标、选词后仅出现一次中文；再组合并按 Escape，确认已提交文字保留。在 100%、125%、150% 缩放下重复。此窗口只有输入与状态显示，不读写笔记。
3. 同机重启冷启动测量独立进行。保留每次数据并记录硬件、显示刷新率和缓存状态。在以上证据齐备前，不将第一阶段标为全面通过。
