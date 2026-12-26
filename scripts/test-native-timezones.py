#!/usr/bin/env python3
"""Run the Dashboard's explicit IANA-zone matrix, independent of host TZ support."""

from pathlib import Path
import subprocess
import sys


TESTS = (
    "services::dashboard::tests::local_day_labels_in_utc_chicago_and_shanghai",
    "services::dashboard::tests::calendar_labels_and_event_windows_follow_the_same_local_midnights",
)


def main() -> int:
    print("Dashboard date regression: UTC, America/Chicago, Asia/Shanghai", flush=True)
    result = subprocess.run(
        [
            "rustup", "run", "1.90.0", "cargo", "test", "--locked", "-p", "prompthub-core",
            "--lib", "--", "--exact", "--format", "pretty", "--color", "never", *TESTS,
        ],
        cwd=Path(__file__).resolve().parents[1],
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    )
    print(result.stdout, end="")
    if result.returncode:
        return result.returncode

    # Cargo exits successfully even when a test was renamed, filtered out or ignored.
    lines = result.stdout.splitlines()
    for name in TESTS:
        if f"test {name} ... ok" not in lines:
            print(f"Missing passing Dashboard test: {name}", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
