import struct
import tempfile
import unittest
from pathlib import Path

import build


class WindowsRelease(unittest.TestCase):
    def test_shell_and_gpui_must_resolve_the_brand_at_every_size(self):
        artwork = (build.REPO / "native/assets/icon.ico").read_bytes()
        images = {}
        group = bytearray(artwork[:6])
        for i in range(6):
            entry = 6 + 16 * i
            length, offset = struct.unpack_from("<II", artwork, entry + 8)
            resource = 20 + i
            images[resource] = artwork[offset:offset + length]
            group.extend(artwork[entry:entry + 12] + struct.pack("<H", resource))

        def check(groups):
            build.check_icons(groups, images.__getitem__, artwork)

        check({1: group})
        for groups in ({}, {7: group}, {1: group, 2: group}, {1: group[:-14]}):
            with self.subTest(ids=list(groups)), self.assertRaises(ValueError):
                check(groups)
        for resource, image in images.items():
            # Same dimensions, byte count and group directory, different pixels.
            images[resource] = image[:64] + bytes(len(image) - 64)
            with self.subTest(resource=resource), self.assertRaises(ValueError):
                check({1: group})
            images[resource] = image

    def test_installed_shortcuts_must_match_the_desktop_and_shell_identity(self):
        links = [["start", "ApplicationProgramsFolder", r"[INSTALLDIR]prompthub.exe", "ProductIcon"],
                 ["desktop", "DesktopFolder", r"[INSTALLDIR]prompthub.exe", "ProductIcon"]]
        props = [[key, "System.AppUserModel.ID", "com.prompthub.desktop"] for key in ("start", "desktop")]
        build.check_shortcuts(links, props)
        for rows, column, wrong in ((links, 1, "OtherFolder"), (links, 2, "prompthub-helper.exe"),
                                    (links, 3, "OtherIcon"), (props, 2, "com.example.other")):
            with self.subTest(column=column, value=wrong):
                original = rows[0][column]
                rows[0][column] = wrong
                with self.assertRaises(ValueError):
                    build.check_shortcuts(links, props)
                rows[0][column] = original

    def test_mixed_pair_or_launcher_cannot_get_a_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in build.NAMES:
                (root / name).write_bytes(name.encode())
            expected = build.digests(root)
            for name in build.NAMES:
                with self.subTest(name=name):
                    file = root / name
                    file.write_bytes(b"different release")
                    with self.assertRaises(ValueError):
                        build.match(root, expected)
                    file.write_bytes(name.encode())
            build.match(root, expected)

    def test_msi_needs_the_product_upgrade_family_and_machine_scope(self):
        props = dict(ProductName="PromptHub", Manufacturer="prompthub", ProductVersion="1.0.0",
                     ProductCode="{00112233-4455-6677-8899-AABBCCDDEEFF}", ALLUSERS="1",
                     UpgradeCode="{EE444147-0F98-5A7B-8173-4FD1973E1CDF}")
        family = props["UpgradeCode"]
        self.assertEqual(build.msi_identity(props, [family], "1.0.0")["scope"], "HKLM")
        for key, wrong in [("UpgradeCode", props["ProductCode"]), ("ALLUSERS", ""),
                           ("ProductName", "PromptHub Preview"), ("Manufacturer", "unknown")]:
            with self.subTest(field=key), self.assertRaises(ValueError):
                build.msi_identity({**props, key: wrong}, [family], "1.0.0")
        with self.assertRaises(ValueError):
            build.msi_identity(props, [], "1.0.0")

    def test_nsis_refuses_a_parallel_or_machine_registration(self):
        fields = {"DisplayName": "PromptHub", "Publisher": "prompthub", "DisplayVersion": "1.0.0",
                  "MainBinaryName": "prompthub.exe", "PromptHubLauncher": "invoke.py",
                  "InstallLocation": "$INSTDIR", "UninstallString": r"$INSTDIR\uninstall.exe"}
        def writes(hive, subkey):
            return [(hive, subkey, key, value) for key, value in fields.items()]
        user = writes("HKCU", build.KEY)
        self.assertEqual(build.nsis_identity(user, "1.0.0")["scope"], "HKCU")
        for rows in (user[:-1], [row for row in user if row[2] != "PromptHubLauncher"],
                     writes("HKLM", build.KEY), user + writes("HKCU", build.KEY + "2")):
            with self.assertRaises(ValueError):
                build.nsis_identity(rows, "1.0.0")
