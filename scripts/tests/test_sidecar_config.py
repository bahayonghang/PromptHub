import json
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[2]


class BundleTests(unittest.TestCase):
    def test_recovery_desktop_and_candidate_share_the_same_identity_and_artwork(self):
        config = json.loads((ROOT / "src-tauri/tauri.conf.json").read_bytes())
        self.assertEqual(config["identifier"], "com.prompthub.desktop")
        self.assertEqual(config["productName"], "PromptHub")
        for icon in ("32x32.png", "128x128@2x.png", "icon.ico", "icon.icns"):
            with self.subTest(icon=icon):
                self.assertEqual((ROOT / "native/assets" / icon).read_bytes(),
                                 (ROOT / "src-tauri/icons" / icon).read_bytes())

    def test_tauri_packages_the_staged_helper_and_runs_staging_before_bundling(self):
        config = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())
        self.assertEqual(config["bundle"]["externalBin"], ["target/sidecars/prompthub-helper"])
        self.assertEqual(config["build"]["beforeBundleCommand"], "node scripts/stage-helper.mjs")
        self.assertTrue((ROOT / "scripts/stage-helper.mjs").is_file())
