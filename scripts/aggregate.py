"""Combine verified native runner artifacts without publishing or downloading anything."""
import argparse
import copy
import hashlib
import json
import plistlib
import shutil
import struct
import tomllib
import zipfile
from pathlib import Path

import increment as inc
from mac import IDS as MAC_IDS


def require(ok, subject):
    if not ok:
        raise ValueError(f"Invalid release artifact: {subject}")


def native(data, target):
    arm = target.startswith("aarch64-")
    if target.endswith("-pc-windows-msvc"):
        require(data.startswith(b"MZ"), target)
        pos = struct.unpack_from("<I", data, 60)[0]
        require(data[pos:pos+6] == b"PE\0\0" + struct.pack("<H", 0xaa64 if arm else 0x8664), target)
    else:
        require(struct.unpack_from("<II", data) == (0xfeedfacf, 0x100000c if arm else 0x1000007), target)


def verify_host(folder, target, version):
    windows = target.endswith("-pc-windows-msvc")
    setup = folder / ("KeyWake-Setup-" + target + (".msi" if windows else ".pkg"))
    with setup.open("rb") as f:
        require(f.read(8).startswith(bytes.fromhex("d0cf11e0a1b11ae1") if windows else b"xar!"), setup)
    portable = folder / f"KeyWake-Portable-{target}.zip"
    with zipfile.ZipFile(portable) as z:
        base = "" if windows else "KeyWake.app/Contents/Resources/"
        data = (folder / "index.json").read_bytes()
        require(z.read(base + "market/index.json") == data, portable)
        app = z.read("KeyWake.exe" if windows else "KeyWake.app/Contents/MacOS/KeyWake")
        native(app, target)
        require(version.encode() in app and inc.digest(data).encode() in app, portable)
        if not windows:
            info = plistlib.loads(z.read("KeyWake.app/Contents/Info.plist"))
            require(info["CFBundleVersion"] == version.split(".")[-1], portable)
        require(len(set(z.namelist())) == len(z.namelist()) and not any(
            n.lower().endswith(".zip") or "plugins" in n.split("/") for n in z.namelist()), portable)
    return [setup, portable]


def verify_plugin(path, item, target):
    pkg, = item["packages"]
    name = item["id"]
    exe = name + (".exe" if target.endswith("-pc-windows-msvc") else "")
    require(path.stat().st_size == pkg["bytes"] and inc.digest(path.read_bytes()) == pkg["sha256"], path)
    with zipfile.ZipFile(path) as z:
        resources = {"plugin.json", "assets/icon.png", "locales/en.json", "locales/zh.json"}
        require(len(z.namelist()) == 5 and set(z.namelist()) == resources | {exe}, path)
        require(sum(i.file_size for i in z.infolist()) == item["bundled_bytes"], path)
        binary = z.read(exe)
        native(binary, target)
        require(inc.digest(binary) == pkg["executable_sha256"], path)
        if not target.endswith("-pc-windows-msvc"):
            require(z.getinfo(exe).external_attr >> 16 & 0o111, path)
        for resource in resources:
            require(z.read(resource) == (inc.ROOT / "plugins" / name / resource).read_bytes(), path)


def aggregate(source, output, tag=None):
    version = tomllib.loads((inc.ROOT / "launcher/Cargo.toml").read_text("utf-8"))["package"]["version"]
    tag = inc.release_tag(version, tag)
    prefix = inc.RELEASE + tag + "/"
    catalog = inc.load(inc.ROOT / "marketplaces/index.json")
    entries = {p["id"]: p for p in catalog["plugins"]}
    merged = copy.deepcopy(catalog)
    listings = {p["id"]: p for p in merged["plugins"]}
    for item in listings.values():
        item.update(platforms=[], packages=[])
        item.pop("bundled_bytes", None)
    baseline = {"version": 1, "targets": {}}
    assets = []
    require({p.name for p in source.iterdir()} == set(inc.TARGETS), source)
    for target in inc.TARGETS:
        folder = source / target
        plan = inc.load(folder / "plan.json")
        require(type(plan["build_host"]) is bool and inc.valid_hash(plan["host_input"]), target)
        files = verify_host(folder, target, version) if plan["build_host"] else []
        index = inc.load(folder / "index.json")
        ids = MAC_IDS if target.endswith("-apple-darwin") else set(entries)
        require(plan["version"] == index["version"] == 1 and plan["target"] == target
                and set(plan["inputs"]) == ids and set(plan["reuse"]) <= ids
                and all(map(inc.valid_hash, plan["inputs"].values())), target)
        require(index["name"] == catalog["name"] and len(index["plugins"]) == len(ids)
                and {p["id"] for p in index["plugins"]} == ids, target)
        record = dict(host_input=plan["host_input"], inputs=plan["inputs"], plugins=index["plugins"])
        baseline["targets"][target] = record
        for item in index["plugins"]:
            name = item["id"]
            expected = entries[name] | dict(platforms=[target], packages=item["packages"],
                                             bundled_bytes=item["bundled_bytes"])
            require(item == expected and len(item["packages"]) == 1, name)
            manifest = inc.ROOT / "plugins" / name / "plugin.json"
            require(inc.reuse_entry(record, item, target, plan["inputs"][name],
                                    inc.digest(manifest.read_bytes())), name)
            pkg, = item["packages"]
            if name in plan["reuse"]:
                require(pkg == plan["reuse"][name] and not pkg["url"].startswith(prefix)
                        and plan["bundled_bytes"][name] == item["bundled_bytes"], name)
            else:
                path = folder / f"KeyWake-Plugin-{name}-{target}.zip"
                require(pkg["url"] == prefix + path.name, name)
                verify_plugin(path, item, target)
                files.append(path)
            listings[name]["platforms"].append(target)
            listings[name]["packages"].append(pkg)
        require({p.name for p in folder.iterdir()} == {"index.json", "plan.json", *(p.name for p in files)}, folder)
        assets.extend(files)

    require(not output.exists() or not any(output.iterdir()), output)
    output.mkdir(parents=True, exist_ok=True)
    for path in assets:
        shutil.copyfile(path, output / path.name)
    for name, data in [("index", merged), ("baseline", baseline)]:
        (output / f"{name}.json").write_bytes((json.dumps(data, ensure_ascii=False, indent=2) + "\n").encode())
    with (output / "SHA256SUMS.txt").open("x", encoding="ascii", newline="\n") as sums:
        for path in sorted(output.iterdir()):
            if path.name != "SHA256SUMS.txt":
                with path.open("rb") as f:
                    sums.write(f"{hashlib.file_digest(f, 'sha256').hexdigest()}  {path.name}\n")
    print(f"{tag}: {len(assets)} assets, {len(baseline['targets'])} targets")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--tag")
    args = parser.parse_args()
    aggregate(args.source, args.output, args.tag)
