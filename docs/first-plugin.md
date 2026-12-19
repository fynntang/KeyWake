# 做一个点击计数器

[文档导航](README.md) · 简体中文 | [English](first-plugin.en.md)

用轻唤自带的模板做一个按钮，每点一次，数字加一。然后把它改成每次加二。全程在自己的电脑上运行，无需克隆仓库或提交审核。

## 1. 准备工具

- 从[发行页](https://github.com/fynntang/KeyWake/releases)下载与你的电脑匹配的 **Portable** 版并解压。先确认轻唤能正常打开。
- 安装[稳定版 Rust](https://rustup.rs/)，在终端运行 `cargo --version` 和 `rustc -vV`。其中 `host` 应与便携包文件名里的目标一致。首次编译需要联网下载依赖。
- **Windows** 安装 Visual Studio Build Tools，选择“使用 C++ 的桌面开发”，包含 MSVC 和 Windows SDK。
- **macOS** 安装并打开一次 Xcode，确认 `xcrun metal --version` 可用。若缺少 Metal 工具链，可在 Xcode 的组件设置里安装。

## 2. 生成项目

只运行自己系统的命令。以下示例会在个人主目录新建 `keywake-lab`。已有同名目录时先换个名字，遇到报错先停下来。

**Windows** 在解压后能看到 `KeyWake.exe` 的文件夹打开 PowerShell。

```powershell
$kw = (Resolve-Path .\KeyWake.exe).Path
New-Item -ItemType Directory -Path "$HOME\keywake-lab" -ErrorAction Stop | Set-Location
& $kw plugin new my-tool | Out-Host
if ($LASTEXITCODE -ne 0) { throw "plugin new failed" }
Set-Location .\my-tool
```

**macOS** 在终端进入能看到 `KeyWake.app` 的文件夹。若已将应用放进“应用程序”，先运行 `cd /Applications`。

```sh
kw="$PWD/KeyWake.app/Contents/MacOS/KeyWake"
mkdir "$HOME/keywake-lab" && cd "$HOME/keywake-lab" &&
  "$kw" plugin new my-tool && cd my-tool
```

现在应位于 `keywake-lab/my-tool`，能看到 `Cargo.toml`、`plugin.json` 和 `src/main.rs`。SDK 在 `vendor/keywake`，移动工程时请一并保留。

## 3. 编译并准备运行目录

在刚才的终端继续。第一次编译让 Cargo 更新模板的锁文件，先别加 `--locked`。

**Windows · PowerShell**

```powershell
cargo build --release --target-dir target
if ($LASTEXITCODE -ne 0) { throw "Build failed" }
$run = '.\target\run\my-tool'
New-Item -ItemType Directory -Force -Path $run | Out-Null
Copy-Item .\plugin.json, .\target\release\my-tool.exe -Destination $run
Copy-Item .\assets, .\locales -Destination $run -Recurse -Force
```

**macOS · Terminal**

```sh
cargo build --release --target-dir target &&
  mkdir -p target/run/my-tool &&
  cp -R plugin.json assets locales target/release/my-tool target/run/my-tool/ &&
  chmod +x target/run/my-tool/my-tool
```

打开 `target/run/my-tool`，确认里面有 `plugin.json`、`assets`、`locales` 和程序。程序在 Windows 叫 `my-tool.exe`，在 Mac 叫 `my-tool`。

## 4. 在轻唤里试用

1. 打开轻唤，搜索“插件市场”。打开右上角的**开发者模式**，阅读提示后点**确认启用**。原生插件可使用你的账户权限，请只加载可信的程序。
2. 点**加载未打包的插件**，选择刚才的 **`target/run/my-tool` 文件夹**。如果旧版终端提示复制到 `plugins/local`，忽略这条提示。
3. 回到轻唤搜索框，输入 `my-tool`，按回车。看到“你好，轻唤！”后点两次，计数应从 0 变为 2。

## 5. 改成每次加二

1. 在“设置 → 已安装插件”找到“你好轻唤”，点**结束运行**。关闭窗口可能只会隐藏插件。
2. 在 `src/main.rs` 把 `this.0 += 1;` 改成 `this.0 += 2;`，保存。保留下一行 `cx.notify();`，它会通知窗口重绘。
3. 在同一个工程目录重跑第 3 步。在轻唤搜索框按 **F5**，也可以在已安装插件页点**重扫插件和应用**。重新打开，点两次应看到 **4**。

搜不到时检查是否选到了含程序的那层文件夹、开发者模式是否开启，以及程序与轻唤的架构是否一致。仍然每次加一时，确认旧进程已退出，且复制的是本次构建的程序。

下一步可修改 `plugin.json` 里的名称和关键词，换上自己的 `assets/icon.png`（256×256 静态 PNG，支持透明，最大 1 MiB）。[窗口、数据和打包](sdk.md) · [申请权限](permissions.md) · [提交插件](submission.md)
