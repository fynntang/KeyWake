"""Build one native macOS release on a matching Mac with Xcode and Python 3.11+."""
import argparse
import json
import os
import platform
import plistlib
import re
import shutil
import subprocess
import tempfile
import tomllib
import zipfile
from pathlib import Path

import increment as inc

IDS = {"scratchpad", "todo", "markdown", "structured-data"}
BUNDLE = "com.github.fynntang.KeyWake"


def check(ok, message):
    if not ok:
        raise ValueError(message)


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def native(path, arch):
    check(run("lipo", "-archs", path) == arch, f"unexpected architecture: {path}")
    for lib in run("otool", "-L", path).splitlines()[1:]:
        check(lib.strip().startswith(("/usr/lib/", "/System/Library/")), f"unbundled dependency: {lib}")


def sign(path):
    run("codesign", "--force", "--sign", "-", "--timestamp=none", path)
    run("codesign", "--verify", "--strict", path)


def pack_plugin(source, binary, archive, target, tag):
    files = {source.name: binary}
    for name in ("plugin.json", "assets/icon.png", "locales/zh.json", "locales/en.json"):
        files[name] = source / name
    with zipfile.ZipFile(archive, "x", zipfile.ZIP_DEFLATED) as z:
        for name, path in files.items():
            check(not path.is_symlink() and path.is_file(), f"bad input: {path}")
            z.write(path, name)
    size = sum(p.stat().st_size for p in files.values())
    check(0 < size <= 128 << 20 and archive.stat().st_size <= 64 << 20, "plugin too large")
    with zipfile.ZipFile(archive) as z:
        check(z.getinfo(source.name).external_attr >> 16 & 0o111, "missing executable mode")
        for name, path in files.items():
            check(z.read(name) == path.read_bytes(), f"ZIP mismatch: {name}")
    return dict(target=target, url=f"{inc.RELEASE}{tag}/{archive.name}",
                bytes=archive.stat().st_size, sha256=inc.digest(archive.read_bytes()),
                executable_sha256=inc.digest(binary.read_bytes()),
                manifest_sha256=inc.digest(files["plugin.json"].read_bytes())), size


def build(args, tmp):
    version, target, out = args.version, args.target, args.out.resolve()
    arch = "arm64" if target.startswith("aarch64-") else "x86_64"
    check(platform.system() == "Darwin" and platform.machine() == arch, "use matching native Mac runner")
    check(re.fullmatch(r"0\.0\.0-alpha\.[0-9]{14}", version), "invalid version")
    check(tomllib.loads(Path("launcher/Cargo.toml").read_text())["package"]["version"] == version,
          "launcher version mismatch")
    tag = inc.release_tag(version, args.tag)
    plan = inc.load(args.plan)
    check(plan["target"] == target and plan["version"] == 1 and set(plan["inputs"]) == IDS
          and type(plan["build_host"]) is bool and inc.valid_hash(plan["host_input"])
          and set(plan["reuse"]) <= IDS, "wrong increment plan")
    check(not out.exists() or not any(out.iterdir()), "use an empty output directory")
    out.mkdir(parents=True, exist_ok=True)
    app = tmp / "KeyWake.app"
    contents = app / "Contents"
    resources = contents / "Resources"
    market = resources / "market"
    (market / "assets").mkdir(parents=True)
    bin_dir = contents / "MacOS"
    bin_dir.mkdir()
    index = inc.load(Path("marketplaces/index.json"))
    index["plugins"] = [p for p in index["plugins"] if p["id"] in IDS]
    check(len(index["plugins"]) == len(IDS) and {p["id"] for p in index["plugins"]} == IDS,
          "missing macOS listing")
    cargo = ["cargo", "build", "--locked", "--release", "--target", target]
    release = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / target / "release"
    os.environ["MACOSX_DEPLOYMENT_TARGET"] = "12.0"
    os.environ["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join([
        f"--remap-path-prefix={Path.home()}=/builder", f"--remap-path-prefix={inc.ROOT}=/keywake"
    ])
    selected = []
    for item in index["plugins"]:
        name = item["id"]
        folder = Path("plugins", name)
        manifest = inc.load(folder / "plugin.json")
        check(item["owner"] == "fynntang" and item["repo"] == "keywake"
              and manifest["system"] is True and manifest["executable"] == name
              and item["icon"] == f"assets/{name}.png"
              and all(item[k] == manifest[k] for k in ("id", "author", "version", "feedback")),
              f"manifest mismatch: {name}")
        shutil.copyfile(folder / "assets/icon.png", market / item["icon"])
        if name not in plan["reuse"]:
            selected.extend(["-p", name + "@" + item["version"]])
    if selected:
        run(*cargo, *selected)
    for item in index["plugins"]:
        name = item["id"]
        folder = Path("plugins", name)
        item["platforms"] = [target]
        if name in plan["reuse"]:
            item["packages"] = [plan["reuse"][name]]
            item["bundled_bytes"] = plan["bundled_bytes"][name]
            previous = dict(inputs=plan["inputs"], plugins=[item])
            check(inc.reuse_entry(previous, item, target, plan["inputs"][name],
                                  inc.digest((folder / "plugin.json").read_bytes())),
                  f"invalid reuse: {name}")
        else:
            binary = tmp / name
            shutil.copy(release / name, binary)
            native(binary, arch)
            sign(binary)
            archive = out / f"KeyWake-Plugin-{name}-{target}.zip"
            pkg, size = pack_plugin(folder, binary, archive, target, tag)
            item.update(packages=[pkg], bundled_bytes=size)

    data = json.dumps(index, ensure_ascii=False, indent=2).encode()
    check(len(data) <= 512 << 10, "oversized index")
    (market / "index.json").write_bytes(data)
    (out / "index.json").write_bytes(data)
    if not plan["build_host"]:
        return
    os.environ["KEYWAKE_INDEX_SHA"] = inc.digest(data)
    os.environ.pop("KEYWAKE_PANEL_SHA", None)
    run(*cargo, "-p", "keywake")
    executable = bin_dir / "KeyWake"
    shutil.copy(release / "KeyWake", executable)
    native(executable, arch)
    shutil.copyfile("LICENSE", resources / "LICENSE.txt")
    icons = tmp / "KeyWake.iconset"
    icons.mkdir()
    for length in (16, 32, 128, 256, 512):
        for scale in (1, 2):
            dim = str(length * scale)
            icon = f"icon_{length}x{length}" + ("@2x" if scale == 2 else "") + ".png"
            run("sips", "-z", dim, dim, "launcher/assets/keywake.png", "--out", icons / icon)
    run("iconutil", "-c", "icns", icons, "-o", resources / "KeyWake.icns")
    info = dict(CFBundleIdentifier=BUNDLE, CFBundleName="KeyWake", CFBundlePackageType="APPL",
                CFBundleExecutable="KeyWake", CFBundleIconFile="KeyWake.icns",
                CFBundleShortVersionString=version.split("-")[0], CFBundleVersion=version.split(".")[-1],
                LSMinimumSystemVersion=os.environ["MACOSX_DEPLOYMENT_TARGET"],
                NSAppleEventsUsageDescription="KeyWake opens Terminal to run a command only when you confirm it in the launcher.",
                NSHighResolutionCapable=True, NSPrincipalClass="NSApplication")
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    sign(app)
    check(version in run(executable, "--version"), "unexpected launcher version")
    portable = out / f"KeyWake-Portable-{target}.zip"
    run("ditto", "-c", "-k", "--keepParent", "--norsrc", app, portable)
    with zipfile.ZipFile(portable) as z:
        check(z.read("KeyWake.app/Contents/Resources/market/index.json") == data, "wrong portable index")
        check(z.getinfo("KeyWake.app/Contents/MacOS/KeyWake").external_attr >> 16 & 0o111,
              "portable executable mode missing")
    setup = out / f"KeyWake-Setup-{target}.pkg"
    run("pkgbuild", "--component", app, "--install-location", "/Applications",
        "--identifier", BUNDLE, "--version", info["CFBundleVersion"], setup)
    expanded = tmp / "expanded"
    run("pkgutil", "--expand-full", setup, expanded)
    installed = next(expanded.rglob("KeyWake.app"))
    run("codesign", "--verify", "--strict", installed)
    check((installed / "Contents/Resources/market/index.json").read_bytes() == data, "wrong setup index")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=["x86_64-apple-darwin", "aarch64-apple-darwin"], required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--tag")
    parser.add_argument("--plan", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    options = parser.parse_args()
    options.plan = options.plan.resolve()
    options.out = options.out.resolve()
    os.chdir(inc.ROOT)
    with tempfile.TemporaryDirectory() as folder:
        build(options, Path(folder))
