# {id} · 轻唤插件

这个独立 Rust 工程使用随附的 `vendor/keywake/sdk` 和固定版本的 GPUI Kit。可以把整个工程移到另一台电脑。首次构建需要 Rust 稳定版、Windows C++ 构建工具及正常的 Cargo 依赖源或缓存。SDK 源码保留 Apache-2.0 许可证。

## 在当前目录编译

```powershell
cargo build --release --target-dir target
```

第一次构建会精简随附的 Cargo.lock。后续构建可加 `--locked`。本地独立调试时，在 PowerShell 里临时指定语言包目录。

```powershell
$before = $env:KEYWAKE_LOCALES_DIR
try {
    $env:KEYWAKE_LOCALES_DIR = (Resolve-Path .\locales).Path
    & ".\target\release\{id}.exe"
} finally {
    $env:KEYWAKE_LOCALES_DIR = $before
}
```

## 安装到轻唤

将下面第一行改为 KeyWake.exe 所在的文件夹。在本工程目录运行。示例使用本机发布者 `local`，仓库名和插件 ID 都用 `{id}`。以后发布到自己的仓库时，可把 `local/{id}` 改成实际的小写发布者和仓库名。请只安装自己信任的本地程序。

```powershell
$app = 'C:\Apps\KeyWake-Official'
# 在设置 → 插件市场 → 开发者模式中核实风险并确认启用。只运行自己信任的原生程序。
$dest = Join-Path $app 'dev-plugins/local/{id}/{id}'
if (!(Test-Path -LiteralPath (Join-Path $app 'KeyWake.exe'))) { throw '请先填写实际的轻唤目录' }
if (Test-Path -LiteralPath $dest) { throw '该插件目录已存在，请先核对并备份' }
New-Item -ItemType Directory -Path $dest -ErrorAction Stop | Out-Null
Copy-Item -LiteralPath '.\plugin.json', '.\target\release\{id}.exe' -Destination $dest
Copy-Item -LiteralPath '.\locales' -Destination $dest -Recurse
Copy-Item -LiteralPath '.\assets' -Destination $dest -Recurse
```

在搜索框中按 F5，输入 `{id}` 并回车。点击示例按钮增加计数，按 Ctrl+D 分离。修改 `src/main.rs` 编写自己的功能，改 `plugin.json` 中的名称与关键词，保持目录名和 id 一致，保留 `system` 为 false。

手动安装时，`plugin.json` 可以声明 `"platforms": ["x86_64-pc-windows-msvc"]`。平台取轻唤进程的操作系统和处理器架构，如 `x86_64-pc-windows-msvc`、`aarch64-apple-darwin` 或 `x86_64-unknown-linux-gnu`。即使省略此字段，轻唤也会检查实际的程序格式和架构。不兼容时不会运行，请按 **F5** 后查看扫描提示并更换匹配的程序。

界面文案放在 `locales/zh.json` 与 `locales/en.json`，由 `keywake_sdk::messages().text("title")` 读取。在设置页切换语言和主题后应保留计数。通过 `keywake_sdk::paths()` 获取当前插件的数据、配置和缓存目录。按上面的路径安装后，托管运行时默认数据目录为 `data/dev-plugins/dev-local/{id}/{id}/`。变更发布者或仓库名将使用另一份数据目录。原生程序拥有当前用户权限。

调试新版时先关掉本插件的所有实例，重新构建并更新插件目录中的程序、清单及资源，按 F5 重新扫描。无需修改主程序工作区。

开发目录由作者维护，停用不删除文件。正式上架需向 KeyWake 仓库提交审核记录，逐目标列出版本、平台、ZIP 位置和包、程序、清单各自的 SHA-256。审核合并并重新构建官方市场后才可安装。

## 自定义图标

只需一张 **256×256 像素的静态 PNG**，不超过 1 MiB。保留透明和半透明像素，至少要有一个可见像素。在 `plugin.json` 中使用 `"icon": "assets/icon.png"`。文件路径相对插件目录，安装时带上 `assets/`。更换图标后重新复制并按 **F5**。首页、搜索和预览显示 36 逻辑像素，已安装 34，市场 42，详情 40，附着标题栏 22，分离标题栏 28。

## 发布前填写开发者信息

本机开发可以暂时留空 `author` 和 `feedback.page`。发布到市场前，请在 `plugin.json` 和市场条目填写相同的作者 `author`、版本 `version` 和反馈页面 `feedback.page`。如提供接收 JSON v1 的接口，可再加 `feedback.endpoint`。两种地址都使用公开 HTTPS，不带凭据、查询参数或片段。只提供网页时，用户可复制报告后在网页提交。

在两处同步更新 `releases`。最新版本排在最前，每条包含 `version`、可选的 `date`、中英文更新说明 `changes.zh` 和 `changes.en`。索引中可用 `packages[].bytes` 标出最终 ZIP 的字节数。

## Quick start

Run `cargo build --release --target-dir target` in this project. Set `$app` in the installation example to the directory containing `KeyWake.exe`. The script copies the executable, `plugin.json`, `assets/` and both locales into `dev-plugins/local/{id}/{id}/`. Enable Developer mode in Plugin Market after reviewing the risks. To use another local build folder named {id}, choose Load unpacked plugin. Pack plugin exports only the manifest, native binary, standard icon and declared Chinese/English resources to a new ZIP. Press **F5** in Search and enter `{id}`. Click the counter, then press **Ctrl+D** to detach it. For a public repository, replace the first two path components after `dev-plugins/` with its lowercase owner and repository name. Use `keywake_sdk::paths()` for storage. A different owner or repository gives the plugin a different data directory.

Supply one static **256×256 PNG** at `assets/icon.png`, up to 1 MiB. Transparency is preserved. Include at least one visible pixel. The home screen, search and preview use 36 logical pixels, installed plugins use 34, the market uses 42 and details use 40. Attached and detached title bars use 22 and 28 respectively.

The manifest may declare `"platforms": ["x86_64-pc-windows-msvc"]` for a manually installed build. KeyWake always checks the executable against the launcher's operating system and CPU architecture. Check the scan warning if a binary is incompatible.

Development files remain yours to manage. Submit the ZIP, executable and manifest hashes for each target to the KeyWake repository for review before distribution.

Before publishing, fill in `author`, `version` and `feedback.page` in both the manifest and the market listing. An optional `feedback.endpoint` can receive a JSON v1 report. Both URLs must use public HTTPS without credentials, queries or fragments. List `releases` newest first with a version, optional date and localized changes. Set `packages[].bytes` to the final ZIP size when available.


## 窗口

默认附着并允许分离。清单中可加 `"window":{"mode":"standalone"}` 仅独立运行，或用 `"window":{"mode":"attachable","default_detached":true}` 默认独立并允许用户选择。附着搜索另加 `"header_search":{"zh":"搜索条目","en":"Search entries"}`，使用 keywake_sdk::run_searchable，按 SearchEvent::Set、Submit、Detached 处理查询和分离，只有 header_active() 时隐藏自己的搜索框。


窗口尺寸可分别用 `window.attached` 和 `window.detached` 指定，值例如 `{"width":790,"height":530}`，为包含标题栏的逻辑像素。详见“第一个插件”指南。
