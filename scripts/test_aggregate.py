"""Synthetic 4-runner fixture. Never executes a generated file."""
import json
import plistlib
import struct
import tempfile
import tomllib
import unittest
import zipfile
from pathlib import Path

import aggregate as agg
import increment as inc


def fixture(folder, target, version, build_host=True):
    folder.mkdir()
    win = target.endswith("-pc-windows-msvc")
    arm = target.startswith("aarch64-")
    native = (b"MZ" + bytes(58) + struct.pack("<I", 64) + b"PE\0\0" + struct.pack("<H", 0xaa64 if arm else 0x8664)
              if win else struct.pack("<II", 0xfeedfacf, 0x100000c if arm else 0x1000007))
    index = inc.load(inc.ROOT / "marketplaces/index.json")
    if not win:
        index["plugins"] = [p for p in index["plugins"] if p["id"] in agg.MAC_IDS]
    plan = dict(host_input="b"*64, build_host=build_host, version=1, target=target, inputs={}, reuse={}, bundled_bytes={})
    for item in index["plugins"]:
        name = item["id"]
        plan["inputs"][name] = "f"*64
        root = inc.ROOT / "plugins" / name
        archive = folder / f"KeyWake-Plugin-{name}-{target}.zip"
        with zipfile.ZipFile(archive, "x") as z:
            info = zipfile.ZipInfo(name + (".exe" if win else ""))
            info.external_attr = 0o100755 << 16
            z.writestr(info, native)
            for resource in ["plugin.json", "assets/icon.png", "locales/zh.json", "locales/en.json"]:
                z.write(root / resource, resource)
            size = sum(i.file_size for i in z.infolist())
        pkg = dict(target=target, bytes=archive.stat().st_size, sha256=inc.digest(archive.read_bytes()),
                   url=inc.RELEASE + f"{inc.release_tag(version)}/{archive.name}", executable_sha256=inc.digest(native),
                   manifest_sha256=inc.digest((root / "plugin.json").read_bytes()))
        if name == "todo" and target == "x86_64-pc-windows-msvc":
            pkg["url"] = inc.RELEASE + f"v0.0.1/{archive.name}"
            plan["reuse"][name] = pkg
            plan["bundled_bytes"][name] = size
            archive.unlink()
        item.update(packages=[pkg], platforms=[target], bundled_bytes=size)
    data = json.dumps(index).encode()
    (folder / "index.json").write_bytes(data)
    (folder / "plan.json").write_text(json.dumps(plan))
    if not build_host:
        return
    with zipfile.ZipFile(folder / f"KeyWake-Portable-{target}.zip", "x") as z:
        z.writestr(("" if win else "KeyWake.app/Contents/Resources/") + "market/index.json", data)
        z.writestr("KeyWake.exe" if win else "KeyWake.app/Contents/MacOS/KeyWake",
                   native + version.encode() + inc.digest(data).encode())
        if not win:
            z.writestr("KeyWake.app/Contents/Info.plist",
                       plistlib.dumps(dict(CFBundleVersion=version.split(".")[-1])))
    (folder / (f"KeyWake-Setup-{target}" + (".msi" if win else ".pkg"))).write_bytes(
        bytes.fromhex("d0cf11e0a1b11ae1") if win else b"xar!")


class Aggregate(unittest.TestCase):
    def test_plugin_only(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as tmp, patch.dict("os.environ", KEYWAKE_RELEASE_TAG="v0.0.0-alpha.20261220012345"):
            source = Path(tmp) / "downloads"
            source.mkdir()
            for target in inc.TARGETS:
                fixture(source / target, target, "0.0.0-alpha.20261219153212", False)
            publish = Path(tmp) / "publish"
            agg.aggregate(source, publish)
            self.assertFalse(list(publish.glob("KeyWake-Setup-*")))
            self.assertFalse(list(publish.glob("KeyWake-Portable-*")))
            for record in inc.load(publish / "baseline.json")["targets"].values():
                self.assertEqual(record["host_input"], "b"*64)

    def test_matrix(self):
        version = tomllib.loads((inc.ROOT / "launcher/Cargo.toml").read_text("utf-8"))["package"]["version"]
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "downloads"
            source.mkdir()
            for target in inc.TARGETS:
                fixture(source / target, target, version)
            publish = Path(tmp) / "publish"
            agg.aggregate(source, publish)
            for p in inc.load(publish / "index.json")["plugins"]:
                self.assertNotIn("bundled_bytes", p)
                self.assertEqual(len(p["packages"]), 4 if p["id"] in agg.MAC_IDS else 2)
            self.assertEqual(len(inc.load(publish / "baseline.json")["targets"]), 4)
            self.assertEqual(len((publish / "SHA256SUMS.txt").read_text().splitlines()), 29)
            path = source / "aarch64-pc-windows-msvc/KeyWake-Plugin-todo-aarch64-pc-windows-msvc.zip"
            path.write_bytes(b"tampered")
            with self.assertRaises(ValueError):
                agg.aggregate(source, Path(tmp) / "bad")
            path.unlink()
            with self.assertRaises(FileNotFoundError):
                agg.aggregate(source, Path(tmp) / "missing")
            with self.assertRaises(ValueError):
                agg.native(struct.pack("<II", 0xfeedfacf, 0x1000007), "aarch64-apple-darwin")


if __name__ == "__main__":
    unittest.main()
