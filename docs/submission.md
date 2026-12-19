# 把插件提交给轻唤

[文档首页](README.md) · [先在本机试用插件](first-plugin.md) · [审核规则](market.md)

第一次提交单个 Windows x64 版本，填写 [GitHub「添加插件」表单](https://github.com/fynntang/KeyWake/issues/new?template=add-plugin.yml)。已有插件更新、macOS、Windows ARM64、多平台或自定义反馈接口，请直接提交 Pull Request（PR）。

**提交后先由维护者审核。** 合并仅保存审核记录。目前四平台自动发行只打包轻唤项目的插件，第三方记录可供本地审核试装，尚不会自动出现在用户的市场中。

## 1. 准备要交给用户的 ZIP

用自己的公开仓库和固定版本，例如 `sample/tools` 的 `hello` 版本 `1.0.0`。下面是 ZIP 打开后直接看到的内容，不要多套一层目录。

```text
plugin.json
hello.exe
assets/icon.png
locales/zh.json
locales/en.json
```

- macOS 的入口叫 `hello`，保留可执行权限。每个[目标](distribution.md#四个构建目标)单独打包，不能只改文件名。
- 清单用 `protocol: 1`、`system: false`，`id` 和 `executable` 都写 `hello`。表单使用 256 × 256 PNG，清单的 `icon` 填 `assets/icon.png`。
- 发布到自己仓库的固定版本，例如 `https://github.com/sample/tools/releases/download/v1.0.0/hello.zip`。请勿用 latest、临时链接或覆盖旧附件。

## 2. 计算表单里的四个数字

先把最终 ZIP 解压到空目录 `unpacked`，在 ZIP 所在目录执行。大小按字节算，三个 SHA-256 分别对应 ZIP、解出的程序和原始清单。不要先编辑清单或重新打包，换行变化也会改变指纹。

**Windows PowerShell**

```powershell
(Get-Item ./hello.zip).Length
Get-FileHash -Algorithm SHA256 -LiteralPath ./hello.zip, ./unpacked/hello.exe, ./unpacked/plugin.json |
  ForEach-Object { $_.Hash.ToLowerInvariant() + '  ' + $_.Path }
```

**macOS 终端**

```sh
wc -c < hello.zip
shasum -a 256 hello.zip unpacked/hello unpacked/plugin.json
```

只复制大小和哈希值，别贴本机路径、令牌或用户数据。审核材料还要写明源码提交、构建步骤、权限用途、网络与数据使用、测试结果。

## 3. 选一种提交方式

**用表单**时，仓库用小写 `owner/repo`，插件 ID 用小写字母开头，只含小写字母、数字、短横线或下划线，最多 64 个字符。反馈页填该仓库已开启的 `https://github.com/<owner>/<repo>/issues`。作者、版本、中英文名称、简介和更新说明要与清单一致。每种语言各填一行，不改表单标题。

**直接提 PR** 时，在仓库根目录用 Python 3.11 或更新版本生成一份示例。Windows 用 `python`，macOS 通常用 `python3`。每次指定新的输出目录。

```sh
python -B scripts/test_submission.py --sample target/submission-example
```

打开生成的 `sample.tools.hello.json`，按[字段说明](market.md#核对审核记录)替换所有示例资料和指纹。只提交自己的 `marketplaces/reviewed/<owner>.<repo>.<id>.json`，把审核材料写进 PR 描述。不要提交 ZIP、改内置索引、改审核脚本或申请内置权限。
