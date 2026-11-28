#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Deterministic regression tests for shipped ``common.workflow_phase`` helpers.

After migrating `.trellis/` to mini-trellis, `.trellis/workflow.md` is retired
(mini-trellis is a memory layer and does not drive tasks), while
``common.workflow_phase`` remains shipped for platform resolution and marker
filtering. These tests exercise the real shipped functions directly with
explicit fixtures and assert the real missing-workflow error on the repo.
"""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

_SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(_SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(_SCRIPTS_DIR))

from common import workflow_phase  # noqa: E402
from common.workflow_phase import (  # noqa: E402
    _parse_marker,
    _read_workflow,
    filter_platform,
    get_phase_index,
    get_step,
    resolve_effective_platform,
)

INLINE_CODEX = {"codex": {"dispatch_mode": "inline"}}
AUTO_CODEX = {"codex": {"dispatch_mode": "auto"}}

SAMPLE_WORKFLOW = """\
# Workflow

## Phase Index

- Phase 1: Plan
[workflow-state:PLANNING]
planning breadcrumb
[/workflow-state:PLANNING]

## Phase 1: Plan

#### 2.1 Implement `[required]`

[Claude Code, Oh My Pi]
Spawn the implement sub-agent via platform hook/plugin auto-handles.
- Active task: <task path>
[/Claude Code, Oh My Pi]

[Kimi Code, grok]
Spawn the implement sub-agent via pull-based sub-agent definition.
- Active task: <task path>
[/Kimi Code, grok]

[codex-sub-agent]
Spawn the implement sub-agent via Codex sub-agent dispatch.
- Active task: <task path>
[/codex-sub-agent]

[codex-inline]
Use `trellis-before-dev` inline without sub-agent dispatch.
[/codex-inline]

---
"""


class TestPlatformResolution(unittest.TestCase):
    """Canonical short IDs map to expected marker labels and Codex modes."""

    def test_display_label_aliases(self) -> None:
        self.assertEqual(resolve_effective_platform("claude", {}), "Claude Code")
        self.assertEqual(resolve_effective_platform("kimi", {}), "Kimi Code")
        self.assertEqual(resolve_effective_platform("omp", {}), "Oh My Pi")
        self.assertEqual(resolve_effective_platform("dsh", {}), "DeepSeek Harness")
        self.assertEqual(resolve_effective_platform("grok", {}), "grok")

    def test_codex_dispatch_modes(self) -> None:
        self.assertEqual(resolve_effective_platform("codex", {}), "codex-sub-agent")
        self.assertEqual(resolve_effective_platform("codex", AUTO_CODEX), "codex-sub-agent")
        self.assertEqual(
            resolve_effective_platform("codex", {"codex": {"dispatch_mode": "sub-agent"}}),
            "codex-sub-agent",
        )
        self.assertEqual(resolve_effective_platform("codex", INLINE_CODEX), "codex-inline")
        self.assertEqual(
            resolve_effective_platform("codex", {"codex": {"dispatch_mode": "unknown"}}),
            "codex-inline",
        )


class TestMarkerParsingAndFiltering(unittest.TestCase):
    """Marker parsing and filtering retain matching blocks and drop mismatches."""

    def test_parse_marker_handles_opening_closing_and_plain_lines(self) -> None:
        self.assertEqual(_parse_marker("[Claude Code, Oh My Pi]"), (False, ["Claude Code", "Oh My Pi"]))
        self.assertEqual(_parse_marker("[/Kimi Code]"), (True, ["Kimi Code"]))
        self.assertIsNone(_parse_marker("Plain markdown line"))
        self.assertIsNone(_parse_marker("[link text](https://example.test)"))

    def test_resolved_platforms_keep_expected_step_content(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            wf_path = Path(tmp) / "workflow.md"
            wf_path.write_text(SAMPLE_WORKFLOW, encoding="utf-8")
            with mock.patch.object(workflow_phase, "_workflow_md_path", return_value=wf_path):
                step_body = get_step("2.1")
                phase_index = get_phase_index()

        self.assertIn("- Phase 1: Plan", phase_index)
        self.assertNotIn("planning breadcrumb", phase_index)

        for platform in ("claude", "omp"):
            with self.subTest(platform=platform):
                rendered = filter_platform(step_body, resolve_effective_platform(platform, {}))
                self.assertIn("platform hook/plugin auto-handles", rendered)
                self.assertIn("Active task:", rendered)
                self.assertNotIn("pull-based sub-agent definition", rendered)

        for platform in ("kimi", "grok"):
            with self.subTest(platform=platform):
                rendered = filter_platform(step_body, resolve_effective_platform(platform, {}))
                self.assertIn("pull-based sub-agent definition", rendered)
                self.assertIn("Active task:", rendered)
                self.assertNotIn("platform hook/plugin auto-handles", rendered)

        codex_auto = filter_platform(step_body, resolve_effective_platform("codex", AUTO_CODEX))
        codex_inline = filter_platform(step_body, resolve_effective_platform("codex", INLINE_CODEX))
        self.assertIn("Codex sub-agent dispatch", codex_auto)
        self.assertNotIn("trellis-before-dev", codex_auto)
        self.assertIn("trellis-before-dev", codex_inline)
        self.assertNotIn("Codex sub-agent dispatch", codex_inline)

    def test_unresolved_short_ids_drop_display_label_blocks(self) -> None:
        """Raw filtering without resolve_effective_platform omits display-label blocks."""
        for short_id in ("claude", "kimi", "omp"):
            with self.subTest(platform=short_id):
                rendered = filter_platform(SAMPLE_WORKFLOW, short_id)
                self.assertIn("#### 2.1 Implement", rendered)
                self.assertNotIn("Active task:", rendered)

    def test_missing_repo_workflow_md_raises_file_not_found(self) -> None:
        """mini-trellis retires `.trellis/workflow.md`; reading it fails explicitly."""
        self.assertFalse(workflow_phase._workflow_md_path().exists())
        with self.assertRaises(FileNotFoundError):
            _read_workflow()


if __name__ == "__main__":
    unittest.main()
