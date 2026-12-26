"""Exercise the Linux package boundaries without executing either product."""

import configparser
from email.parser import Parser
import hashlib
import json
from pathlib import Path
import struct
import tempfile
import unittest

import audit
import build


def elf(path, identity, machine=62):
    # ELF64 with a section-name table, a release ID, and a decoy string.
    names = b"\0.shstrtab\0.phid\0"
    value = identity.encode()
    start = 64 + 3 * 64
    header = struct.pack("<16sHHIQQQIHHHHHH", b"\x7fELF\2\1\1", 3, machine, 1,
                         0, 0, 64, 0, 64, 0, 0, 64, 3, 1)
    table = struct.pack("<IIQQQQIIQQ", 1, 3, 0, 0, start, len(names), 0, 0, 1, 0)
    marker = struct.pack("<IIQQQQIIQQ", 11, 1, 2, 0, start + len(names), len(value), 0, 0, 1, 0)
    path.write_bytes(header + bytes(64) + table + marker + names + value + b"desktop:1.0.0")


class PackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_release_marker_not_arbitrary_embedded_strings_controls_pairing(self):
        binary = self.root / "prompthub"
        elf(binary, "desktop:1.0.0")
        build.elf_version(binary, "desktop", "1.0.0")
        for identity, machine in [("helper:1.0.0", 62), ("desktop:1.0.1", 62), ("desktop:1.0.0", 183)]:
            elf(binary, identity, machine)
            with self.assertRaises(ValueError):
                build.elf_version(binary, "desktop", "1.0.0")

    def test_receipts_are_extracted_bytes_and_reject_wrong_launcher(self):
        extracted = self.root / "extracted"
        output = self.root / "output"
        output.mkdir()
        archive = output / "PromptHub.deb"
        archive.write_bytes(b"example archive")
        expected = {}
        for relative in ("usr/bin/prompthub", "usr/bin/prompthub-helper", "usr/share/prompt-hub/invoke.py"):
            path = extracted / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(path.name.encode())
            expected[path.name] = hashlib.sha256(path.name.encode()).hexdigest()
        result = build.receipt("deb", archive, extracted, expected)
        self.assertEqual(result["payload"], expected)
        self.assertEqual(result["size"], 15)
        self.assertEqual((output / "deb/prompthub-helper").read_bytes(), b"prompthub-helper")
        for name, relative in build.PAYLOAD.items():
            (extracted / relative).write_bytes(name.encode())
        (extracted / "usr/share/prompt-hub/invoke.py").write_bytes(b"stale")
        with self.assertRaisesRegex(ValueError, "invoke.py"):
            build.receipt("appimage", archive, extracted, expected)
        self.assertFalse((output / "appimage").exists())

    def test_patch_copy_supplies_both_binaries_and_version_not_the_current_checkout(self):
        (self.root / "native").mkdir()
        (self.root / "native/Cargo.toml").write_text('[package]\nversion = "1.0.1"\n', "utf-8")
        launcher = self.root / "skills/prompthub/scripts/invoke.py"
        launcher.parent.mkdir(parents=True)
        launcher.write_text('HELPER_VERSION = "1.0.1"\n', "utf-8")
        elf(self.root / "prompthub-native", "desktop:1.0.1")
        elf(self.root / "prompthub-helper", "helper:1.0.1")
        stage = self.root / "stage"
        version, hashes = build.stage_pair(stage, self.root)
        self.assertEqual(version, "1.0.1")
        self.assertEqual(hashes["prompthub"], build.digest(self.root / "prompthub-native"))
        self.assertEqual((stage / "usr/share/prompt-hub/invoke.py").read_bytes(), launcher.read_bytes())
        launcher.write_text('HELPER_VERSION = "1.0.0"\n', "utf-8")
        with self.assertRaisesRegex(ValueError, "launcher"):
            build.stage_pair(self.root / "other", self.root)

    def test_fake_type2_header_cannot_replace_the_pinned_runtime(self):
        fake = self.root / "runtime-x86_64"
        with fake.open("wb") as stream:
            stream.write(b"\x7fELF\x02\x01\x01\0AI\x02")
            stream.truncate(944632)
        with self.assertRaisesRegex(ValueError, "runtime"):
            build.runtime_bytes(fake)

    def test_same_product_desktop_and_debian_metadata_with_no_parallel_installer(self):
        stage = self.root / "AppDir"
        build.desktop_files(stage, "1.0.1")
        build.debian_files(stage, "1.0.1", "libc6 (>= 2.36)")
        control = Parser().parsestr((stage / "DEBIAN/control").read_text("utf-8"))
        self.assertEqual((control["Package"], control["Version"], control["Architecture"]),
                         ("prompt-hub", "1.0.1", "amd64"))
        deps = set(control["Depends"].split(", "))
        self.assertTrue({"libvulkan1", "wl-clipboard", "xclip", "libc6 (>= 2.36)"} <= deps)
        entry = configparser.ConfigParser()
        entry.read(stage / "usr/share/applications/com.prompthub.desktop", encoding="utf-8")
        self.assertEqual(entry["Desktop Entry"]["Exec"], "prompthub")
        self.assertEqual(entry["Desktop Entry"]["Name"], "PromptHub")
        build.image_files(stage)
        self.assertFalse((stage / "DEBIAN").exists())
        self.assertEqual([p.name for p in stage.glob("*.desktop")], ["com.prompthub.desktop"])
        self.assertTrue((stage / (entry["Desktop Entry"]["Icon"] + ".png")).is_file())

    def test_parallel_deb_or_unowned_helper_cannot_count_as_an_upgrade(self):
        installed = "prompt-hub\t1.0.0\tamd64\tinstall ok installed\n"
        owners = "prompt-hub: /usr/bin/prompthub\nprompt-hub: /usr/bin/prompthub-helper\n"
        audit.deb_identity(installed, owners, "1.0.0", False)
        for row, files in [(installed + "prompthub\t1.0.0\tamd64\tinstall ok installed\n", owners),
                           (installed.replace("amd64", "arm64"), owners),
                           (installed.replace("1.0.0", "1.0.1"), owners),
                           (installed, owners.replace("prompt-hub:", "other:")),
                           (installed, owners.splitlines()[0])]:
            with self.assertRaises(ValueError):
                audit.deb_identity(row, files, "1.0.0", False)
        with self.assertRaises(ValueError):
            audit.deb_identity(installed, owners, "1.0.0", True)
        audit.deb_identity(installed, owners + "prompt-hub: /usr/share/prompt-hub/invoke.py\n", "1.0.0", True)

    def test_discovery_reads_both_the_archived_path_and_the_pinned_executable(self):
        launcher = self.root / "invoke.py"
        helper = self.root / "selected helper"
        helper.write_bytes(b"no execution")
        for expression in ("path", "path.open('rb')"):
            launcher.write_text(f"from pathlib import Path\npath = Path({str(helper)!r})\n"
                                f"def installed_helper(): return {expression}\n", "utf-8")
            self.assertEqual(audit.selected_helper(launcher), helper)

    def test_external_launcher_must_match_selected_package_and_be_outside_the_checkout(self):
        path = self.root / "invoke.py"
        path.write_text('HELPER_VERSION = "1.0.0"\n', "utf-8")
        data = {"schemaVersion": 1, "reference": False, "version": "1.0.0", "artifacts": [
            {"package": "appimage", "file": "PromptHub.AppImage", "size": 1024, "sha256": "2" * 64,
             "payload": {"prompthub": "3" * 64, "prompthub-helper": "4" * 64, "invoke.py": build.digest(path)}}]}
        manifest = self.root / "manifest.json"
        manifest.write_text(json.dumps(data), "utf-8")
        release = audit.candidate(manifest, "appimage", path)
        self.assertEqual(release["version"], "1.0.0")
        with self.assertRaises(ValueError):
            audit.candidate(manifest, "deb", path)
        # A mislabeled receipt must never select the matching launcher for a rejection probe.
        data["version"] = "1.0.1"
        manifest.write_text(json.dumps(data), "utf-8")
        with self.assertRaisesRegex(ValueError, "launcher"):
            audit.candidate(manifest, "appimage", path)
        path.write_text('HELPER_VERSION = "1.0.1"\n', "utf-8")
        with self.assertRaisesRegex(ValueError, "launcher"):
            audit.candidate(manifest, "appimage", path)
        internal = build.REPO / "skills/prompthub/scripts/invoke.py"
        with self.assertRaisesRegex(ValueError, "outside"):
            audit.external_launcher(internal, build.digest(internal))

    def test_no_false_mismatch_pass_when_helper_is_merely_missing(self):
        rejected = {"ok": False, "error": {"code": "CAPABILITY_UNAVAILABLE"}}
        with self.assertRaises(ValueError):
            audit.mismatch(rejected)
        rejected["error"]["details"] = {"reason": "versionMismatch"}
        audit.mismatch(rejected)
        with self.assertRaises(ValueError):
            audit.mismatch({"ok": True, "data": {"id": "unexpected"}})
