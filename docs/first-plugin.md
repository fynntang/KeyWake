# 你的第一个轻唤插件

在试用包中打开 PowerShell，运行 `.\KeyWake.exe plugin new my-tool`。轻唤会在**当前工作目录**生成 `my-tool/`。项目自带 SDK 源码，可单独复制、开发和构建，无需克隆轻唤主仓库，也无需从 crates.io 安装 KeyWake SDK。

新项目默认零权限。需要按功能询问、检查结果和监听撤销时，见[授权清单和可运行示例](permissions.md)。隐私相关功能只有收到明确的 Allowed 才能执行。

## 1. 用一条命令创建项目

Windows 图形程序有时会让 PowerShell 提前返回。下面用 `Out-Host` 等待命令结束并显示输出。在 `KeyWake.exe` 所在目录运行一次即可。

```powershell
.\KeyWake.exe plugin new my-tool | Out-Host
if ($LASTEXITCODE -ne 0) { throw "创建插件失败，退出码 $LASTEXITCODE" }
```

查看帮助可运行 `.\KeyWake.exe --help | Out-Host`。如果要把源码放到其他目录，先切换到目标父目录，再用 `&` 加上 `KeyWake.exe` 的完整路径运行同一条命令。项目目录可以是新目录或空目录。ID 需以小写英文字母开头，最多 64 个字符，可用小写英文字母、数字、短横线和下划线，避开 Windows 设备名。

在自动化脚本中，也可用下面的写法等待并获取退出码。两种创建方式任选一种。

```powershell
$process = Start-Process -FilePath .\KeyWake.exe -ArgumentList 'plugin', 'new', 'my-tool' -WorkingDirectory $PWD.Path -WindowStyle Hidden -Wait -PassThru
$process.ExitCode
```

退出码 0 表示成功，1 表示目标已占用或写入失败，2 表示命令或 ID 有误。项目的插件 ID 为 `my-tool`，Windows 构建产物是 `my-tool.exe`，显示名称沿用“你好轻唤”。装好后可以按 ID 搜索，稍后再修改清单和文案。

```text
my-tool/
    Cargo.toml
    Cargo.lock
    src/main.rs
    plugin.json
    assets/icon.png
    locales/zh.json
    locales/en.json
    README.md
    LICENSE
    .gitignore
    vendor/keywake/
```

**SDK 和版本。** `Cargo.toml` 使用相对路径引用 `vendor/keywake/` 中随试用版提供的 SDK 及其配套源码。移动或提交工程时保留整个目录。当前 SDK 尚未单独发布，请保留所用的源码版本。升级时可用新版轻唤在另一个目录生成示例，对照更新 SDK、GPUI Kit 和清单的 `protocol`，避免覆盖自己的代码。

[PowerShell 脚本](../examples/standalone/new-plugin.ps1) 也可以创建源码工程。可用 `-KeyWakePath` 指向仓库下的 `target/KeyWake-Local/KeyWake.exe`。目标目录名需与插件 ID 一致。

## 2. 运行示例并装到轻唤

Windows 构建需要支持 Rust 2024 的稳定版 Rust 和 Visual Studio C++ 构建工具（含 Windows SDK）。首次构建可能需要下载第三方依赖。项目带有一份 SDK 的 `Cargo.lock`，**第一次构建请省略 `--locked`**，让 Cargo 裁剪无关依赖并加入新包。之后将独立项目的锁文件纳入版本控制，常规构建可使用 `--locked`。

下面假定当前目录仍是试用包目录，且 `my-tool` 位于其中。若工程和轻唤分开放置，分别将 `$app` 和 `$project` 改为对应的绝对路径。

```powershell
$app = $PWD.Path
$project = Join-Path $PWD 'my-tool'
$previous = $env:KEYWAKE_LOCALES_DIR
try {
    $env:KEYWAKE_LOCALES_DIR = (Resolve-Path -LiteralPath "$project\locales").ProviderPath
    cargo run --release --manifest-path "$project\Cargo.toml" --target-dir "$project\target"
} finally {
    $env:KEYWAKE_LOCALES_DIR = $previous
}
```

点击计数按钮，再点右上角的 × 退出。独立调试时，`KEYWAKE_LOCALES_DIR` 指向语言包绝对路径。也可以把 `plugin.json`、`assets/` 和 `locales/` 复制到 `$project\target\release`，直接运行其中的 `my-tool.exe`。

**只安装可信插件。** 原生插件拥有当前用户的系统权限。安装前请核对来源、清单和程序。在设置 → 插件市场 → 开发者模式中核对风险并确认启用。开发模式默认关闭，请只放可信程序。

- **加载未打包的插件** 直接选取名为 `my-tool` 的本机运行目录，根部应有 `plugin.json` 和已编译的 `my-tool.exe`（Windows）。开发身份为 `dev--path/<规范目录路径的 SHA-256>/my-tool`，移动目录会得到新的开发身份。按 F5 重读构建产物。停用后保留关联，重新启用会重读。移除关联不会删除目录或数据。
- **打包插件** 选择同样结构的本机目录，再指定尚不存在的 ZIP 文件。当前支持 SDK 标准布局，只收录 `plugin.json`、与 ID 同名的当前平台程序、声明的 `assets/icon.png` 及语言目录中的已声明 `locales/zh.json`、`locales/en.json`。不要把密钥或个人数据写入这些文件。自定义附加资源需另行按审核规范打包。不会运行构建脚本、安装、上传或授予市场资格。
- 若更喜欢固定目录，也可以用下面的脚本。两种方式任选其一。

```powershell
$dest = Join-Path $app 'dev-plugins/local/my-tool/my-tool'
if (Test-Path -LiteralPath $dest) { throw '该插件目录已存在，请先核对并备份' }
New-Item -ItemType Directory -Path $dest -ErrorAction Stop | Out-Null
Copy-Item -LiteralPath "$project\plugin.json", "$project\target\release\my-tool.exe" -Destination $dest
Copy-Item -LiteralPath "$project\locales" -Destination $dest -Recurse -Force
if (Test-Path -LiteralPath "$project\assets" -PathType Container) {
    Copy-Item -LiteralPath "$project\assets" -Destination $dest -Recurse -Force
}
```

示例只需以下运行文件，`vendor/` 和 Cargo 工程留在开发目录。其他插件如需图片、字典等文件，可放在 `assets/` 中随插件安装。

```text
dev-plugins/local/my-tool/my-tool/
    plugin.json
    my-tool.exe
    assets/icon.png
    locales/zh.json
    locales/en.json
```

1. 在轻唤搜索框按 **F5**，或按 **Ctrl+,** 打开设置，在“已安装插件”列表点“重新扫描”。搜索 `my-tool` 并回车，点击几次计数按钮。
2. 点向外箭头或按 **Ctrl+D**（macOS 用 **⌘D**）分离，检查计数是否保持。
3. 更新插件前先从“已安装插件”中结束对应进程。关闭窗口可能只会隐藏它。运行 `cargo build --locked --release --manifest-path "$project\Cargo.toml" --target-dir "$project\target"`，备份旧文件，只重复上面的复制步骤并按 F5。改动依赖后先去掉 `--locked` 更新锁文件。
4. 开发目录由作者管理，不提供一键卸载。要测试全新的状态，换一个开发仓库名或使用空白测试目录。日常调试更新运行文件并按 **F5**。

本地调试目录为 `dev-plugins/<owner>/<repo>/<id>/`，开发发布者最多 76 字符，运行身份自动加 `dev-` 前缀，例如 `dev-local/my-tool/my-tool`。其配置、数据和授权与正式身份隔离。停用前先结束运行，文件由作者自行管理。清单的 `id` 只写最后一段。

### 本地开发时的平台检查

本机复制的 `plugin.json` 可用 `"platforms": ["x86_64-pc-windows-msvc"]` 声明 Windows x64。标识使用轻唤当前进程的操作系统和 CPU 架构，例如 `i686-pc-windows-msvc` 对应 32 位 Windows 进程，另有 `aarch64-apple-darwin`、`x86_64-unknown-linux-gnu`。请按实际构建目标填写。即使省略此字段，轻唤也会检查程序格式和当前架构。若平台不匹配或程序无效，扫描会提示问题，程序不会运行。请换成匹配的可执行文件，再按 **F5**。市场索引另外要求 `platforms` 和对应的 `packages[].target`。

## 3. 换成自己的功能

1. 编辑独立项目中的 `plugin.json`。保留 `system: false`。ID 与安装目录名必须一致，避开 `con`、`nul`、`com1` 等 Windows 设备名。程序名不带路径或扩展名。扫描会拒绝把目录、清单或程序重定向到别处的链接。
2. 在 `languages` 中声明支持的界面语言，例如 `["zh", "en"]`。旧清单若未声明，轻唤从 `name` 的语言键推断。用相应语言填写 `name`、`description`、`commands` 和 `keywords`。设置的应用页展示当前语言的指令。缺少文案时尝试另一种语言，缺少指令时使用名称。搜索同时匹配 ID、各语言名称、指令与关键词。
3. 修改 `src/main.rs` 和 `locales/`。把数据放在视图字段中，更新后调用 `cx.notify()`。使用 `keywake_sdk::run_localized` 依次传入标题函数、视图构造函数、恢复焦点的函数、语言或主题改变时的回调。只在构造时创建编辑器，恢复焦点和切换语言时沿用现有控件，保留选区与撤销记录。
4. 按第 2 节重新构建和扫描。若找不到插件，查看“设置 → 应用”中的扫描错误，再核对目录、ID、来源标记、程序名和协议版本。

### 开发者、版本和反馈

新工程的 `author` 和 `feedback.page` 由你填写。本地开发时可以留空。发布到市场前在 `plugin.json` 和索引条目中填写并保持一致。下面的地址仅作示例，请换成你自己的公开 HTTPS 地址。

```json
{
  "author": "Example Tools",
  "version": "0.1.0",
  "feedback": {
    "page": "https://tools.example.org/issues"
  },
  "releases": [
    {
      "version": "0.1.0",
      "date": "2026-01-02",
      "changes": { "zh": "支持点击计数", "en": "Added a click counter" }
    }
  ]
}
```

`releases` 按最新版本在前排列，`date` 可省略。`changes` 使用中英文文案。维护自己的反馈接口时，可在 `feedback` 里增加 `endpoint`。两个地址都不能带凭据、查询参数或片段，也不能指向私网。没有接口时，用户可复制报告并打开网页自行提交。详见[市场反馈协议](market.md#反馈与更新记录)。

### 自定义插件图标

在 Windows 上，SDK 将同一张通过校验的 PNG 用作标题栏图案和原生窗口的大小图标，独立打开和分离都生效。无需另交 ICO。更新已运行窗口的原生图标需要退出该插件后重新打开。内置图标名或无效文件保留 Windows 的默认图标。

准备**一张 256×256 像素的静态 PNG**，大小不超过 1 MiB。透明和半透明像素会保留，至少要有一个可见像素。将文件放在 `assets/icon.png`，在 `plugin.json` 中填写 `"icon": "assets/icon.png"`。路径相对清单目录，请使用真实文件，避开链接、目录联接、上级路径和网络地址。替换文件后重新复制 `assets/` 并按 **F5**。无效图标回退为通用图案。

轻唤按显示缩放比例渲染同一张图，无需准备多套文件。以下尺寸单位为逻辑像素。

| 首页、搜索和预览 | 已安装 | 插件市场 | 插件详情 | 附着标题栏 | 分离标题栏 |
| --- | --- | --- | --- | --- | --- |
| 36 | 34 | 42 | 40 | 22 | 28 |

## 4. 保存插件数据

调用 `keywake_sdk::paths()` 获得 `Option<PluginPaths>`。托管启动时轻唤传入 `KEYWAKE_PLUGIN_DATA_DIR`，值为当前插件的数据目录绝对路径。下列示例假定数据目录仍为程序旁的 `data`。

| 字段 | 示例 | 用途 |
| --- | --- | --- |
| `data` | `data/dev-plugins/dev-local/my-tool/my-tool/` | 需要保留的用户数据 |
| `config` | `data/dev-plugins/dev-local/my-tool/my-tool/config/` | 插件自己的设置 |
| `cache` | `data/dev-plugins/dev-local/my-tool/my-tool/cache/` | 可重新生成的缓存 |

正式插件默认使用 `data/plugins/<owner>/<repo>/<id>/`，例如 TodoList 待办保存在 `data/plugins/fynntang/keywake/todo/`。内置稿纸沿用 `data/scratchpad/`。更改发布者、仓库或插件 ID 会让插件使用另一份数据。

**卸载不可恢复。** 它会清空程序目录，以及当前和设置记录的历次数据根目录下明确属于该插件的数据、配置、缓存、历史和草稿，连同首页固定项、最近使用和插件偏好。重装从初始状态开始。请将工程源码及备份放在上述受管目录之外。插件运行中、数据归属未知、路径重叠或含链接时会阻止卸载。开发插件由作者自行管理，停用不删除。

SDK 只返回路径，写入时按需调用 `std::fs::create_dir_all`。若返回 `None`，请提示路径不可用并保留当前内容。用户更换数据目录后需重启轻唤，原目录内容会保留。

[计算稿纸](../plugins/scratchpad/README.md)用 `paths.data.join("draft.json")` 自动保存当前页，用 `paths.data.join("history.json")` 保存按日更新的记录和独立快照，无需再拼接一次 ID。分离时保留原编辑器、光标和撤销记录。关闭进程后再打开会恢复原文并重新计算，撤销记录只在原进程内有效。Hello 的计数仅保存在内存中。要在自己的插件中恢复状态，请自行实现读取、写入和失败提示。

独立运行且没有上述环境变量时，SDK 在系统用户数据目录下使用 `KeyWake/<可执行文件名去掉后缀>/`。Windows 的基目录为 `%LOCALAPPDATA%`，macOS 为 `~/Library/Application Support`，Linux 优先使用 `$XDG_DATA_HOME`，否则用 `~/.local/share`。调试时可将 `KEYWAKE_PLUGIN_DATA_DIR` 设成专用临时目录的绝对路径。

**分目录不能隔离进程权限。** 插件拥有当前用户权限，能访问用户有权读写的其他文件。仅安装可信程序。

## 5. 按需声明能力

- `background` 允许 Windows 托管窗口隐藏并恢复。新 SDK 还支持在 `capabilities` 中同时声明 `session`，宿主会发送 `Retain(bool)`。启用时独立窗口关闭会回报 `Parked`，下一次用 `Activate` 恢复。用户选择立即结束时，关闭会真正结束运行，请为需要持久化的数据实现保存。显式结束和退出发送 `End`，SDK 在连接结束时回收窗口。旧插件未声明时沿用原有协议能力，独立窗口的后台保留与退出行为取决于其 SDK。
- `arithmetic_preview` 允许用户开启搜索框算式预览。参考 [计算稿纸入口](../plugins/scratchpad/src/main.rs)，先调用 `keywake_sdk::preview::serve`，若返回 `true` 就结束进程。预览不创建窗口，单独接收一条短算式，不会读取当前稿纸的变量或写入历史。变量、跨行续算、数学函数、矩阵、日期等完整用法见[计算功能对照](../plugins/scratchpad/COVERAGE.md)。
- 未实现的能力不必写进 `capabilities`。Hello 没有后台能力，点关闭 会结束计数器。需要保留当前计数时可先分离。

## 6. 通过市场安装和维护

第三方作者按[审核与发布指南](market.md)提交完整身份、版本和各平台的包位置、大小、ZIP / 原生程序 / plugin.json 的 SHA-256。正式包的程序名与 ID 相同，Windows 加 .exe，清单必须为 system: false。审核合并后由维护者生成新的官方快照及绑定摘要的启动器。用户只能通过随包市场安装，无法自行添加来源。审核不授予内置权限，也不能保证第三方原生程序安全。

主程序升级时保留自己的工程、插件、设置和数据。需要更新的随包文件见[插件维护指南](../plugins/README.md)。

## 轻唤主仓库的代码入口

| 职责 | 目录 |
| --- | --- |
| 主窗口、键盘交互和插件切换 | `launcher/src/main.rs` 和 `view.rs` |
| 清单校验、来源和搜索 | `crates/catalog` |
| 官方快照、下载与校验安装 | `crates/market`、`launcher/src/marketplace.rs` |
| 消息与进程管理 | `crates/protocol`、`crates/runtime` |
| 插件入口、共享控件和平台适配 | `sdk`、`crates/ui`、`crates/platform` |
| 界面语言 | `crates/i18n`、各包的 `locales` |
| 独立计算与历史 | `plugins/scratchpad/calc`、`plugins/scratchpad/history` |

## 消息与窗口生命周期

托管入口为 `--keywake-v1 <owner> <icon>`。标准输入输出每行一个 UTF-8 JSON 对象，含换行最多 4096 字节，例如 `{"version":1,"message":"ready"}`。标准输出留给协议，单独调试时可向标准错误写诊断信息。消息定义见 [protocol](../crates/protocol/src/lib.rs)。

| 阶段 | 主程序和插件的约定 |
| --- | --- |
| 启动和显示 | 插件发 `ready`。主程序用 `focus` 显示内容，Windows 插件回送 `running`。托管位置变化发送 `layout`。 |
| 临时隐藏和最小化 | `hide` 隐藏插件窗口。Windows 最小化前发送 `suspend`，插件隐藏窗口并回送 `suspended`。 |
| 后台 | 主程序发送 `{"background":{"quit_if_clean":false}}` 作为消息内容。Windows 插件留在后台时回送 `background`，决定退出时回送 `closed`。 |
| 分离 | `detach` 保留原进程和窗口，解除跟随并回送 `detached`。此后 SDK 仅接收 `configure` 更新，主程序退出不关闭独立窗口。 |
| 关闭 | 分离前收到 `close` 或输入管道关闭，会结束托管会话。插件主动关闭时回送 `closed`。 |

预览入口为 `--keywake-preview-v1`。使用相同的版本封装，`message` 输入为含数字和运算符的算式字符串，输出为单行结果字符串或 `null`。输入上限 512 字节，结果上限 256 字节。进程应答后即退出。超时或消息无效时不显示预览。

## 界面语言和主题

主程序和共享控件的 JSON 资源在编译时嵌入。每个插件按 `plugin.json` 的 `languages` 提供自己的运行时资源。例如声明 `["zh", "en"]` 后，在程序旁的 `locales/zh.json` 和 `locales/en.json` 中维护相同的键，内容使用 UTF-8 JSON 对象。

```json
{
  "title": "计数器",
  "count": "已点击 {n} 次"
}
```

用 `keywake_sdk::messages().text("title")` 读取标题，用 `keywake_sdk::messages().text("count").replace("{n}", &n.to_string())` 填入计数。需要判断界面语言时可调用 `keywake_sdk::Lang::current()`。只改语言包时，结束插件、重新复制 JSON 资源并打开插件即可。若修改了清单，还要按 F5。

启动时读取 `KEYWAKE_LANG` 和 `KEYWAKE_THEME`。主程序用 `configure` 同步主题及语言，SDK 更新窗口后调用本地化回调。在常规中切换中文和英文、浅色和深色，检查文字、图标、按钮和当前计数。托管启动时 SDK 忽略调试用的 `KEYWAKE_LOCALES_DIR`，请把语言包一并装到插件目录。

**平台差异。** `crates/platform` 按编译目标适配快捷键和窗口操作，`crates/ui` 提取原生窗口句柄。Windows 使用两个独立窗口，插件跟随主窗口的客户区。其他平台由 SDK 绘制共用控制栏，分离前将操作交给主程序，分离后自行处理。macOS 和 Linux X11 有快捷键适配，Wayland 不注册全局键。当前托盘、置顶、后台保留和预载仅适用于 Windows。上述 Windows 操作示例不涵盖其他平台的实机表现。


## 窗口方式和标题栏搜索

两项能力均可省略。默认可以附着并通过 Ctrl+D 分离。向 plugin.json 顶层添加以下字段，示例中的搜索文案由插件提供。

```json
{
  "window": { "mode": "attachable", "default_detached": false, "attached": {"width": 1000, "height": 680}, "detached": {"width": 1200, "height": 800} },
  "header_search": { "zh": "搜索任务", "en": "Search tasks" }
}
```

将 default_detached 改为 true，首次打开默认独立，用户在应用设置中可以改回附着。若只能独立，使用如下配置。右下角定位和置顶记忆可单独省略。Windows 使用鼠标所在显示器的工作区，宽高为逻辑像素。

```json
{
  "window": { "mode": "standalone", "placement": "bottom_right", "detached": {"width": 460, "height": 720}, "min_width": 440, "remember_pin": true }
}
```

attached 和 detached 分别是附着和独立窗口的首次尺寸，均为含标题栏的逻辑像素，填写非负整数 width 和 height。独立窗可选 min_width，按逻辑像素指定最小宽度，范围 312 到初始宽度。附着宽度 480–4096，独立宽度 320–4096，高度 220–4096。Windows 按显示器缩放并限制在工作区内。未声明时附着沿用搜索宽度和 420 高，手动分离沿用当前外框。Windows 只在手动拖动边框并完成缩放后保存正常外框宽高。宿主在专属配置目录写 window-attached.json，SDK 写 window-detached.json。记录按完整身份和模式独立，重启优先恢复，损坏时回退清单。分离先用独立偏好，若没有独立偏好且本次刚拖过附着窗则沿用当前外框，否则用独立声明。最大化、最小化、移屏、程序调整及刷新不改变偏好。不保存位置。开发与正式配置分开，正式插件确认卸载后清除。

独立插件直接启动，宿主不先创建附着会话。相同启动器进程内再次调用会激活已有面板，不参与后台预载。使用随本版提供的 SDK。协议 v1 以 owner=0 表示独立启动，窗口报告 detached 后继续接收 activate 和 configure，宿主退出时由新 SDK 收尾。

需要附着搜索时以 `keywake_sdk::run_searchable(title, build, focus, changed, search)` 启动。前四项与 run_localized 一致。最后一项接收 `(&mut T, keywake_sdk::SearchEvent, &mut Window, &mut Context<T>)`。

- Set(String) 更新内部筛选词，Submit 响应回车，Detached 通知恢复内部搜索框。保留同一编辑器和筛选状态。
- 仅当 `header_active()` 为真时隐藏内部搜索框。Ctrl+F 调用 `focus_header()`，插件主动清空时调用 `set_header_text("")`。在独立窗口或无原生跟随平台保留内部输入。
- 每个活动会话有单独输入状态。标题栏消息为 header、submit，反向为 header_focus、header，文本最多 8192 个 UTF-8 字节。不要在标题搜索中收集全局搜索词、写入日志或发送网络请求。

可参考 [待办](../plugins/todo/src/view.rs)、[Markdown 笔记](../plugins/markdown/src/view.rs) 和 [剪贴板清单](../plugins/clipboard/plugin.json)。


## 接收用户选定的内容

在 plugin.json 增加 `"content": ["json"]`，也可选择 `english` 或 `arithmetic`。不声明时没有内容操作。匹配在宿主本地进行，仅展示已安装且可用的插件。英文与 JSON 使用专用标签，算式沿用明确开启的计算结果预览。不要把网页链接声明为处理接口。

SDK 的 `keywake_sdk::run_with_content` 前四项参数与 `run_localized` 相同，第五项为 `fn(&mut T, String, &mut Window, &mut Context<T>)`。用户确认后，宿主用协议 v1 的 `Command::Content(String)` 发送原文，使用 UTF-8，至多 8192 字节。显示摘要不改变实际内容。首次打开、唤回和已分离的实例均可接收。插件应保护已有编辑内容，替换前确认，避免记录输入或自动外发。参考 plugins/structured-data 和 plugins/polyglot。

独立插件可用 `run_with_titlebar` 取代 `run_with_content`，第六个参数签名为 `fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement`。提供标题栏左侧内容时请保留拖动空白、为窄窗设计溢出操作，并从插件设置调用 `keywake_sdk::request_feedback()`。图钉、最小化、最大化和关闭由 SDK 绘制。


## 后台面板和共享配置

官方剪贴板使用 `"background_start": true` 和 `window.mode = standalone` 申请后台启动。宿主还要核对完整内置身份及构建时绑定的程序 SHA-256。第三方清单不能自行取得这一权限。运行 scripts/build.ps1 时会将当前打包剪贴板的摘要写入主程序，更新版本请同时复制主程序和官方插件。独立启动的开发版本不会获得后台启动标记。

插件配置目录来自 `keywake_sdk::paths().unwrap().config`。本版的共享配置适配器使用 `config/history.json`，与存放实际记录的 `clips.json` 分开。使用 `keywake_sdk::options::read(&config)` 读取 JSON 对象，`panel(&value)` 检查 enabled 和 days。enabled 表示暂停偏好，缺项默认 true，天数默认 7。旧 consent 字段只用于导入已有显式决定。新版将授权和暂停分开，必须先通过 SDK 确认 clipboard.history / local 的状态为 Allowed，且 enabled 为 true 才能记录，旧版 enabled=true 或单次复制匹配均不能代替授权。损坏文件按错误处理，不能回退到开启。只向 `options::patch(&config, serde_json::json!({"enabled":false}))` 提交变更字段，写入时加锁、重新合并并原子替换。插件写入后 SDK 发 OptionsChanged，主程序重读配置。宿主写入后发送 ReloadOptions，插件在轮询时检查 `options::take_reload()` 并重新读取，布尔状态用 report_recording 通知宿主。原始内容和历史条目不走这条通道。宿主设置页只展示已适配的官方选项，不会自动执行外部清单代码。
