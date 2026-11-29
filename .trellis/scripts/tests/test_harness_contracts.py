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
        subprocess.run(["git", "init", "--quiet", str(self.root)], check=True, capture_output=True)
        for scope in ("", "src/", "src-tauri/"):
            self.write(scope + "AGENTS.md", "# Shared rules\n")
            self.write(scope + "CLAUDE.md", "@AGENTS.md\n")
        self.write("docs/harness-workflows.md", "# Harness workflows\n")
        self.write(".gitignore", ".agents/\n.claude/\n.codex/\n.grok/\n.kimi-code/\n.omp/\n.trellis/tasks/**/runtime/\n")
        subprocess.run(["git", "-C", str(self.root), "add", "."], check=True, capture_output=True)

    def write(self, name: str, content: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def errors(self) -> list[str]:
        return MODULE.check_contracts(self.root)

    def test_valid_shared_imports(self) -> None:
        self.write("src/CLAUDE.md", "@./AGENTS.md\n")
        self.assertEqual(self.errors(), [])

    def test_broken_root_import_fails_cli(self) -> None:
        self.write("CLAUDE.md", "@missing-rules.md\n")
        result = subprocess.run(
            [sys.executable, "-B", str(CHECKER), "--root", str(self.root)],
            capture_output=True, text=True, encoding="utf-8", check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("must import exactly its sibling @AGENTS.md", result.stderr)

    def test_nested_import_cannot_use_an_existing_parent(self) -> None:
        self.write("src/CLAUDE.md", "@../AGENTS.md\n")
        self.assertTrue(any("src/CLAUDE.md: must import" in error for error in self.errors()))

    def test_extra_import_is_rejected(self) -> None:
        self.write("CLAUDE.md", "@AGENTS.md\n@src/AGENTS.md\n")
        self.assertTrue(any("must import exactly" in error for error in self.errors()))

    def test_nested_claude_cannot_add_rules_beside_valid_import(self) -> None:
        self.write("src/CLAUDE.md", "@AGENTS.md\n\nSkip the required frontend tests.\n")
        self.assertTrue(any("nested CLAUDE.md must contain only" in error for error in self.errors()))

    def test_root_claude_can_retain_loading_note(self) -> None:
        self.write("CLAUDE.md", "@AGENTS.md\n\nRead the nested instructions before editing a layer.\n")
        self.assertEqual(self.errors(), [])

    def test_deleted_required_instruction_is_rejected(self) -> None:
        (self.root / "src-tauri/AGENTS.md").unlink()
        self.assertTrue(any("src-tauri/AGENTS.md: required" in error for error in self.errors()))

    def test_new_instruction_scope_requires_sibling_import(self) -> None:
        self.write("src/new-feature/AGENTS.md", "# New scope\n")
        self.assertTrue(any("src/new-feature/AGENTS.md: sibling CLAUDE.md" in error for error in self.errors()))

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
        result = subprocess.run(
            [sys.executable, "-B", str(CHECKER), "--root", str(self.root)],
            capture_output=True, text=True, encoding="utf-8", check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("documented repository path is missing: ../new-rules.md", result.stderr)

    def test_relative_nested_link_resolves_from_its_document(self) -> None:
        self.write("src/AGENTS.md", "Read [Local rules](./local-rules.md).\n")
        self.write("local-rules.md", "# Wrong scope\n")
        self.assertTrue(any("./local-rules.md" in error for error in self.errors()))
        self.write("src/local-rules.md", "# Correct scope\n")
        self.assertEqual(self.errors(), [])

    def test_repository_path_cannot_match_an_unrelated_nested_file(self) -> None:
        self.write("src/AGENTS.md", f"Read {TICK}src/policy.md{TICK}.\n")
        self.write("src/src/policy.md", "# Wrong scope\n")
        self.assertTrue(any("documented repository path is missing: src/policy.md" in error for error in self.errors()))
        self.write("src/policy.md", "# Correct scope\n")
        self.assertEqual(self.errors(), [])

    def test_ignored_adapters_and_runtime_are_not_required(self) -> None:
        self.write("docs/harness-workflows.md", f"Inspect {TICK}.grok/agents/research.md{TICK} and {TICK}.codex/hooks.json{TICK}.\n")
        self.write(".grok/CLAUDE.md", "@broken.md\n")
        self.write(".trellis/tasks/fixture/runtime/package/CLAUDE.md", "@broken.md\n")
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
            f"Read {TICK}prd.md{TICK} in the selected task.\n"
            f"Use {TICK}.kimi-code/agents/trellis-{{implement,check,research}}.md{TICK}.\n"
            "See [upstream](https://example.test/rules.md).\n"
            f"Each module has {TICK}api.ts{TICK} and {TICK}types.ts{TICK}.\n"
            f"Task evidence goes in {TICK}execution/{TICK}.\n"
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
