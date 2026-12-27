"""Reconcile #19 source coverage. Add --check-dev in a checkout with an updated local dev.

A successful exit means the review is complete, not that a gate ran or an
installer qualified. Evidence numbers refer to the #19 index, not pass counts.
"""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess

from native_reference import Invalid, require, unique


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
# Hash canonical JSON: a change to a replay under an existing ID also needs review.
INVENTORY_SHA256 = "217a38837a325bed99c9aabe2af996e9ac877a835a3620d09db0a71bb667e5de"
GATES = {
    "inventory": "python -B migration/native/test_inventory.py -v",
    "capture": "python -B -m unittest discover -s migration/native/capture",
    "windows-package": "python -B -m unittest discover -s migration/native/package/windows",
    **{name: f"just {name}" for name in (
        "legacy-ci", "frontend-test", "legacy-test-rust", "frontend-test-timezones",
        "legacy-test-skill", "native-check",
    )},
}


def load(path):
    return json.loads(path.read_bytes(), object_pairs_hook=unique)


def strings(values):
    return (type(values) is list and values
            and all(type(value) is str and value.strip() for value in values)
            and len(set(values)) == len(values))


def check_groups(groups, inventory):
    require(type(groups) is list, "invalid workflows")
    expected = {row["id"]: row for row in inventory["checks"]}
    coverage = {}
    for group in groups:
        require(type(group) is dict and group.keys() == {"checks", "sources", "gates", "evidence"},
                "expected workflow checks, sources, gates and evidence")
        checks = group["checks"]
        require(type(checks) is dict and checks, "empty workflow")
        label = next(iter(checks))
        gates = group["gates"]
        require(strings(gates) and set(gates) <= GATES.keys(), f"{label}: invalid gates")
        require(strings(group["sources"]), f"{label}: missing sources")
        for source in group["sources"]:
            path = Path(source)
            require(re.fullmatch(r"[\w./-]+", source) and not path.anchor
                    and {"..", "target", "dist", "node_modules"}.isdisjoint(path.parts)
                    and (ROOT / path).resolve().is_relative_to(ROOT) and (ROOT / path).is_file(),
                    f"{label}: broken sources link: {source}")
        issues = group["evidence"]
        require(type(issues) is list and all(type(n) is int for n in issues)
                and len(set(issues)) == len(issues), f"{label}: invalid evidence")
        for key, delta in checks.items():
            require(key in expected, f"unknown workflow: {key}")
            require(key not in coverage, f"duplicate workflow: {key}")
            require(type(delta) is str and delta.strip(), f"missing delta: {key}")
            coverage[key] = issues
    missing = sorted(expected.keys() - coverage.keys())
    require(not missing, f"missing workflows: {', '.join(missing)}")
    return coverage


def check_platforms(deltas, installed):
    targets = {}
    for slot in installed:
        targets.setdefault(slot["os"], set()).add(slot["package"])
    require(type(deltas) is dict and deltas.keys() == targets.keys(), "missing or new platform")
    for platform, formats in targets.items():
        row = deltas[platform]
        require(type(row) is dict and row.keys() == {"formats", "status", "remaining"}
                and row["status"] == "not-qualified" and strings(row["remaining"])
                and strings(row["formats"]) and set(row["formats"]) == formats,
                f"{platform}: expected unqualified deltas for all formats")


def check_evidence(index, inventory, coverage):
    # The owning ticket alone predates these cross-ticket integrations.
    integrated = {
        "editor.dirty": {34, 41},
        "settings.general": {39, 40, 41, 42},
        "desktop.tray": {22},
        "helper.status": {41},
        "helper.tags.add": {31},
        "helper.tags.set": {41},
        "api.run": {36},
    }
    for row in inventory["checks"]:
        key, owner = row["id"], row["issue"]
        required = integrated.get(key, set())
        # #20 has no development record. #44 onward own installed and release gates.
        if owner == 19 or 21 <= owner <= 43:
            required = required | {owner}
        for issue in sorted(required):
            require(issue in coverage[key], f"{key}: missing evidence link to #{issue}")

    require(index["commit"] == inventory["commit"], "evidence index has a different reference")
    records = [index["reference"], *index["development"]]
    summaries = {}
    for issue in sorted({n for issues in coverage.values() for n in issues}):
        rows = [row for row in records if row["issue"] == issue and row["os"] == "windows"
                and row["architecture"] == "x86_64" and row["package"] == "release"]
        require(len(rows) == 1, f"missing or ambiguous evidence for #{issue}")
        row = rows[0]
        name = row["summary"]
        require(re.fullmatch(r"[\w-]+\.json", name), f"invalid evidence name for #{issue}")
        summary = load(HERE / "evidence" / name)
        require(all(summary[field] == row[field] for field in ("os", "architecture", "package", "status")),
                f"mismatched evidence for #{issue}")
        if issue == 19:
            require(summary["commit"] == inventory["commit"], "wrong reference summary")
        else:
            require(summary["issue"] == issue, f"wrong development summary for #{issue}")
            # Some historical observations explicitly identify replays across tickets.
            for key in summary["interactive"].get("inventory", []):
                require(issue in coverage.get(key, ()), f"{key}: missing evidence link to #{issue}")
        summaries[issue] = {"summary": name, "status": row["status"]}
    return summaries


def validate(review, inventory, *, dev_tip=None):
    require(type(review) is dict and review.keys() == {
        "schemaVersion", "reviewedDev", "workflows", "platformDeltas",
    } and review["schemaVersion"] == 1, "invalid reconciliation")
    coverage = check_groups(review["workflows"], inventory)
    canonical = json.dumps(inventory, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
    require(sha256(canonical.encode()).hexdigest() == INVENTORY_SHA256, "#19 inventory changed")
    require(review["reviewedDev"] == inventory["commit"], "unreviewed dev revision")
    if dev_tip is not None:
        require(dev_tip == review["reviewedDev"],
                f"dev changed: review git diff {review['reviewedDev']} dev and reconcile affected workflows")
    index = load(HERE / "evidence" / "index.json")
    check_platforms(review["platformDeltas"], index["installed"])
    return {
        "scope": "source-only",
        "reviewedDev": review["reviewedDev"],
        "devChecked": dev_tip is not None,
        "covered": len(coverage),
        "gates": GATES,
        "evidence": check_evidence(index, inventory, coverage),
        "platformDeltas": review["platformDeltas"],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-dev", action="store_true", help="also check local refs/heads/dev")
    args = parser.parse_args()
    try:
        dev_tip = None
        if args.check_dev:
            tip = subprocess.run(
                ["git", "rev-parse", "--verify", "refs/heads/dev^{commit}"],
                cwd=ROOT, capture_output=True, text=True,
            )
            require(tip.returncode == 0, "cannot resolve local dev; use a checkout with refs/heads/dev")
            dev_tip = tip.stdout.strip()
        report = validate(load(HERE / "reconciliation.json"), load(HERE / "inventory.json"), dev_tip=dev_tip)
        print(json.dumps(report, indent=2))
    except (Invalid, OSError, json.JSONDecodeError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
