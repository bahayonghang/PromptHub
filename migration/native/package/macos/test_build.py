"""Portable tests for the macOS package boundaries. Never launch a product."""

import hashlib
import json
import plistlib
import struct
import tempfile
import unittest
import zipfile
from pathlib import Path

import build


INTEL = (0x01000007, 3)
ARM = (0x0100000C, 0)


def thin(cpu, marker, *, kind=2, dependency=b"/usr/lib/libSystem.B.dylib"):
    # mach_header_64, LC_SEGMENT_64 with one section, LC_LOAD_DYLIB.
    dylib_size = (24 + len(dependency) + 8) & ~7
    offset = 32 + 152 + dylib_size
    header = struct.pack("<8I", 0xFEEDFACF, *cpu, kind, 2, offset - 32, 0, 0)
    segment = struct.pack("<2I16s4Q4I", 0x19, 152, b"__TEXT", 0, 4096,
                          0, offset + len(marker), 5, 5, 1, 0)
    section = struct.pack("<16s16s2Q8I", b"__phid", b"__TEXT", offset, len(marker),
                          offset, 0, 0, 0, 0, 0, 0, 0)
    dylib = struct.pack("<6I", 0xC, dylib_size, 24, 0, 0, 0) + dependency.ljust(dylib_size - 24, b"\0")
    return header + segment + section + dylib + marker


def universal(first, second):
    header = struct.pack(">II", 0xCAFEBABE, 2)
    intel = struct.pack(">5I", *INTEL, 4096, len(first), 12)
    arm = struct.pack(">5I", *ARM, 16384, len(second), 14)
    return ((header + intel + arm).ljust(4096, b"\0") + first).ljust(16384, b"\0") + second


REPO = Path(__file__).resolve().parents[4]


def app_fixture(root, version, reference=False):
    app = root / "PromptHub.app"
    binary = app / "Contents/MacOS"
    binary.mkdir(parents=True)
    resources = app / "Contents/Resources"
    resources.mkdir()
    (resources / "icon.icns").write_bytes((REPO / "src-tauri/icons/icon.icns").read_bytes())
    info = {"CFBundleIdentifier": "com.prompthub.desktop", "CFBundleName": "PromptHub",
            "CFBundlePackageType": "APPL", "CFBundleExecutable": "prompthub",
            "CFBundleShortVersionString": version, "CFBundleVersion": version, "CFBundleIconFile": "icon.icns"}
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps(info))
    for name, role in (("prompthub", "desktop"), ("prompthub-helper", "helper")):
        marker = f"{role}:{version}".encode()
        image = universal(thin(INTEL, marker), thin(ARM, marker))
        if reference:
            image = image.replace(b"__phid", b"__text")
        (binary / name).write_bytes(image)
        (binary / name).chmod(0o755)
    if not reference:
        launcher = (REPO / "skills/prompthub/scripts/invoke.py").read_text("utf-8")
        (binary / "invoke.py").write_text(launcher.replace('"1.0.0"', f'"{version}"'), "utf-8")
    return app


class BundleTests(unittest.TestCase):
    def test_patch_receipt_requires_original_identity_and_matching_launcher(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = app_fixture(Path(tmp), "1.0.1")
            binary = app / "Contents/MacOS"
            receipt = build.audit_bundle(app, "1.0.1")
            self.assertEqual(receipt, {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                                       for p in binary.iterdir()})
            info = app / "Contents/Info.plist"
            original = plistlib.loads(info.read_bytes())
            for field, wrong in [("CFBundleIdentifier", "org.invalid.app"), ("CFBundleName", "Other"),
                                 ("CFBundleExecutable", "prompthub-helper"), ("CFBundleVersion", "1.0.0")]:
                info.write_bytes(plistlib.dumps({**original, field: wrong}))
                with self.subTest(field=field), self.assertRaises(ValueError):
                    build.audit_bundle(app, "1.0.1")
            info.write_bytes(plistlib.dumps(original))
            moved = (binary / "prompthub-helper").rename(app / "Contents/Resources/prompthub-helper")
            with self.assertRaises(ValueError):
                build.audit_bundle(app, "1.0.1")
            moved.rename(binary / "prompthub-helper")
            with (binary / "invoke.py").open("a", encoding="utf-8") as script:
                script.write("\nHELPER_VERSION = '0.9.0'\n")
            with self.assertRaises(ValueError):
                build.audit_bundle(app, "1.0.1")
            (binary / "invoke.py").write_bytes((REPO / "skills/prompthub/scripts/invoke.py").read_bytes())
            with self.assertRaises(ValueError):
                build.audit_bundle(app, "1.0.1")

    def test_frozen_reference_does_not_require_a_native_marker_or_bundled_launcher(self):
        with tempfile.TemporaryDirectory() as tmp:
            app = app_fixture(Path(tmp), "1.0.0", reference=True)
            self.assertEqual(set(build.audit_bundle(app, "1.0.0", reference=True)),
                             {"prompthub", "prompthub-helper"})
            with self.assertRaises(ValueError):
                build.audit_bundle(app, "1.0.0")
            renamed = app.rename(app.with_name("Other.app"))
            with self.assertRaises(ValueError):
                build.audit_bundle(renamed, "1.0.0", reference=True)


class SourceTests(unittest.TestCase):
    def test_external_patch_uses_its_own_version_launcher_and_icon(self):
        self.assertEqual(build.release_version(REPO), "1.0.0")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("Cargo.toml", "native/Cargo.toml", "skills/prompthub/scripts/invoke.py"):
                dest = root / name
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_text((REPO / name).read_text("utf-8").replace('"1.0.0"', '"1.0.1"'), "utf-8")
            icon = root / "src-tauri/icons/icon.icns"
            icon.parent.mkdir(parents=True)
            icon.write_bytes((REPO / "src-tauri/icons/icon.icns").read_bytes())
            self.assertEqual(build.release_version(root), "1.0.1")
            contents = root / "stage/PromptHub.app/Contents"
            build.stage_resources(contents, root, "1.0.1")
            metadata = plistlib.loads((contents / "Info.plist").read_bytes())
            self.assertEqual(metadata["CFBundleIdentifier"], "com.prompthub.desktop")
            self.assertEqual(metadata["CFBundleShortVersionString"], "1.0.1")
            self.assertEqual(metadata["CFBundleVersion"], "1.0.1")
            self.assertEqual((contents / "Resources" / metadata["CFBundleIconFile"]).read_bytes(),
                             icon.read_bytes())
            self.assertIn('HELPER_VERSION = "1.0.1"', (contents / "MacOS/invoke.py").read_text("utf-8"))
            (root / "Cargo.toml").write_bytes((REPO / "Cargo.toml").read_bytes())
            with self.assertRaises(ValueError):
                build.release_version(root)


class ReceiptTests(unittest.TestCase):
    def test_manifest_requires_both_matching_formats(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            app = app_fixture(root / "bundle", "1.0.0")
            expected = build.audit_bundle(app, "1.0.0")
            zip_row = {"package": "app", "file": "PromptHub.app.zip", "payload": expected}
            dmg_row = {"package": "dmg", "file": "PromptHub.dmg", "payload": expected}
            for invalid in ([zip_row], [dmg_row, dmg_row],
                            [zip_row, dict(dmg_row, payload={**expected, "invoke.py": "wrong"})]):
                with self.assertRaises(ValueError):
                    build.publish(root, "1.0.0", False, invalid)
                self.assertFalse((root / "manifest.json").exists())
            build.publish(root, "1.0.0", False, [zip_row, dmg_row])
            self.assertEqual(json.loads((root / "manifest.json").read_bytes()),
                             {"schemaVersion": 1, "reference": False, "version": "1.0.0",
                              "artifacts": [zip_row, dmg_row]})

    def test_receipts_are_bound_to_extracted_bytes_for_the_selected_package(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            app = app_fixture(root / "original", "1.0.0")
            expected = build.audit_bundle(app, "1.0.0")
            archive = root / "PromptHub.app.zip"
            with zipfile.ZipFile(archive, "w") as stream:
                for path in app.rglob("*"):
                    if path.is_file():
                        stream.write(path, path.relative_to(app.parent))
            with zipfile.ZipFile(archive) as stream:
                stream.extractall(root / "expanded")
            expanded = root / "expanded/PromptHub.app"
            files = expanded / "Contents/MacOS"
            for name in ("prompthub", "prompthub-helper"):
                (files / name).chmod(0o755)
            receipt = build.receipt(expanded, archive, "app", "1.0.0", False, expected)
            self.assertEqual(receipt, {"package": "app", "file": "PromptHub.app.zip",
                                       "size": archive.stat().st_size, "payload": expected,
                                       "sha256": hashlib.sha256(archive.read_bytes()).hexdigest()})
            for name in expected:
                self.assertEqual((root / "app" / name).read_bytes(), (files / name).read_bytes())
            manifest = root / "manifest.json"
            manifest.write_text(json.dumps({"schemaVersion": 1, "reference": False,
                                           "version": "1.0.0", "artifacts": [receipt]}), "utf-8")
            report = build.match_installation(expanded, manifest, "app")
            self.assertEqual(report["payload"], expected)
            with self.assertRaises(ValueError):
                build.match_installation(expanded, manifest, "dmg")
            # Same release marker and layout, but changed code in one extracted slice.
            with (files / "prompthub-helper").open("ab") as stream:
                stream.write(b"changed")
            with self.assertRaises(ValueError):
                build.match_installation(expanded, manifest, "app")
            with self.assertRaises(ValueError):
                build.receipt(expanded, archive, "app", "1.0.0", False, expected)

    def test_installed_discovery_rejects_every_test_override_before_any_probe(self):
        with tempfile.TemporaryDirectory() as tmp:
            for key in ("PROMPTHUB_TEST_INSTALL_ROOT", "PROMPTHUB_TEST_APP_DATA_ROOT"):
                with self.subTest(key=key), self.assertRaisesRegex(ValueError, "override"):
                    build.check_context(Path(tmp), {key: ""})
            with self.assertRaisesRegex(ValueError, "checkout"):
                build.check_context(REPO / "native", {})


class UniversalTests(unittest.TestCase):
    def test_both_slices_must_be_the_same_standalone_release(self):
        intel = thin(INTEL, b"desktop:1.0.1")
        arm = thin(ARM, b"desktop:1.0.1")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "prompthub"
            path.write_bytes(universal(intel, arm))
            self.assertEqual(build.macho(path, "desktop", "1.0.1"), {"x86_64", "arm64"})
            for bad in [intel, universal(intel, intel), universal(intel, arm)[:-1],
                        universal(thin(INTEL, b"helper:1.0.1"), arm),
                        universal(intel, thin(ARM, b"desktop:1.0.0")),
                        universal(intel, thin(ARM, b"desktop:1.0.1", kind=6)),
                        universal(intel, thin(ARM, b"desktop:1.0.1", dependency=b"/opt/homebrew/lib/test.dylib")),
                        universal(intel, arm.replace(b"__phid", b"__text"))]:
                with self.subTest(size=len(bad)), self.assertRaises(ValueError):
                    path.write_bytes(bad)
                    build.macho(path, "desktop", "1.0.1")
