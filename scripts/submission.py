"""Turn one GitHub Issue Form event into one new review record, offline."""
import json
from pathlib import Path
import re
import sys
import unicodedata

ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = ROOT / ".github/ISSUE_TEMPLATE/add-plugin.yml"
LABELS = re.findall(r"^      label: (.+)$", TEMPLATE.read_text("utf-8"), re.M)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def parse(event):
    issue = event["issue"]
    require(event["repository"]["full_name"] == "fynntang/KeyWake" and
            event["action"] == "labeled" and event["label"]["name"] == "review-plugin" and
            issue["state"] == "open" and "pull_request" not in issue, "Unexpected event")
    body = issue["body"].replace("\r\n", "\n").strip()
    fields = re.split(r"^### (.+)\n", body, flags=re.M)
    require(not fields[0] and fields[1::2] == LABELS, "Use the unmodified add-plugin form")
    (source, plugin, author, version, zh, en, desc_zh, desc_en, change_zh, change_en,
     feedback, target, download, size, archive, executable, manifest, audit) = (
        field.strip() for field in fields[2::2])
    require(audit and audit != "_No response_", "Missing review notes")
    for value, limit in ((author, 160), (zh, 160), (en, 160), (desc_zh, 1024),
                         (desc_en, 1024), (change_zh, 8192), (change_en, 8192)):
        require(value and value != "_No response_" and len(value.encode()) <= limit and
                all(unicodedata.category(c) not in ("Cc", "Cf", "Zl", "Zp") for c in value),
                "Invalid display text")
    require(re.fullmatch(r"[a-z0-9][a-z0-9-]{0,38}/[a-z0-9][a-z0-9._-]{0,79}", source)
            and not source.startswith("dev-") and source != "fynntang/keywake"
            and not source.endswith(".") and ".." not in source, "Invalid or reserved repository")
    owner, repo = source.split("/")
    require(re.fullmatch(r"[a-z][a-z0-9_-]{0,63}", plugin), "Invalid plugin ID")
    for segment in (owner, repo, plugin):
        require(not re.match(r"^(con|prn|aux|nul|com\d|lpt\d)(\.|$)", segment), "Device name")
    require(re.fullmatch(r"\d+\.\d+\.\d+(?:-[a-zA-Z0-9]+(?:\.[a-zA-Z0-9]+)*)?", version,
                         flags=re.ASCII) and len(version) <= 48, "Invalid version")
    homepage = "https://github.com/" + source
    require(feedback == homepage + "/issues", "Use the project's GitHub Issues page")
    prefix = f"{homepage}/releases/download/v{version}/"
    require(download.startswith(prefix) and re.fullmatch(
        r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,120}\.zip", download[len(prefix):]), "Invalid asset URL")
    require(target == "x86_64-pc-windows-msvc", "Unsupported submission target")
    require(re.fullmatch(r"[1-9][0-9]{0,7}", size) and int(size) <= 64 * 1024**2, "Invalid size")
    for digest in (archive, executable, manifest):
        require(re.fullmatch("[a-f0-9]{64}", digest), "Invalid SHA-256")
    identity = f"{source}/{plugin}"
    return {
        "owner": owner, "repo": repo, "id": plugin, "version": version, "author": author,
        "name": {"zh": zh, "en": en}, "description": {"zh": desc_zh, "en": desc_en},
        "keywords": [plugin], "feedback": {"page": feedback},
        "releases": [{"version": version, "changes": {"zh": change_zh, "en": change_en}}],
        "icon": f"assets/{identity}.png", "homepage": homepage, "platforms": [target],
        "packages": [{
            "target": target, "url": f"packages/{identity}/{version}/{target}.zip",
            "download_url": download, "bytes": int(size), "sha256": archive,
            "executable_sha256": executable, "manifest_sha256": manifest,
        }],
    }


def generate(event, directory):
    item = parse(event)
    identity = tuple(item[key] for key in ("owner", "repo", "id"))
    builtins = json.loads((ROOT / "marketplaces/index.json").read_text("utf-8-sig"))["plugins"]
    require(not any(identity == (p["owner"], p["repo"], p["id"]) for p in builtins),
            "Built-in identity")
    require(directory.resolve() == directory.absolute() and directory.is_dir(),
            "Invalid output directory")
    path = directory / (".".join(identity) + ".json")
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(item, stream, ensure_ascii=False, indent=2)
        stream.write("\n")
    return path


if __name__ == "__main__":
    print(generate(json.loads(Path(sys.argv[1]).read_text("utf-8")), ROOT / "marketplaces/reviewed").name)
