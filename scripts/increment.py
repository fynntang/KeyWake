"""Plan official plugin reuse against a maintainer-reviewed local baseline (Python 3.11+)."""
import argparse
import hashlib
import json
import re
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGETS = {"macos-x86_64": ("x86_64-apple-darwin", "x64"),
           "macos-aarch64": ("aarch64-apple-darwin", "arm64"),
           "windows-x86_64": ("x86_64-pc-windows-msvc", "x64"),
           "windows-aarch64": ("aarch64-pc-windows-msvc", "arm64")}
# Bump when build.ps1 changes the plugin payload or compilation rules.
FORMAT = "1:release:exe,plugin.json,assets/icon.png,locales/{zh,en}.json"
RELEASE = "https://github.com/fynntang/KeyWake/releases/download/"
HASHES = {"sha256", "executable_sha256", "manifest_sha256"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def load(path):
    def distinct(pairs):
        obj = dict(pairs)
        if len(obj) != len(pairs):
            raise ValueError(f"duplicate JSON field in {path}")
        return obj
    return json.loads(path.read_bytes(), object_pairs_hook=distinct)


def dependency_inputs(root, target, metadata):
    lock = tomllib.loads((root / "Cargo.lock").read_text("utf-8"))
    checksums = {(p["name"], p["version"], p.get("source")): p.get("checksum")
                 for p in lock["package"]}
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    workspace = tomllib.loads((root / "Cargo.toml").read_text("utf-8"))
    common = [FORMAT, target, workspace.get("profile"), workspace["workspace"].get("resolver")]
    for name in [".cargo/config.toml", ".cargo/config", "rust-toolchain.toml", "rust-toolchain"]:
        if (root / name).is_file():
            common.append((name, digest((root / name).read_bytes())))

    def key(pid):
        p = packages[pid]
        return p["name"], p["version"], p["source"]

    cache = {}
    def fingerprint(pid):
        if pid not in cache:
            p, node = packages[pid], nodes[pid]
            deps = [(d["name"], key(d["pkg"])) for d in node["deps"]
                    if any(k["kind"] != "dev" for k in d["dep_kinds"])]
            files = {}
            if not p["source"]:
                folder = Path(p["manifest_path"]).resolve().parent
                for path in folder.rglob("*"):
                    if path.is_file() and "target" not in path.relative_to(folder).parts:
                        files[path.relative_to(root).as_posix()] = digest(path.read_bytes())
            record = [key(pid), checksums[key(pid)], sorted(node["features"]), sorted(deps), files]
            cache[pid] = (record, [d["pkg"] for d in node["deps"]
                                   if any(k["kind"] != "dev" for k in d["dep_kinds"])])
        return cache[pid]

    def closure(folder):
        pending = [p["id"] for p in packages.values() if not p["source"]
                   and Path(p["manifest_path"]).resolve().parent == folder]
        if len(pending) != 1:
            raise ValueError(f"missing plugin crate {folder}")
        records = {}
        while pending:
            pid = pending.pop()
            if pid not in records:
                records[pid], children = fingerprint(pid)
                pending.extend(children)
        return digest(json.dumps([common, sorted(records.values())], sort_keys=True).encode())
    return closure


def valid_hash(value):
    return isinstance(value, str) and bool(re.fullmatch("[a-f0-9]{64}", value)) and value != "0"*64


def reuse_entry(previous, item, target, signature, manifest_hash):
    plugin = item["id"]
    if previous["inputs"].get(plugin) != signature:
        return None
    matches = [p for p in previous["plugins"] if all(p[k] == item[k] for k in ("owner", "repo", "id"))]
    if len(matches) != 1:
        return None
    old = matches[0]
    if old["version"] != item["version"] or target not in old["platforms"]:
        return None
    packages = [p for p in old["packages"] if p["target"] == target]
    if len(packages) != 1:
        return None
    package = packages[0]
    if set(package) != HASHES | {"target", "url", "bytes"}:
        return None
    if not all(valid_hash(package[k]) for k in HASHES) or package["manifest_sha256"] != manifest_hash:
        return None
    for size in (package["bytes"], old["bundled_bytes"]):
        if type(size) is not int or not 0 < size <= 64 * 1024 * 1024:
            return None
    os_name = target.split("-")[0]
    asset = f"KeyWake-Plugin-{plugin}-{os_name}-{TARGETS[target][1]}.zip"
    url = package["url"]
    legacy = target == "windows-x86_64" and url == RELEASE + f"v0.0.0-alpha.20261219132301/{plugin}.zip"
    if not legacy and not re.fullmatch(re.escape(RELEASE) + r"v[0-9]+\.[0-9]+\.[0-9]+(?:-alpha\.[0-9]{14})?/" + re.escape(asset), url):
        return None
    return package, old["bundled_bytes"]


def plan(root, target, metadata, baseline):
    closure = dependency_inputs(root, target, metadata)
    output = {"version": 1, "target": target, "inputs": {}, "reuse": {}, "bundled_bytes": {}}
    previous = baseline.get("targets", {}).get(target) if baseline.get("version") == 1 else None
    for item in load(root / "marketplaces/index.json")["plugins"]:
        plugin = item["id"]
        if (item["owner"], item["repo"]) != ("fynntang", "keywake") or not re.fullmatch("[a-z0-9-]+", plugin):
            raise ValueError("unexpected official identity")
        if target.startswith("macos-") and plugin not in {"scratchpad", "todo", "markdown", "structured-data"}:
            continue
        folder = root / "plugins" / plugin
        path = folder / "plugin.json"
        manifest = load(path)
        if manifest["id"] != plugin or manifest["version"] != item["version"] or plugin in output["inputs"]:
            raise ValueError(f"invalid official entry {plugin}")
        signature = closure(folder)
        output["inputs"][plugin] = signature
        if previous:
            result = reuse_entry(previous, item, target, signature, digest(path.read_bytes()))
            if result:
                output["reuse"][plugin], output["bundled_bytes"][plugin] = result
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    meta = subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked",
                                    "--filter-platform", TARGETS[args.target][0]], cwd=ROOT)
    result = plan(ROOT, args.target, json.loads(meta), load(args.baseline) if args.baseline else {})
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", "utf-8")
