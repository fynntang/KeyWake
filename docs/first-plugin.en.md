# Build a click counter

[简体中文](first-plugin.md) | English · [Documentation index (Chinese)](README.md)

Build a button that counts clicks, load it in KeyWake, then make it count by twos. The launcher includes the example and the SDK. You don't need a repository checkout or a marketplace account.

## 1. Get the tools

- Download the **Portable** archive for your system from [Releases](https://github.com/fynntang/KeyWake/releases). Extract it and check that KeyWake opens.
- Install [stable Rust](https://rustup.rs/). Run `cargo --version` and `rustc -vV`. The `host` triple should match the target in the archive name. The first build downloads dependencies.
- **Windows** — Install Visual Studio Build Tools with **Desktop development with C++**, including MSVC and the Windows SDK.
- **macOS** — Install Xcode, open it once, then check `xcrun metal --version`. If needed, install the Metal toolchain in Xcode's Components settings.

## 2. Create the project

Follow only the commands for your system. They create a new folder called `keywake-lab` in your home directory. Pick a different name if it already exists. Stop if any command fails.

**Windows** — Open PowerShell in the extracted folder containing `KeyWake.exe`.

```powershell
$kw = (Resolve-Path .\KeyWake.exe).Path
New-Item -ItemType Directory -Path "$HOME\keywake-lab" -ErrorAction Stop | Set-Location
& $kw plugin new my-tool | Out-Host
if ($LASTEXITCODE -ne 0) { throw "plugin new failed" }
Set-Location .\my-tool
```

**macOS** — In Terminal, go to the folder containing `KeyWake.app`. If you moved it to Applications, run `cd /Applications` first.

```sh
kw="$PWD/KeyWake.app/Contents/MacOS/KeyWake"
mkdir "$HOME/keywake-lab" && cd "$HOME/keywake-lab" &&
  "$kw" plugin new my-tool && cd my-tool
```

You should now be in `keywake-lab/my-tool` with `Cargo.toml`, `plugin.json` and `src/main.rs`. Keep `vendor/keywake` with the project when you move it. It contains the SDK.

## 3. Build and stage the plugin

Use the same terminal. Leave off `--locked` on the first build so Cargo can update the template's lockfile.

**Windows · PowerShell**

```powershell
cargo build --release --target-dir target
if ($LASTEXITCODE -ne 0) { throw "Build failed" }
$run = '.\target\run\my-tool'
New-Item -ItemType Directory -Force -Path $run | Out-Null
Copy-Item .\plugin.json, .\target\release\my-tool.exe -Destination $run
Copy-Item .\assets, .\locales -Destination $run -Recurse -Force
```

**macOS · Terminal**

```sh
cargo build --release --target-dir target &&
  mkdir -p target/run/my-tool &&
  cp -R plugin.json assets locales target/release/my-tool target/run/my-tool/ &&
  chmod +x target/run/my-tool/my-tool
```

Check `target/run/my-tool` for `plugin.json`, `assets`, `locales` and the executable. Windows uses `my-tool.exe`. On a Mac the executable is `my-tool`.

## 4. Try it in KeyWake

1. Search for “Plugin marketplace” in KeyWake. Turn on **Developer mode** at the top right, read the warning and choose **Confirm and enable**. Native plugins run with your account's privileges. Only load code you trust.
2. Click **Load unpacked** and choose the **`target/run/my-tool` folder**. Ignore any older Alpha prompt suggesting you copy files into `plugins/local`.
3. Back in KeyWake, search for `my-tool` and press Enter. Click the “Hello, KeyWake!” button twice. The count should go from 0 to 2.

## 5. Make each click count twice

1. In **Settings → Installed plugins**, select **Hello KeyWake** and choose **Stop plugin** if it's running. Closing the window can leave the process running.
2. In `src/main.rs`, change `this.0 += 1;` to `this.0 += 2;` and save. Keep the next line, `cx.notify();`, so the window redraws.
3. Repeat step 3 from the project folder. Press **F5** in KeyWake search or choose **Rescan plugins and apps** in Installed plugins. Reopen the counter. Two clicks should now give **4**.

Can't find it? Check that Developer mode is on, you picked the folder containing the executable and the build matches KeyWake's architecture. If clicks still add one, stop the old process and copy the new executable again.

To personalize the plugin, edit the names and keywords in `plugin.json` and replace `assets/icon.png` with one static 256×256 PNG up to 1 MiB. Transparency is supported.

Further reading in Chinese · [SDK and packaging](sdk.md) · [Permissions](permissions.md) · [Submit a plugin](submission.md)
