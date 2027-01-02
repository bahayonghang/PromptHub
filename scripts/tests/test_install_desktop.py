import ctypes
from ctypes import wintypes
import importlib.util
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "install_desktop.py"
spec = importlib.util.spec_from_file_location("prompthub_install_desktop", SCRIPT)
installer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(installer)


def fake_pe_image(role: str, version: str) -> bytes:
    """Build a minimal x86-64 PE image with a valid .phid section."""
    payload = f"{role}:{version}".encode("ascii")
    pe_offset = 0x80
    optional_size = 0xF0
    section_offset = pe_offset + 24 + optional_size
    raw_offset = 0x200
    buf = bytearray(raw_offset + max(len(payload), 16))
    buf[0:2] = b"MZ"
    struct.pack_into("<I", buf, 60, pe_offset)
    buf[pe_offset : pe_offset + 4] = b"PE\0\0"
    struct.pack_into("<HH", buf, pe_offset + 4, 0x8664, 1)
    struct.pack_into("<H", buf, pe_offset + 20, optional_size)
    struct.pack_into("<8sIIII", buf, section_offset, b".phid\0\0\0", len(payload), 0x1000, len(payload), raw_offset)
    buf[raw_offset : raw_offset + len(payload)] = payload
    return bytes(buf)


def prepare_fake_repo(root: Path, version: str = "1.2.3") -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "Cargo.toml").write_text(
        f'[workspace.package]\nversion = "{version}"\n',
        encoding="utf-8",
    )
    release = root / "target" / "release"
    release.mkdir(parents=True)
    suffix = ".exe" if os.name == "nt" else ""
    (release / f"prompthub-native{suffix}").write_bytes(fake_pe_image("desktop", version))
    (release / f"prompthub-helper{suffix}").write_bytes(fake_pe_image("helper", version))
    launcher = root / "skills" / "prompthub" / "scripts" / "invoke.py"
    launcher.parent.mkdir(parents=True)
    launcher.write_text(f'HELPER_VERSION = "{version}"\n', encoding="utf-8")
    return root


class FakeKey:
    def __init__(self, tree: dict[str, dict[str, tuple[int, object]]], path: str):
        self.tree = tree
        self.path = path

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False


class FakeWinreg:
    HKEY_CURRENT_USER = 1
    HKEY_LOCAL_MACHINE = 2
    KEY_READ = 1
    KEY_SET_VALUE = 2
    KEY_QUERY_VALUE = 4
    KEY_WOW64_64KEY = 0x100
    KEY_WOW64_32KEY = 0x200
    REG_SZ = 1
    REG_DWORD = 4

    def __init__(self, initial: dict[tuple[int, str], dict[str, tuple[int, object]]] | None = None):
        self.data: dict[tuple[int, str], dict[str, tuple[int, object]]] = {}
        if initial:
            for (hive, path), values in initial.items():
                self.data[(hive, path.casefold())] = dict(values)

    def _norm(self, key_or_hive, subkey: str) -> tuple[int, str]:
        if isinstance(key_or_hive, FakeKey):
            hive, base = key_or_hive.path
            joined = f"{base}\\{subkey}" if subkey else base
            return hive, joined.casefold()
        return key_or_hive, subkey.casefold()

    def OpenKey(self, key, sub_key, reserved=0, access=0):
        target = self._norm(key, sub_key)
        if target in self.data:
            return FakeKey(self.data, target)
        prefix = target[1] + "\\"
        if any(h == target[0] and p.startswith(prefix) for h, p in self.data):
            return FakeKey(self.data, target)
        raise FileNotFoundError(sub_key)

    def CreateKeyEx(self, key, sub_key, reserved=0, access=0):
        target = self._norm(key, sub_key)
        self.data.setdefault(target, {})
        return FakeKey(self.data, target)

    def QueryInfoKey(self, key: FakeKey):
        hive, base = key.path
        prefix = base + "\\"
        children = {
            p[len(prefix) :].split("\\", 1)[0]
            for h, p in self.data
            if h == hive and p.startswith(prefix)
        }
        return (len(children), len(self.data.get(key.path, {})), 0)

    def EnumKey(self, key: FakeKey, index: int):
        hive, base = key.path
        prefix = base + "\\"
        children = sorted(
            {
                p[len(prefix) :].split("\\", 1)[0]
                for h, p in self.data
                if h == hive and p.startswith(prefix)
            }
        )
        return children[index]

    def QueryValueEx(self, key: FakeKey, name: str):
        values = self.data.get(key.path, {})
        if name not in values:
            raise FileNotFoundError(name)
        kind, value = values[name]
        return value, kind

    def SetValueEx(self, key: FakeKey, name: str, reserved: int, kind: int, value: object):
        self.data.setdefault(key.path, {})[name] = (kind, value)


class InstallerValidationTests(unittest.TestCase):
    def test_verifies_pe_release_identity_and_rejects_mismatch(self):
        with tempfile.TemporaryDirectory() as tmp:
            exe = Path(tmp) / "prompthub-native.exe"
            exe.write_bytes(fake_pe_image("desktop", "1.0.0"))
            installer.verify_pe_release_id(exe, "desktop", "1.0.0")
            with self.assertRaisesRegex(installer.InstallError, "mismatch"):
                installer.verify_pe_release_id(exe, "desktop", "1.0.1")
            with self.assertRaisesRegex(installer.InstallError, "mismatch"):
                installer.verify_pe_release_id(exe, "helper", "1.0.0")

    def test_isolated_output_rejects_inside_repo_and_existing_directory(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            repo = prepare_fake_repo(base / "repo")
            with self.assertRaisesRegex(installer.InstallError, "outside the checkout"):
                installer.install_isolated_prefix(repo / "out", repo=repo)

            existing = base / "already-here"
            existing.mkdir()
            with self.assertRaisesRegex(installer.InstallError, "already exists"):
                installer.install_isolated_prefix(existing, repo=repo)

            fresh = base / "isolated"
            dest = installer.install_isolated_prefix(fresh, repo=repo)
            self.assertEqual(dest, fresh.resolve() / "bin")
            suffix = ".exe" if os.name == "nt" else ""
            self.assertTrue((dest / f"prompthub-native{suffix}").is_file())
            self.assertTrue((dest / f"prompthub-helper{suffix}").is_file())

    def test_justfile_install_recipe_routes_empty_and_explicit_output(self):
        dry_run = subprocess.run(
            ["just", "--dry-run", "--no-deps", "install"],
            cwd=ROOT,
            capture_output=True,
            encoding="utf-8",
            check=True,
        )
        code = compile(dry_run.stderr, "just install", "exec")
        calls = []

        def fake_run(cmd):
            calls.append(cmd)
            return subprocess.CompletedProcess(cmd, 0)

        with mock.patch.object(sys, "argv", ["install", ""]), mock.patch.object(subprocess, "run", fake_run):
            with self.assertRaises(SystemExit) as exit_info:
                exec(code, {})
            self.assertEqual(exit_info.exception.code, 0)
        self.assertEqual(calls[-1][-1], "scripts/install_desktop.py")

        with mock.patch.object(sys, "argv", ["install", "C:/tmp/out"]), mock.patch.object(subprocess, "run", fake_run):
            with self.assertRaises(SystemExit) as exit_info:
                exec(code, {})
            self.assertEqual(exit_info.exception.code, 0)
        self.assertEqual(calls[-1][-3:], ["scripts/install_desktop.py", "--output", "C:/tmp/out"])


class WindowsResolutionAndRegistrationTests(unittest.TestCase):
    def test_resolves_existing_hkcu_install_location(self):
        fake_reg = FakeWinreg(
            {
                (
                    FakeWinreg.HKEY_CURRENT_USER,
                    f"{installer.WINDOWS_UNINSTALL_KEY}\\PromptHub",
                ): {
                    "DisplayName": (FakeWinreg.REG_SZ, "PromptHub"),
                    "Publisher": (FakeWinreg.REG_SZ, "prompthub"),
                    "InstallLocation": (FakeWinreg.REG_SZ, r'"C:\Apps\PromptHub"'),
                },
                (FakeWinreg.HKEY_CURRENT_USER, installer.WINDOWS_HISTORY_KEY): {
                    "": (FakeWinreg.REG_SZ, r"C:\Apps\PromptHub"),
                },
            }
        )
        dest, existed = installer.resolve_windows_install_dir(
            winreg_mod=fake_reg,
            related_products_fn=lambda: [],
            local_app_data=r"C:\Users\demo\AppData\Local",
        )
        self.assertEqual(dest, Path(r"C:\Apps\PromptHub"))
        self.assertTrue(existed)

    def test_defaults_to_localappdata_when_no_registration_exists(self):
        fake_reg = FakeWinreg()
        dest, existed = installer.resolve_windows_install_dir(
            winreg_mod=fake_reg,
            related_products_fn=lambda: [],
            local_app_data=r"C:\Users\demo\AppData\Local",
        )
        self.assertEqual(dest, Path(r"C:\Users\demo\AppData\Local\PromptHub"))
        self.assertFalse(existed)

    def test_rejects_machine_wide_msi_conflict(self):
        fake_reg = FakeWinreg()
        with self.assertRaisesRegex(installer.InstallError, "machine-wide or MSI"):
            installer.resolve_windows_install_dir(
                winreg_mod=fake_reg,
                related_products_fn=lambda: ["{11111111-2222-3333-4444-555555555555}"],
                local_app_data=r"C:\Users\demo\AppData\Local",
            )

    def test_rejects_conflicting_hkcu_history_and_uninstall_paths(self):
        fake_reg = FakeWinreg(
            {
                (
                    FakeWinreg.HKEY_CURRENT_USER,
                    f"{installer.WINDOWS_UNINSTALL_KEY}\\PromptHub",
                ): {
                    "DisplayName": (FakeWinreg.REG_SZ, "PromptHub"),
                    "Publisher": (FakeWinreg.REG_SZ, "prompthub"),
                    "InstallLocation": (FakeWinreg.REG_SZ, r'"C:\Apps\PromptHubA"'),
                },
                (FakeWinreg.HKEY_CURRENT_USER, installer.WINDOWS_HISTORY_KEY): {
                    "": (FakeWinreg.REG_SZ, r"C:\Apps\PromptHubB"),
                },
            }
        )
        with self.assertRaisesRegex(installer.InstallError, "Conflicting"):
            installer.resolve_windows_install_dir(
                winreg_mod=fake_reg,
                related_products_fn=lambda: [],
                local_app_data=r"C:\Users\demo\AppData\Local",
            )

    def test_rejects_running_prompthub_processes(self):
        with self.assertRaisesRegex(installer.InstallError, r"prompthub\.exe \(PID 4242\)"):
            installer.ensure_windows_processes_stopped(probe_fn=lambda: [("prompthub.exe", 4242)])

    def test_validate_windows_install_dir_rejects_root_inside_repo_and_stale_stage(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            repo = base / "repo"
            repo.mkdir()
            with self.assertRaisesRegex(installer.InstallError, "non-root"):
                installer.validate_windows_install_dir(Path(base.anchor), repo=repo)
            with self.assertRaisesRegex(installer.InstallError, "outside the repository"):
                installer.validate_windows_install_dir(repo / "install", repo=repo)
            target = base / "PromptHub"
            (target / installer.WINDOWS_STAGE_DIR).mkdir(parents=True)
            with self.assertRaisesRegex(installer.InstallError, "staging directory"):
                installer.validate_windows_install_dir(target, repo=repo)

    def test_updates_hkcu_registration_with_launcher_and_preserves_uninstaller_only_when_present(self):
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / "PromptHub"
            dest.mkdir()
            (dest / "prompthub.exe").write_bytes(b"a" * 4096)
            (dest / "prompthub-helper.exe").write_bytes(b"b" * 2048)
            (dest / "invoke.py").write_text('HELPER_VERSION = "1.0.0"\n', encoding="utf-8")

            fake_reg = FakeWinreg()
            installer.update_windows_registration(dest, "1.0.0", winreg_mod=fake_reg)
            prod = fake_reg.data[(FakeWinreg.HKEY_CURRENT_USER, f"{installer.WINDOWS_UNINSTALL_KEY}\\prompthub".casefold())]
            self.assertEqual(prod["DisplayName"], (FakeWinreg.REG_SZ, "PromptHub"))
            self.assertEqual(prod["Publisher"], (FakeWinreg.REG_SZ, "prompthub"))
            self.assertEqual(prod["DisplayVersion"], (FakeWinreg.REG_SZ, "1.0.0"))
            self.assertEqual(prod["MainBinaryName"], (FakeWinreg.REG_SZ, "prompthub.exe"))
            self.assertEqual(prod["PromptHubLauncher"], (FakeWinreg.REG_SZ, "invoke.py"))
            self.assertEqual(prod["InstallLocation"], (FakeWinreg.REG_SZ, f'"{dest}"'))
            self.assertNotIn("UninstallString", prod)

            (dest / "uninstall.exe").write_bytes(b"u" * 1024)
            installer.update_windows_registration(dest, "1.0.0", winreg_mod=fake_reg)
            prod = fake_reg.data[(FakeWinreg.HKEY_CURRENT_USER, f"{installer.WINDOWS_UNINSTALL_KEY}\\prompthub".casefold())]
            self.assertEqual(prod["UninstallString"], (FakeWinreg.REG_SZ, f'"{dest / "uninstall.exe"}"'))


@unittest.skipUnless(sys.platform == "win32", "Windows NTFS transaction and shortcut checks")
class WindowsLiveTransactionAndShortcutTests(unittest.TestCase):
    def test_transactional_replace_commits_and_rolls_back_on_interruption(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            src = base / "src"
            dest = base / "dest"
            src.mkdir()
            dest.mkdir()

            (dest / "prompthub.exe").write_bytes(b"old-desktop")
            (dest / "prompthub-helper.exe").write_bytes(b"old-helper")
            (dest / "uninstall.exe").write_bytes(b"keep-uninstaller")

            (src / "prompthub.exe").write_bytes(b"new-desktop")
            (src / "prompthub-helper.exe").write_bytes(b"new-helper")
            (src / "invoke.py").write_text('HELPER_VERSION = "1.0.0"\n', encoding="utf-8")

            payload = {
                "prompthub.exe": src / "prompthub.exe",
                "prompthub-helper.exe": src / "prompthub-helper.exe",
                "invoke.py": src / "invoke.py",
            }

            # Simulate PromptHub starting right before CommitTransaction: must roll back cleanly.
            calls = {"count": 0}

            def busy_on_third_check():
                calls["count"] += 1
                return [("prompthub.exe", 999)] if calls["count"] == 3 else []

            with self.assertRaisesRegex(installer.InstallError, "Still running"):
                installer.replace_windows_files_transacted(dest, payload, process_probe_fn=busy_on_third_check)

            self.assertEqual((dest / "prompthub.exe").read_bytes(), b"old-desktop")
            self.assertEqual((dest / "prompthub-helper.exe").read_bytes(), b"old-helper")
            self.assertFalse((dest / "invoke.py").exists())
            self.assertFalse((dest / installer.WINDOWS_STAGE_DIR).exists())

            # Now succeed cleanly and preserve uninstall.exe.
            installer.replace_windows_files_transacted(dest, payload, process_probe_fn=lambda: [])
            self.assertEqual((dest / "prompthub.exe").read_bytes(), b"new-desktop")
            self.assertEqual((dest / "prompthub-helper.exe").read_bytes(), b"new-helper")
            self.assertEqual((dest / "invoke.py").read_text(encoding="utf-8"), 'HELPER_VERSION = "1.0.0"\n')
            self.assertEqual((dest / "uninstall.exe").read_bytes(), b"keep-uninstaller")
            self.assertFalse((dest / installer.WINDOWS_STAGE_DIR).exists())

    def test_creates_shortcut_with_expected_app_user_model_id(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe = base / "prompthub.exe"
            exe.write_bytes(b"stub")
            lnk = base / "PromptHub.lnk"
            installer.create_windows_shortcut(lnk, exe, base)
            self.assertTrue(lnk.is_file())

            shell32 = ctypes.WinDLL("shell32", use_last_error=True)
            ole32 = ctypes.WinDLL("ole32", use_last_error=True)
            ole32.CoInitialize(None)
            iid = installer._GUID(
                0x886D8EEB, 0x8CF2, 0x4446, (ctypes.c_ubyte * 8)(0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99)
            )
            pkey = installer._PROPERTYKEY(
                installer._GUID(
                    0x9F4C2855, 0x9F79, 0x4B39, (ctypes.c_ubyte * 8)(0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3)
                ),
                5,
            )
            store = ctypes.c_void_p()
            hr = shell32.SHGetPropertyStoreFromParsingName(str(lnk), None, 0, ctypes.byref(iid), ctypes.byref(store))
            self.assertEqual(hr, 0)
            try:
                vtbl = ctypes.cast(store, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
                get_value = ctypes.WINFUNCTYPE(
                    ctypes.c_long,
                    ctypes.c_void_p,
                    ctypes.POINTER(installer._PROPERTYKEY),
                    ctypes.POINTER(installer._PROPVARIANT),
                )(vtbl[5])
                pv = installer._PROPVARIANT()
                self.assertEqual(get_value(store, ctypes.byref(pkey), ctypes.byref(pv)), 0)
                try:
                    self.assertEqual(pv.vt, 31)
                    self.assertEqual(ctypes.wstring_at(pv.val), installer.APP_ID)
                finally:
                    ole32.PropVariantClear(ctypes.byref(pv))
            finally:
                release = ctypes.WINFUNCTYPE(wintypes.ULONG, ctypes.c_void_p)(vtbl[2])
                release(store)
                ole32.CoUninitialize()


if __name__ == "__main__":
    unittest.main()
