"""Consumer checks for the pinned #19 reference, not candidate qualification."""

import json
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parent
BASE = "4223c27d85e8c1bfb6db522704b8c10c7ef28c08"


def load(name):
    return json.loads((ROOT / name).read_text(encoding="utf-8"))


# Frozen wire contract, not the moving candidate's command registry. A handler
# without a mounted control must not be accepted as a shipping workflow.
REGISTERED_ONLY = """
    prompt.list evaluation.runGet data.getPath data.exportCancel app.revealPath
    window.toggleVisibility window.enterFullscreen window.exitFullscreen
    rules.list rules.scan rules.read rules.save rules.addProject rules.removeProject rules.deleteVersion
    media.select image.save image.saveBuffer image.saveBase64 image.download image.list
    image.read image.exists image.getSize image.delete image.clear video.save video.saveBuffer
    video.saveBase64 video.list video.read video.exists video.getSize video.delete video.clear
""".split()

REACHABLE = """
    app_status dashboard.stats prompt.get prompt.search prompt.counts prompt.create prompt.update
    prompt.delete prompt.duplicate prompt.batchMove prompt.batchTag prompt.batchDelete prompt.copy
    prompt.incrementUsage reference.list tag.list tag.rename tag.delete promptType.list promptType.create
    prompt.bundleExport prompt.bundlePreview prompt.bundleImport folder.list folder.create folder.update
    folder.delete folder.reorder version.list version.create version.rollback evaluation.profileList
    evaluation.profileSave evaluation.render evaluation.run evaluation.runList evaluation.cancel
    evaluation.testSetList evaluation.testSetSave evaluation.testSetExport evaluation.testSetImport
    evaluation.evaluatorList evaluation.evaluatorCreate evaluation.matrixRun evaluation.matrixRetry
    evaluation.matrixList evaluation.matrixGet evaluation.manualResult evaluation.labelList
    evaluation.labelMove evaluation.labelRollback evaluation.labelHistory settings.get settings.update
    settings.list_system_fonts security.status security.setMasterPassword security.changeMasterPassword
    security.unlock security.lock data.getStatus data.previewChange data.applyChange data.recoveryScan
    data.recoveryPreview data.recoveryApply webdav.test s3.test data.exportZip backup.create backup.list
    backup.restore backup.delete window.minimize window.maximize window.restore window.close window.quit
    window.hide window.toggleFullscreen window.setCloseAction app.setAutoLaunch shortcut.register
    app.showNotification app.getCacheSize app.clearCache app.getRuntimePaths app.openPath app.getVersion
    app.getPlatform
""".split()


class ReferenceInventory(unittest.TestCase):
    def test_find_a_replay_for_each_operation_without_inventing_screens(self):
        catalog = load("inventory.json")
        self.assertEqual(catalog["commit"], BASE)
        rows = catalog["checks"]
        self.assertCountEqual({row["id"] for row in rows}, [row["id"] for row in rows])
        self.assertEqual({row["issue"] for row in rows}, set(range(19, 49)))
        for row in rows:
            with self.subTest(check=row["id"]):
                self.assertRegex(row["id"], r"^[a-z]+[a-z0-9.-]*$")
                self.assertEqual(row["status"], "unavailable")
                for key in ("source", "replay", "expect"):
                    self.assertTrue(row[key].strip(), key)

        for surface, expected in (
            ("registered-only", REGISTERED_ONLY),
            ("reachable", REACHABLE),
            ("unprovisioned", ["updater.check", "updater.download", "updater.install"]),
        ):
            with self.subTest(surface=surface):
                self.assertCountEqual(
                    [name for row in rows if row["surface"] == surface for name in row.get("commands", [])],
                    expected,
                )
        self.assertCountEqual(
            [row["action"] for row in rows if row["surface"] == "helper"],
            ["status", "create", "search", "get", "tags.add", "tags.set"],
        )
        self.assertCountEqual(
            [event for row in rows for event in row.get("events", [])],
            [
                "app:init-failed", "app:capability-degraded", "updater:status",
                "window:fullscreen-changed", "window:visibility-changed", "window:close-requested",
                "shortcut:triggered", "ai:stream-chunk", "ai:stream-error", "ai:stream-complete",
                "evaluation:run-chunk", "evaluation:run-terminal", "evaluation:matrix-progress",
            ],
        )
        self.assertCountEqual(catalog["locales"], ["en", "zh", "zh-TW", "ja", "de", "fr", "es"])
        self.assertEqual(catalog["bridgeGates"], {
            "appUpdate": "updater.", "dataRecovery": "data.recovery", "desktopWindowControls": "window."
        })

    def test_staged_installers_cannot_count_as_verified_fallbacks(self):
        evidence = load("evidence/index.json")
        rollback = load("rollback.json")
        self.assertEqual(evidence["commit"], BASE)
        self.assertEqual(rollback["commit"], BASE)
        self.assertRegex(rollback["candidate"], r"^[0-9a-f]{40}$")
        self.assertNotEqual(rollback["candidate"], BASE)
        expected = {
            (os, arch, package)
            for os, archs, packages in (
                ("windows", ["x86_64"], ["nsis", "msi"]),
                ("macos", ["x86_64", "aarch64"], ["app", "dmg"]),
                ("linux", ["x86_64"], ["deb", "appimage"]),
            )
            for arch in archs
            for package in packages
        }
        for entries in (evidence["installed"], rollback["sets"]):
            self.assertCountEqual(
                [(r["os"], r["architecture"], r["package"]) for r in entries],
                expected,
            )
            for row in entries:
                with self.subTest(package=row["package"], arch=row["architecture"]):
                    self.assertTrue(row["reason"].strip())
                    if entries is rollback["sets"] and row["os"] == "windows":
                        self.assertEqual(row["status"], "staged")
                        self.assertEqual(row["manifestId"], row["id"] + "/manifest.json")
                        self.assertRegex(row["manifestSha256"], r"^[0-9a-f]{64}$")
                        self.assertTrue(row["buildId"])
                    else:
                        self.assertEqual(row["status"], "unavailable")
                        for field in ("buildId", "manifestId", "manifestSha256"):
                            self.assertIsNone(row[field], field)
        by_id = {r["id"]: r for r in rollback["sets"]}
        self.assertEqual(len(by_id), len(expected))
        for entry in by_id.values():
            if entry["status"] == "staged":
                frozen = load("evidence/windows-x86_64-native-44.json")["artifacts"][0]
                self.assertIs(frozen["reference"], True)
                receipt, = [r for r in frozen["artifacts"] if r["package"] == entry["package"]]
                by_path = {item["path"]: item["sha256"] for item in entry["artifacts"]}
                for path, digest in receipt["payload"].items():
                    self.assertEqual(by_path[path], digest)
                package, = [f for f in entry["artifacts"] if f["role"] == "package"]
                self.assertEqual(package["sha256"], receipt["sha256"])
                self.assertTrue(entry["evidenceIds"])
            else:
                self.assertEqual(entry["artifacts"], [])
                self.assertEqual(entry["evidenceIds"], [])
            self.assertIsNone(entry["retrieval"])
            self.assertIsNone(entry["verifiedLauncher"])
        for row in evidence["installed"]:
            for key in ("os", "architecture", "package"):
                self.assertEqual(row[key], by_id[row["fallback"]][key])

    def test_missing_capture_is_neither_a_zero_latency_comparator_nor_a_profile(self):
        reference = load("evidence/index.json")["reference"]
        report = load("evidence/" + reference["summary"])
        self.assertEqual(report["commit"], BASE)
        for key in ("os", "architecture", "package", "status"):
            self.assertEqual(reference[key], report[key])
        self.assertEqual(report["status"], "unavailable")
        self.assertIs(report["valid"], False)
        for field in ("buildId", "manifestId", "manifestSha256", "signOff"):
            self.assertIsNone(reference[field])
        for field in ("exeSha256", "operator", "signOff", "archive"):
            self.assertIsNone(report[field])
        self.assertCountEqual([data["size"] for data in report["datasets"]], [25, 10000])
        expected = {
            "startup", "folder", "tag", "favorite", "list-grid", "grid-list", "scroll",
            "search-zero", "search-broad", "search-narrow", "search-ime",
            "echo-zero", "echo-broad", "echo-narrow", "echo-ime",
        }
        for data in report["datasets"]:
            self.assertCountEqual([metric["case"] for metric in data["metrics"]], expected)
            self.assertIsNone(data["snapshotSha256"])
            for metric in data["metrics"]:
                with self.subTest(size=data["size"], case=metric["case"]):
                    self.assertEqual(metric["unit"], "ms")
                    self.assertEqual(metric["sampleCount"], 0)
                    self.assertIs(metric["valid"], False)
                    self.assertIsNone(metric["p95"])
        self.assertCountEqual(report["profiles"], [
            "initialJoin", "keywordDelay", "tagList", "tagCounts", "searchCount",
            "searchPage", "projection", "layoutAndPresent", "favoriteRefresh",
        ])
        for duration in report["profiles"].values():
            self.assertIsNone(duration)


if __name__ == "__main__":
    unittest.main()
