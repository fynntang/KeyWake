# 插件开发参考

[文档导航](README.md) · [先运行计数器](first-plugin.md) · [申请权限](permissions.md) · [提交审核](submission.md)

插件是独立的原生程序，以当前用户身份运行。先用本地开发目录调试。准备上架时再生成各平台的发布包。

## 换名称、搜索词和图标

以生成的 `plugin.json` 为准，也可对照[计数器清单](../examples/hello/plugin.json)。

| 想改什么 | 在哪里改 |
| --- | --- |
| 程序身份 | `id` 与运行文件夹同名，`executable` 填相同名称，不写路径和扩展名。Windows 实际文件带 `.exe`，Mac 需要执行权限。保留 `protocol: 1`、`system: false`。 |
| 搜索入口 | `languages` 填 `["zh","en"]`。在 `name`、`description`、`commands`、`keywords` 分语言写名称、介绍、指令、关键词。搜索支持 ID 和两种语言，缺指令时用名称。 |
| 窗口里的文字 | 编辑 `locales/zh.json` 和 `locales/en.json`，使用相同键名。用 `keywake_sdk::messages().text("title")` 读取，缺项会尝试另一种语言。段落用 JSON 的 `\n`。 |
| 图标 | `"icon": "assets/icon.png"`。只交一张 256×256 静态 PNG，最多 1 MiB，至少一个像素可见。保留原色和透明度。避免链接、上级路径和网址。无效图标回退为通用图案。 |
| 平台 | 可用 `"platforms": ["aarch64-apple-darwin"]` 限定目标。即使省略，轻唤也检查程序格式、架构与自身是否匹配。[各平台打包规则](market.md)。 |

脚手架要求 ID 至多 64 个字符，以小写英文字母开头，只用小写字母、数字、短横线和下划线，避开 `con`、`nul`、`com1` 等设备名。命令返回 0 表示成功，1 表示目录占用或写入失败，2 表示参数有误。

首页、搜索、预览和市场列表的图标用 36 逻辑像素，已安装列表 34、详情 40、附着标题栏 25、独立标题栏 28。Windows 原生窗口图标复用同一张图。改资源后先结束旧进程，复制资源到运行目录，重扫再打开，无需重编译。

## 窗口与焦点

[计数器源码](../examples/hello/src/main.rs)用 `keywake_sdk::run_localized(title, build, focus, changed)`。只在 `build` 创建编辑器。`focus` 恢复焦点，语言或主题变化时在 `changed` 调用 `cx.notify()`，沿用原控件以保留选区和撤销记录。

在清单根对象中按需加入以下字段。仅需要尺寸时省略 `header_search`。

```json
{
  "window": {
    "mode": "attachable",
    "default_detached": false,
    "attached": {"width": 1000, "height": 680},
    "detached": {"width": 1200, "height": 800}
  },
  "header_search": {"zh": "搜索任务", "en": "Search tasks"}
}
```

- `attachable` 允许分离。将 `default_detached` 设为 `true` 可默认独立打开。只需独立窗则用 `"mode": "standalone"`，可参考[剪贴板的右下角定位与置顶](../plugins/clipboard/plugin.json)。
- 尺寸含标题栏，单位为逻辑像素。宽高成对填写。附着宽 480–4096，独立宽 320–4096，高 220–4096。可选 `min_width` 从 312 到初始宽度。
- Windows 会按工作区限幅，手动调整的正常尺寸优先。两种模式分别写入配置目录的 `window-attached.json` 和 `window-detached.json`。分离时如无独立偏好，优先沿用本次手调尺寸。最大化和最小化不改偏好。其他平台不要依赖 Windows 的双窗跟随、预载或尺寸记忆。

## 选择输入方式

| 需要的功能 | 接口与例子 |
| --- | --- |
| 在标题栏搜索插件内部内容 | 声明 `header_search`，调用 `run_searchable(title, build, focus, changed, search)`。回调收到 `SearchEvent::Set(String)` 时过滤，`Submit` 时确认，`Detached` 时保留筛选词。仅在 `header_active()` 为真时隐藏内部输入框。用 `focus_header()` 聚焦，`set_header_text("")` 清空。见[待办](../plugins/todo/src/view.rs)。 |
| 接收用户选中的文本 | 在清单声明 `"content": ["json"]`，也支持 `english`、`arithmetic`。用 `run_with_content` 在四个基础参数后加 `fn(&mut T, String, &mut Window, &mut Context<T>)`。首次打开和已有会话都要检查未保存的输入，覆盖前征求同意。见[结构化数据工具](../plugins/structured-data/)。 |
| 自绘顶部站点标签 | `run_with_titlebar` 在内容回调之后再接收标题区渲染函数，保留拖动空白、窄窗布局和 `request_feedback()` 入口。见[聚合翻译](../plugins/polyglot/)。 |
| 提供算式预览 | 声明 `arithmetic_preview` 能力。在创建窗口前调用 `keywake_sdk::preview::serve`，返回 true 就结束。只计算本次输入，不读写草稿或历史。见[计算稿纸](../plugins/scratchpad/src/main.rs)。 |

标题栏输入和确认交给插件的原文各限 8192 个 UTF-8 字节。不要写入日志或自动外发。算式预览另有开关，使用单次进程，输入最多 512 字节，结果最多 256 字节。

## 保留草稿和配置

调用 `keywake_sdk::paths()`，拿到 `Some(paths)` 后再用 `std::fs::create_dir_all` 创建所需目录。返回 `None` 或写入失败时提示用户，保留内存中的内容。

- `paths.data` 放草稿和历史，`paths.config` 放偏好，`paths.cache` 只放能重建的内容。不必再拼插件名。
- 轻唤通过 `KEYWAKE_PLUGIN_DATA_DIR` 传入专属路径。独立调试时可将它指向临时绝对路径。未指定时独立程序默认用 Windows 的 `%LOCALAPPDATA%` 或 macOS 的 `~/Library/Application Support` 下的 `KeyWake/<程序名>/`。
- 如需共享设置，使用 `keywake_sdk::options::read(&paths.config)` 读取，`patch` 只提交变化字段，`take_reload()` 返回真时重读。宿主只为已集成的选项提供界面。设置文件不能代替授权。
- 只声明已实现的能力。支持隐藏复用时参照[待办清单](../plugins/todo/plugin.json)的 `background`、`session`。窗口关闭可能保留进程，也可能按用户偏好直接退出。需要跨进程恢复的内容应及时保存。用 `set_has_draft` 更新草稿状态，敏感视图可定期检查 `take_hidden()` 并及时清空。

**卸载正式插件会清除受管数据、配置、缓存和授权。** 重要内容请提供导出途径。开发目录由作者管理，关闭开发者模式或移除目录关联不删除文件。

## 调试与打包

- **加载未打包的插件**按规范化路径的 SHA-256 分配开发身份 `dev--path/<摘要>/<id>`。移动目录会获得新的身份。也可从开发者模式打开固定目录，放到 `dev-plugins/<owner>/<repo>/<id>/`，运行时发布者带 `dev-` 前缀。两种方式选一种，都不继承正式插件的数据或授权。
- **打包插件**只收录 `plugin.json`、与 ID 同名的本机程序、可选的 `assets/icon.png` 及声明的中英文语言包。选择尚不存在的 ZIP 文件。不会运行构建脚本或上传。额外资源需另按[市场规范](market.md)处理。
- **提交审核**前补齐作者、版本、公开 HTTPS 反馈页和由新到旧的更新记录。只在确有接收接口时填写 `feedback.endpoint`。详见[提交插件](submission.md)。
- **升级 SDK** 时用新版轻唤另建示例，对照 `vendor/keywake`、GPUI Kit 依赖和协议版本更新，保留原项目代码及许可证。

## 排查进程通信

SDK 处理[协议 v1](../crates/protocol/src/lib.rs)。标准输入输出每行一条 UTF-8 JSON，含换行最多 65,536 字节，如 `{"version":1,"message":"ready"}`。诊断信息写标准错误，避免输出用户内容。

宿主用 `--keywake-v1` 启动插件，`ready` 后通过 `focus` 显示。分离沿用原进程，收到 `detached` 后仍同步 `configure`。保留会话时关闭窗口回报 `parked`，再次打开收到 `activate`，真正结束收到 `end`。算式预览使用[独立参数和校验](../crates/protocol/src/preview.rs)。
