import tempfile
import unittest
from pathlib import Path

import build


class WindowsRelease(unittest.TestCase):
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

    def test_msi_needs_the_reference_upgrade_family_and_machine_scope(self):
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
                  "InstallLocation": "$INSTDIR", "UninstallString": r"$INSTDIR\uninstall.exe"}
        def writes(hive, subkey):
            return [(hive, subkey, key, value) for key, value in fields.items()]
        user = writes("HKCU", build.KEY)
        self.assertEqual(build.nsis_identity(user, "1.0.0")["scope"], "HKCU")
        for rows in (user[:-1], writes("HKLM", build.KEY), user + writes("HKCU", build.KEY + "2")):
            with self.assertRaises(ValueError):
                build.nsis_identity(rows, "1.0.0")
