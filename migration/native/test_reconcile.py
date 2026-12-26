"""Source-coverage checks; no Windows session, installer or Git checkout needed."""

import json
from pathlib import Path
import subprocess
import sys
import unittest


HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from reconcile import Invalid, load, validate


class Coverage(unittest.TestCase):
    def setUp(self):
        self.review = load(HERE / "reconciliation.json")
        self.inventory = load(HERE / "inventory.json")

    def group(self, key):
        return next(group for group in self.review["workflows"] if key in group["checks"])

    def test_report_distinguishes_source_review_from_installed_results(self):
        result = subprocess.run(
            [sys.executable, "-B", HERE / "reconcile.py"],
            capture_output=True, text=True, encoding="utf-8",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["scope"], "source-only")
        self.assertEqual(report["covered"], 95)
        self.assertIs(report["devChecked"], False)
        self.assertCountEqual(report["platformDeltas"]["windows"]["formats"], ["nsis", "msi"])

    def test_a_tray_replay_cannot_replace_a_missing_hidden_helper_action(self):
        del self.group("helper.tags.set")["checks"]["helper.tags.set"]
        with self.assertRaisesRegex(Invalid, "helper.tags.set"):
            validate(self.review, self.inventory)

    def test_repeated_editor_case_does_not_cover_another_flow(self):
        self.group("desktop.close")["checks"]["editor.dirty"] = "Close from the tray."
        with self.assertRaisesRegex(Invalid, "duplicate workflow: editor.dirty"):
            validate(self.review, self.inventory)

    def test_an_unreviewed_new_inventory_workflow_blocks_closure(self):
        self.inventory["checks"].append({"id": "desktop.new-action", "issue": 41})
        with self.assertRaisesRegex(Invalid, "desktop.new-action"):
            validate(self.review, self.inventory)

    def test_reusing_a_pinned_id_for_a_new_expectation_is_drift(self):
        row = next(row for row in self.inventory["checks"] if row["id"] == "desktop.shortcuts")
        row["expect"] = "All local shortcuts must also fire while hidden."
        with self.assertRaisesRegex(Invalid, "inventory changed"):
            validate(self.review, self.inventory)

    def test_stale_sources_and_nonexistent_gates_cannot_count(self):
        for field, value in (
            ("sources", ["native/src/removed-settings.rs"]),
            ("sources", ["../native/src/preferences.rs"]),
            ("gates", ["nonexistent"]),
            ("gates", []),
        ):
            with self.subTest(value=value):
                group = self.group("settings.general")
                original = group[field]
                group[field] = value
                with self.assertRaisesRegex(Invalid, field):
                    validate(self.review, self.inventory)
                group[field] = original

    def test_editor_and_palette_observations_do_not_cover_later_exit_integration(self):
        self.group("editor.dirty")["evidence"].remove(41)
        with self.assertRaisesRegex(Invalid, "editor.dirty.*41"):
            validate(self.review, self.inventory)

    def test_uncatalogued_observation_is_not_evidence(self):
        self.group("desktop.shortcuts")["evidence"].append(999)
        with self.assertRaisesRegex(Invalid, "evidence.*999"):
            validate(self.review, self.inventory)

    def test_a_build_record_cannot_be_promoted_to_operator_signoff(self):
        self.review["platformDeltas"]["windows"]["signOff"] = "passed"
        with self.assertRaisesRegex(Invalid, "windows"):
            validate(self.review, self.inventory)

    def test_one_windows_format_does_not_cover_the_other(self):
        self.review["platformDeltas"]["windows"]["formats"] = ["msi"]
        with self.assertRaisesRegex(Invalid, "windows"):
            validate(self.review, self.inventory)

    def test_new_dev_tip_needs_review_even_if_inventory_ids_have_not_changed(self):
        tip = "a" * 40
        with self.assertRaisesRegex(Invalid, "dev changed"):
            validate(self.review, self.inventory, dev_tip=tip)
        self.review["reviewedDev"] = tip
        with self.assertRaisesRegex(Invalid, "unreviewed dev"):
            validate(self.review, self.inventory, dev_tip=tip)


if __name__ == "__main__":
    unittest.main()
