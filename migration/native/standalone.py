"""Export the committed native product into a new directory without retiring the fallback."""

import argparse
from pathlib import Path
import subprocess
import tempfile
import tomllib
import zipfile


ROOT = Path(__file__).resolve().parents[2]
INPUTS = (
    "Cargo.toml", "Cargo.lock", "crates", "native", "native.just", "justfile",
    "AGENTS.md", "CLAUDE.md", "DESIGN.md", "README.md", "README.en.md", "code_map.md",
    "docs/harness-workflows.md", ".trellis/spec/cross-layer/harness-contracts.md",
    ".trellis/scripts/common", ".trellis/scripts/tests", "scripts/check-harness-contracts.py",
    "scripts/test-native-timezones.py", "scripts/tests/test_skill_launcher.py", "scripts/tests/desktop_probe.rs",
    "scripts/skills-install.test.mjs", "skills-lock.json", "skills/prompthub", "migration/native",
)


def project(manifest):
    members = tomllib.loads(manifest)["workspace"]["members"]
    kept = ["crates/core", "crates/helper"]
    if members == kept:
        return manifest
    if members != [*kept, "src-tauri"]:
        raise ValueError("Review the changed workspace members before projecting them")
    projected = manifest.replace(', "src-tauri"', '', 1)
    if tomllib.loads(projected)["workspace"]["members"] != kept:
        raise ValueError("Cannot project this workspace")
    return projected


def verify_lock(original, projected):
    def pin(row):
        return tuple(row.get(field) for field in ("name", "version", "source", "checksum"))

    allowed = {pin(row) for row in original}
    for package in projected:
        if pin(package) not in allowed:
            raise ValueError(f"Changed locked dependency: {package['name']}")
        if package["name"].startswith(("tauri", "wry", "webkit", "webview2")):
            raise ValueError(f"Desktop runtime left in shared lock: {package['name']}")


def project_workspace(dest):
    manifest = dest / "Cargo.toml"
    lock = dest / "Cargo.lock"
    old = manifest.read_text("utf-8")
    new = project(old)
    if old == new:
        return
    manifest.write_text(new, encoding="utf-8", newline="\n")
    pins = tomllib.loads(lock.read_text("utf-8"))["package"]
    # Only Cargo rewrites the reduced lock. No build script runs until we know
    # the resolver merely pruned packages; every subsequent build is locked.
    subprocess.run(["rustup", "run", "1.90.0", "cargo", "tree", "--depth", "0", "--workspace"],
                   cwd=dest, check=True)
    verify_lock(pins, tomllib.loads(lock.read_text("utf-8"))["package"])


def export(dest):
    dest = dest.resolve()
    if dest.is_relative_to(ROOT):
        raise ValueError("Choose a new directory outside the checkout")
    dest.mkdir()
    with tempfile.TemporaryFile() as snapshot:
        subprocess.run(["git", "archive", "--format=zip", "HEAD", "--", *INPUTS],
                       cwd=ROOT, stdout=snapshot, check=True)
        with zipfile.ZipFile(snapshot) as archive:
            archive.extractall(dest)
            print("Committed native snapshot:", archive.comment.decode("ascii"))
    recipes = dest / "justfile"
    text = recipes.read_text("utf-8")
    # Keep the optional skill installer verbatim, not npm/Tauri app targets.
    start = text.index("# Restore locked project skills")
    stop = text.index("# --- Dev ---", start)
    recipes.write_text('set windows-shell := ["cmd.exe", "/c"]\n\ndefault:\n    @just --list\n\n'
                       + text[start:stop] + "# --- Dev ---\nimport 'native.just'\n\n"
                       + "test-skills-install:\n    node --test scripts/skills-install.test.mjs\n",
                       encoding="utf-8", newline="\n")
    project_workspace(dest)
    print("In", dest, "run: just native-ci")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    export(parser.parse_args().output)
