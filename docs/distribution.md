# 发布轻唤或更新一个插件

[文档首页](README.md) · [本地构建](build.md) · [审核投稿](market.md) · [发布说明模板](release-template.md)

本页供仓库维护者使用。只想安装轻唤，请到 [Releases](https://github.com/fynntang/KeyWake/releases) 选择安装版或便携版。

## 1. 确认要发布什么

从最新 main 开始，沿用已核验的 [baseline.json](../marketplaces/baseline.json)。它记录上次发布时各平台的输入和附件指纹。不要采用投稿者提供的基线。

| 示例 | 需要修改 | 预期结果 |
| --- | --- | --- |
| 只改启动器搜索 | 同步 `launcher/Cargo.toml`、`Cargo.lock` 和 `launcher/keywake.rc` 的版本 | 重建启动器，未变插件沿用原下载链接和指纹 |
| 只改待办 | 更新插件自己的版本、清单和 [市场条目](../marketplaces/index.json)，不改启动器版本 | 为四个目标生成待办 ZIP，不重发启动器 |
| 改公共 SDK | 检查所有依赖者，包括启动器内置的开发模板 | 按实际依赖重建受影响的程序 |

[增量脚本](../scripts/increment.py)逐目标比较源码、清单、资源、依赖和构建配置。缺少可信基线时全量构建。归档规则改变时同步更新脚本的 `FORMAT`。旧附件不得替换或删除，后续目录可能仍引用它们。

## 2. 验证候选版本

选定一次本地时间戳 `YYYYMMDDHHmmss`。推送到本仓库的 `codex/alpha-<时间戳>` 分支，触发 [KeyWake distribution](../.github/workflows/distribution.yml)。若发布启动器，其版本必须是 `0.0.0-alpha.<时间戳>`。只更新插件也要用新的分支时间戳。

### 四个构建目标

| 设备 | Rust target 与附件后缀 | 安装版 |
| --- | --- | --- |
| Windows x64 | `x86_64-pc-windows-msvc` | MSI |
| Windows ARM64 | `aarch64-pc-windows-msvc` | MSI |
| macOS（Apple 芯片） | `aarch64-apple-darwin` | PKG |
| macOS（Intel 处理器） | `x86_64-apple-darwin` | PKG |

四个目标都有便携 ZIP。Windows 含六款可选插件，macOS 暂不分发剪贴板和聚合翻译。系统权限、图形交互和真实站点仍需实机测试。Windows 版未做 Authenticode 签名，Mac 版未做 Developer ID 签名或 Apple 公证。

检查四个原生任务和 `aggregate` 都成功，确认 `KeyWake-release` 工件只含本次需上传的文件。检查完整市场目录 `index.json`、下次复用的 `baseline.json` 和 `SHA256SUMS.txt`。校验清单不含自身。若只有元数据，没有程序变化，不要打发布标签。

手动运行 Actions 可检查构建；勾选 `check_baseline` 只检查能否全部复用。正式发布要求上面分支的 **push** 运行成功，手动运行不能替代。

## 3. 合并后发布

1. 确保验证提交保留在 main 历史中，避免 squash 或 rebase 改写该提交。除 `.github/workflows/publish.yml` 外，main 文件必须与验证提交一致。若内容变了，重新验证。
2. 核对 main 最新提交，再由有写入权限的维护者在该提交上推送新轻量标签 `v0.0.0-alpha.<同一时间戳>`。**推送标签会公开发布。** 不移动旧标签。
3. [发布工作流](../.github/workflows/publish.yml)在 GitHub 内校验来源、工件摘要、附件、下载地址和三项指纹，创建同名 Pre-release。含启动器时用[模板](release-template.md)，替换第一行和 `@BASE@`，另附基线链接。仅插件发布时使用工作流内的短说明。发布前核对当次更新文案，尤其是工作流内写死的首段和模板中的四行下载链接。
4. 检查 Release 附件与索引，再核实 main 已同步 [发布目录](../marketplaces/published/index.json) 和基线。若 main 已前进或分支策略阻止写入，核对已发布附件的摘要，通过单独 PR 同步这两个文件。不要重发或强推。

新目录生效后，现有用户可在插件市场手动刷新。刷新只影响当前会话，不会自动安装或替换插件。离线仍可查看随包快照，新包下载需要联网。

## 在本地检查增量判断

从仓库根目录运行，需 Python 3.11+ 和 Cargo。macOS 通常将 `python` 换成 `python3`，并换用上表对应目标。最后一条命令会生成计划，先确保 `target/` 目录存在。

```sh
python -B scripts/test_increment.py
python -B scripts/test_aggregate.py
python -B scripts/increment.py --target x86_64-pc-windows-msvc --baseline marketplaces/baseline.json --output target/plan.json
```

查看 `build_host` 是否要构建启动器，以及 `reuse` 中有哪些插件。未发布的候选下载地址还不能用，离线试装请用[本地构建](build.md)。
