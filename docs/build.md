# 在本机从源码构建轻唤

[文档导航](README.md) · [开发一个插件](first-plugin.md) · [发行与增量打包](distribution.md)

只想开发插件可以直接用便携版里的生成器。以下命令用于修改启动器或检查整个项目。

## 准备源码

安装 Git 和[稳定版 Rust](https://rustup.rs/)。在可写目录打开 PowerShell 或终端，运行以下命令。已有源码时直接进入仓库根目录。

```sh
git clone https://github.com/fynntang/KeyWake.git
cd KeyWake
rustc -vV
```

查看输出中的 `host`，用与本机架构匹配的工具链。首次构建需要联网下载依赖。以下操作不需要发布权限。

## Windows

安装 PowerShell 7.3 以上版本和 Visual Studio C++ 桌面开发工具，包含 Windows SDK。ARM64 还需要对应的 MSVC 工具。在仓库根目录用 PowerShell 7 运行。

```powershell
$triple = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
./scripts/build.ps1 -BundleName KeyWake-Local -Target $triple
```

入口是 `target\KeyWake-Local\KeyWake.exe`。如需验包，请先完成下面的检查再运行。这是本地验证包，七款插件归档放在 `market\packages` 中，需在市场手动安装。已有同名输出时请换新的 BundleName，避免覆盖。

要检查文件是否齐全，请用**尚未打开过**的干净构建目录验包，避免把配置和个人数据装进去。以下命令只用于新构建。

```powershell
[IO.Compression.ZipFile]::CreateFromDirectory("$PWD/target/KeyWake-Local", "$PWD/target/KeyWake-Local-$triple.zip")
./scripts/verify-package.ps1 -BundleName KeyWake-Local -Target $triple
```

看到 `0 preinstalled plugins` 和 `7 verified plugin ZIPs` 表示零预装且七个归档通过校验。

## macOS

安装 Xcode、Metal 工具链和 Python 3.11 以上版本。打开 Xcode 完成初始化。用本机架构的终端，先检查 `xcrun metal --version`。若不可用，在 Xcode 的组件设置中安装 Metal 工具链。

```sh
mkdir -p target
triple=$(rustc -vV | awk '/^host:/ {print $2}')
version=$(python3 -c 'import tomllib; print(tomllib.load(open("launcher/Cargo.toml","rb"))["package"]["version"])')
python3 -B scripts/increment.py --target "$triple" --output target/local-plan.json &&
python3 -B scripts/mac.py --target "$triple" --version "$version" --plan target/local-plan.json --out target/local-mac
```

在 `target/local-mac` 中找到 Portable ZIP，解压后打开 KeyWake.app。使用空输出目录。脚本还会生成 PKG 和四个插件归档，并检查架构、依赖和临时签名。

Mac 脚本生成发行格式的市场地址，不会启动本地下载服务。未发布的地址或与公开版本指纹不同的本地包无法从市场安装。要验证自己的插件，使用[开发者模式](first-plugin.md)。本机应用共用 `~/Library/Application Support/KeyWake`，验证新版本请用隔离账户。

## 查找代码

- [启动器](../launcher/)负责搜索、设置和插件窗口。[公共库](../crates/)包含目录、通信、平台适配、界面和语言资源。
- [SDK](../sdk/)供插件作者使用。[插件源码](../plugins/)按插件分目录，清单和语言资源随插件维护。
- [市场条目](../marketplaces/index.json)与[第三方审核记录](../marketplaces/reviewed/)分开维护。发布前看[审核步骤](market.md)。
