# 网站、发行与回滚

仓库：https://github.com/machaoxin0407/inkdown

网站：http://150.158.39.166/inkdown/ （HTTP；GitHub Releases 为 HTTPS 备用下载）

## 网站发布

修改 `website/`，提交并推送到 `main`；GitHub Actions 的 **Deploy download website** 自动执行。也可在 Actions 页面点击 Run workflow。修改部署脚本同样触发部署；普通桌面源码提交不触发网站发布。

主下载入口固定为工作流 `NATIVE_TAG` 指定的原生候选版，当前是 `v1.0.0-rc.1`。稳定版入口读取 GitHub 最新正式版，当前是 `v0.5.0`。工作流分别下载完整的两套资产，核对发布状态和 SHA-256。原生版清单还须与仓库 `native/verification/SHA256SUMS.txt` 一致。生成的 `release.json` 在顶层描述主下载版本，在 `stable` 字段保留稳定版信息。两个版本都使用 `downloads/<标签>/` 独立路径。核验通过后上传网站并原子切换，随后比对线上首页和版本信息。构建步骤只用 Node.js 内置模块，不需要 npm install。网页运行时只读取本站的 `release.json`，不调用 GitHub API。加载失败、版本不符或 JavaScript 未启用时，下载入口链接到各自的 GitHub 发布页。

上传使用 rsync 校验内容并复用服务器当前版本中未变化的文件，避免每次改网页都重传安装包。服务器需要 Python 3、rsync 和 tar；最终仍验证完整文件清单与 SHA-256，校验通过后才切换 current。

GitHub `production` 环境需要：Secrets `DEPLOY_KEY`、`DEPLOY_KNOWN_HOSTS`；Variables `DEPLOY_HOST`、`DEPLOY_USER`。部署账号没有 sudo；密钥不存入仓库。known_hosts 必须来自经验证的服务器主机密钥，不在每次部署时盲目接受扫描结果。

服务器复用 Caddy；`/inkdown/*` 映射至 `/srv/inkdown/current`，去掉 URL 前缀。`/inkdown` 跳转到末尾带斜线的路径，其他 IP 请求保留原有跳转。配置变更先 `caddy validate` 再 reload。

## 原生候选版的 GitHub 预发布

原生版单独使用 `native/Cargo.toml` 的版本号，旧版 Tauri 和 npm 仍为 0.5.0。原生版的[构建、测试和打包](native/README.md)在 Windows x64 上完成。将 `release/native/` 中匹配版本的安装包、免安装 ZIP、SHA-256 清单及 `verify-native-windows.ps1` 作为 GitHub 预发布附件。免安装包内的两个 EXE 必须放在一起。

从已验证的提交创建 `v1.0.0-rc.1` 这类标签，创建预发布草稿并核对上传后的大小和 SHA-256。发布时保留 `prerelease` 标识并关闭 `latest`。发布预览版本身不会触发站点切换。选择下一候选版时，需要同时更新工作流的 `NATIVE_TAG`、原生版校验清单和展示截图，验证后推送到 `main`。不要覆盖已经发布的稳定版文件。

## 旧版 Tauri 正式发行

1. 更新 package.json、package-lock.json、Cargo.toml、Cargo.lock、tauri.conf.json 的一致版本和发行说明。
2. Windows 上执行 `npm ci`、`npm test`、`npm run package`，运行桌面回归。依赖变化时更新第三方许可，再打包。
3. 执行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/collect-release.ps1`。发布资产必须包含 `Inkdown_VERSION_x64-setup.exe`、`Inkdown_VERSION_x64-standalone.zip`、`Inkdown.exe`、`LICENSE`、`THIRD_PARTY_NOTICES.txt` 和 `SHA256SUMS.txt`。校验文件需覆盖前五个文件；仅上传当前版本资产。
4. 提交源码并推送，创建匹配的 `vVERSION` 标签，使用 GitHub Releases 创建草稿，上传六个资产并写明发行说明，然后发布为正式版。不要在已发布的版本上替换文件，修正应发布新版本。
5. `release.published` 触发网站同步。若使用 Actions 的默认 GITHUB_TOKEN 创建 Release，GitHub 不会为此再触发普通工作流，需显式调用网站 workflow_dispatch；人工发布或通过 gh 发布可触发。

首次 v0.1.1 使用现有已验证二进制；免安装包增加开源许可和更新后的文档。后续桌面安装器仍需按此流程在 Windows 构建；不包含自动打包流水线或客户端自动更新。

## 本地检查网站

```powershell
$repo = 'machaoxin0407/inkdown'
$native = 'v1.0.0-rc.1'
$root = Join-Path 'artifacts' ('site-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path "$root/native","$root/stable" | Out-Null
gh release view $native --repo $repo --json tagName,publishedAt,isDraft,isPrerelease | Set-Content -Encoding utf8 "$root/native.json"
gh release view --repo $repo --json tagName,publishedAt,isDraft,isPrerelease | Set-Content -Encoding utf8 "$root/stable.json"
$stable = (Get-Content "$root/stable.json" -Raw | ConvertFrom-Json).tagName
gh release download $native --repo $repo --dir "$root/native"
gh release download $stable --repo $repo --dir "$root/stable"
node --test tests/test-website-build.mjs
node scripts/build-website.mjs "$root/native" "$root/native.json" "$root/stable" "$root/stable.json" "$root/site"
node scripts/check-website.mjs "$root/site"
```

生成目录必须不存在；重复测试时使用新的输出目录。`check-website.mjs` 使用本机 Chrome，启动临时 HTTP 服务并检查页面，不需要改变服务器。上线后用 `node scripts/check-website.mjs "$root/site" http://150.158.39.166/inkdown/`。该命令用 Chrome 验证本地构建的页面行为，另用 Node.js 读取公开清单，对比线上首页、脚本、图片及两套下载文件的 SHA-256。两项检查分开报告。

现有官网使用 HTTP。部分浏览器会自动改用 HTTPS，当前 IP 地址的证书可能无法通过验证。请保留浏览器安全设置，遇到此情况可使用 [GitHub HTTPS 备用下载](https://github.com/machaoxin0407/inkdown/releases/tag/v1.0.0-rc.1)。公开文件比对无法验证用户浏览器的证书信任状态。

部署脚本的原子链接切换测试在 Linux 上运行：`python3 -m unittest discover -s tests -p test_website_deploy.py`。普通 Windows 账号可能没有创建符号链接的权限，不能直接完成这项服务器专用测试。

## 日志、失败与回滚

- Actions：https://github.com/machaoxin0407/inkdown/actions/workflows/deploy-website.yml 。日志记录具体失败步骤，不打印私钥。站点部署失败时，已有 current 不变。
- 上传长时间没有输出时，可手动运行 **Diagnose download deployment**。它使用同一部署环境，只读检查 current、磁盘空间、部署账号进程和相隔 15 秒的 incoming 大小，并将 GitHub 下载测速内容丢弃到 `/dev/null`；不修改服务器上的发行文件，也不自动重启或取消部署。持续增长表示传输仍在进行，可避免误判为卡死。
- 服务器：`/srv/inkdown/releases/` 保存最近三个成功部署，`current` 指向在线版本。incoming 是传输暂存区；失败上传可由部署账号清理。Caddy 服务日志用 `sudo journalctl -u caddy` 查看。
- 回滚：SSH 登录部署账号，先执行 `readlink -f /srv/inkdown/current` 与 `ls -lt /srv/inkdown/releases`，选择已验证的旧目录。执行 `ln -s /srv/inkdown/releases/所选目录 /srv/inkdown/rollback-link`，再执行 `mv -Tf /srv/inkdown/rollback-link /srv/inkdown/current`。目录名必须从列表中选择；切换后检查网页和下载。无需重启 Caddy。下一次自动部署会再次切到新版本。
- 完整性校验测试覆盖篡改文件、路径穿越和保留版本数；上线时额外对真实服务器执行一次失败包测试，确认 current 不变。

## 首次上线验收（2026-09-17）

- 公开仓库及 MIT 许可可匿名访问；GitHub 安装包可匿名下载。
- 网站在 1440、768、375 像素宽度下无横向溢出，图片、锚点、键盘入口及版本信息失败时的备用下载通过检查；真实 Caddy CSP 下页面无脚本错误。
- 服务器全部六个发布资产与本地发布文件逐字节及 SHA-256 一致，GitHub 安装包同样一致。
- [首次成功的自动部署](https://github.com/machaoxin0407/inkdown/actions/runs/35224428380)已将 current 切换到 `gh-35224428380-1`。损坏包随后被拒绝，current 保持不变；保留三个版本和路径穿越拒绝的 Linux 测试通过。
- 现有域名网站仍返回 200，IP 根地址保留原跳转；`/inkdown` 正确跳转至 `/inkdown/`。
- 应用 11 项 TypeScript 单元测试通过，类型检查 0 错误、0 警告。软件包使用此前已完成桌面验证的 v0.1.1 二进制。
