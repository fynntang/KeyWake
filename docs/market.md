# 维护轻唤官方插件市场

## 一份随版本发布的离线目录

打开「设置 → 插件市场」。轻唤只使用程序旁的 `market/index.json`，启动器编译时已固定这份文件的 SHA-256。旧市场配置、缓存、GitHub 地址、HTTPS 地址和本地索引都不能加入目录。官方目录升级需要一起更新可信的启动器、索引、图标和配套安装包。当前没有在线发布、下载服务或自动更新。

**首次使用时已安装插件为零。** 正式版只随包提供目录与图标，浏览、搜索、查看详情均无需下载插件。只有用户确认安装后才下载本机目标的插件 ZIP。本地验证版可直接使用随包的六份离线归档。在插件市场逐个点击「安装」并确认，校验通过后才会写入 `plugins/<owner>/<repo>/<id>/`。启动、重扫和升级不会自动安装缺少的插件。未安装剪贴板插件时不会弹出历史记录授权，也不会运行记录器。

审核通过的第三方条目可随同一索引分发。第三方上架不会获得系统插件身份、自启动特权或用户授权。没有匹配审核记录或指纹不符的正式目录文件不会获得运行资格，请自行保留需要的旧文件。开发调试请按[第一个插件](first-plugin.md)显式启用本地开发目录 `dev-plugins/<owner>/<repo>/<id>/`，开发身份使用单独的 `dev-` 前缀，不继承正式插件的授权或数据。

**信任边界**　插件是使用当前用户权限运行的原生程序。程序漏洞或恶意代码可能访问本机文件、剪贴板和网络。审核及指纹核验无法保证插件行为安全，也无法防御启动器本身被替换。请认准发行渠道、开发者和完整身份，对不了解的程序取消安装，或[向轻唤提交需求](https://github.com/fynntang/KeyWake/issues)。请勿在公开反馈中附带私人数据。

## 第三方如何提交

1. 在本项目仓库提出审核变更。说明项目源码、版本对应提交、作者和发布权、构建步骤、依赖、所需权限与理由、数据存储和网络使用、支持目标与测试结果，提供可访问的项目主页和反馈页。只提交插件材料，切勿附带用户数据、凭据、私钥或历史记录。
2. 把一个插件的完整 JSON 条目放在 `marketplaces/reviewed/<owner>.<repo>.<id>.json`。审核者单独取得每个目标的 ZIP（不得提交二进制到 Git），在本地暂存到该目录下的 `packages/<owner>/<repo>/<id>/<version>/<target>.zip`。只有审核后合并进仓库并构建到正式版本，客户端才能看到。提交者不修改内置插件索引、审核脚本或宿主信任配置。
3. 审核者独立检查作者身份、源码差异、可复现构建或可信产物凭据、每个目标的真实程序和清单，核对下述三份提交指纹，复查权限、资源和安装后行为。使用可信版本的检查脚本验证材料，避免在受信任环境中运行来自待审核变更的脚本或程序。新版本或任何包内容变化须重新审核并更新记录，不能从临时获取的文件自动生成审核基准。
4. 在仓库根目录使用 PowerShell 7.3+ 执行 `./scripts/verify-review.ps1`。全部记录按目标离线检查，不执行插件。然后在隔离测试包验证正确目标的安装、正常启动、反馈入口、结束、卸载和重装。构建脚本会再次检查审核材料。当前没有强制 GitHub 分支保护或自动审核服务，合并与发行仍需维护者把关。

### 条目与目标包

- 身份显式写入 `owner`、`repo`、`id`。发布者与仓库各 1–80 字符，使用小写英文、数字、短横线、下划线和点，字母或数字开头，不能以点结尾。ID 由小写字母开头，只含小写字母、数字、短横线和下划线，最多 64 字符。避开 Windows 保留名、`dev-` 发布者前缀和内置的 `fynntang/keywake`。同名插件按完整身份区分。
- 索引条目写 `version`（数字开头，例如 `0.1.0`）、`author`、`name`、`description`、`feedback` 和 `releases`，与所有包内清单保持一致。再提供 `homepage`（公开 HTTPS）、`keywords`（字符串数组）、`icon`、`platforms` 和 `packages`。不填写 `bundled_bytes`。索引自定义图标写 `assets/<owner>/<repo>/<id>.png`，构建时从第一份经校验的包中读取 `assets/icon.png`。各包使用同一张 256 × 256 PNG，允许透明，最多 1 MiB。也可用内置图标名。
- `platforms` 每个目标对应一个 `packages` 对象。同一个发布者、仓库和 ID 只写一份记录，所有目标版本一致。目标名区分大小写。每份包必须显式提交以下六项。

| 字段 | 值 |
| --- | --- |
| `target` | 例如 `windows-x86_64` |
| `url` | 严格使用 `packages/<owner>/<repo>/<id>/<version>/<target>.zip`，只支持相对路径 |
| `bytes` | 最终 ZIP 的实际字节数，整数 |
| `sha256` | 完整 ZIP 文件的 SHA-256 |
| `executable_sha256` | 包中实际入口程序的 SHA-256 |
| `manifest_sha256` | 包中 `plugin.json` 的原始字节 SHA-256，包括换行和编码 |

三份指纹均为 64 位小写十六进制字符串。作者在生成最终 ZIP 后可用 `(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()` 分别核对 ZIP、装入包的程序和清单。改动打包顺序、时间戳或压缩参数也可能改变 ZIP 指纹。脚本只比较第三方已提交值；六个内置插件由维护者在受控构建中从源码打包并计算。

ZIP 根目录直接放 `plugin.json`、入口和资源。清单写 `protocol: 1`、`system: false`，`id` 和 `executable` 都只填 ID，不带扩展名。若声明 `platforms` 必须包含包的目标。保留 `locales/zh.json`、`locales/en.json` 和需要的资源。只打包实际文件，使用正斜杠，禁止链接、绝对路径、上级跳转、嵌套外壳目录、加密、重叠或大小写冲突的路径。ZIP 最多 64 MiB、展开合计 128 MiB、512 项，清单最多 256 KiB，单个语言文件最多 1 MiB。最终索引格式版本为 1，最大 512 KiB，含系统插件最多 256 个条目。

### 在本机生成完整审核样例

仅用于隔离测试。在 Windows x64 的仓库根目录执行下列命令。两个样例均从仓库 Hello 工程生成，测试身份、示例反馈域名和图标用于检查同名隔离。生成器只针对本地测试工程，不能用于替第三方包建立信任。构建输出请使用未存在的新目录。

```powershell
cargo build --release --locked -p hello --target-dir target
if ($LASTEXITCODE) { throw 'Hello build failed' }
./scripts/new-review-sample.ps1 -ReviewDirectory target/review-hello -Owner alice
./scripts/new-review-sample.ps1 -ReviewDirectory target/review-hello -Owner bob
Get-Content -Raw target/review-hello/alice.tools.hello.json
./scripts/verify-review.ps1 -ReviewDirectory target/review-hello
./scripts/test-review.ps1
./scripts/build.ps1 -BundleName KeyWake-ChoiceReview -ReviewDirectory target/review-hello
[IO.Compression.ZipFile]::CreateFromDirectory("$PWD/target/KeyWake-ChoiceReview","$PWD/target/KeyWake-ChoiceReview-x64.zip")
./scripts/verify-package.ps1 -BundleName KeyWake-ChoiceReview -ReviewDirectory target/review-hello
./scripts/test-market.ps1 -Stage final  # 隔离 Windows 桌面运行双样例测试
```

在隔离环境的市场搜索 `hello`。应能分别看到 `alice/tools/hello` 和 `bob/tools/hello`，按完整身份区分安装、使用、反馈和卸载。测试目录参数只影响本次源码构建及验包，正式发布时不传。任何篡改已构建目录的操作只在独立副本进行。

## 正式构建与交付

Windows x64 预发布 `v0.0.0-alpha.20261219132301` 的发布基址为 `https://github.com/fynntang/KeyWake/releases/download/v0.0.0-alpha.20261219132301`。GitHub 附件为扁平结构，直接上传 `<BundleName>-packages/` 中的各 ZIP，内置包名为 `<id>.zip`，审核包的路径分隔符转换为 `--`。发布时另附生成的 `market/index.json`、主 ZIP 和 `SHA256SUMS.txt`，标记为预发布。不得原地替换已有版本。客户端只接受固定 HTTPS 目标以及受限的 GitHub 资产重定向。下文的 `packages/` 子路径仅适用于普通 HTTPS 文件服务器。

使用 PowerShell 7.3+，在仓库根目录运行。以下示例只在本地生成测试分发产物，示例域名没有安装服务。每次使用新的目录名。每次构建后立即创建 ZIP 并验包，下一次构建会替换用于校验的 `target/release/KeyWake.exe`。

```powershell
$options = @{ BundleName = 'KeyWake-ReleaseTest'; ReleaseBase = 'https://packages.example.org/keywake/v1' }
./scripts/build.ps1 @options
[IO.Compression.ZipFile]::CreateFromDirectory("$PWD/target/KeyWake-ReleaseTest","$PWD/target/KeyWake-ReleaseTest-x64.zip")
./scripts/verify-package.ps1 @options
```

- 主目录与主 ZIP 只交付 `KeyWake.exe`、`LICENSE`、`使用说明.txt`、`market/index.json` 和市场图标。插件程序仅在独立 ZIP 内。构建、验包都不向发布地址上传或请求文件。
- 正式上线前，先确定由维护者控制的公共 HTTPS 基址。只用域名和普通路径段，不带凭据、端口、查询或片段。每次发布用新的不可变版本路径，替换示例基址重新构建、验包。基址末尾的斜杠可省略。脚本将审核材料中的相对路径整体接到基址后，如 `https://packages.example.org/keywake/v1/packages/scratchpad.zip`。
- 经发行授权后，将 `target/<BundleName>-packages/` **内的文件**原样部署到 `<ReleaseBase>/packages/`，保留子目录。系统插件是 `<id>.zip`，已审核的其他插件是 `<owner>/<repo>/<id>/<version>/<target>.zip`。逐个核对目标可下载和实际 SHA-256 后再分发主 ZIP。保留旧版路径供旧客户端重装，不要重新压缩或原位替换。
- [构建脚本](../scripts/build.ps1)将[内置条目](../marketplaces/index.json)与已合并的审核记录合成唯一的官方索引。它在写入最终 URL 后计算原始文件的 SHA-256，编译进启动器。用户无法在运行时另选来源。[验包脚本](../scripts/verify-package.ps1)重建索引并核对主目录、主 ZIP、分离归档、程序与清单摘要。客户端安装时仍校验目标、版本及指纹，断网或校验失败可在问题解决后重试。

### 本地离线验证

不传 `-ReleaseBase` 时，默认目录为 `KeyWake-Local`，插件 ZIP 位于 `market/packages/`。此包用于离线试用，不能替代轻量正式包。两种模式都不预装插件。

```powershell
./scripts/build.ps1
[IO.Compression.ZipFile]::CreateFromDirectory("$PWD/target/KeyWake-Local","$PWD/target/KeyWake-Local-x64.zip")
./scripts/verify-package.ps1
```

## 卸载与恢复

**卸载不可恢复，重装从初始状态开始。** 卸载前把重要内容备份到插件目录和轻唤管理的数据目录之外。结束运行中的插件、后台实例及分离窗口。从市场详情或已安装详情发起卸载，确认前核对开发者和完整的 `owner/repo/id`。

- 确认后删除该插件的程序目录。轻唤还会检查当前数据根目录及设置中记录的历次数据根目录，清除明确属于该插件的数据、配置、缓存、历史和草稿，以及对应的固定项、最近使用和插件偏好。
- 遇到运行中实例、归属不明、目录重叠或链接时，会阻止卸载。请先查明提示原因，避免手工删除共享目录。
- 卸载后仅在市场再次手动安装才会恢复程序。六份系统插件安装包只含程序、清单、图标和语言资源。重新安装无法找回原来的笔记、任务、剪贴板历史或稿纸。
- 原位升级请按[升级说明](../plugins/README.md)合并新版文件，保留原插件身份和数据。

## 反馈与更新记录

新市场插件的索引条目和包内 `plugin.json` 都应填写相同的 `author`、`version` 和 `feedback`。新建工程的作者和反馈页面留给开发者填写。本地运行时，缺少可用反馈地址会提示尚未配置。

```json
{
  "author": "Example Tools",
  "version": "0.2.0",
  "feedback": {
    "page": "https://tools.example.org/issues",
    "endpoint": "https://tools.example.org/api/feedback"
  },
  "releases": [
    {
      "version": "0.2.0",
      "date": "2026-01-02",
      "changes": { "zh": "支持重置计数", "en": "Added a reset button" }
    },
    {
      "version": "0.1.0",
      "changes": { "zh": "支持点击计数", "en": "Added a click counter" }
    }
  ]
}
```

- `releases` 在清单与索引中保持同步，最新在前。`date` 可省略。`changes` 按用户界面语言显示，并在缺少文案时回退。
- `packages[].bytes` 为必填的 ZIP 实际字节数，须在归档完成后读取。市场显示下载大小，已安装列表按程序和资源文件大小求和，跳过链接、缓存、历史和用户数据。两者通常不同。
- `feedback.page` 填实际反馈页面。用户可以复制报告，在网页中粘贴并提交。`feedback.endpoint` 可省略。若填写，须能直接接收下方的请求。两者均要求公开 HTTPS，不能包含用户名、密码、查询参数或片段，不能指向私网地址。

用户选择通过接口提交时，轻唤向 `endpoint` 发送 UTF-8 编码的 `POST` 请求，内容类型为 `application/json`。协议版本为 1。接口应直接返回 2xx 表示成功，客户端不跟随重定向。

```json
{
  "version": 1,
  "plugin_id": "sample/tools/hello",
  "plugin_version": "0.1.0",
  "title": "计数未更新",
  "description": "点一次按钮后，数字仍为零。",
  "steps": "打开示例，按下计数按钮。"
}
```

`plugin_id` 使用完整身份 `owner/repo/id`。插件版本未知时 `plugin_version` 为空字符串。报告文字去掉首尾空白后按 Unicode 字符计数。标题必填，最多 150 字符。说明必填，最多 4000 字符。复现步骤可空，最多 2000 字符。提交前请检查报告，移除敏感数据。

## 同一版本提供多个目标包

选择依据是启动器自身的操作系统和编译架构，模拟运行时可能与物理 CPU 不同。只有对应实际目标包的条目才会显示。下表是编译和命名约定，当前 Windows x64 交付不代表已在这些平台分别完成实机验证。非 Windows 提交此处使用单一架构的 ELF 或 Mach-O 程序，仍需在目标平台实测依赖和启动。

| 系统与进程架构 | Rust 编译目标示例 | 索引 `packages[].target` 与清单 `platforms` 值 | ZIP 根目录程序 |
| --- | --- | --- | --- |
| Windows x64 | `x86_64-pc-windows-msvc` | `windows-x86_64` | `hello.exe` |
| Windows ARM64 | `aarch64-pc-windows-msvc` | `windows-aarch64` | `hello.exe` |
| Windows x86（32 位） | `i686-pc-windows-msvc` | `windows-x86` | `hello.exe` |
| macOS Intel | `x86_64-apple-darwin` | `macos-x86_64` | `hello` |
| macOS Apple 芯片 | `aarch64-apple-darwin` | `macos-aarch64` | `hello` |
| Linux x64 | `x86_64-unknown-linux-gnu` | `linux-x86_64` | `hello` |
| Linux ARM64 | `aarch64-unknown-linux-gnu` | `linux-aarch64` | `hello` |
