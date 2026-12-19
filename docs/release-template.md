## 本次更新

- **截图（Windows）**　从插件市场安装后，主动打开并授权。可框选、手绘或点选多边形，复制或置顶贴图。曲线和斜边经过抗锯齿处理。矩形选区支持手动向下滚动拼接，按 Esc 取消。截图不会自动落盘，复制会替换剪贴板内容。
- **计算稿纸 0.2.0**　新增可撤销的分类示例和 `LEN`。点选「乘方 2³ = 8」插入 `2**3`，`^` 仍表示异或。
- **终端**　输入 `>` 打开终端，或输入 `> echo KeyWake` 预览命令。核对后按回车或点击结果才执行。只运行可信命令。Windows 使用 cmd，macOS 可能要求允许控制终端。
- **主搜索框**　修复 g、p、y、j 等字母下沿被截断的问题。没有匹配项时显示「没有找到匹配结果」。

## 下载轻唤

**先找到自己的设备，再选一份下载。** 安装版按提示安装，便携版请完整解压后再打开。

| 设备 | 安装版 | 便携版 |
| --- | --- | --- |
| Windows x64（AMD64） | [KeyWake-Setup-x86_64-pc-windows-msvc.msi](@BASE@/KeyWake-Setup-x86_64-pc-windows-msvc.msi) | [KeyWake-Portable-x86_64-pc-windows-msvc.zip](@BASE@/KeyWake-Portable-x86_64-pc-windows-msvc.zip) |
| Windows ARM64 | [KeyWake-Setup-aarch64-pc-windows-msvc.msi](@BASE@/KeyWake-Setup-aarch64-pc-windows-msvc.msi) | [KeyWake-Portable-aarch64-pc-windows-msvc.zip](@BASE@/KeyWake-Portable-aarch64-pc-windows-msvc.zip) |
| macOS（Apple 芯片） | [KeyWake-Setup-aarch64-apple-darwin.pkg](@BASE@/KeyWake-Setup-aarch64-apple-darwin.pkg) | [KeyWake-Portable-aarch64-apple-darwin.zip](@BASE@/KeyWake-Portable-aarch64-apple-darwin.zip) |
| macOS（Intel 处理器） | [KeyWake-Setup-x86_64-apple-darwin.pkg](@BASE@/KeyWake-Setup-x86_64-apple-darwin.pkg) | [KeyWake-Portable-x86_64-apple-darwin.zip](@BASE@/KeyWake-Portable-x86_64-apple-darwin.zip) |

不确定该选哪一行？Windows 打开「设置 → 系统 → 系统信息」查看系统类型。Mac 打开「 → 关于本机」查看芯片或处理器。

## 安装插件

首次打开没有预装插件。搜索「插件市场」，选中需要的工具并确认安装。插件由市场按系统和处理器选择，无需手动下载附件中的插件 ZIP。

- Windows 和 macOS 都可安装计算稿纸、待办、Markdown 笔记和结构化数据工具。
- Windows 还提供截图、剪贴板和聚合翻译。记录剪贴板历史需要授权和系统验证，翻译网页需要 WebView2 和网络。
- 手动刷新市场可查看本次会话的最新目录。刷新不会自动替换已安装插件。

## 升级前请留意

先完全退出轻唤并备份数据。Windows 安装版面向当前用户。Mac 安装版放在「应用程序」，两种 Mac 版本共用当前用户的应用支持目录。

**已有计算稿纸 0.1.0**　先确认自动保存成功、退出轻唤并备份数据。将旧程序目录 `plugins/fynntang/keywake/scratchpad` 移到插件目录之外，保留原数据目录和配置。启动新版后从市场安装 0.2.0，沿用原稿纸和历史。

不要混用新旧程序文件。若旧插件指纹不匹配，请先备份并移出对应的插件程序目录，再从市场安装。**要保留数据，请勿点击「卸载」。轻唤卸载插件时会清除它管理的插件数据。**

这是 Alpha 预发布版。Windows 版未做代码签名，Mac 版未做 Developer ID 签名或 Apple 公证。系统可能阻止安装或运行，请遵循系统安全提示。

[校验清单](@BASE@/SHA256SUMS.txt) · [官方市场索引](@BASE@/index.json) · [添加插件](https://github.com/fynntang/KeyWake/issues/new?template=add-plugin.yml)
