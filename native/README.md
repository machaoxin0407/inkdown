# 墨页原生版

Windows x64 候选版 **1.0.0-rc.1** 由 Rust 和 GPUI 直接绘制。主程序管理笔记、文件和编辑状态，独立的 Rust 排版程序处理公式、图表与 PDF。两个程序均静态链接 MSVC 运行库。运行不需要 Tauri、WebView2、浏览器、Node、Python 或外部排版程序。

[试用与回退说明](packaging/README.md) · [功能验收](verification/RESULTS.md) · [性能报告](verification/PERFORMANCE.md) · [存储与迁移](STORAGE.md)

![原生笔记库与中文时序图](verification/books.png)

## 试用

从 [GitHub 预发布页](https://github.com/machaoxin0407/inkdown/releases/tag/v1.0.0-rc.1) 下载安装包或免安装 ZIP。本地打包输出目录为 `release/native/`。安装版和免安装版共享原生用户配置，均可与墨页 0.5 并存。免安装版请完整解压，保留 `inkdown-native.exe` 和 `inkdown-typeset.exe` 的相对位置。未默认替换系统的 Markdown 打开程序，未自动转换旧库。

先用 `Ctrl+O` 打开文档，或按 `Ctrl+Shift+O` 选择文件夹。用 `Ctrl+1`、`Ctrl+2`、`Ctrl+3` 切换阅读、编辑、分栏。编辑状态下可以通过 `Ctrl+H` 查找替换。库内笔记自动保存，普通文件手动保存。界面内的「笔记本 → ⋯」提供迁移、备份、恢复与导出。

![深色模式](verification/books-dark.png)

## 架构

界面参考 [Argus 的视图分层](https://github.com/Ray-lea/Argus/blob/44461ebd2980238940e4406cdfa9691e69db6ed2/docs/architecture/frontend.md) 与[主题参数](https://github.com/Ray-lea/Argus/blob/44461ebd2980238940e4406cdfa9691e69db6ed2/resources/theme.json)。沿用 13 px 控件字体、48 px 标题区、16 × 3 px 选中指示、浅深两套强调色与半透明面板。第二行把资料类型、显示模式和文档操作分组。墨页保留笔记层级、可调分栏、状态栏和窄窗抽屉。

| 目录 | 责任 |
|---|---|
| [files](files/src/lib.rs) | 新旧程序共用的 UTF-8、BOM、换行、磁盘指纹、原子保存、路径限制与无覆盖重命名 |
| [markdown](markdown/src/lib.rs) | 基于 pulldown-cmark 的分块模型、源码定位、查找和链接解析。原始 HTML 按文字显示 |
| [core](core/src/lib.rs) | 笔记库元数据、历史、操作恢复、迁移、全文索引、文件监听、会话与草稿。没有窗口依赖 |
| [desktop](desktop/src/main.rs) | GPUI 0.3、GPUI Component 1.1、GPUI Base、原生窗口和可见区域绘制。导航、命令、文档、数据与排版分别维护 |
| [typeset](typeset/src/main.rs) | MiTeX 数学转换、Mermaid Rust 渲染、SVG 校验、Typst 排版和 PDF 生成。预览与保存使用同一份 PDF |
| [phase1](phase1/README.md) | 独立的早期验证与 0.5.0 基线，保留历史结果，不参与候选版打包 |

解析和搜索带有文档版本或请求编号。切换标签时可取消旧的解析任务。显示时只为可见块及附近内容排版。图片按需读取，普通文档只允许访问文档目录或它所在的已打开工作区。活动 SVG、远程图片和任意 Typst 源码不作为可执行输入。排版子进程受 Windows Job 限制，图形处理限时 25 秒，PDF 限时 120 秒，每个子进程限制 1 GiB。遇到不支持的语法会给出提示，支持程度见[验收记录](verification/RESULTS.md)。

## 构建与检查

在项目根目录使用 PowerShell 7。需要 Rust 1.101.0、MSVC x64 和包含 `fxc.exe` 的 Windows SDK。本仓库有 `.tools/cargo/bin/cargo.exe` 时优先使用仓库工具链。脚本结束后恢复原来的终端环境。首次构建需要准备 Rust 工具链与锁定的 crate，之后可加 `-Offline`。

```powershell
./scripts/native.ps1 -Mode Dev
./scripts/native.ps1 -Mode Build
./scripts/native.ps1 -Mode Run -SkipBuild
./scripts/native.ps1 -Mode Test
./scripts/native.ps1 -Mode Check
./scripts/native.ps1 -Mode Verify
./scripts/native.ps1 -Mode Bench
./scripts/native.ps1 -Mode Package
```

- `Dev` 编译并启动调试版。`Build` 只构建发布版。产物在 `artifacts/native-static/x86_64-pc-windows-msvc/release/`。
- `Test` 执行工作区测试。`Check` 运行 Rust 格式检查与所有目标的严格 Clippy 检查。`Verify` 在隔离的配置目录启动测试窗口，包含布局、快捷键、文件拖放、草稿、重启、真实窗口消息、自动保存、目录替换与重连和 PDF 验证。
- `Bench` 测量多种文件大小的打开、输入、滚动和检索。可用 `-Fixture` 指定 0.5 基线测试生成的 `notes` 目录。未指定时会在构建目录生成同结构的 1 万份测试文件。
- `Verify`、`Bench` 和 `Package` 使用 Python 3.11 或更新版。测试依赖为 `pywin32 psutil Pillow pymupdf pypdf pefile`。打包还需要 NSIS 3。检测到 `7z.exe` 时会从本次生成的安装包提取卸载程序，在未注册的临时副本上验证文件保留。可用环境变量 `MAKENSIS` 指定 NSIS 编译器。构建发布版时重新映射编译器写入的源文件路径。打包脚本检查本机路径残留、PE 导入、许可证、ZIP 完整性和安装器解包内容，再用解出的程序运行回归。它没有联网发布步骤。
- `Package` 输出独立的安装包、免安装 ZIP、SHA-256 清单与 [Windows 验收脚本](../scripts/verify-native-windows.ps1)。安装器交互模式按用户安装。`/S /PORTABLE` 只解包。仅在专门的安装测试环境使用 `/S /INTEGRATE` 检查注册及卸载。
- `Ime` 是人工验收入口。测试窗口先插入表情与空格，请用微软拼音输入 `zhongwen`，确认候选窗位置后选中「中文」，再输入 `nihao` 并按 Escape 取消。此项依赖实际键盘焦点和人工观察。
- 自检必须同时具备 `--inkdown-self-test`、指定的测试场景、独立配置目录及 `test-profile` 标记。正常双击不会运行测试场景。自检默认写到 `artifacts/native/`，可用 `INKDOWN_NATIVE_DATA` 为独立试用指定另一份配置目录。

## 切换条件

候选版经过本机 Windows 10 测试。正式替换前仍需完成未安装 WebView2 的离线 Windows 10/11 验证、真实输入法候选窗检查和重启后的启动测量。原有 0.5 源码、发布文件及用户数据保留。先核对新库副本，再决定是否切换。
