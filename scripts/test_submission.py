"""Offline, synthetic issue events only."""
import argparse
import json
from pathlib import Path
import tempfile
import unittest
from submission import generate, parse


def event(**replacements):
    fields = {
        "GitHub 发布者与仓库": "sample/tools", "插件 ID": "hello", "作者或团队": "Sample",
        "版本": "1.0.0", "中文名称": "计数", "英文名称": "Counter",
        "中文简介": "本地计数", "英文简介": "Offline counter",
        "中文更新说明": "首次发布", "英文更新说明": "First release",
        "反馈页面": "https://github.com/sample/tools/issues", "平台与架构": "x86_64-pc-windows-msvc",
        "固定版本 ZIP 地址": "https://github.com/sample/tools/releases/download/v1.0.0/hello.zip",
        "ZIP 字节数": "1024", "ZIP SHA-256": "a"*64, "程序 SHA-256": "b"*64,
        "plugin.json SHA-256": "c"*64, "审核材料": "Local test only",
    }
    fields.update(replacements)
    body = "\r\n\r\n".join(f"### {k}\r\n\r\n{v}" for k, v in fields.items())
    return {"repository": {"full_name": "fynntang/KeyWake"}, "action": "labeled",
            "label": {"name": "review-plugin"}, "issue": {"state": "open", "body": body}}


class Submission(unittest.TestCase):
    def test_new_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp).resolve()
            path = generate(event(), out)
            self.assertEqual(path, out / "sample.tools.hello.json")
            data = json.loads(path.read_text("utf-8"))
            package = data["packages"][0]
            self.assertEqual(package["url"], "packages/sample/tools/hello/1.0.0/x86_64-pc-windows-msvc.zip")
            self.assertTrue(package["download_url"].endswith("/v1.0.0/hello.zip"))
            self.assertNotIn("system", data)
            with self.assertRaises(FileExistsError):
                generate(event(中文名称="覆盖"), out)
            self.assertEqual(json.loads(path.read_text("utf-8")), data)

    def test_rejected(self):
        for key, value in [
            ("插件 ID", "../file"), ("插件 ID", "con"), ("插件 ID", "a;echo"),
            ("GitHub 发布者与仓库", "dev-a/tools"), ("GitHub 发布者与仓库", "a/../../b"),
            ("版本", "latest"), ("中文名称", "x\u202ey"), ("ZIP 字节数", "67108865"),
            ("固定版本 ZIP 地址", "https://github.com/sample/tools/releases/download/v2.0.0/a.zip"),
            ("固定版本 ZIP 地址", "https://github.com/sample/tools/releases/download/v1.0.0/../a.zip"),
            ("平台与架构", "i686-pc-windows-msvc"), ("反馈页面", "http://unknown.invalid"),
            ("程序 SHA-256", "x"*64), ("plugin.json SHA-256", ""), ("ZIP SHA-256", "1"*63),
            ("作者或团队", "Team\n### 插件 ID\nother"),
        ]:
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                parse(event(**{key: value}))
        reserved = event(**{"GitHub 发布者与仓库": "fynntang/keywake", "插件 ID": "clipboard"})
        reserved["issue"]["body"] = reserved["issue"]["body"].replace("sample/tools", "fynntang/keywake")
        with self.assertRaises(ValueError):
            parse(reserved)
        with self.assertRaises(ValueError):
            parse(dict(event(), action="opened"))


def sample(folder, fixture):
    values = {}
    if fixture:
        item = json.loads(fixture.read_text("utf-8-sig"))
        pkg = item["packages"][0]
        source = f"{item['owner']}/{item['repo']}"
        changes = item["releases"][0]["changes"]
        values = {
            "GitHub 发布者与仓库": source, "插件 ID": item["id"], "作者或团队": item["author"],
            "版本": item["version"], "中文名称": item["name"]["zh"], "英文名称": item["name"]["en"],
            "中文简介": item["description"]["zh"], "英文简介": item["description"]["en"],
            "中文更新说明": changes["zh"], "英文更新说明": changes["en"],
            "反馈页面": item["feedback"]["page"], "平台与架构": pkg["target"],
            "固定版本 ZIP 地址": f"https://github.com/{source}/releases/download/v{item['version']}/hello.zip",
            "ZIP 字节数": pkg["bytes"], "ZIP SHA-256": pkg["sha256"],
            "程序 SHA-256": pkg["executable_sha256"], "plugin.json SHA-256": pkg["manifest_sha256"],
        }
    folder.mkdir(parents=True, exist_ok=True)
    print(generate(event(**values), folder.resolve()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--sample", type=Path)
    parser.add_argument("--fixture", type=Path)
    args = parser.parse_args()
    if args.sample:
        sample(args.sample, args.fixture)
    else:
        unittest.main()
