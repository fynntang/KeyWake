# 审核市场投稿

[文档首页](README.md) · [作者投稿](submission.md) · [发行流程](distribution.md)

插件会以当前用户的权限运行，可能访问本机文件、剪贴板和网络。指纹只能核实文件是否与送审版本一致。审核时还要查作者身份、发布权、源码、依赖、数据去向和实际行为。上架不授予系统插件身份、后台自启或用户权限。

## 从 Issue 建立审查分支

1. 按[投稿说明](submission.md)初审公开资料。只有具备写入、维护或管理权限的人给开放的 Issue 添加 `review-plugin` 标签时，[投稿工作流](../.github/workflows/plugin-submission.yml)才会继续。
2. 工作流从 main 读取表单解析脚本，只把一条新记录写到 `plugin-review/<记录文件名>` 分支。它不下载投稿包、不执行投稿程序、不直接写 main。重复记录或已有同名分支会阻止创建。
3. 从 Actions 运行摘要打开比较链接，确认改动范围后点 **Create pull request**。分支写入受限时，请作者直接提 PR。已有 PR 从下一步开始。

## 核对审核记录

一份 `marketplaces/reviewed/<owner>.<repo>.<id>.json` 对应一个发布者、仓库和插件。不要按显示名识别插件。保留 `dev-` 发布者前缀和 `fynntang/keywake` 身份，避开 Windows 设备名。

- `version`、`author`、`name`、`description`、`feedback`、`releases` 必须与所有包内清单一致。另填公开 HTTPS 主页 `homepage`、搜索词数组 `keywords`。
- `icon` 可用内置图标名，或写 `assets/<owner>/<repo>/<id>.png`。后者取自包里的 `assets/icon.png`，各平台使用同一张 256 × 256 PNG，最多 1 MiB。
- `platforms` 列出[完整 Rust 目标](distribution.md#四个构建目标)。每个目标在 `packages` 中恰好一条，同一版本分别提供下列数据。

| 字段 | 核对内容 |
| --- | --- |
| `target` | 与实际可执行文件的系统、架构一致 |
| `download_url` | 投稿仓库固定版本的公开附件，形如 `https://github.com/<owner>/<repo>/releases/download/v<version>/<file>.zip` |
| `url` | 本地暂存路径 `packages/<owner>/<repo>/<id>/<version>/<target>.zip` |
| `bytes` | 最终 ZIP 的字节数 |
| `sha256` | ZIP 的 SHA-256 |
| `executable_sha256` | 包内入口程序的 SHA-256 |
| `manifest_sha256` | 原始 `plugin.json` 的 SHA-256 |

每项指纹均为 64 位小写十六进制。要求作者事先提交，维护者独立核对。不要用下载结果自动改写审核基准。包内容或版本变化就重新审核。

## 验包和试装

在隔离环境核对源码提交、可复现构建过程或可信构建证明。把每个目标的 ZIP 按记录的 `url` 放到 `marketplaces/reviewed/` 下，不提交二进制。在可信仓库根目录用 PowerShell 7.3+ 执行下列命令。请用可信脚本和纯数据记录，勿把投稿者修改的脚本带进有写权限的作业。

```powershell
pwsh -NoProfile -File scripts/verify-review.ps1
```

脚本逐条检查暂存包、程序架构、清单和指纹，不运行插件。ZIP 最多 64 MiB、512 项，展开合计最多 128 MiB，清单最多 256 KiB。只打包普通文件，路径使用正斜杠，禁用绝对路径、上级跳转、链接、加密和忽略大小写后的重名。每条审核记录最多 512 KiB，最多 250 条。

在 Windows x64 可用[源码构建环境](build.md)运行 `./scripts/build.ps1 -BundleName KeyWake-Review`，在隔离目录打开 `target/KeyWake-Review/KeyWake.exe`。确认能找到匹配架构的条目，手动安装后再测试启动、拒绝授权、反馈入口、退出、卸载和重装。**只用测试数据，卸载会清除该插件的受管数据。** 其他架构还要在对应平台测试。

审核合并后，记录留在 [reviewed](../marketplaces/reviewed/)。本地构建可读取记录和暂存包。当前四平台发布脚本只接收[项目自有插件](../marketplaces/index.json)，无法靠合并第三方记录自动分发。不要把投稿者改成项目身份绕过限制。

## 反馈与更新记录

`releases` 最新在前，`date` 可省略。示例为清单中的两个字段。

```json
{
  "feedback": {
    "page": "https://tools.example.org/issues",
    "endpoint": "https://tools.example.org/api/feedback"
  },
  "releases": [
    { "version": "1.0.0", "changes": { "zh": "新增计数器", "en": "Added a counter" } }
  ]
}
```

`page` 是用户打开后自行提交的网页。只有作者提供专用接口才填 `endpoint`。两者都必须是公开 HTTPS 地址，不能带凭据、查询参数、片段或指向私网。

用户确认后，客户端才向接口发送 UTF-8 的 `POST application/json`。接口须直接返回 2xx，客户端不跟随重定向。

```json
{
  "version": 1,
  "plugin_id": "sample/tools/hello",
  "plugin_version": "1.0.0",
  "title": "计数未更新",
  "description": "点击按钮后计数仍为零。",
  "steps": "打开示例，点击一次计数按钮。"
}
```

插件版本未知时用空字符串。去除首尾空白后，标题和说明必填，上限分别为 150、4000 个 Unicode 字符。复现步骤可选，最多 2000 个字符。提交前请移除私人信息。
