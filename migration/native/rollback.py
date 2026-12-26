"""Verify a custodian's offline copy against an independently obtained index. Never install."""

import argparse
from hashlib import file_digest, sha256
import json
from pathlib import Path
import re
import stat
import sys


HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))  # python -ISB, including from an unrelated working directory
from native_reference import Invalid, reference, require, unique


REFERENCE = "4223c27d85e8c1bfb6db522704b8c10c7ef28c08"
LAUNCHER = "skills/prompthub/scripts/invoke.py"
SKILL = "skills/prompthub/SKILL.md"
PAIR = {
    "applicationId": "com.prompthub.desktop", "applicationVersion": "1.0.0",
    "helperVersion": "1.0.0", "protocolVersion": 1, "launcher": LAUNCHER, "sqliteUserVersion": 8,
}
# Exact reference blobs and their Windows Git archive (CRLF) exports, respectively.
PINS = {
    LAUNCHER: ("332eebeb760c7c00a4e751e2ef4dc00c7837d1a6688bf6b674fc90b47cd7f8c4",
               "e21b0c76eeba164f871de196540bece8cd78e699bbc2989a5bc8c01aa896a895"),
    SKILL: ("a15b48080b6004ea3df8cf3ad8c9fb6f3d43043a97f886c1f6ccbf447bbc5d35",
            "b6096ed08056e24c36575954cd499cf0bdfd053ed48c4f566cd93c72bfd055e3"),
}
SUFFIXES = {"nsis": "exe", "msi": "msi", "app": "app.zip", "dmg": "dmg",
            "deb": "deb", "appimage": "AppImage"}
TARGETS = {
    f"{system}-{arch}-{package}": dict(os=system, architecture=arch, package=package, issue=issue)
    for system, arch, issue, packages in (
        ("windows", "x86_64", 44, ("nsis", "msi")),
        ("macos", "x86_64", 45, ("app", "dmg")),
        ("macos", "aarch64", 45, ("app", "dmg")),
        ("linux", "x86_64", 46, ("deb", "appimage")),
    ) for package in packages
}


def text(value):
    return type(value) is str and value.strip() and value.isprintable()


def token(value):
    return (type(value) is str and re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9+_.-]*", value)
            and not value.endswith(".") and not re.fullmatch(
                r"CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9]", value.split(".")[0].upper()))


def digest(value):
    return type(value) is str and re.fullmatch("[0-9a-f]{64}", value)


def fields(record, names):
    require(type(record) is dict and record.keys() == set(names.split()), "unexpected record fields")


def matches(record, expected):
    # bool and float compare equal to integers in Python, but aren't schema versions or sizes.
    require(type(record) is dict, "expected record")
    for key, value in expected.items():
        actual = record.get(key)
        require(key in record and type(actual) is type(value) and actual == value, f"wrong {key}")


def decode(raw):
    def invalid_number(_):
        raise Invalid("invalid JSON number")

    data = json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=invalid_number)
    require(type(data) is dict and data, "expected JSON object")
    return data


def inspect(path, directory=False):
    info = path.lstat()
    require(not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
            "reparse point")
    if directory:
        require(stat.S_ISDIR(info.st_mode), "expected plain directory")
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "expected standalone file")
    return info


def location(path, directory=False):
    require(path.is_absolute() and not path.drive.startswith("\\") and ".." not in path.parts,
            "expected absolute local path")
    for parent in reversed(path.parents):
        inspect(parent, directory=True)
    inspect(path, directory)
    return path.resolve(strict=True)


def artifacts(row):
    ext = ".exe" if row["os"] == "windows" else ""
    # PromptHub.exe and prompthub.exe alias each other on Windows.
    package = "PromptHub." + SUFFIXES[row["package"]]
    if row["package"] == "nsis":
        package = "package/" + package
    required = {
        package: "package", "prompthub" + ext: "desktop",
        "prompthub-helper" + ext: "helper", LAUNCHER: "launcher", SKILL: "skill",
        "restore.txt": "instructions", **{f"evidence/{key}.json": "evidence" for key in row["evidenceIds"]},
    }
    records = {}
    require(type(row["artifacts"]) is list, "invalid artifacts")
    seen = set()
    for item in row["artifacts"]:
        fields(item, "role path size sha256")
        name = item["path"]
        require(type(name) is str and all(token(part) for part in name.split("/")), "unsafe artifact path")
        require(name.lower() not in seen, "duplicate artifact")
        seen.add(name.lower())
        role = required.get(name)
        if not role and name.startswith("skills/prompthub/"):
            role = "skill"
        require(role and role == item["role"], "wrong artifact role or path")
        require(type(item["size"]) is int and item["size"] > 0 and digest(item["sha256"]),
                "invalid artifact metadata")
        records[name] = item
    require(required.keys() <= records.keys(), "missing required artifact")
    return records


def check_retrieval(row, candidate):
    record = row["retrieval"]
    fields(record, "candidate target buildId manifestSha256 installedBuildId operatorRole "
                   "environment evidenceIds clean verified signOff")
    matches(record, dict(candidate=candidate, target=row["id"], buildId=row["buildId"],
                         manifestSha256=row["manifestSha256"], evidenceIds=row["evidenceIds"],
                         clean=True, verified=True, signOff="approved"))
    require(text(record["operatorRole"]) and text(record["environment"]), "missing operator evidence")
    require(token(record["installedBuildId"]), "invalid installed build ID")


def installed_slots(index):
    path = location(index.parent / "evidence/index.json")
    data = decode(path.read_bytes())
    matches(data, dict(schemaVersion=1, commit=REFERENCE))
    require(type(data.get("installed")) is list, "missing installed targets")
    slots = {}
    for slot in data["installed"]:
        fields(slot, "os architecture package issue status buildId manifestId manifestSha256 "
                     "reason fallback summary signOff")
        target = slot["fallback"]
        require(type(target) is str and target in TARGETS and target not in slots,
                "unknown or duplicate installed target")
        matches(slot, TARGETS[target])
        slots[target] = slot
    require(slots.keys() == TARGETS.keys(), "incomplete installed index")
    return slots


def check_installed(index, row, slot, candidate):
    build = row["retrieval"]["installedBuildId"]
    matches(slot, dict(status="verified", buildId=build, manifestId=build + "/manifest.json",
                       signOff="approved", reason=None))
    require(digest(slot["manifestSha256"]), "invalid installed manifest digest")
    locator = slot["summary"]
    require(type(locator) is str, "missing summary")
    exe = locator.split("/", 1)[0]
    require(digest(exe) and locator == f"{exe}/{row['id']}.json", "wrong installed summary locator")
    summary = decode(location(index.parent / "evidence" / locator).read_bytes())
    matches(summary, dict(schemaVersion=1, commit=REFERENCE, candidate=candidate, valid=True,
                          exeSha256=exe, rollback=row["retrieval"]))
    matches(summary, {key: slot[key] for key in ("os", "architecture", "package", "buildId",
                                                "manifestId", "manifestSha256", "status", "signOff")})
    matches(summary["rollback"], row["retrieval"])


def read_index(path):
    index = decode(path.read_bytes())
    fields(index, "schemaVersion commit candidate sourcePair custodian retention procedure sets")
    matches(index, dict(schemaVersion=1, commit=REFERENCE, sourcePair=PAIR,
                        procedure="README.md#archive-and-rollback"))
    matches(index["sourcePair"], PAIR)
    require(reference(HERE) == REFERENCE, "reference pin changed")
    candidate = index["candidate"]
    require(type(candidate) is str and re.fullmatch("[a-f0-9]{40}", candidate)
            and candidate not in (REFERENCE, "0" * 40), "invalid candidate")
    require(text(index["custodian"]) and text(index["retention"]), "missing custody")
    rows = {}
    files = {}
    ids = set()
    require(type(index["sets"]) is list, "invalid sets")
    for row in index["sets"]:
        fields(row, "id os architecture package issue status buildId manifestId manifestSha256 "
                    "reason artifacts verifiedLauncher evidenceIds retrieval")
        target = row["id"]
        require(type(target) is str and target in TARGETS and target not in rows, "unknown or duplicate target")
        matches(row, TARGETS[target])
        rows[target] = row
        if row["status"] == "unavailable":
            matches(row, dict(buildId=None, manifestId=None, manifestSha256=None, artifacts=[],
                              verifiedLauncher=None, evidenceIds=[], retrieval=None))
            require(text(row["reason"]), "missing reason")
            continue
        if row["status"] == "verified":
            matches(row, dict(verifiedLauncher=LAUNCHER, reason=None))
            check_retrieval(row, candidate)
            installed = row["retrieval"]["installedBuildId"].lower()
            require(installed not in ids, "duplicate installed build ID")
            ids.add(installed)
        else:
            require(row["status"] == "staged" and text(row["reason"]), "invalid staged status")
            matches(row, dict(verifiedLauncher=None, retrieval=None))
        matches(row, dict(manifestId=target + "/manifest.json"))
        require(digest(row["manifestSha256"]), "invalid manifest digest")
        require(type(row["evidenceIds"]) is list and row["evidenceIds"], "missing evidence IDs")
        for name in (row["buildId"], *row["evidenceIds"]):
            require(token(name) and name.lower() not in ids, "unsafe or duplicate ID")
            ids.add(name.lower())
        files[target] = artifacts(row)
    require(rows.keys() == TARGETS.keys(), "incomplete target index")
    return candidate, rows, files


def check_tree(root, names):
    # Enumerate explicitly: a glob can silently skip an unreadable subtree.
    children = {}
    for name in names:
        prefix, _, rest = name.partition("/")
        children.setdefault(prefix, []).append(rest)
    require({entry.name for entry in root.iterdir()} == children.keys(), "missing or unexpected member")
    for prefix, rest in children.items():
        path = root / prefix
        if rest == [""]:
            inspect(path)
        else:
            inspect(path, directory=True)
            check_tree(path, rest)


def check_receipt(receipt, key, row, files, candidate):
    matches(receipt, dict(id=key, commit=REFERENCE, candidate=candidate, buildId=row["buildId"]))
    package = next(item for item in files.values() if item["role"] == "package")
    payload = {name: item["sha256"] for name, item in files.items()
               if item["role"] in ("desktop", "helper")}
    matches(receipt.get("artifact"), dict(package=row["package"], size=package["size"],
                                          sha256=package["sha256"], payload=payload))
    return receipt.get("state") == "installed" and receipt.get("operatorSignOff") == "approved"


def check_archive(archive, row, files, candidate):
    root = archive / row["id"]
    inspect(root, directory=True)
    check_tree(root, ["manifest.json", *files])
    raw = (root / "manifest.json").read_bytes()
    require(sha256(raw).hexdigest() == row["manifestSha256"], "manifest digest mismatch")
    manifest = decode(raw)
    fields(manifest, "schemaVersion id commit candidate os architecture package sourcePair buildId "
                     "toolchain system capabilities restore evidenceIds artifacts")
    matches(manifest, dict(schemaVersion=1, commit=REFERENCE, candidate=candidate, sourcePair=PAIR))
    matches(manifest["sourcePair"], PAIR)
    matches(manifest, {key: row[key] for key in (
        "id", "os", "architecture", "package", "buildId", "evidenceIds", "artifacts")})
    require(text(manifest["toolchain"]) and text(manifest["system"]), "missing platform details")
    for key in ("capabilities", "restore"):
        items = manifest[key]
        require(type(items) is list and items and all(map(text, items)), f"invalid {key}")
    installed = False
    for item in manifest["artifacts"]:
        require(type(item["size"]) is int, "invalid manifest size")
        name = item["path"]
        path = root / name
        require(inspect(path).st_size == item["size"], "artifact length mismatch")
        if item["role"] == "evidence":
            raw = path.read_bytes()
            require(sha256(raw).hexdigest() == item["sha256"], "receipt digest mismatch")
            installed |= check_receipt(decode(raw), path.stem, row, files, candidate)
        else:
            with path.open("rb") as stream:
                checksum = file_digest(stream, "sha256").hexdigest()
            require(checksum == item["sha256"], "artifact digest mismatch")
    require(installed or row["status"] == "staged", "no approved installed receipt")
    for name, pins in PINS.items():
        require(files[name]["sha256"] in pins, "wrong reference skill or launcher")


def verify(index, archive, target, development):
    index = location(index)
    archive = location(archive, directory=True)
    require(not archive.is_relative_to(HERE.parents[1]) and not index.is_relative_to(archive),
            "archive must be independent of repository and index")
    candidate, rows, files = read_index(index)
    targets = [target] if target else list(TARGETS)
    slots = None
    for entry in archive.iterdir():
        require(entry.name in rows and rows[entry.name]["status"] != "unavailable", "unowned archive entry")
        inspect(entry, directory=True)
    for key in targets:
        row = rows[key]
        if row["status"] == "verified":
            if slots is None:
                slots = installed_slots(index)
            check_installed(index, row, slots[key], candidate)
        else:
            require(development and row["status"] == "staged", "no qualified rollback set")
        check_archive(archive, row, files[key], candidate)
    return dict(scope="development" if development else "verified", candidate=candidate, targets=targets)


class Once(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest) is not None:
            parser.error(f"repeated {option_string}")
        setattr(namespace, self.dest, values)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--index", type=Path, action=Once)
    parser.add_argument("--archive", type=Path, required=True, action=Once)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--target", choices=TARGETS, action=Once)
    group.add_argument("--all", action="store_true")
    parser.add_argument("--development", action="store_true")
    args = parser.parse_args()
    if args.all and args.development:
        parser.error("--all requires operator evidence")
    try:
        result = verify(args.index or HERE / "rollback.json", args.archive, args.target, args.development)
    except Invalid as error:
        sys.exit(f"Rollback refused: {error}")
    except (OSError, ValueError, RecursionError):
        sys.exit("Rollback refused: missing or unreadable file or invalid JSON")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
