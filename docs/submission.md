# 向轻唤官方市场提交插件

在 GitHub 选择 [Issues → 添加插件](https://github.com/fynntang/KeyWake/issues/new?template=add-plugin.yml)，或直接提交 PR。申请、生成分支和开 PR 都不会上架或运行插件。

## 首次提交

表单适合仅有一次发布记录的 Windows x64 插件。请使用公开仓库，填写小写的 GitHub 发布者与仓库名、插件 ID 和版本（如 `1.0.0`）。禁止使用 `dev-` 发布者和 `fynntang/keywake` 内置身份。请保持以下资料与包内 `plugin.json` 一致。

- 作者、名称、简介、更新记录与反馈页面。双语对象依次填 `zh`、`en`，各一行。反馈页用 `https://github.com/<owner>/<repo>/issues`，需已开启 Issues。
- `system` 为 `false`，`executable` 和 `id` 相同。ZIP 根目录有 `plugin.json`、`<id>.exe`、`assets/icon.png`（256 × 256）及必要资源。
- 上传固定版本资产，例如 `https://github.com/example/tools/releases/download/v1.0.0/hello.zip`。不能用 latest、临时链接或替换旧文件。版本链接本身不能证明文件未变，审核仍核对指纹。
- 填写 ZIP 实际字节数（上限 64 MiB）及 ZIP、原生程序、原始清单各自的 64 位小写十六进制 SHA-256。对最终文件逐个运行 `(Get-FileHash -Algorithm SHA256 -LiteralPath 文件名).Hash.ToLowerInvariant()`。勿在公开 Issue 填写令牌、私人路径或用户数据。

附上源码提交、可复现构建步骤、权限用途和测试证据。表单之外的功能、多版本更新或更多目标请直接按[市场审核指南](market.md)提交 PR，只增改自己的 `marketplaces/reviewed/<owner>.<repo>.<id>.json`，不提交二进制，不改内置索引。每个目标的 `url` 是相对暂存路径，`download_url` 是固定版本的公开下载地址。

## 维护者处理

1. 核实提交人和项目归属。具有写权限的维护者在原仓库为仍打开的申请添加 `review-plugin` 标签（首次使用需维护者创建该标签）。只有本次标记时的表单快照会进入处理流程。
2. 工作流仅使用主分支上的受信脚本，将审核记录提交到 `plugin-review/<owner>.<repo>.<id>.json` 分支。它不访问投稿地址，不运行投稿代码，不写 main 或发送评论。在 Actions 运行摘要中点比较链接，人工核对变更仅为新增一份记录，再点 **Create pull request**。重复身份或已有同名分支会阻止新投稿。若仓库禁止分支写入，改走普通 PR。
3. 在独立审核环境核实来源和程序，按记录的 `url` 将核实过的包暂存到 `marketplaces/reviewed/packages/<owner>/<repo>/<id>/<version>/<target>.zip`。从可信工作树运行 `pwsh -NoProfile -File scripts/verify-review.ps1`，核对程序、平台架构、清单、大小和三份指纹。脚本不会替人审核代码、发布者或权限。不要把未审核投稿中的脚本放进有写权限的流水线执行。
4. 审核通过再合并。下一次官方构建读取已合并的审核记录和对应包，生成市场快照。已发布客户端不会自动信任新记录，需等包含新快照的版本发布。上架不授予内置特权。

本地运行 `python -B scripts/test_submission.py` 可用合成事件检查生成与拒绝路径。需要检查 JSON 结构时追加 `--sample target/submission-example`，示例指纹只用于本地测试。
