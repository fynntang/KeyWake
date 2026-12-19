# 轻唤插件 · KeyWake plugins

## 源码与安装目录

官方市场提供[计算稿纸](scratchpad/README.md)、[待办](todo/README.md)、[Markdown 笔记](markdown/)、[剪贴板](clipboard/) 、[聚合翻译](polyglot/) 和 [结构化数据工具](structured-data/)。从仓库根目录运行 `pwsh -File .\scripts\build.ps1 -BundleName KeyWake-Local` 后，可在 `target/KeyWake-Local/` 找到以下文件。

| 内容 | 在试用包中的位置 |
| --- | --- |
| 主程序 | `KeyWake.exe` |
| 仅本地验证包附带的离线安装包 | `market/packages/<id>.zip` |
| 从 [index.json](../marketplaces/index.json) 生成的官方索引 | `market/index.json` |
| 官方市场预览图 | `market/assets/<id>.png` |

轻量发布主包只带启动器、说明、许可证和官方目录及图标，六份插件归档单独生成，由维护者另行部署。全新试用包不含已安装插件。用户在插件市场逐个确认后，轻唤才校验并安装到 `plugins/fynntang/keywake/<id>/`。首次启动、刷新、升级及卸载后均不会自动安装。各插件分别使用安装目录下的 `assets/icon.png`。待办默认保存到 `data/plugins/fynntang/keywake/todo/`。计算稿纸沿用 `data/scratchpad/`。

正式插件位于 `plugins/<owner>/<repo>/<id>/`。发布者和仓库名统一小写，清单的 `id` 只写最后一段。不同的 `owner/repo/id` 可并存。系统插件标记对应随包来源，不授予额外权限。第三方插件用 `system: false`。原生程序拥有当前用户的权限，只安装可信插件。

## 插件市场

正式市场只读取随包索引，校验构建时绑定的摘要。每个目标固定包、程序和清单指纹，第三方提交须经仓库审核并纳入新版。参阅[审核与发布指南](../docs/market.md)。本地测试需显式开启“插件市场 → 开发者模式”，选择“加载未打包的插件”或使用独立的 `dev-plugins/<owner>/<repo>/<id>/`，开发插件数据另存，停用不删除。

发布新插件时，在索引和安装包清单中同步填写 `author`、`version`、`feedback.page`。有接口时可填 `feedback.endpoint`。地址必须使用公开 HTTPS，不含查询、凭据或片段。按最新版本在前维护 `releases` 和中英文说明。市场条目可用 `packages[].bytes` 标记实际 ZIP 字节数，已安装大小按运行文件计算。未配置反馈的插件仍可在本地打开。详见[反馈与更新记录](../docs/market.md#反馈与更新记录)。

## 彻底卸载

**确认卸载后无法恢复。** 先导出或备份重要内容，保存到插件目录与轻唤管理的数据目录之外。在设置详情点“结束运行”退出后台和分离实例，再从已安装或市场详情核对作者、完整身份并确认。插件仍在运行、归属不明、路径重叠或含链接时，轻唤会阻止卸载。

卸载会删除程序目录，并清理当前及设置中记录的历次数据根目录中明确属于该插件的数据、配置、缓存、历史和草稿。首页固定项、最近使用和插件偏好一并清除。重装时从初始状态开始。

## 升级和保留数据

退出轻唤，关闭分离窗口，备份整个旧目录和自选数据目录。原位升级时只合并以下文件，其他文件保留。

| 操作 | 试用目录中的文件 |
| --- | --- |
| 更新 | `KeyWake.exe`、`使用说明.txt`、`LICENSE` 和配套 `market/` 内容 |
| 保留 | 已有 `plugins/` 目录、`keywake-config.json`、`data/` 和自选数据目录 |

升级时保持插件的完整身份不变，以便继续使用原有设置和数据。旧程序与新快照不符时，先备份并将对应程序目录移出 `plugins/`，再到市场手动安装。不要通过卸载来更新，卸载会清除数据。计算稿纸沿用 `data/scratchpad/`。

其他插件默认使用 `data/plugins/<owner>/<repo>/<id>/`。插件通过 `keywake_sdk::paths()` 获取自己的数据目录及其中的 `config/` 和 `cache/`。`keywake-home.json` 保存首页记录，`keywake-settings.json` 保存插件选项。更换数据目录需重启，旧数据保留在原位置。分发试用包请使用新目录，避开个人文件。

## 计算稿纸的恢复和扩展计算

在稿纸输入 `100×` 后正常关闭，重开补上 `2` 即可继续计算。点“新建”换页，“存快照”另存当时的文字和结果。分离会保留编辑器、光标和撤销记录。进程重启后按原文重算，`@now`、`random()` 等结果可能变化。

备份数据目录下的整个 `scratchpad/`。其中 `draft.json` 保存当前页，`history.json` 保存最近 50 条自动记录和快照，旧版历史按快照读取。`config/results.conf` 保存结果栏宽度和收起状态。若提示保存失败，先复制原文，再检查写入权限和可用空间。

计算和历史代码分别在 `scratchpad/calc/` 和 `scratchpad/history/`。除变量、续算和大数外，还可试算 `2**10 + 5!`、`sin(30°)` 或 `@2024-01-31 + #1m > @`。函数、进制、字符串、矩阵和日期用法见[计算功能对照](scratchpad/COVERAGE.md)。

## 插件开发与本地化

1. 在试用目录运行 `.\KeyWake.exe plugin new my-tool | Out-Host`。按[第一个插件](../docs/first-plugin.md)编译，把程序、`plugin.json`、`locales/`、`assets/` 及运行时资源装到 `dev-plugins/local/my-tool/my-tool/`，在搜索框按 **F5** 重扫。
2. ID 以小写英文字母开头，可使用小写英文字母、数字、短横线和下划线，避开 Windows 设备名。`executable` 保持与 ID 一致并省略后缀，`protocol` 对齐[协议版本](../crates/protocol/src/lib.rs)。
3. 在 `languages` 声明支持的语言，为 `name`、`description`、`commands`、`keywords` 分别填写 `zh` 和 `en`。搜索覆盖两种语言的名称、指令与关键词。每个插件在运行时读取程序旁的 `locales/zh.json` 和 `locales/en.json`，用 `keywake_sdk::messages().text("title")` 获取标题。独立调试时可把 `KEYWAKE_LOCALES_DIR` 临时设为语言包目录的绝对路径。
4. 更新前关闭插件所有窗口，保留原身份和数据，只更新运行文件，再按 **F5**。可用 `cargo test --workspace --locked` 检查代码，并从“常规”切换语言和主题检查界面。

手动复制的清单可以声明 `"platforms": ["x86_64-pc-windows-msvc"]`。标识匹配轻唤当前进程的操作系统与处理器架构。缺省时仍检查实际程序格式与架构。程序不兼容时不会启动，按 **F5** 后查看“已安装”中的扫描提示。

稿纸声明 `background` 和 `arithmetic_preview`。在 Windows 上可以后台保留，预载和搜索框算式预览均需用户主动开启。

## Official market

Use the [review guide](../docs/market.md) to submit native programs for the next official snapshot. Local testing requires explicit opt-in under Plugin Market → Developer mode. Load an unpacked plugin folder or use `dev-plugins/<owner>/<repo>/<id>/` and press F5.
