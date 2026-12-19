## 本次更新

- 确认安装插件后，列表和详情页会显示进度，滚动时也能看到。下载时显示已接收的数据量，知道总大小时还显示百分比。本地安装包直接进入校验和安装。
- 安装期间会阻止重复点击。成功后提示插件已能在启动中心搜到，失败时显示原因并提供重试入口。
- 更新了中英文使用指南和插件入门教程。新建插件后会提示如何在 Windows 和 macOS 上通过开发者模式加载。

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

首次打开没有预装插件。搜索「插件市场」，选中需要的工具并确认安装。本次只更新启动器，插件沿用上版的下载地址和校验信息，无需单独下载。

- Windows 和 macOS 都可安装计算稿纸、待办、Markdown 笔记和结构化数据工具。
- Windows 还提供剪贴板和聚合翻译。记录剪贴板历史需要授权和系统验证，翻译网页需要 WebView2 和网络。
- 手动刷新市场可查看本次会话的最新目录。刷新不会自动替换已安装插件。

## 升级前请留意

先完全退出轻唤并备份数据。Windows 安装版面向当前用户。Mac 安装版放在「应用程序」，两种 Mac 版本共用当前用户的应用支持目录。

不要混用新旧程序文件。若旧插件指纹不匹配，请先备份并移出对应的插件程序目录，再从市场安装。**要保留数据，请勿点击「卸载」。轻唤卸载插件时会清除它管理的插件数据。**

这是 Alpha 预发布版。Windows 版未做代码签名，Mac 版未做 Developer ID 签名或 Apple 公证。系统可能阻止安装或运行，请遵循系统安全提示。

[校验清单](@BASE@/SHA256SUMS.txt) · [官方市场索引](@BASE@/index.json) · [添加插件](https://github.com/fynntang/KeyWake/issues/new?template=add-plugin.yml)
