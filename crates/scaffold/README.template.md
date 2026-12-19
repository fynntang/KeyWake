# {id} · KeyWake

[中文入门](https://github.com/fynntang/KeyWake/blob/main/docs/first-plugin.md) · [English tutorial](https://github.com/fynntang/KeyWake/blob/main/docs/first-plugin.en.md)

这是一个计数按钮。每点一次，数字就加一。下面的命令在本文件所在目录执行，只选你的系统。需要 Rust 稳定版、Windows 的 Visual Studio C++ 构建工具和 Windows SDK，或 Mac 的 Xcode 和 Metal 工具。首次构建需下载依赖，请保留 `vendor/keywake`。

This project builds a counter. Run the block for your system in the folder containing this README. Install stable Rust and either Visual Studio C++ Build Tools with the Windows SDK or Xcode with the Metal toolchain. Cargo downloads dependencies on the first build. Keep the bundled SDK in `vendor/keywake`.

## Windows · PowerShell

```powershell
cargo build --release --target-dir target
if ($LASTEXITCODE) { throw 'Build failed' }
$dest = 'target/run/{id}'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
Copy-Item -LiteralPath 'plugin.json','locales','assets','target/release/{id}.exe' -Destination $dest -Recurse -Force
```

## macOS · Terminal

```sh
cargo build --release --target-dir target &&
mkdir -p target/run/{id} &&
cp -R plugin.json locales assets target/release/{id} target/run/{id}/ &&
chmod +x target/run/{id}/{id}
```

## 在轻唤中试用

1. 打开轻唤 → 插件市场 → 开发者模式。确认风险后，点「加载未打包的插件」，选择 `target/run/{id}`。原生程序拥有当前用户权限，只加载你信任的代码。
2. 在轻唤搜索 `{id}`，回车，点一下按钮，计数应从 0 变成 1。
3. 在设置 → 已安装插件中选它，点「结束运行」。修改 `src/main.rs`，把 `this.0 += 1` 改成 `this.0 += 2`。重跑上面的命令，按 F5 重扫，再打开，点一次应显示 2。

## Try it in KeyWake

1. Open Plugin marketplace → Developer mode. Review the warning and choose **Load unpacked**. Select `target/run/{id}`. Native plugins run with your account’s privileges. Only load code you trust.
2. Search for `{id}`, press Enter, then click the button. The count should change from 0 to 1.
3. In Settings, select the installed plugin and choose **Stop plugin**. In `src/main.rs`, change `this.0 += 1` to `this.0 += 2`. Repeat the build and copy commands above. Press F5 in KeyWake, reopen the plugin and click once. You should see 2.

图标 / Icon · `assets/icon.png` · 256 × 256 PNG. [SDK](https://github.com/fynntang/KeyWake/blob/main/docs/sdk.md) · [投稿前填写作者和反馈地址 / Set your author and feedback page before submission](https://github.com/fynntang/KeyWake/blob/main/docs/submission.md)
