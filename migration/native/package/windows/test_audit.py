"""Synthetic Windows registrations only; never inspect the developer's registry."""
from contextlib import chdir, nullcontext, redirect_stderr
from hashlib import sha256
from io import StringIO
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import audit


UNINSTALL = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
HISTORY = r"Software\prompthub\PromptHub"
EXE = "prompthub.exe"
HELPER = "prompthub-helper.exe"
LAUNCHER = "invoke.py"
PRODUCT = "{DBB75706-B903-478C-8A4E-3028DFA9AD60}"
OLD = "{032F534B-C385-4CE6-8160-D31970711A91}"


class Registry:
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE = "HKCU", "HKLM"
    KEY_READ, KEY_WOW64_64KEY, KEY_WOW64_32KEY = 1, 64, 32

    def __init__(self):
        self.keys = {}

    def OpenKey(self, parent, path, reserved=0, access=KEY_READ):
        if isinstance(parent, dict):
            return nullcontext(parent[path])
        try:
            return nullcontext(self.keys[parent, access & ~self.KEY_READ, path.lower()])
        except KeyError:
            raise FileNotFoundError from None

    def QueryInfoKey(self, key):
        return len(key), 0, 0

    def EnumKey(self, key, index):
        return list(key)[index]

    def QueryValueEx(self, key, name):
        if name not in key:
            raise FileNotFoundError
        return key[name], 1


class AuditTests(unittest.TestCase):
    def setUp(self):
        base = Path(self.enterContext(TemporaryDirectory()))
        self.root = base / "Prompt Hub"
        self.root.mkdir()
        work = base / "unrelated"
        work.mkdir()
        self.enterContext(chdir(work))
        self.reg = Registry()
        self.enterContext(patch.dict(sys.modules, winreg=self.reg))
        self.enterContext(patch.object(sys, "platform", "win32"))
        self.enterContext(patch.dict(os.environ))
        for name in list(os.environ):
            if name.startswith("PROMPTHUB_TEST_"):
                del os.environ[name]
        self.files = {EXE: b"desktop", HELPER: b"helper"}
        self.row = dict(DisplayName="PromptHub", Publisher="prompthub", DisplayVersion="1.0.0",
                        InstallLocation=f'"{self.root}"', MainBinaryName=EXE,
                        UninstallString=f'"{self.root / "uninstall.exe"}"')
        self.reg.keys["HKCU", 64, UNINSTALL.lower()] = {"PromptHub": self.row}
        self.reg.keys["HKCU", 64, HISTORY.lower()] = {"": str(self.root)}
        (self.root / "uninstall.exe").write_bytes(b"uninstaller")
        for name, data in self.files.items():
            (self.root / name).write_bytes(data)
            (self.root / name).chmod(0o700)

    def options(self, state="reference", fmt="nsis"):
        args = ["--disposable-account", "--state", state, "--format", fmt, "--install-dir", str(self.root)]
        for flag, name in [("exe", EXE), ("helper", HELPER), ("launcher", LAUNCHER)]:
            if name in self.files:
                args.extend([f"--{flag}-sha256", sha256(self.files[name]).hexdigest()])
        return args

    def inspect(self, *args, related=()):
        return audit.inspect_installation(audit.arguments(list(args) or self.options()), list(related))

    def use_msi(self):
        self.reg.keys.clear()
        (self.root / "uninstall.exe").unlink()
        self.row = dict(DisplayName="PromptHub", Publisher="prompthub", DisplayVersion="1.0.0",
                        InstallLocation=str(self.root) + os.sep, WindowsInstaller=1,
                        UninstallString=f"MsiExec.exe /I{PRODUCT}")
        self.reg.keys["HKLM", 64, UNINSTALL.lower()] = {PRODUCT: self.row}
        return self.options(fmt="msi") + ["--product-code", PRODUCT.lower()]

    def test_only_one_matching_msi_product_can_own_the_registration(self):
        args = self.use_msi()
        report = self.inspect(*args, related=[PRODUCT])
        self.assertEqual(report["productCode"], PRODUCT)
        self.assertEqual(report["upgradeCode"], "{EE444147-0F98-5A7B-8173-4FD1973E1CDF}")
        for related in [[], [OLD], [PRODUCT, OLD]]:
            with self.subTest(related=related), self.assertRaises(audit.Invalid):
                self.inspect(*args, related=related)
        for change in [{"WindowsInstaller": 0}, {"UninstallString": f"MsiExec.exe /I{OLD}"},
                       {"InstallLocation": str(self.root.parent)}, {"Publisher": None}]:
            with self.subTest(change=change), patch.dict(self.row, change), self.assertRaises(audit.Invalid):
                self.inspect(*args, related=[PRODUCT])
        for key in [("HKCU", 64), ("HKLM", 32)]:
            other = (*key, UNINSTALL.lower())
            with self.subTest(key=key), patch.dict(self.reg.keys, {other: {PRODUCT: self.row}}), self.assertRaises(audit.Invalid):
                self.inspect(*args, related=[PRODUCT])
        self.reg.keys["HKLM", 32, UNINSTALL.lower()] = self.reg.keys.pop(("HKLM", 64, UNINSTALL.lower()))
        with self.assertRaises(audit.Invalid):
            self.inspect(*args, related=[PRODUCT])

    def test_shared_hkcu_is_one_registration_but_stale_or_damaged_entries_block_it(self):
        self.reg.keys["HKCU", 32, UNINSTALL.lower()] = {"PromptHub": self.row.copy()}
        self.assertEqual(self.inspect()["discovery"], "adjacent")
        for scope, view, name, row in [
            ("HKCU", 32, "PromptHub", {}),
            ("HKLM", 64, "PromptHub", self.row),
            ("HKLM", 32, OLD, {"DisplayName": "PromptHub"}),
            ("HKCU", 64, OLD, {"Publisher": "prompthub"}),
            ("HKLM", 32, OLD, {"InstallLocation": str(self.root)}),
        ]:
            key = scope, view, UNINSTALL.lower()
            records = {**self.reg.keys.get(key, {}), name: row}
            with self.subTest(key=key), patch.dict(self.reg.keys, {key: records}), self.assertRaises(audit.Invalid):
                self.inspect()
        with self.assertRaises(audit.Invalid):
            self.inspect(related=[OLD])
        self.reg.keys["HKCU", 64, HISTORY.lower()][""] = "wrong"
        with self.assertRaises(audit.Invalid):
            self.inspect()
        self.reg.keys.pop(("HKCU", 64, UNINSTALL.lower()))
        with self.assertRaises(audit.Invalid):
            self.inspect()

    def test_native_reentry_requires_all_three_selected_digests_and_no_stale_launcher(self):
        self.files[LAUNCHER] = b"raise RuntimeError('never import the installed launcher')"
        (self.root / LAUNCHER).write_bytes(self.files[LAUNCHER])
        self.row["DisplayVersion"] = "1.0.1"
        args = self.options("native") + ["--version", "1.0.1"]
        with patch("subprocess.Popen", side_effect=AssertionError("unexpected execution")):
            report = self.inspect(*args)
        self.assertEqual(set(report["sha256"]), {EXE, HELPER, LAUNCHER})
        for name, content in self.files.items():
            with self.subTest(name=name):
                path = self.root / name
                path.write_bytes(b"stale")
                with self.assertRaises(audit.Invalid):
                    self.inspect(*args)
                path.write_bytes(content)
        for changed in (args[:-4] + args[-2:], self.options("reference") + args[-2:],
                        self.options("reference")[:-2] + args[-2:]):
            with self.subTest(args=changed), self.assertRaises(audit.Invalid):
                self.inspect(*changed)
        (self.root / LAUNCHER).unlink()
        with self.assertRaises(audit.Invalid):
            self.inspect(*args)

    def test_uninstall_leaves_no_registrations_related_products_or_old_programs(self):
        self.files.clear()
        args = self.options("uninstalled")
        for file in self.root.iterdir():
            file.unlink()
        with self.assertRaises(audit.Invalid):
            self.inspect(*args)
        del self.reg.keys["HKCU", 64, UNINSTALL.lower()]
        # The Tauri uninstaller remembers the directory unless the user requests data deletion.
        self.assertEqual(self.inspect(*args)["discovery"], "absent")
        with self.assertRaises(audit.Invalid):
            self.inspect(*self.options("clean"))
        self.reg.keys.clear()
        for fmt in ("nsis", "msi"):
            args = self.options("uninstalled", fmt)
            with self.assertRaises(audit.Invalid):
                self.inspect(*args, related=[PRODUCT])
            with self.assertRaises(audit.Invalid):
                self.inspect(*args, "--helper-sha256", "0" * 64)
            for name in [EXE, HELPER, LAUNCHER, "uninstall.exe", "prompthub-native.exe"]:
                path = self.root / name
                path.write_bytes(b"stale")
                with self.subTest(fmt=fmt, name=name), self.assertRaises(audit.Invalid):
                    self.inspect(*args)
                path.unlink()
            self.assertEqual(self.inspect(*args)["discovery"], "absent")
        self.root.rmdir()
        self.assertEqual(self.inspect(*self.options("clean", "msi"))["state"], "clean")

    def test_requires_explicit_opt_in_and_rejects_conflicting_digest_selections(self):
        args = self.options()
        with redirect_stderr(StringIO()), self.assertRaises(SystemExit) as exit_code:
            audit.arguments(args[1:])
        self.assertEqual(exit_code.exception.code, 2)
        for override in [
            ["--helper-sha256", "0" * 64],
            ["--state=native"],
            ["--version", "1.0.1", "--version=1.0.0"],
        ]:
            with self.subTest(override=override), self.assertRaises(audit.Invalid):
                self.inspect(*args[:1], *override, *args[1:])

    @unittest.skipUnless(os.name == "nt", "Windows paths compare case-insensitively")
    def test_nsis_paths_are_quoted_and_match_the_selected_directory_regardless_of_case(self):
        self.row["InstallLocation"] = self.row["InstallLocation"].swapcase()
        self.row["UninstallString"] = self.row["UninstallString"].swapcase()
        self.assertEqual(self.inspect()["installLocation"], "matched")
        self.row["InstallLocation"] = str(self.root)
        with self.assertRaises(audit.Invalid):
            self.inspect()

    def test_refuses_override_unsafe_paths_or_wrong_cwd_even_with_correct_digests(self):
        for name in ("PROMPTHUB_TEST_INSTALL_ROOT", "PROMPTHUB_TEST_APP_DATA_ROOT"):
            with patch.dict(os.environ, {name: str(self.root)}), self.assertRaises(audit.Invalid):
                self.inspect()
        for cwd in (self.root, audit.REPO):
            with chdir(cwd), self.assertRaises(audit.Invalid):
                self.inspect()
        for path in (".", str(self.root / ".." / self.root.name), self.root.anchor):
            args = self.options("clean")[:7]
            args[-1] = path
            with self.subTest(path=path), self.assertRaises(audit.Invalid):
                audit.arguments(args)
        helper = self.root / HELPER
        alias = self.root.parent / "outside"
        alias.write_bytes(helper.read_bytes())
        helper.unlink()
        helper.hardlink_to(alias)
        with self.assertRaises(audit.Invalid):
            self.inspect()

    def test_msi_native_upgrade_cannot_reuse_another_product_code(self):
        self.use_msi()
        self.files[LAUNCHER] = b"not executed"
        (self.root / LAUNCHER).write_bytes(self.files[LAUNCHER])
        args = self.options("native", "msi")
        with self.assertRaises(audit.Invalid):
            self.inspect(*args, related=[PRODUCT])
        with self.assertRaises(audit.Invalid):
            self.inspect(*args, "--product-code", OLD, related=[OLD])
        self.assertEqual(self.inspect(*args, "--product-code", PRODUCT, related=[PRODUCT])["state"], "native")

    def test_reference_discovery_rejects_wrong_identity_or_missing_executable(self):
        with patch("subprocess.Popen", side_effect=AssertionError("must not run an installed file")):
            report = self.inspect()
        self.assertEqual(report["discovery"], "adjacent")
        self.assertNotIn(str(self.root), str(report))
        for field, value in [("Publisher", "unrelated"), ("DisplayName", "Other"),
                             ("DisplayVersion", "1.0.1"), ("InstallLocation", "relative"),
                             ("MainBinaryName", "renamed.exe"), ("UninstallString", "wrong.exe")]:
            with self.subTest(field=field), patch.dict(self.row, {field: value}), self.assertRaises(audit.Invalid):
                self.inspect()
        (self.root / HELPER).unlink()
        with self.assertRaises(audit.Invalid):
            self.inspect()
