#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Grok/Kimi argv construction honors skip_permissions and named resume.

Tests call shipped ``CLIAdapter.build_run_command`` and
``CLIAdapter.build_resume_command`` and assert argument arrays. They do not
spawn grok, kimi, or any other model CLI.
The approved policy uses Grok 1.0.45 ``--always-approve`` and Kimi 2.0.0
``--yolo`` (Ask When Needed). Kimi ``--auto`` (Never Ask) is excluded.
Native approval behavior and live session resume remain unverified.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

_SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(_SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(_SCRIPTS_DIR))

from common.cli_adapter import CLIAdapter  # noqa: E402

PROMPT = "audit-only-construction"
AGENT = "dispatch"
NAMED_SESSION = "sess-abc-123"


def _run(
    platform: str,
    *,
    skip_permissions: bool | None = None,
    session_id: str | None = NAMED_SESSION,
    verbose: bool = True,
    json_output: bool = True,
) -> list[str]:
    adapter = CLIAdapter(platform)
    kwargs: dict = {
        "agent": AGENT,
        "prompt": PROMPT,
        "session_id": session_id,
        "verbose": verbose,
        "json_output": json_output,
    }
    if skip_permissions is not None:
        kwargs["skip_permissions"] = skip_permissions
    return adapter.build_run_command(**kwargs)


def _resume(platform: str, session_id: str = NAMED_SESSION) -> list[str]:
    return CLIAdapter(platform).build_resume_command(session_id)


class TestGrokKimiSkipPermissions(unittest.TestCase):
    """AC1/AC3: explicit false, true, and default follow the approved policy."""

    def test_false_omits_approval_flags(self) -> None:
        for platform in ("grok", "kimi"):
            with self.subTest(platform=platform):
                cmd = _run(platform, skip_permissions=False)
                self.assertEqual(cmd, [platform, "-p", PROMPT])

    def test_true_uses_platform_approval_policy(self) -> None:
        for platform, flag in (("grok", "--always-approve"), ("kimi", "--yolo")):
            with self.subTest(platform=platform):
                cmd = _run(platform, skip_permissions=True)
                self.assertEqual(cmd, [platform, "-p", PROMPT, flag])

    def test_default_parameter_uses_platform_approval_policy(self) -> None:
        for platform, flag in (("grok", "--always-approve"), ("kimi", "--yolo")):
            with self.subTest(platform=platform):
                cmd = CLIAdapter(platform).build_run_command(
                    agent=AGENT, prompt=PROMPT
                )
                self.assertEqual(cmd, [platform, "-p", PROMPT, flag])


class TestGrokNamedResume(unittest.TestCase):
    """AC2: Grok resume passes the requested session ID via --resume."""

    def test_resume_passes_exact_session_id(self) -> None:
        cmd = _resume("grok", NAMED_SESSION)
        self.assertEqual(cmd, ["grok", "--resume", NAMED_SESSION])
        self.assertNotIn("-c", cmd)
        self.assertNotIn("--continue", cmd)

    def test_resume_does_not_drop_a_second_named_id(self) -> None:
        other = "54b260d1-8d76-4f64-a763-73fcf02cbe95"
        cmd = _resume("grok", other)
        self.assertEqual(cmd, ["grok", "--resume", other])
        self.assertEqual(cmd[-1], other)


class TestOtherPlatformArraysUnchanged(unittest.TestCase):
    """AC3: other-platform arrays stay the same; no model CLI is launched."""

    def test_claude_still_maps_skip_permissions(self) -> None:
        self.assertEqual(
            _run("claude", skip_permissions=True),
            [
                "claude",
                "-p",
                "--agent",
                AGENT,
                "--session-id",
                NAMED_SESSION,
                "--dangerously-skip-permissions",
                "--output-format",
                "stream-json",
                "--verbose",
                PROMPT,
            ],
        )
        self.assertEqual(
            _run(
                "claude",
                skip_permissions=False,
                session_id=None,
                verbose=False,
                json_output=False,
            ),
            ["claude", "-p", "--agent", AGENT, PROMPT],
        )

    def test_run_arrays_for_other_cli_platforms(self) -> None:
        expected = {
            "opencode": [
                "opencode",
                "run",
                "--agent",
                AGENT,
                "--format",
                "json",
                "--log-level",
                "DEBUG",
                "--print-logs",
                PROMPT,
            ],
            "iflow": ["iflow", "-y", "-p", f"${AGENT} {PROMPT}"],
            "codex": ["codex", "exec", PROMPT],
            "kiro": ["kiro", "run", PROMPT],
            "gemini": ["gemini", PROMPT],
            "qoder": ["qodercli", "-p", PROMPT],
            "pi": ["pi", "-p", PROMPT],
        }
        for platform, argv in expected.items():
            for skip_permissions in (None, False, True):
                with self.subTest(
                    platform=platform, skip_permissions=skip_permissions
                ):
                    self.assertEqual(
                        _run(platform, skip_permissions=skip_permissions), argv
                    )

    def test_resume_arrays_for_other_cli_platforms(self) -> None:
        expected = {
            "claude": ["claude", "--resume", NAMED_SESSION],
            "opencode": ["opencode", "run", "--session", NAMED_SESSION],
            "iflow": ["iflow", "-c"],
            "codex": ["codex", "resume", NAMED_SESSION],
            "kiro": ["kiro", "resume", NAMED_SESSION],
            "gemini": ["gemini", "--resume", NAMED_SESSION],
            "qoder": ["qodercli", "--resume", NAMED_SESSION],
            "pi": ["pi", "-c", NAMED_SESSION],
            "kimi": ["kimi", "--session", NAMED_SESSION],
        }
        for platform, argv in expected.items():
            with self.subTest(platform=platform):
                self.assertEqual(_resume(platform), argv)


if __name__ == "__main__":
    unittest.main()
