"""Exercise the workspace projection without a registry, build tree or user library."""
import importlib.util
from pathlib import Path
import tempfile
import tomllib
import unittest


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
spec = importlib.util.spec_from_file_location("standalone", HERE / "standalone.py")
standalone = importlib.util.module_from_spec(spec)
spec.loader.exec_module(standalone)


class Projection(unittest.TestCase):
    def test_never_overwrites_existing_output_or_exports_into_the_repository(self):
        with tempfile.TemporaryDirectory() as directory:
            receiver = Path(directory)
            marker = receiver / "retained"
            marker.write_bytes(b"previous export")
            with self.assertRaises(FileExistsError):
                standalone.export(receiver)
            self.assertEqual(marker.read_bytes(), b"previous export")
            self.assertEqual(list(receiver.iterdir()), [marker])
        with self.assertRaisesRegex(ValueError, "outside"):
            standalone.export(ROOT / "unsafe")

    def test_only_the_desktop_member_is_removed(self):
        original = (ROOT / "Cargo.toml").read_text("utf-8")
        projected = tomllib.loads(standalone.project(original))
        expected = tomllib.loads(original)
        expected["workspace"]["members"] = ["crates/core", "crates/helper"]
        self.assertEqual(projected, expected)
        with self.assertRaisesRegex(ValueError, "workspace"):
            standalone.project(original.replace('"crates/helper"', '"other"'))

    def test_pruning_cannot_replace_a_locked_dependency(self):
        pinned = {"name": "serde", "version": "1.0.1", "source": "registry+a", "checksum": "ab"}
        inherited = [pinned, {"name": "wry", "version": "1.0.0"}]
        standalone.verify_lock(inherited, [pinned])
        for key in pinned:
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "locked"):
                standalone.verify_lock(inherited, [dict(pinned, **{key: "different"})])
        with self.assertRaisesRegex(ValueError, "runtime"):
            standalone.verify_lock(inherited, inherited)
