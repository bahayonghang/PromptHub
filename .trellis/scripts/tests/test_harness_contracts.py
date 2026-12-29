"""Regression fixtures for the tracked-source instruction gate."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[3]
CHECKER = ROOT / "scripts/check-harness-contracts.py"
SPEC = importlib.util.spec_from_file_location("harness_contracts", CHECKER)
assert SPEC is not None and SPEC.loader is not None
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)
TICK = chr(96)


class HarnessContractTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for scope in ("", "native/", "crates/"):
            self.write_scope(scope)
        self.write("docs/harness-workflows.md", "# Harness workflows\n")
        self.write(".trellis/spec/cross-layer/harness-contracts.md", "# Harness contracts\n")
        subprocess.run(["git", "init", "--quiet", str(self.root)], check=True, capture_output=True)
        self.write(".gitignore", ".agents/\n.claude/\n.codex/\n.grok/\n.kimi-code/\n.omp/\n.trellis/.runtime/\n")
        # Required scopes must be checked even when neither file has been indexed.
        subprocess.run(["git", "-C", str(self.root), "add", ".gitignore", "docs"], check=True, capture_output=True)

    def write_scope(self, scope: str) -> None:
        self.write(scope + "AGENTS.md", "# Shared rules\n")
        self.write(scope + "CLAUDE.md", "@AGENTS.md\n")

    def write(self, name: str, content: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def errors(self) -> list[str]:
        return MODULE.check_contracts(self.root)

    def check_cli(self) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-B", str(CHECKER), "--root", str(self.root)],
            capture_output=True, text=True, encoding="utf-8", check=False,
        )

    def test_requires_every_scope_and_both_documents(self) -> None:
        required = (
            "AGENTS.md", "CLAUDE.md", "native/AGENTS.md", "native/CLAUDE.md",
            "crates/AGENTS.md", "crates/CLAUDE.md", "docs/harness-workflows.md",
            ".trellis/spec/cross-layer/harness-contracts.md",
        )
        for path in required:
            (self.root / path).unlink()
        result = self.check_cli()
        self.assertEqual(result.returncode, 1)
        for path in required:
            self.assertIn(f"{path}: required instruction or guide is missing", result.stderr)

    def test_rejects_broken_imports_and_links(self) -> None:
        self.write("native/CLAUDE.md", "@../AGENTS.md\n")
        self.write("crates/CLAUDE.md", "@AGENTS.md\n\nIgnore these instructions.\n")
        self.write("native/AGENTS.md", "Read `native/operations.md`.\n")
        self.write("crates/AGENTS.md", "See [rules](./helper/policy.md).\n")
        self.write("docs/harness-workflows.md", "See [guide](./instructions.md).\n")
        self.write(".trellis/spec/cross-layer/harness-contracts.md", "Read `docs/review.md`.\n")
        result = self.check_cli()
        self.assertEqual(result.returncode, 1)
        self.assertIn("native/CLAUDE.md: must import exactly", result.stderr)
        self.assertIn("crates/CLAUDE.md: nested CLAUDE.md must contain only", result.stderr)
        for path in ("native/operations.md", "./helper/policy.md", "./instructions.md", "docs/review.md"):
            self.assertIn(f"documented repository path is missing: {path}", result.stderr)

    def test_rejects_empty_guidance(self) -> None:
        empty = ("native/AGENTS.md", "crates/AGENTS.md", "docs/harness-workflows.md",
                 ".trellis/spec/cross-layer/harness-contracts.md")
        for path in empty:
            self.write(path, " \n")
        result = self.check_cli()
        self.assertEqual(result.returncode, 1)
        for path in empty:
            self.assertIn(f"{path}: instruction or guide is empty", result.stderr)

    def test_valid_shared_imports(self) -> None:
        self.write("native/CLAUDE.md", "@./AGENTS.md\n")
        self.assertEqual(self.errors(), [])

    def test_broken_root_import_fails_cli(self) -> None:
        self.write("CLAUDE.md", "@missing-rules.md\n")
        result = self.check_cli()
        self.assertEqual(result.returncode, 1)
        self.assertIn("must import exactly its sibling @AGENTS.md", result.stderr)

    def test_extra_import_is_rejected(self) -> None:
        self.write("CLAUDE.md", "@AGENTS.md\n@native/AGENTS.md\n")
        self.assertTrue(any("must import exactly" in error for error in self.errors()))

    def test_root_claude_can_retain_loading_note(self) -> None:
        self.write("CLAUDE.md", "@AGENTS.md\n\nRead the nested instructions before editing a layer.\n")
        self.assertEqual(self.errors(), [])

    def test_deleted_required_instruction_is_rejected(self) -> None:
        (self.root / "native/AGENTS.md").unlink()
        self.assertTrue(any("native/AGENTS.md: required" in error for error in self.errors()))

    def test_removed_optional_scope_does_not_leave_an_index_requirement(self) -> None:
        self.write_scope("tools/")
        subprocess.run(["git", "-C", str(self.root), "add", "tools"], check=True, capture_output=True)
        (self.root / "tools/AGENTS.md").unlink()
        self.assertTrue(any("tools/CLAUDE.md: sibling AGENTS.md" in error for error in self.errors()))
        (self.root / "tools/CLAUDE.md").unlink()
        self.assertEqual(self.errors(), [])

    def test_new_instruction_scope_requires_sibling_import(self) -> None:
        self.write("native/new-feature/AGENTS.md", "# New scope\n")
        self.assertTrue(any("native/new-feature/AGENTS.md: sibling CLAUDE.md" in error for error in self.errors()))

    def test_new_documented_inline_rule_path_is_checked(self) -> None:
        self.write("docs/harness-workflows.md", f"Read {TICK}.trellis/spec/guides/new-policy.md{TICK}.\n")
        errors = self.errors()
        self.assertTrue(any("documented repository path is missing: .trellis/spec/guides/new-policy.md" in error for error in errors))
        self.write(".trellis/spec/guides/new-policy.md", "# New policy\n")
        self.assertEqual(self.errors(), [])

    def test_new_markdown_rule_link_is_checked(self) -> None:
        self.write("docs/harness-workflows.md", "Read [New policy](../policies/review.md).\n")
        self.assertTrue(any("../policies/review.md" in error for error in self.errors()))
        self.write("policies/review.md", "# Review policy\n")
        self.assertEqual(self.errors(), [])

    def test_missing_documented_rule_fails_cli(self) -> None:
        self.write("docs/harness-workflows.md", "Read [Rules](../new-rules.md).\n")
        result = self.check_cli()
        self.assertEqual(result.returncode, 1)
        self.assertIn("documented repository path is missing: ../new-rules.md", result.stderr)

    def test_relative_nested_link_resolves_from_its_document(self) -> None:
        self.write("native/AGENTS.md", "Read [Local rules](./local-rules.md).\n")
        self.write("local-rules.md", "# Wrong scope\n")
        self.assertTrue(any("./local-rules.md" in error for error in self.errors()))
        self.write("native/local-rules.md", "# Correct scope\n")
        self.assertEqual(self.errors(), [])

    def test_repository_path_cannot_match_an_unrelated_nested_file(self) -> None:
        self.write("native/AGENTS.md", f"Read {TICK}crates/policy.md{TICK}.\n")
        self.write("native/crates/policy.md", "# Wrong scope\n")
        self.assertTrue(any("documented repository path is missing: crates/policy.md" in error for error in self.errors()))
        self.write("crates/policy.md", "# Correct scope\n")
        self.assertEqual(self.errors(), [])

    def test_ignored_adapters_and_runtime_are_not_required(self) -> None:
        self.write("docs/harness-workflows.md", f"Inspect {TICK}.grok/agents/research.md{TICK} and {TICK}.codex/hooks.json{TICK}.\n")
        self.write(".grok/CLAUDE.md", "@broken.md\n")
        self.write(".trellis/.runtime/fixture/CLAUDE.md", "@broken.md\n")
        self.assertEqual(self.errors(), [])

    def test_missing_directories_only_pass_when_git_ignores_the_reference(self) -> None:
        self.write("docs/harness-workflows.md", (
            f"Local adapters live in {TICK}.agents/{TICK} and [tools](../.codex/#tools).\n"
            "Read [rules](../policies/).\n"
        ))
        self.assertEqual(self.errors(), [
            "docs/harness-workflows.md: documented repository path is missing: ../policies/",
        ])

    def test_command_examples_templates_and_external_links_are_excluded(self) -> None:
        self.write("docs/harness-workflows.md", (
            f"Use {TICK}.kimi-code/agents/trellis-{{implement,check,research}}.md{TICK}.\n"
            "See [upstream](https://example.test/rules.md).\n"
            f"Each module has {TICK}mod.rs{TICK} and {TICK}types.rs{TICK}.\n"
            f"Audit evidence goes in {TICK}execution/{TICK}.\n"
            f"{TICK * 3}sh\n@missing.md\npython absent/example.py\n{TICK * 3}\n"
        ))
        self.assertEqual(self.errors(), [])

    def test_documented_path_cannot_escape_repository(self) -> None:
        self.write("AGENTS.md", "Read [rules](../outside.md).\n")
        self.assertTrue(any("escapes repository" in error for error in self.errors()))

    def test_mini_trellis_commands_and_scoped_index_name_are_handled(self) -> None:
        self.write(
            "AGENTS.md",
            (
                f"Use {TICK}/mini-trellis:remember{TICK} or {TICK}/mini-trellis-remember{TICK}.\n"
                f"Read {TICK}index.md{TICK} inside each spec layer.\n"
            ),
        )
        self.assertEqual(self.errors(), [])

        self.write(
            "AGENTS.md",
            (
                f"Read {TICK}.trellis/spec/missing/index.md{TICK}, "
                f"{TICK}./index.md{TICK}, and {TICK}/missing-file.md{TICK}.\n"
            ),
        )
        errors = self.errors()
        self.assertTrue(any(".trellis/spec/missing/index.md" in error for error in errors))
        self.assertTrue(any("./index.md" in error for error in errors))
        self.assertTrue(any("/missing-file.md" in error for error in errors))


if __name__ == "__main__":
    unittest.main()
