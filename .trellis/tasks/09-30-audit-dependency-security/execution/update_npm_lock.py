"""Resolve the approved versions with npm while preserving the root manifest."""

import datetime
import json
import pathlib
import shutil
import subprocess

root = pathlib.Path.cwd()
evidence = pathlib.Path(__file__).resolve().parent
candidate = evidence / "npm-candidate"
candidate.mkdir(exist_ok=True)
original_manifest = (root / "package.json").read_bytes()
original_lock = (root / "package-lock.json").read_bytes()
(evidence / "package-before.json").write_bytes(original_manifest)
(evidence / "package-lock-before.json").write_bytes(original_lock)
(candidate / "package.json").write_bytes(original_manifest)
(candidate / "package-lock.json").write_bytes(original_lock)
packages = {
    "vitest": "4.1.11",
    **{"@vitest/" + name: "4.1.11" for name in
       ("expect", "mocker", "pretty-format", "runner", "snapshot", "spy", "utils")},
    "baseline-browser-mapping": "2.11.0",
    "browserslist": "4.28.7",
    "nanoid": "3.3.18",
    "postcss": "8.5.23",
    "postcss-selector-parser": "6.1.3",
    "caniuse-lite": "1.0.30001806",
    "node-releases": "2.0.51",
    "electron-to-chromium": "1.5.393",
}
npm = shutil.which("npm.cmd") or shutil.which("npm")


def run(name, arguments):
    command = [npm, *arguments]
    started = datetime.datetime.now(datetime.timezone.utc).isoformat()
    result = subprocess.run(command, cwd=candidate, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    (evidence / (name + ".log")).write_bytes(result.stdout)
    (evidence / (name + ".result.json")).write_text(json.dumps({
        "command": command, "cwd": str(candidate), "started_at": started,
        "ended_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "exit_code": result.returncode,
    }, indent=2) + "\n", encoding="utf-8")
    if result.returncode:
        raise SystemExit(result.returncode)


run("npm-resolve-targets", ["install", "--package-lock-only", "--ignore-scripts",
    "--no-audit", "--no-fund", "--save-dev", "--save-exact",
    *[name + "@" + version for name, version in packages.items()]])
(candidate / "package.json").write_bytes(original_manifest)
run("npm-restore-root-contract", ["install", "--package-lock-only", "--ignore-scripts",
    "--no-audit", "--no-fund", "--prefer-offline"])
before = json.loads(original_lock)["packages"]
after = json.loads((candidate / "package-lock.json").read_text())["packages"]
changes = []
for path in sorted(set(before) | set(after)):
    old = before.get(path)
    new = after.get(path)
    if old != new:
        changes.append({"path": path, "before": old and old.get("version"),
                        "after": new and new.get("version"),
                        "changed_fields": sorted(key for key in set(old or {}) | set(new or {})
                                                 if (old or {}).get(key) != (new or {}).get(key))})
summary = {"approved_targets": packages, "changes": changes,
           "root_contract_preserved": before[""] == after[""]}
(evidence / "npm-candidate-diff.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
print(json.dumps(summary, indent=2))
