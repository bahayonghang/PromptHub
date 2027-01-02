import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from unittest import mock


ROOT = Path(__file__).resolve().parents[2]
LAUNCHER = ROOT / "skills" / "prompthub" / "scripts" / "invoke.py"
spec = importlib.util.spec_from_file_location("prompthub_invoke", LAUNCHER)
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)


class ReleaseTests(unittest.TestCase):
    def assert_matching_release(self, root):
        workspace = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
        shared_version = workspace["workspace"]["package"]["version"]
        self.assertEqual(launcher.HELPER_VERSION, shared_version, "Cargo.toml")
        for name in ("native/Cargo.toml", "crates/core/Cargo.toml", "crates/helper/Cargo.toml"):
            package = tomllib.loads((root / name).read_text(encoding="utf-8"))["package"]
            version = package["version"]
            if version == {"workspace": True}:
                version = shared_version
            self.assertEqual(launcher.HELPER_VERSION, version, name)

    def test_skill_release_matches_the_shipped_helper_and_bundle(self):
        self.assert_matching_release(ROOT)

    def test_rejects_incompatible_package_releases(self):
        manifests = ("Cargo.toml", "native/Cargo.toml", "crates/core/Cargo.toml", "crates/helper/Cargo.toml")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in manifests:
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / name, root / name)
            for name in manifests:
                table = "workspace.package" if name == "Cargo.toml" else "package"
                (root / name).write_text(f'[{table}]\nversion = "999.0.0"\n', encoding="utf-8")
                with self.subTest(manifest=name), self.assertRaisesRegex(AssertionError, name):
                    self.assert_matching_release(root)
                shutil.copyfile(ROOT / name, root / name)


class InvocationTests(unittest.TestCase):
    status = {"protocolVersion": 1, "helperVersion": "1.0.0", "mode": "offline"}
    request = json.dumps({"protocolVersion": 1, "action": "create", "input": {
        "title": "标题", "userPrompt": 'first\n"@@Title" {{x}}', "tags": ["写作"],
    }}, ensure_ascii=False).encode()

    def invoke(self, wire):
        output = io.BytesIO()
        code = launcher.run(wire, output)
        return code, json.loads(output.getvalue())

    def child(self, data):
        return subprocess.CompletedProcess([], 0, json.dumps({"ok": True, "data": data}).encode())

    def test_packaged_actions_reach_the_compatible_installed_helper(self):
        cases = json.loads((LAUNCHER.parents[1] / "references/protocol-v1.json").read_text(encoding="utf-8"))
        for case in cases["actions"]:
            request = case["request"]
            if request["action"] == "status":
                continue
            with self.subTest(action=request["action"]), \
                 mock.patch.object(launcher, "installed_helper", return_value=Path("installed")), \
                 mock.patch.object(subprocess, "run", side_effect=[self.child(self.status),
                                   self.child(case["response"]["data"])]) as run:
                wire = json.dumps(request).encode()
                self.assertEqual(self.invoke(wire), (case["exitCode"], case["response"]))
                self.assertEqual(run.call_args.kwargs["input"], wire)

    def test_get_rejects_incompatible_versions_and_invalid_fields_before_discovery(self):
        for version, payload, error in ((2, {}, "CAPABILITY_UNAVAILABLE"), (1, {}, "VALIDATION"),
                                        (1, {"id": "id", "dataPath": "elsewhere"}, "VALIDATION")):
            with self.subTest(version=version, payload=payload), mock.patch.object(subprocess, "run") as run:
                request = {"protocolVersion": version, "action": "get", "input": payload}
                code, response = self.invoke(json.dumps(request).encode())
                self.assertEqual((code, response["error"]["code"]), (1, error))
                if version == 2:
                    self.assertEqual(response["error"]["details"]["reason"], "versionMismatch")
                run.assert_not_called()

    def test_compatible_helper_receives_original_utf8_once_via_stdin(self):
        receipt = {"id": "a", "tags": ["写作"], "agents": [], "models": [], "currentVersion": 1}
        with mock.patch.object(launcher, "installed_helper", return_value=Path("installed helper")), \
             mock.patch.object(subprocess, "run", side_effect=[self.child(self.status), self.child(receipt)]) as run:
            code, response = self.invoke(self.request)
        self.assertEqual((code, response), (0, {"ok": True, "data": receipt}))
        self.assertEqual([c.args[0] for c in run.call_args_list], [[Path("installed helper")]] * 2)
        self.assertEqual([json.loads(c.kwargs["input"])["action"] for c in run.call_args_list], ["status", "create"])
        self.assertEqual(run.call_args.kwargs["input"], self.request)

    def test_classification_and_search_validation_before_discovery(self):
        invalid_cases = [
            ("create", {"title": "Outline", "userPrompt": "Synthetic text", "agents": None}),
            ("create", {"title": "Outline", "userPrompt": "Synthetic text", "models": [1]}),
            ("search", {"agents": ["Codex"], "unassignedAgents": True}),
            ("search", {"models": ["GPT-5.4"], "unassignedModels": True}),
            ("search", {"unassignedAgents": 1}),
            ("search", {"agents": [1]}),
            ("classification.add", {"id": "target"}),
            ("classification.add", {"id": "target", "agents": None}),
            ("classification.add", {"id": "target", "agents": ["Codex"], "models": None}),
            ("classification.add", {"id": "target", "agents": ["Codex"], "expectedVersion": 1}),
            ("classification.set", {"id": "target", "expectedVersion": 1}),
            ("classification.set", {"id": "target", "agents": None, "expectedVersion": 1}),
            ("classification.set", {"id": "target", "agents": [], "models": None, "expectedVersion": 1}),
            ("classification.set", {"id": "target", "agents": ["Codex"]}),
            ("classification.set", {"id": "target", "models": [42], "expectedVersion": 1}),
        ]
        for action, payload in invalid_cases:
            with self.subTest(action=action, payload=payload), \
                 mock.patch.object(launcher, "installed_helper", side_effect=AssertionError("unexpected discovery")):
                wire = {"protocolVersion": 1, "action": action, "input": payload}
                code, result = self.invoke(json.dumps(wire).encode())
                self.assertEqual((code, result["error"]["code"]), (1, "VALIDATION"))

        valid_cases = [
            ("search", {"agents": ["Codex"], "unassignedModels": True}),
            ("search", {"agents": [], "unassignedAgents": True}),
            ("search", {"agents": None, "unassignedAgents": None}),
            ("classification.add", {"id": "target", "models": ["GPT-5.4"]}),
            ("classification.set", {"id": "target", "agents": [], "expectedVersion": 1}),
            ("classification.set", {"id": "target", "agents": ["Codex"], "models": ["GPT-5.4"], "expectedVersion": 1}),
        ]
        for action, payload in valid_cases:
            reply_data = (
                {"items": [], "total": 0, "limit": 50, "offset": 0, "hasMore": False}
                if action == "search"
                else {"id": "target", "currentVersion": 2, "tags": [], "agents": [], "models": []}
            )
            with self.subTest(valid_action=action, payload=payload), \
                 mock.patch.object(launcher, "installed_helper", return_value=Path("installed")), \
                 mock.patch.object(subprocess, "run", side_effect=[self.child(self.status), self.child(reply_data)]):
                wire = {"protocolVersion": 1, "action": action, "input": payload}
                code, result = self.invoke(json.dumps(wire).encode())
                self.assertEqual((code, result["ok"]), (0, True))

    def test_out_of_scope_create_and_status_are_rejected_before_discovery(self):
        fields = {"title": "Outline", "userPrompt": "Synthetic text"}
        for action, payload in [
            ("create", dict(fields, isPrivate=True)),
            ("create", dict(fields, dataPath="different-library")),
            ("status", {"appDataRoot": "different-library"}),
        ]:
            with self.subTest(action=action, fields=list(payload)), \
                 mock.patch.object(launcher, "installed_helper", side_effect=AssertionError("unexpected discovery")):
                wire = {"protocolVersion": 1, "action": action, "input": payload}
                code, result = self.invoke(json.dumps(wire).encode())
                self.assertEqual((code, result["error"]["code"]), (1, "VALIDATION"))
                self.assertNotIn("Synthetic text", json.dumps(result))

    def test_mismatched_selected_helper_reports_upgrade_without_writing(self):
        for platform in ("win32", "darwin", "linux"):
            with self.subTest(platform=platform), \
                 mock.patch.dict(os.environ, {"HOME": str(ROOT), "USERPROFILE": str(ROOT)}, clear=True), \
                 mock.patch.object(sys, "platform", platform), \
                 mock.patch.object(launcher, "windows_helper", return_value=Path("w")), \
                 mock.patch.object(launcher, "mac_helper", return_value=Path("m")), \
                 mock.patch.object(launcher, "linux_helper", return_value=Path("l")), \
                 mock.patch.object(subprocess, "run", return_value=self.child(dict(self.status, protocolVersion=2))) as run:
                code, response = self.invoke(self.request)
                self.assertEqual(code, 1)
                self.assertEqual(response["error"]["details"]["reason"], "versionMismatch")
                self.assertEqual(run.call_count, 1)

    def test_lost_or_malformed_write_receipt_is_unknown_and_never_replayed(self):
        failed = [
            subprocess.CompletedProcess([], 0, b"{"),
            self.child({}),
            self.child({"id": "valid", "currentVersion": 1, "tags": []}),
            self.child({"id": "  ", "currentVersion": 1, "tags": [], "agents": [], "models": []}),
            self.child({"id": "valid", "currentVersion": 2**63, "tags": [], "agents": [], "models": []}),
            self.child({"id": "valid", "currentVersion": 1, "tags": [], "agents": [1], "models": []}),
            self.child({"id": "valid", "currentVersion": 1, "tags": [], "agents": [], "models": None}),
            subprocess.TimeoutExpired("", 1),
        ]
        for result in failed:
            with self.subTest(result=result), mock.patch.object(launcher, "installed_helper", return_value=Path("installed")), \
                 mock.patch.object(subprocess, "run", side_effect=[self.child(self.status), result]) as run:
                code, response = self.invoke(self.request)
                self.assertEqual(code, 2)
                self.assertEqual(response["error"]["details"]["reason"], "outcomeUnknown")
                self.assertEqual(run.call_count, 2)

    def test_broken_stdout_preserves_read_and_write_exit_semantics(self):
        receipt = {"id": "target", "tags": [], "agents": [], "models": [], "currentVersion": 1}
        output = mock.Mock()
        output.flush.side_effect = OSError("closed")
        for action in ("status", "search", "get", "create", "tags.add", "tags.set",
                       "classification.add", "classification.set"):
            payload = {"id": "target", "tags": []}
            reply = receipt
            if action == "status":
                payload = {}
                reply = self.status
            elif action == "search":
                payload = {"agents": ["Codex"]}
                reply = {"items": [], "total": 0, "limit": 50, "offset": 0, "hasMore": False}
            elif action == "get":
                payload = {"id": "target"}
                reply = {"id": "target", "title": "t", "promptType": "text", "systemPrompt": None,
                         "userPrompt": "u", "messages": [], "tags": [], "agents": [], "models": [], "currentVersion": 1}
            elif action == "tags.set":
                payload["expectedVersion"] = 1
            elif action == "create":
                payload = {"title": "test", "userPrompt": "body"}
            elif action == "classification.add":
                payload = {"id": "target", "agents": ["Codex"]}
            elif action == "classification.set":
                payload = {"id": "target", "models": [], "expectedVersion": 1}
            wire = json.dumps({"protocolVersion": 1, "action": action, "input": payload}).encode()
            responses = [self.child(self.status)] if action == "status" else [self.child(self.status), self.child(reply)]
            with self.subTest(action=action), mock.patch.object(launcher, "installed_helper", return_value=Path("installed")), \
                 mock.patch.object(subprocess, "run", side_effect=responses):
                self.assertEqual(launcher.run(wire, output), 1 if action in ("status", "search", "get") else 2)

    def test_receipt_for_another_prompt_is_unknown(self):
        for action in ("tags.add", "tags.set", "classification.add", "classification.set"):
            payload = {"id": "target", "tags": []} if action.startswith("tags.") else {"id": "target", "agents": []}
            if action.endswith(".set"):
                payload["expectedVersion"] = 1
            wire = json.dumps({"protocolVersion": 1, "action": action, "input": payload}).encode()
            wrong = {"id": "another-id", "tags": [], "agents": [], "models": [], "currentVersion": 1}
            with self.subTest(action=action), mock.patch.object(launcher, "installed_helper", return_value=Path("installed")), \
                 mock.patch.object(subprocess, "run", side_effect=[self.child(self.status), self.child(wrong)]) as run:
                code, response = self.invoke(wire)
                self.assertEqual((code, response["error"]["details"]["reason"]), (2, "outcomeUnknown"))
                self.assertEqual(run.call_count, 2)

    def test_helper_release_must_match_before_dispatch(self):
        for version in ("0.1.0", "1.0.1", "junk", None):
            with self.subTest(version=version), \
                 mock.patch.object(launcher, "installed_helper", return_value=Path("selected")), \
                 mock.patch.object(subprocess, "run", return_value=self.child(dict(self.status, helperVersion=version))) as run:
                code, response = self.invoke(self.request)
                self.assertEqual(code, 1)
                self.assertEqual(response["error"]["details"]["reason"], "versionMismatch")
                self.assertEqual(run.call_count, 1)

    def test_copied_skill_invokes_from_an_unrelated_cwd_without_falling_back(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            package = base / "installed skills/prompthub"
            shutil.copytree(LAUNCHER.parents[1], package)
            cwd = base / "unrelated"
            cwd.mkdir()
            result = subprocess.run(
                [sys.executable, package / "scripts/invoke.py"], cwd=cwd, capture_output=True, input=self.request,
                env=dict(os.environ, PROMPTHUB_TEST_INSTALL_ROOT=str(base / "missing helper")),
            )
            self.assertEqual(result.stderr, b"")
            self.assertEqual(result.returncode, 1)
            self.assertEqual(json.loads(result.stdout)["error"]["code"], "CAPABILITY_UNAVAILABLE")


class DiscoveryTests(unittest.TestCase):
    def discover_registry_fixture(self, views):
        registry = mock.Mock(HKEY_CURRENT_USER="user", HKEY_LOCAL_MACHINE="machine", KEY_READ=0,
                             KEY_WOW64_64KEY=64, KEY_WOW64_32KEY=32)

        class Key(dict):
            def __enter__(self):
                return self

            def __exit__(self, *_):
                pass

        def opened(parent, key, access=None):
            if access is None:
                result = parent[key]
            else:
                result = views.get((parent, access), FileNotFoundError())
            if isinstance(result, Exception):
                raise result
            return Key(result)

        def value(entry, field):
            result = entry.get(field, FileNotFoundError())
            if isinstance(result, Exception):
                raise result
            return result, 1

        registry.OpenKey.side_effect = opened
        registry.QueryInfoKey.side_effect = lambda parent: (len(parent), 0, 0)
        registry.EnumKey.side_effect = lambda parent, index: list(parent)[index]
        registry.QueryValueEx.side_effect = value
        with mock.patch.dict(sys.modules, {"winreg": registry}):
            return launcher.windows_helper(launcher.registry_entries)

    def test_registry_skips_unreadable_view_and_unrelated_subkeys(self):
        with tempfile.TemporaryDirectory() as root:
            expected = Path(root) / "prompthub-helper.exe"
            expected.touch(mode=0o700)
            views = {("user", 64): PermissionError(), ("user", 32): {
                "protected": PermissionError(),
                "another app": {"DisplayName": "Another app", "InstallLocation": PermissionError()},
                "{product-guid}": {"DisplayName": "PromptHub", "Publisher": "prompthub", "InstallLocation": root},
            }}
            self.assertEqual(self.discover_registry_fixture(views), expected)

    def test_unreadable_prompthub_registration_keeps_priority_over_machine_install(self):
        with tempfile.TemporaryDirectory() as root:
            (Path(root) / "prompthub-helper.exe").touch(mode=0o700)
            machine = {"DisplayName": "PromptHub", "Publisher": "prompthub", "InstallLocation": root}
            for key, entry in (("PromptHub", PermissionError()),
                               ("{product-guid}", dict(machine, InstallLocation=PermissionError()))):
                with self.subTest(key=key), self.assertRaisesRegex(launcher.DiscoveryError, "Repair"):
                    self.discover_registry_fixture({("user", 64): {key: entry}, ("machine", 64): {"PromptHub": machine}})

    def test_registry_selection_handles_quoted_nsis_and_msi_in_both_scopes(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            for scope in ("user", "machine"):
                folder = base / scope
                folder.mkdir()
                (folder / "prompthub-helper.exe").touch(mode=0o700)
            for user_kind, machine_kind in (("PromptHub", "{product-guid}"), ("{product-guid}", "PromptHub")):
                def entries(scope):
                    key = user_kind if scope == "user" else machine_kind
                    location = str(base / scope)
                    return [(key, f'"{location}"' if key == "PromptHub" else location)]
                self.assertEqual(launcher.windows_helper(entries), base / "user/prompthub-helper.exe")
                self.assertEqual(
                    launcher.windows_helper(lambda scope: [] if scope == "user" else entries(scope)),
                    base / "machine/prompthub-helper.exe",
                )
            (base / "user/prompthub-helper.exe").unlink()
            with self.assertRaisesRegex(launcher.DiscoveryError, "install"):
                launcher.windows_helper(entries)

    def test_damaged_appimage_never_falls_through_to_a_working_deb(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            system = base / "usr/bin"
            system.mkdir(parents=True)
            (system / "prompthub").touch()
            (system / "prompthub-helper").touch(mode=0o700)
            install = base / "prompthub-appimage"
            install.mkdir(mode=0o700)
            (install / "prompthub-helper").touch(mode=0o700)
            for entry in [None, b"", b"relative", bytes(system / "prompthub") + b"\x00"]:
                with self.subTest(entry=entry):
                    if entry is not None:
                        (install / "image-path").write_bytes(entry)
                    with self.assertRaisesRegex(launcher.DiscoveryError, "AppImage"):
                        launcher.linux_helper(base, system)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux registration permissions and xattrs")
    def test_linux_rejects_unsafe_or_replaced_members_before_sending_requests(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            install = base / "prompthub-appimage"
            install.mkdir(mode=0o700)
            image = base / "PromptHub.AppImage"
            image.touch(mode=0o700)
            entry = install / "image-path"
            entry.write_bytes(bytes(image))
            helper = install / "prompthub-helper"
            helper.touch(mode=0o700)
            for path in (install, helper, entry, image):
                with self.subTest(path=path.name):
                    old_mode = path.stat().st_mode
                    path.chmod(0o777)
                    with self.assertRaisesRegex(launcher.DiscoveryError, "AppImage"):
                        launcher.linux_helper(base, base)
                    path.chmod(old_mode)
            helper.unlink()
            helper.symlink_to(image)
            with self.assertRaisesRegex(launcher.DiscoveryError, "AppImage"):
                launcher.linux_helper(base, base)
            helper.unlink()
            helper.touch(mode=0o700)
            before = [path.stat() for path in (image, helper)]
            stamp = [[s.st_dev, s.st_ino, s.st_size, s.st_mtime_ns, s.st_ctime_ns] for s in before]
            os.setxattr(entry, "user.prompthub.pair", json.dumps(stamp).encode())
            with launcher.linux_helper(base, base) as selected:
                self.assertTrue(os.path.samefile(selected.name, helper))
            image.write_bytes(b"replacement at the same path")
            with self.assertRaisesRegex(launcher.DiscoveryError, "AppImage"):
                launcher.linux_helper(base, base)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux executable descriptor pinning")
    def test_appimage_mutation_cannot_switch_executable_after_version_probe(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            install = base / "prompthub-appimage"
            install.mkdir(mode=0o700)
            image = base / "PromptHub.AppImage"
            image.touch(mode=0o700)
            (install / "image-path").write_bytes(bytes(image))
            helper = install / "prompthub-helper"
            helper.write_text('''#!/usr/bin/env python3
import json, os, sys
if json.load(sys.stdin)["action"] == "status":
    os.unlink(os.environ["SYNTHETIC_HELPER"])
    data = {"protocolVersion": 1, "helperVersion": "1.0.0", "mode": "offline"}
else:
    data = {"id": "pinned", "currentVersion": 1, "tags": [], "agents": [], "models": []}
print(json.dumps({"ok": True, "data": data}))
''', encoding="utf-8")
            helper.chmod(0o700)
            env = {"PATH": os.environ["PATH"], "XDG_DATA_HOME": str(base), "SYNTHETIC_HELPER": str(helper)}
            output = io.BytesIO()
            with mock.patch.dict(os.environ, env, clear=True):
                code = launcher.run(InvocationTests.request, output)
            self.assertEqual((code, json.loads(output.getvalue())["data"]["id"]), (0, "pinned"))

    def test_linux_prefers_the_registered_persistent_appimage_helper(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            system = base / "usr/bin"
            system.mkdir(parents=True)
            (system / "prompthub").touch()
            deb_helper = system / "prompthub-helper"
            deb_helper.touch(mode=0o700)
            self.assertEqual(launcher.linux_helper(base, system), deb_helper)
            install = base / "prompthub-appimage"
            install.mkdir(mode=0o700)
            image = base / "PromptHub.AppImage"
            image.touch(mode=0o700)
            (install / "image-path").write_bytes(bytes(image))
            with self.assertRaisesRegex(launcher.DiscoveryError, "install"):
                launcher.linux_helper(base, system)
            persistent = install / "prompthub-helper"
            persistent.touch(mode=0o700)
            with launcher.linux_helper(base, system) as selected:
                self.assertTrue(os.path.samefile(selected.name, persistent))
            image.unlink()
            with self.assertRaisesRegex(launcher.DiscoveryError, "AppImage"):
                launcher.linux_helper(base, system)

    def test_mac_user_install_takes_priority_even_when_damaged(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            user = base / "home"
            system = base / "root"
            app = Path("Applications/PromptHub.app/Contents/MacOS")
            user_install = user / app
            machine_install = system / app
            machine_install.mkdir(parents=True)
            machine_helper = machine_install / "prompthub-helper"
            machine_helper.touch(mode=0o700)
            self.assertEqual(launcher.mac_helper(user, system), machine_helper)
            user_install.mkdir(parents=True)
            with self.assertRaisesRegex(launcher.DiscoveryError, "install"):
                launcher.mac_helper(user, system)
            user_helper = user_install / "prompthub-helper"
            user_helper.touch(mode=0o700)
            self.assertEqual(launcher.mac_helper(user, system), user_helper)
