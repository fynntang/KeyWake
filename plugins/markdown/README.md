# Markdown 笔记

在轻唤搜索“笔记”或 `md`，回车打开。首次打开显示一篇可编辑的示例。点击铅笔或按 **Ctrl+E** 编辑 Markdown 源码，点眼睛返回阅读模式。按 **Ctrl+D** 分离当前插件，再拉宽窗口，正文会保持居中。

## 整理笔记

按 **Ctrl+F** 搜索所有笔记，回车打开首篇匹配的笔记。附着时在轻唤顶栏输入，只筛选当前笔记库。按 **Ctrl+D** 分离后，搜索框移到笔记左栏，保留关键词和筛选结果。新建笔记会清空筛选。

- 左栏上方可新建笔记、文件夹或导入本机 UTF-8 `.md` 文件。右击文件夹在其中创建子目录、笔记，或导入文件。点击目录名折叠或展开，可嵌套八层。
- 右侧标题可以直接编辑。右击笔记或文件夹可重命名、导出或删除。删除前会再次确认，非空目录需要先清空。搜索会匹配所有标题和正文，包括折叠的笔记。
- 右上角“更多操作”可显示或隐藏格式工具栏，调整字号或导出。支持 12 到 24 逻辑像素。选中文字后按格式按钮可添加标题、强调、列表、引用、链接、表格或代码围栏。
- 导出笔记保存原始 Markdown 正文。导出文件夹会在所选目标下新建目录，逐层写入笔记。文件名附加内部编号以区分重名项。已有文件不会被覆盖。

| 操作 | Windows / Linux |
| --- | --- |
| 搜索全部笔记，回车打开首篇结果 | Ctrl+F |
| 在当前笔记所在文件夹新建 | Ctrl+N |
| 导入、导出当前笔记 | Ctrl+O、Ctrl+Shift+S |
| 编辑与阅读切换 | Ctrl+E 或 Ctrl+Alt+/ |
| 粗体、斜体、链接 | Ctrl+B、Ctrl+I、Ctrl+K |
| 立即保存 | Ctrl+S |

macOS 上使用 ⌘ 代替 Ctrl。若输入法正在组词，先确认文字。

## 本地存储

托管数据位于轻唤数据目录下的 `plugins/fynntang/keywake/markdown/`。`notes.json` 保存文件夹、正文、上次选中的笔记、工具栏、字号和阅读状态。编辑暂停约 320 毫秒后自动写入，关闭时还会尝试保存。备份时请先关闭所有笔记窗口并复制整个目录。库文件采用普通 UTF-8 JSON，不提供加密。

独立窗口可同时修改不同笔记。不同窗口对同一篇笔记的修改发生冲突时，磁盘版本保留。请从当前窗口导出未保存的正文。关闭前仍无法保存时会尝试在原目录创建 `recovery-*.json`，供手动取回内容。原库损坏时会停止写入。请检查权限、剩余空间和备份。

每篇正文最多 512 KiB，标题最多 160 字。笔记和文件夹合计不超过 1024 项，序列化后的笔记库最多 16 MiB。阅读模式对超过 128 KiB、1800 行、5000 个语法节点或深度过大的文本会提示改用源码，仍可原样导出。

## 阅读范围

阅读模式用 GPUI 原生绘制 Markdown 标题、段落、强调、删除线、引用、列表、任务、表格和代码块。点击任务框可直接修改 `- [ ]` 或 `- [x]`。链接会显示文字和地址，图片显示替代文字。不会打开链接、下载图片、运行 HTML 或脚本。代码高亮是针对常见关键字、字符串、数字与注释的简单着色。

下列扩展只支持列出的常用写法。复杂图表与公式请切回源码查看和编辑。当前只导出 Markdown。

- `mermaid` 围栏可显示 `graph LR`、`flowchart TD` 等声明下的节点和 `-->` 方向关系，每条边一行，最多 20 条。没有引入 Mermaid 脚本。
- `echarts` 围栏接受严格 JSON 的单系列非负柱图，`xAxis.data` 提供标签，`series[0].type` 为 `bar`，最多 16 项。
- `$...$` 与 `$$` 块支持数字上下标、`\pi`、`\times` 等少量符号替换。复杂 TeX 命令保留原文。

## 开发与测试

在仓库根目录运行 `cargo test --locked -p keywake-markdown-core`。存储、并发冲突和导入导出测试均使用临时目录。Windows 专项测试 `markdown_smoke` 默认为忽略，必须由专属测试桌面启动并校验名称。它只操作自建窗口和临时数据，截图保存到 `target/window-tests/`。

## Markdown Notes

Search for **md** in KeyWake. Press **Ctrl+E** to edit the source or read the formatted note. Use **Ctrl+N** to create a note, **Ctrl+F** to search all titles and contents, and the context menu to manage folders. Import UTF-8 Markdown files with **Ctrl+O**. Export the current note with **Ctrl+Shift+S**. Existing files are preserved.

Notes are saved locally in `notes.json`. If another window edits the same note, export a copy before closing. The native reader supports task toggles, tables, simple code highlighting, limited flow diagrams, single-series bar charts and basic mathematical symbols. Network images, executable HTML and scripts are disabled.
