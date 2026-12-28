import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from release_graph import NATIVE as NATIVE_DIR, validate

NATIVE = """prompthub-native v1.0.0|
prompthub-core v1.0.0|
nsh-core v0.11.0|animation,animation-gif
nsh-engine v0.11.0|
nsh-platform-gpui v0.11.0|
gpui-fast v0.1.24|font-kit,wayland,x11
gpui-fast-platform v0.1.24|font-kit,wayland,x11"""
HELPER = "prompthub-helper v1.0.0|\nprompthub-core v1.0.0|"


class GraphTests(unittest.TestCase):
    def test_only_the_portable_core_is_shared(self):
        validate(NATIVE, HELPER)
        for dependency in ["wry v0.5|", "nsh-js v0.11.0|", "tauri-runtime v2.1|",
                           "gpui v0.2|", "gpui-fast v0.1.23|", "rquickjs v0.6|",
                           "webkit2gtk v2.0|", "webview2-com v0.39|", "ureq v3.0|"]:
            with self.subTest(dep=dependency), self.assertRaises(ValueError):
                validate(NATIVE + "\n" + dependency, HELPER)
        with self.assertRaises(ValueError):
            validate(NATIVE, HELPER + "\ngpui-fast v0.1.24|")

    def test_windows_must_resume_pending_frames_after_hidden_startup(self):
        windows = "\ngpui-fast-windows v0.1.24|default,d3d11,windows-manifest"
        path = NATIVE_DIR / "vendor" / "gpui-fast-d3d11"
        d3d11 = f"\ngpui-fast-d3d11 v0.1.24 ({path})|"
        registry = "\ngpui-fast-d3d11 v0.1.24|"
        validate(NATIVE + windows + d3d11, HELPER)
        for invalid in (windows, d3d11, windows.replace("0.1.24", "0.1.23") + d3d11,
                        windows + registry, windows + registry + d3d11, windows + d3d11 + registry,
                        windows + d3d11.replace(str(path), str(path.parent / "unpaired vendor")),
                        windows.replace(",d3d11", "") + d3d11,
                        windows + d3d11 + "test-support", windows + d3d11 + "headless-renderer"):
            with self.subTest(target=invalid), self.assertRaises(ValueError):
                validate(NATIVE + invalid, HELPER)

    def test_only_paired_platform_backends_are_permitted(self):
        apple = ("\ngpui-fast-macos v0.1.24|font-kit\ngpui-fast-apple v0.1.24|default,font-kit"
                 "\nnsh-platform-apple v0.11.0|")
        linux = ("\ngpui-fast-linux v0.1.24|wayland,x11,gpui_renderer_wgpu"
                 "\ngpui-fast-wgpu v0.1.24|default,font-kit")
        for target in (apple, linux):
            validate(NATIVE + target, HELPER)
        for invalid in (apple + linux, apple + "default", linux + ",webview",
                        "\nnsh-platform-apple v0.11.0|", "\ngpui-fast-wgpu v0.1.24|"):
            with self.subTest(target=invalid), self.assertRaises(ValueError):
                validate(NATIVE + invalid, HELPER)

    def test_features_versions_and_release_identity_fail_closed(self):
        for before, after in [("v0.11.0|", "v0.11.0|default,js"),
                              ("animation,", "loader,"), ("v0.11.0|", "v0.12.0|"),
                              ("wayland", "hot-reload"), ("gpui-fast-platform", "other"),
                              ("nsh-engine", "other"), ("prompthub-native v1", "prompthub-native v2")]:
            with self.subTest(change=after), self.assertRaises(ValueError):
                validate(NATIVE.replace(before, after), HELPER)
        with self.assertRaises(ValueError):
            validate(NATIVE, HELPER.replace("v1.0.0", "v1.0.1"))
