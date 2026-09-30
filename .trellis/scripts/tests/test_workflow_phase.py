#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Canonical platform IDs must keep phase 1.3 / 2.1 / 2.2 instructions.

Callers pass ``claude``, ``codex``, ``grok``, ``kimi``, and ``omp``. The
resolved platform must preserve the shipped workflow's required content.
This file drives ``get_step`` + ``resolve_effective_platform`` +
``filter_platform``; it does not reimplement filtering. Heading-only extracts
and missing dispatch guards fail these content assertions.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

_SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(_SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(_SCRIPTS_DIR))

from common.workflow_phase import (  # noqa: E402
    _parse_marker,
    _read_workflow,
    filter_platform,
    get_step,
    resolve_effective_platform,
)

CANONICAL_IDS = ("claude", "codex", "grok", "kimi", "omp")
DISPATCH_IDS = CANONICAL_IDS
INLINE_CODEX = {"codex": {"dispatch_mode": "inline"}}
AUTO_CODEX = {"codex": {"dispatch_mode": "auto"}}


def _extract(step: str, platform: str, config: dict | None = None) -> str:
    body = get_step(step)
    effective = resolve_effective_platform(platform, config if config is not None else {})
    return filter_platform(body, effective)


def _marker_entries() -> list[tuple[bool, list[str]]]:
    entries: list[tuple[bool, list[str]]] = []
    for line in _read_workflow().splitlines():
        parsed = _parse_marker(line)
        if parsed is not None:
            entries.append(parsed)
    return entries


class TestCanonicalPhaseContext(unittest.TestCase):
    """AC1: five canonical IDs retain jsonl / dispatch / review instructions."""

    def test_step_1_3_curates_jsonl_manifests(self) -> None:
        for platform in DISPATCH_IDS:
            with self.subTest(platform=platform):
                text = _extract("1.3", platform)
                self.assertIn("implement.jsonl", text)
                self.assertIn("check.jsonl", text)
                self.assertIn("add-context", text)
                self.assertIn("Curate", text)
                self.assertNotIn("trellis-before-dev", text)

    def test_step_2_1_dispatches_trellis_implement(self) -> None:
        for platform in DISPATCH_IDS:
            with self.subTest(platform=platform):
                text = _extract("2.1", platform)
                self.assertIn("trellis-implement", text)
                self.assertIn("Active task:", text)
                self.assertIn("Spawn the implement sub-agent", text)
                self.assertNotIn("trellis-before-dev", text)

    def test_step_2_1_claude_omp_use_hook_injection(self) -> None:
        for platform in ("claude", "omp"):
            with self.subTest(platform=platform):
                text = _extract("2.1", platform)
                self.assertIn("platform hook/plugin auto-handles", text)
                self.assertNotIn("pull-based sub-agent definition", text)

    def test_step_2_1_grok_kimi_use_pull_context(self) -> None:
        for platform in ("grok", "kimi"):
            with self.subTest(platform=platform):
                text = _extract("2.1", platform)
                self.assertIn("pull-based sub-agent definition", text)
                self.assertNotIn("platform hook/plugin auto-handles", text)

    def test_step_2_2_dispatches_trellis_check(self) -> None:
        for platform in DISPATCH_IDS:
            with self.subTest(platform=platform):
                text = _extract("2.2", platform)
                self.assertIn("trellis-check", text)
                self.assertIn("Active task:", text)
                self.assertIn("Spawn the check sub-agent", text)
                self.assertIn("Final pass", text)


class TestCodexAutoVersusInline(unittest.TestCase):
    """AC2: Codex auto dispatches; inline skips dispatch and uses before-dev/check."""

    def test_codex_resolves_to_sub_agent_by_default(self) -> None:
        self.assertEqual(resolve_effective_platform("codex", {}), "codex-sub-agent")
        self.assertEqual(resolve_effective_platform("codex", AUTO_CODEX), "codex-sub-agent")
        self.assertEqual(
            resolve_effective_platform("codex", {"codex": {"dispatch_mode": "sub-agent"}}),
            "codex-sub-agent",
        )
        self.assertEqual(resolve_effective_platform("codex", INLINE_CODEX), "codex-inline")

    def test_codex_auto_keeps_dispatch_blocks(self) -> None:
        text_13 = _extract("1.3", "codex", AUTO_CODEX)
        text_21 = _extract("2.1", "codex", AUTO_CODEX)
        text_22 = _extract("2.2", "codex", AUTO_CODEX)
        self.assertIn("implement.jsonl", text_13)
        self.assertIn("Spawn the implement sub-agent", text_21)
        self.assertIn("Active task:", text_21)
        self.assertIn("Spawn the check sub-agent", text_22)
        self.assertIn("Active task:", text_22)
        self.assertNotIn("trellis-before-dev", text_21)

    def test_codex_inline_skips_dispatch_and_uses_before_dev(self) -> None:
        text_13 = _extract("1.3", "codex", INLINE_CODEX)
        text_21 = _extract("2.1", "codex", INLINE_CODEX)
        text_22 = _extract("2.2", "codex", INLINE_CODEX)

        self.assertIn("Skip this step", text_13)
        self.assertIn("trellis-before-dev", text_13)
        self.assertNotIn("implement.jsonl", text_13)
        self.assertNotIn("add-context", text_13)

        self.assertIn("trellis-before-dev", text_21)
        self.assertNotIn("Spawn the implement sub-agent", text_21)
        self.assertNotIn("Active task:", text_21)

        self.assertIn("Load the `trellis-check` skill", text_22)
        self.assertNotIn("Spawn the check sub-agent", text_22)
        self.assertNotIn("Active task:", text_22)

        auto_21 = _extract("2.1", "codex", AUTO_CODEX)
        self.assertNotEqual(auto_21, text_21)

    def test_opening_and_closing_platform_markers_are_balanced(self) -> None:
        stack: list[list[str]] = []
        entries = _marker_entries()
        self.assertTrue(entries, "workflow must retain platform marker blocks")
        for is_closing, names in entries:
            if not is_closing:
                stack.append(names)
                continue
            self.assertTrue(stack, f"closing marker {names!r} has no opening marker")
            opened = stack.pop()
            self.assertEqual(
                opened,
                names,
                "opening and closing platform markers must list the same labels",
            )
        self.assertEqual(stack, [], f"unclosed platform markers: {stack!r}")


class TestHeadingOnlyRegression(unittest.TestCase):
    """AC3: canonical resolution keeps content; raw filtering needs marker labels."""

    def test_canonical_ids_retain_required_workflow_content(self) -> None:
        required_content = {
            "1.3": ("implement.jsonl", "check.jsonl", "add-context"),
            "2.1": ("Spawn the implement sub-agent", "Active task:"),
            "2.2": ("Spawn the check sub-agent", "Active task:"),
        }
        for platform in CANONICAL_IDS:
            for step, required in required_content.items():
                with self.subTest(platform=platform, step=step):
                    text = _extract(step, platform)
                    for fragment in required:
                        self.assertIn(fragment, text)

    def test_display_name_markers_yield_heading_only_baseline(self) -> None:
        """Raw display-name filtering loses content; shipped extraction keeps it."""
        baseline = (
            "#### 2.1 Implement `[required · repeatable]`\n"
            "\n"
            "[Claude Code, Cursor, OpenCode, Oh My Pi]\n"
            "\n"
            "Spawn the implement sub-agent:\n"
            "- **Agent type**: `trellis-implement`\n"
            "- **Dispatch prompt guard**: Active task: <task path>\n"
            "\n"
            "[/Claude Code, Cursor, OpenCode, Oh My Pi]\n"
            "\n"
            "[Kimi Code]\n"
            "\n"
            "Spawn the implement sub-agent:\n"
            "- **Agent type**: `trellis-implement`\n"
            "- **Dispatch prompt guard**: Active task: <task path>\n"
            "\n"
            "[/Kimi Code]\n"
        )
        for platform in ("claude", "kimi", "omp"):
            with self.subTest(platform=platform, stage="baseline"):
                text = filter_platform(baseline, platform)
                self.assertNotIn("trellis-implement", text)
                self.assertNotIn("Active task:", text)
                self.assertIn("#### 2.1", text)
            with self.subTest(platform=platform, stage="shipped"):
                text = _extract("2.1", platform)
                self.assertIn("trellis-implement", text)
                self.assertIn("Active task:", text)


if __name__ == "__main__":
    unittest.main()
