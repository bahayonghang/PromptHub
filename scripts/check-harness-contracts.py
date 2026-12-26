#!/usr/bin/env python3
"""Validate repository instructions without requiring ignored local adapters.

Check indexed files and nonignored source additions, so a new instruction file
is covered before staging. Git ignore rules exclude generated adapters and
task-local toolchains. Historical task receipts are not repository rule files.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import unquote


NATIVE_SCOPES = (Path("."), Path("native"), Path("crates"))
REQUIRED_SCOPES = (*NATIVE_SCOPES, Path("src"), Path("src-tauri"))
GUIDE = Path("docs/harness-workflows.md")
CONTRACT = Path(".trellis/spec/cross-layer/harness-contracts.md")
INSTRUCTION_NAMES = {"AGENTS.md", "CLAUDE.md"}
RULE_SUFFIXES = {".md", ".json", ".toml", ".yaml", ".yml"}
TASK_ARTIFACT_NAMES = {"prd.md", "design.md", "implement.md", "implement.jsonl", "check.jsonl"}
SCOPED_DOC_NAMES = {"index.md"}


def git(root: Path, *args: str, input_text: str | None = None) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        ["git", "-C", str(root), *args],
        input=input_text, capture_output=True, text=True, encoding="utf-8", check=False,
    )
    if result.returncode not in (0, 1) or (result.returncode == 1 and args[0] != "check-ignore"):
        raise RuntimeError(result.stderr.strip() or f"git {args[0]} failed")
    return result


def without_fences(text: str) -> str:
    """Commands and illustrative fenced snippets are not path declarations."""
    lines = []
    fence: str | None = None
    for line in text.splitlines():
        marker = re.match(r"^\s*(`{3,}|~{3,})", line)
        if marker:
            token = marker.group(1)
            if fence is None:
                fence = token
            elif token[0] == fence[0] and len(token) >= len(fence):
                fence = None
            lines.append("")
        else:
            lines.append(line if fence is None else "")
    return "\n".join(lines)


def references(text: str) -> list[tuple[str, bool]]:
    """Read concrete inline paths and Markdown links from the actual guidance."""
    text = without_fences(text)
    result = [(match, False) for match in re.findall(r"(?<!`)`([^`\n]+)`(?!`)", text)]
    result.extend((match, True) for match in re.findall(r"\[[^]\n]*\]\(([^)\n]+)\)", text))
    result.extend((match, True) for match in re.findall(r"(?m)^\s*\[[^]\n]+\]:\s*(\S+)", text))
    return result


def reference_path(token: str, markdown_link: bool) -> str:
    token = unquote(token.strip().split("#", 1)[0])
    return token.strip("<>").split(' "', 1)[0] if markdown_link else token


def path_candidates(root: Path, source: Path, token: str, markdown_link: bool) -> list[Path]:
    if not token or re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*:", token) or token.startswith(("@", "//")):
        return []
    if any(char in token for char in "*{}<>\n\t") or (not markdown_link and " " in token):
        return []
    path = Path(token)
    if not markdown_link and (token in TASK_ARTIFACT_NAMES or token in SCOPED_DOC_NAMES):
        return []
    if not markdown_link and "/" not in token and path.suffix not in RULE_SUFFIXES:
        return []
    # Bare source examples (api.ts, commands/events.rs) and task-relative
    # receipt directories are not repository rule declarations. Explicit
    # root paths, Markdown links, and rule/document suffixes are checked.
    if (not markdown_link and path.suffix not in RULE_SUFFIXES
            and not token.startswith(".")
            and not (root / path.parts[0]).exists()):
        return []
    if token.startswith(("/trellis:", "/mini-trellis:", "/mini-trellis-")):
        return []
    if token.startswith("/"):
        return [root / token.lstrip("/")]
    if markdown_link or token.startswith(("./", "../")):
        return [source.parent / path]
    # Unqualified inline paths name repository sources. A document-relative
    # declaration must use ./, ../, or a Markdown link; do not accept an
    # unrelated file with the same name in another scope.
    return [root / path]


def check_contracts(root: Path, *, native_only: bool = False) -> list[str]:
    root = root.resolve()
    scopes = NATIVE_SCOPES if native_only else REQUIRED_SCOPES
    instructions = {scope / name for scope in scopes for name in INSTRUCTION_NAMES}
    guides = {GUIDE, CONTRACT} if native_only else {GUIDE}
    if not native_only:
        sources = git(root, "ls-files", "--cached", "--others", "--exclude-standard", "-z")
        instructions.update(
            path for path in map(Path, sources.stdout.split("\0")) if path.name in INSTRUCTION_NAMES
        )
    errors: list[str] = []
    texts: dict[Path, str] = {}
    for relative in sorted(instructions | guides):
        source = root / relative
        if not source.is_file():
            errors.append(f"{relative.as_posix()}: required instruction or guide is missing")
            continue
        texts[relative] = source.read_text(encoding="utf-8-sig")
        if not texts[relative].strip():
            errors.append(f"{relative.as_posix()}: instruction or guide is empty")
        if relative.name == "AGENTS.md" and relative.with_name("CLAUDE.md") not in instructions:
            errors.append(f"{relative.as_posix()}: sibling CLAUDE.md is missing from repository sources")
        if relative.name == "CLAUDE.md":
            imports = re.findall(r"(?m)^\s*@([^\s]+)\s*$", without_fences(texts[relative]))
            if len(imports) != 1 or imports[0] not in ("AGENTS.md", "./AGENTS.md"):
                errors.append(f"{relative.as_posix()}: must import exactly its sibling @AGENTS.md")
            if relative != Path("CLAUDE.md") and texts[relative].strip() not in ("@AGENTS.md", "@./AGENTS.md"):
                errors.append(f"{relative.as_posix()}: nested CLAUDE.md must contain only the sibling import")
            if not source.with_name("AGENTS.md").is_file():
                errors.append(f"{relative.as_posix()}: sibling AGENTS.md is missing")

    pending: list[tuple[Path, str, list[str]]] = []
    for relative, content in texts.items():
        for token, is_link in references(content):
            target = reference_path(token, is_link)
            # Shared documents also describe checkout-only files and ignored adapters.
            # Keep their Markdown links and native paths, and all nested guidance paths.
            if (native_only and not is_link and (relative in guides or relative.parent == Path("."))
                    and not target.startswith(("native/", "crates/"))):
                continue
            candidates = path_candidates(root, root / relative, target, is_link)
            if not candidates:
                continue
            local = []
            for candidate in candidates:
                try:
                    local.append(candidate.resolve().relative_to(root))
                except ValueError:
                    errors.append(f"{relative.as_posix()}: documented path escapes repository: {token}")
                    break
            else:
                # Task, workspace, and archived research receipts are historical evidence, not rules.
                if any(
                    path.parts[:2] in ((".trellis", "tasks"), (".trellis", "workspace"))
                    or path.parts[:3] == (".trellis", "research", "archive")
                    for path in local
                ):
                    continue
                # Git needs the trailing slash to match directory-only ignore
                # rules when a fresh checkout has no such directory on disk.
                suffix = "/" if target.endswith("/") else ""
                pending.append((relative, token, [path.as_posix() + suffix for path in local]))

    ignored = set()
    if pending and not native_only:
        names = sorted({path for _, _, paths in pending for path in paths})
        ignored = set(git(root, "check-ignore", "--stdin", "-z", input_text="\0".join(names) + "\0").stdout.split("\0"))
    for relative, token, candidates in pending:
        if any(path in ignored or (root / path).exists() for path in candidates):
            continue
        errors.append(f"{relative.as_posix()}: documented repository path is missing: {token}")
    return sorted(set(errors))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--native-only", action="store_true",
                        help="Check root, native and crates guidance in a standalone export without Git.")
    args = parser.parse_args()
    try:
        errors = check_contracts(args.root, native_only=args.native_only)
    except (OSError, RuntimeError) as error:
        print(f"Harness contract check failed: {error}", file=sys.stderr)
        return 1
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1
    if args.native_only:
        print("Harness contracts passed (native-only): standalone guidance, sibling imports and export links.")
    else:
        print("Harness contracts passed: sibling imports and documented repository paths.")
        print("Boundary: repository source only; ignored adapters, native sessions, and historical receipts are excluded.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
