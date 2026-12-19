## 轻唤 KeyWake · Alpha

**先按设备选择一行，再选安装版或便携版。** 使用插件市场安装所需插件，无需在附件中逐个下载。首次启动零预装。

| 设备 | 安装版 | 便携版 |
| --- | --- | --- |
| Windows x64（AMD64） | [KeyWake-Setup-x86_64-pc-windows-msvc.msi](@BASE@/KeyWake-Setup-x86_64-pc-windows-msvc.msi) | [KeyWake-Portable-x86_64-pc-windows-msvc.zip](@BASE@/KeyWake-Portable-x86_64-pc-windows-msvc.zip) |
| Windows ARM64 | [KeyWake-Setup-aarch64-pc-windows-msvc.msi](@BASE@/KeyWake-Setup-aarch64-pc-windows-msvc.msi) | [KeyWake-Portable-aarch64-pc-windows-msvc.zip](@BASE@/KeyWake-Portable-aarch64-pc-windows-msvc.zip) |
| macOS（Apple 芯片） | [KeyWake-Setup-aarch64-apple-darwin.pkg](@BASE@/KeyWake-Setup-aarch64-apple-darwin.pkg) | [KeyWake-Portable-aarch64-apple-darwin.zip](@BASE@/KeyWake-Portable-aarch64-apple-darwin.zip) |
| macOS（Intel 处理器） | [KeyWake-Setup-x86_64-apple-darwin.pkg](@BASE@/KeyWake-Setup-x86_64-apple-darwin.pkg) | [KeyWake-Portable-x86_64-apple-darwin.zip](@BASE@/KeyWake-Portable-x86_64-apple-darwin.zip) |

Mac 可从  → 关于本机查看“芯片”或“处理器”。Windows 可在设置 → 系统 → 系统信息查看系统类型。

- Windows 安装版面向当前用户，便携版需完整解压。Mac 安装版放入应用程序目录，便携版解压后打开 KeyWake.app。两个 Mac 版本共用当前用户的应用支持目录。
- 四个目标提供计算稿纸、待办、Markdown 笔记、结构化数据工具。Windows 另有剪贴板、聚合翻译。剪贴板历史需用户授权和系统验证。翻译网页需要 WebView2 和网络。
- 本版支持官方插件通过已配置的本机 HTTP 代理下载。仅限无凭据 IPv4 回环服务，未支持 PAC 或需认证的代理。插件可独立发行，在市场手动刷新官方目录即可查看。刷新结果仅在本次运行有效，重启后请再次刷新。更新前请退出轻唤、备份数据，勿混用新旧索引和程序。旧插件指纹不匹配时，先移出其程序目录再安装新版，勿用会清除数据的卸载操作替代升级。
- Alpha 预发布，Windows 未使用代码签名证书。Mac 只有临时签名，未使用 Developer ID 签名或 Apple 公证，系统可能阻止安装或运行。请遵循系统安全提示。构建验包不覆盖所有设备的图形界面、身份验证及外部网站。

[校验清单](@BASE@/SHA256SUMS.txt) · [官方市场索引](@BASE@/index.json) · [添加插件](https://github.com/fynntang/KeyWake/issues/new?template=add-plugin.yml)
