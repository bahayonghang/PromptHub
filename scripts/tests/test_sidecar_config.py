import json
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[2]


class BundleTests(unittest.TestCase):
    def test_tauri_packages_the_staged_helper_and_runs_staging_before_bundling(self):
        config = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())
        self.assertEqual(config["bundle"]["externalBin"], ["target/sidecars/prompthub-helper"])
        self.assertEqual(config["build"]["beforeBundleCommand"], "node scripts/stage-helper.mjs")
        self.assertTrue((ROOT / "scripts/stage-helper.mjs").is_file())
