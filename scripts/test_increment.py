import json
import tempfile
import unittest
from pathlib import Path

import increment as inc

TARGET = "x86_64-pc-windows-msvc"


class Increment(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        (self.root / "Cargo.toml").write_text('[workspace]\nresolver="3"')
        (self.root / "marketplaces").mkdir()
        self.meta = {"packages": [], "resolve": {"nodes": []}}
        plugins = []
        lock = ""
        for name in ["todo", "markdown", "sdk", "launcher"]:
            folder = self.root / ("plugins/" + name if name in ("todo", "markdown") else name)
            folder.mkdir(parents=True)
            lock += f'[[package]]\nname="{name}"\nversion="1"\n'
            self.meta["packages"].append(dict(name=name, id=name, source=None, version="1",
                                              manifest_path=str(folder / "Cargo.toml")))
            deps = []
            if folder.parent.name == "plugins":
                deps = [dict(name="sdk", pkg="sdk", dep_kinds=[dict(kind=None)])]
                record = dict(owner="fynntang", repo="keywake", id=name, version="1")
                path = folder / "plugin.json"
                path.write_text(json.dumps(record))
                package = dict(target=TARGET, url=inc.RELEASE + f"v0.0.1/KeyWake-Plugin-{name}-{TARGET}.zip",
                               sha256="a"*64, executable_sha256="b"*64, bytes=200,
                               manifest_sha256=inc.digest(path.read_bytes()))
                plugins.append(dict(record, platforms=[TARGET], packages=[package], bundled_bytes=400))
            self.meta["resolve"]["nodes"].append(dict(id=name, features=[], deps=deps))
        (self.root / "Cargo.lock").write_text(lock)
        (self.root / "marketplaces/index.json").write_text(json.dumps(dict(plugins=plugins)))
        self.base = {}
        initial = self.run_plan()
        self.assertFalse(initial["reuse"])
        self.assertTrue(initial["build_host"])
        self.old = dict(host_input=initial["host_input"], inputs=initial["inputs"], plugins=plugins)
        self.base = dict(version=1, targets={TARGET: self.old})

    def run_plan(self, target=TARGET):
        return inc.plan(self.root, target, self.meta, self.base)

    def test_dependency_closure(self):
        (self.root / "launcher/main.rs").write_text("new")
        lock = self.root / "Cargo.lock"
        lock.write_text(lock.read_text().replace('name="launcher"\nversion="1"', 'name="launcher"\nversion="2"'))
        self.meta["packages"][-1]["version"] = "2"
        self.assertTrue(self.run_plan()["build_host"])
        self.assertEqual(len(self.run_plan()["reuse"]), 2)

    def test_docs_do_not_trigger_release(self):
        (self.root / "README.md").write_text("home")
        (self.root / "docs").mkdir(exist_ok=True)
        (self.root / "docs/usage.md").write_text("guide")
        self.assertFalse(self.run_plan()["build_host"])
        self.assertEqual(len(self.run_plan()["reuse"]), 2)

    def test_plugin_only(self):
        self.assertFalse(self.run_plan()["build_host"])
        (self.root / "plugins/todo/icon.png").write_bytes(b"new")
        self.assertEqual(list(self.run_plan()["reuse"]), ["markdown"])
        self.assertFalse(self.run_plan()["build_host"])
        (self.root / "sdk/lib.rs").write_text("new")
        self.assertTrue(self.run_plan()["build_host"])
        self.assertFalse(self.run_plan()["reuse"])

    def test_new_target(self):
        for target in set(inc.TARGETS) - {TARGET}:
            self.assertFalse(self.run_plan(target)["reuse"])

    def test_pinned_asset(self):
        old = self.old["plugins"][0]
        p = old["packages"][0]
        p["url"] = inc.RELEASE + "v0.0.1/KeyWake-Plugin-todo-x86_64-pc-windows-msvc.zip"
        self.assertEqual(self.run_plan()["reuse"]["todo"], p)
        for obj, key, bad in [(old, "owner", "other"), (old, "version", "2"),
                              (p, "bytes", -1), (p, "target", "aarch64-pc-windows-msvc"),
                              (p, "url", p["url"] + "?other"), (p, "sha256", ""),
                              (p, "executable_sha256", "bad"), (p, "manifest_sha256", "a"*64)]:
            good = obj[key]
            obj[key] = bad
            self.assertNotIn("todo", self.run_plan()["reuse"])
            obj[key] = good


if __name__ == "__main__":
    unittest.main()
