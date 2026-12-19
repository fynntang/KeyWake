# 四目标打包与增量发行

推送到本仓库的 `codex/alpha-YYYYMMDDHHmmss` 验证分支，四个目标自动使用该时间戳生成安装包地址。Actions 中手动运行 **KeyWake distribution** 仅供验证，勾选 check_baseline 可仅检查四个原生目标是否全部复用。构建任务只有读取权限，不会自动创建标签或发布。四个原生构建必须全部通过，汇总才产生 `KeyWake-release`。不混用不同提交的附件。各目标共用 `launcher/Cargo.toml` 的版本，更新启动器时同步 Cargo.lock 和 launcher/keywake.rc，README 不绑定版本，Windows 随包说明来自 docs/usage.md，使用一次性本机时间戳 `0.0.0-alpha.YYYYMMDDHHmmss`。

| 设备 | Rust TARGET（索引标识与附件后缀） |
|---|---|
| Windows x64 | x86_64-pc-windows-msvc |
| Windows ARM64 | aarch64-pc-windows-msvc |
| macOS（Apple 芯片） | aarch64-apple-darwin |
| macOS（Intel 处理器） | x86_64-apple-darwin |

下载时选择 KeyWake-Setup 或 KeyWake-Portable。Mac 用户可在  → 关于本机查看芯片或处理器。Windows 面向当前用户，使用 WiX 生成 MSI，静态链接 VC 运行库，仍需 Windows 系统 ICU 等组件。翻译依赖 WebView2，历史记录依赖系统认证，因此两款仅在 Windows 提供。Mac 包含四款其余插件的目录信息，使用系统工具生成 .app、ZIP 与 .pkg。安装目录为 /Applications，运行时插件和用户配置位于 ~/Library/Application Support/KeyWake。Mac 不具备 Developer ID 签名或公证，系统可能阻止安装或运行。Windows 未做 Authenticode 签名。

## 可信基线

1. 没有基线时完整打包。首版没有发布输入指纹，且 Windows 静态运行库规则已变，本轮需要完整构建。仅信任发布流程在公开附件校验通过后同步到 `marketplaces/baseline.json` 的基线。不得采用未审核投稿或同次生成的基线跳过构建。
2. 计划脚本按目标比较插件自身资源、清单、非开发依赖闭包、解析出的版本与包校验值、共享库和构建配置。改变归档格式或编译规则时同步修改 `scripts/increment.py` 的 FORMAT。缺失目标、无效指纹、版本或链接不合规均不可作为复用依据。旧版固定下载地址按原样保留。
3. **只修改启动器** 时，输入不变的插件继续引用原 URL 与三份 SHA-256，构建主程序及市场元数据即可。**只修改待办** 时，每个支持它的目标重打待办；改 SDK 时重打依赖该 SDK 的插件。插件独立发行时，使用新的验证分支时间戳，更新插件自身版本和对应目录记录，保持启动器版本不变，未变化的主包不会构建或上传。用户在市场点击刷新才从固定官方地址下载目录，本次会话内核对版本、平台及三项指纹，重启后需要再次刷新才能识别随包目录之外的版本。离线仍可识别原快照的程序。已安装的同身份程序不会自动替换。公开 index.json 汇总所有目标，不能拿它替换主包内的目标索引。
4. 核对四个原生任务与汇总均通过后，将验证分支合入 main。维护者在 main 最新提交上推送同一时间戳的 `v0.0.0-alpha.YYYYMMDDHHmmss` 标签。只有标签触发 **Publish verified KeyWake Alpha**。工作流核对维护者、源码、四目标、工件摘要、三项指纹及发布地址，再在 GitHub 内创建同名预发布，按[模板](release-template.md)生成主包链接。仅插件更新时只发变化的插件和元数据。禁止重用旧标签。
5. 云端比对全部公开附件的 SHA-256 后，以一次快进提交将 index.json 和 baseline.json 分别同步到 `marketplaces/published/index.json` 和 `marketplaces/baseline.json`。若 main 已前进或分支策略拒绝写入，同步会停止。维护者需核对该次发行的两份摘要、检查并发变更后只合入两份元数据，勿重发附件或移动标签。合并插件投稿本身不会自动发布或授权。

## 本机验证

在仓库根目录使用 Python 3.11+ 与 PowerShell 7.3+，用新输出目录。已核验基线才加 --baseline 参数。

```powershell
New-Item -ItemType Directory -Force target | Out-Null
python -B scripts/increment.py --target x86_64-pc-windows-msvc --output target/plan.json
./scripts/windows-dist.ps1 -Target x86_64-pc-windows-msvc -Plan target/plan.json -Output target/dist
python -B scripts/test_increment.py
python -B scripts/test_aggregate.py
```

未发布候选的 GitHub URL 尚不可用。离线开发请使用不传 ReleaseBase 的构建命令。Windows 保留原发布的官方地址检查、指纹校验和受限本地代理支持，不需要修改系统配置。
