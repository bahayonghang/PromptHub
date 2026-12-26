"""Exercise extracted packages against copies of a generated #19 library only."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile

from build import REPO, NAMES, digest, match, require


def sample(source, selected):
    source = source.resolve()
    require(source.parent == Path(tempfile.gettempdir()).resolve()
            and source.name.startswith("prompthub-native-v1-"), "Use fixtures/generate.py --size 25")
    fixture = json.loads((source / "fixture.json").read_bytes())
    pinned = json.loads((REPO / "migration/native/fixtures/v1/25.json").read_bytes())
    require(all(fixture[key] == pinned[key] for key in ("version", "seed", "schema", "size", "snapshotSha256")),
            "Unknown snapshot")
    db = selected / "prompthub.db"
    selected.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source / "data/prompthub.db", db)
    require(digest(db) == fixture["databaseSha256"], "Changed snapshot")
    return db


def payload(directory, kind, reference=False):
    receipt = json.loads((directory / "manifest.json").read_bytes())
    require(receipt["reference"] is reference, "Wrong host")
    row, = [row for row in receipt["artifacts"] if row["package"] == kind]
    require(set(row["payload"]) == set(NAMES[:2] if reference else NAMES), "Incomplete pair")
    root = directory / kind
    match(root, row["payload"])
    return root, receipt["version"]


def replay(args, kind, custom, scratch):
    base = scratch / "app"
    base.mkdir()
    selected = scratch / "selected" if custom else base / "data"
    db = sample(args.fixture, selected)
    pointer = base / "data/data-path.json"
    if custom:
        pointer.parent.mkdir()
        pointer.write_text(json.dumps({"dataPath": str(selected), "updatedAt": "2026-01-01T00:00:00Z"}), "utf-8")
    before = pointer.read_bytes() if custom else None
    legacy = payload(args.reference, kind, True)
    first = payload(args.current, kind)
    patch = payload(args.patch, kind)
    require(first[1] == legacy[1] != patch[1], "Expected a second native release")
    launcher = scratch / "legacy.py"
    shutil.copyfile(args.launcher, launcher)
    require(digest(launcher) == "e21b0c76eeba164f871de196540bece8cd78e699bbc2989a5bc8c01aa896a895",
            "Supply the #19 archived reference launcher")
    for index, (root, version) in enumerate([first, patch, legacy, first]):
        env = dict(os.environ, PROMPTHUB_TEST_INSTALL_ROOT=str(root), PROMPTHUB_TEST_APP_DATA_ROOT=str(base))
        script = launcher if root == legacy[0] else root / "invoke.py"

        def invoke(action, data=None, wrong=False):
            chosen = (first if version == patch[1] else patch)[0] / "invoke.py" if wrong else script
            wire = {"protocolVersion": 1, "action": action, "input": data or {}}
            result = subprocess.run([sys.executable, "-I", "-B", chosen], input=json.dumps(wire).encode(),
                                    cwd=scratch, env=env, capture_output=True, timeout=70)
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
            invoke("tags.set", dict(row, tags=["legacy"], expectedVersion=current["currentVersion"]))
        saved = invoke("get", row)
        require(saved["currentVersion"] == min(index + 1, 3), "Revision continuity")
        require(saved["tags"] == [["initial"], ["initial", "patch"], ["legacy"], ["legacy"]][index], "Tags")
        require((pointer.read_bytes() if pointer.exists() else None) == before, "Pointer changed")
        require(not custom or not (base / "data/prompthub.db").exists(), "Parallel library")
        with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
            require(conn.execute("PRAGMA user_version").fetchone() == (8,), "Unexpected schema")
            require(conn.execute("SELECT count(*) FROM prompts").fetchone() == (26,), "Unexpected write")
            require(conn.execute("SELECT count(*) FROM prompt_versions WHERE prompt_id=?", (prompt,)).fetchone()
                    == (saved["currentVersion"],), "Missing history")
    print(kind, "custom" if custom else "default", "v8: six operations, patch, Tauri edit, return, mismatch passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("reference", "current", "patch", "launcher", "fixture"):
        parser.add_argument(option, type=lambda arg: Path(arg).resolve())
    args = parser.parse_args()
    for kind in ("nsis", "msi"):
        for custom in (False, True):
            with tempfile.TemporaryDirectory(prefix="prompthub-roundtrip-") as tmp:
                replay(args, kind, custom, Path(tmp))
