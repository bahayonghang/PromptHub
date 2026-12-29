"""Exercise an extracted Windows release and its next patch on a fresh GPUI library."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys

from build import REPO, NAMES, match, require

sys.path.insert(0, str(REPO / "native/fixtures"))
from gpui import fixture


def payload(directory, kind):
    receipt = json.loads((directory / "manifest.json").read_bytes())
    require(receipt["schemaVersion"] == 1, "Unsupported package manifest")
    row, = [row for row in receipt["artifacts"] if row["package"] == kind]
    require(set(row["payload"]) == set(NAMES), "Incomplete pair")
    root = directory / kind
    match(root, row["payload"])
    return root, receipt["version"]


def replay(kind, first, patch, custom, scratch):
    selected = scratch / "data"
    base = scratch / "app" if custom else scratch
    pointer = base / "data/data-path.json"
    if custom:
        pointer.parent.mkdir(parents=True)
        pointer.write_text(json.dumps({"dataPath": str(selected), "updatedAt": "2026-01-01T00:00:00Z"}), "utf-8")
    db = selected / "prompthub.db"
    before = pointer.read_bytes() if custom else None
    for index, (root, version) in enumerate([first, patch, patch, patch]):
        env = dict(os.environ, PROMPTHUB_TEST_INSTALL_ROOT=str(root), PROMPTHUB_TEST_APP_DATA_ROOT=str(base))
        other = first[0] if index else patch[0]

        def invoke(action, data=None, wrong=False):
            chosen = (other if wrong else root) / "invoke.py"
            wire = {"protocolVersion": 1, "action": action, "input": data or {}}
            result = subprocess.run([sys.executable, "-I", "-B", chosen], input=json.dumps(wire).encode(),
                                    cwd=base, env=env, capture_output=True, timeout=70)
            require(result.returncode == int(wrong) and not result.stderr, f"{kind} step {index}: {action}")
            reply = json.loads(result.stdout)
            if wrong:
                require(reply["error"]["details"]["reason"] == "versionMismatch", "Missing mismatch refusal")
            else:
                return reply["data"]

        require(invoke("status") == {"protocolVersion": 1, "mode": "offline", "helperVersion": version}, "Identity")
        title = "Qualification-44"
        values = {"title": title, "userPrompt": "Synthetic fixture", "tags": ["initial"]}
        if index == 0:
            prompt = invoke("create", values)["id"]
        row = {"id": prompt}
        current = invoke("get", row)
        invoke("create", values, wrong=True)
        require(invoke("search", {"keyword": title})["total"] == 1, "Duplicate after rejection")
        if index:
            require(current == saved, "Prior release lost a write")
        if index == 1:
            invoke("tags.add", dict(row, tags=["patch"]))
        if index == 2:
            invoke("tags.set", dict(row, tags=["updated"], expectedVersion=current["currentVersion"]))
        saved = invoke("get", row)
        require(saved["currentVersion"] == min(index + 1, 3), "Revision continuity")
        require(saved["tags"] == [["initial"], ["initial", "patch"], ["updated"], ["updated"]][index], "Tags")
        require((pointer.read_bytes() if pointer.exists() else None) == before, "Pointer changed")
        require(not custom or not (base / "data/prompthub.db").exists(), "Parallel library")
        with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
            require(conn.execute("PRAGMA user_version").fetchone() == (8,), "Unexpected schema")
            require(conn.execute("SELECT count(*) FROM prompts").fetchone() == (26,), "Unexpected write")
            require(conn.execute("SELECT count(*) FROM prompt_versions WHERE prompt_id=?", (prompt,)).fetchone()
                    == (saved["currentVersion"],), "Missing history")
    print(kind, "custom" if custom else "default", "v8: six operations, patch, history and mismatch passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("current", "patch"):
        parser.add_argument(option, type=lambda arg: Path(arg).resolve())
    args = parser.parse_args()
    for kind in ("nsis", "msi"):
        first = payload(args.current, kind)
        patch = payload(args.patch, kind)
        major, minor, revision = first[1].split(".")
        require(patch[1] == f"{major}.{minor}.{int(revision) + 1}", "Expected the next patch release")
        for custom in (False, True):
            with fixture(25) as base:
                replay(kind, first, patch, custom, base)
