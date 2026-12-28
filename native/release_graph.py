"""Check resolved normal edges, not unused entries in the cross-platform lockfiles."""

import subprocess
from pathlib import Path

NATIVE = Path(__file__).resolve().parent
# The published Windows backend enables GPUI's default marker transitively.
# It expands only to the three features the NSH adapter already requests.
PLATFORM = {"font-kit", "wayland", "x11"}
FEATURES = {
    "gpui-fast": PLATFORM | {"default"},
    "gpui-fast-platform": PLATFORM,
    "gpui-fast-windows": {"default", "d3d11", "windows-manifest"},
    "gpui-fast-macos": {"font-kit"},
    "gpui-fast-apple": {"default", "font-kit"},
    # The GPUI adapter uses this for headless lifetime hooks, not rendering.
    "nsh-platform-apple": set(),
    "gpui-fast-linux": {
        "as-raw-xcb-connection", "ashpd", "calloop-wayland-source", "filedescriptor",
        "gpui_renderer_wgpu", "memmap2", "open", "wayland", "wayland-backend",
        "wayland-client", "wayland-cursor", "wayland-protocols", "wayland-protocols-plasma",
        "wayland-protocols-wlr", "x11", "x11rb", "xim", "xkbcommon",
    },
    "gpui-fast-wgpu": {"default", "font-kit"},
    "gpui-fast-macros": set(),
    "gpui-fast-scheduler": set(),
    "gpui-fast-d3d11": set(),
    "nsh-core": {"animation", "animation-gif"},
    "nsh-macros": set(),
    "nsh-base": set(),
    "nsh-engine": set(),
    "nsh-platform-gpui": set(),
}
REQUIRED = {"gpui-fast", "gpui-fast-platform", "nsh-core", "nsh-engine", "nsh-platform-gpui"}
FORBIDDEN = ("tauri", "wry", "webview", "webkit", "javascriptcore", "quickjs", "rquickjs",
             "libquickjs", "boa_engine", "v8", "deno_core", "ureq", "gpui-platform", "gpui_platform")


def check_graph(tree, app):
    seen = {}
    for line in tree.splitlines():
        package, features = line.removesuffix(" (*)").split("|")
        name, version, *source = package.split(maxsplit=2)
        if name == "gpui-fast-d3d11":
            location = source[0] if source else ""
            vendor = NATIVE / "vendor" / name
            if (not location.startswith("(") or not location.endswith(")")
                    or Path(location[1:-1]).resolve() != vendor.resolve()):
                raise ValueError("The Windows renderer must come from the reviewed native vendor tree")
        if name == "gpui-fast-windows" and "d3d11" not in features.split(","):
            raise ValueError("Windows must enable the paired D3D11 backend")
        if name == "gpui" or name.startswith(FORBIDDEN):
            raise ValueError(f"Unexpected runtime or loader in {app}: {name}")
        if name.startswith(("gpui-fast", "nsh-")):
            if app != "prompthub-native" or name not in FEATURES:
                raise ValueError(f"Unapproved UI dependency in {app}: {name}")
            expected = "v0.11.0" if name.startswith("nsh-") else "v0.1.24"
            if version != expected or set(filter(None, features.split(","))) - FEATURES[name]:
                raise ValueError(f"Unapproved {name} {version} features: {features}")
        if name.startswith("prompthub-") and name in seen and seen[name] != version:
            raise ValueError(f"Multiple versions of {name}")
        seen[name] = version
    if app == "prompthub-native" and (missing := REQUIRED - seen.keys()):
        raise ValueError(f"Missing renderer dependencies: {sorted(missing)}")
    if app not in seen or seen[app] != seen.get("prompthub-core"):
        raise ValueError(f"Missing core or mismatched release for {app}")
    for backend, partner in (("gpui-fast-d3d11", "gpui-fast-windows"),
                             ("gpui-fast-apple", "gpui-fast-macos"),
                             ("nsh-platform-apple", "gpui-fast-macos"),
                             ("gpui-fast-wgpu", "gpui-fast-linux")):
        if (backend in seen) != (partner in seen):
            raise ValueError(f"Incomplete platform backend: {backend} / {partner}")
    if len({"gpui-fast-windows", "gpui-fast-macos", "gpui-fast-linux"} & seen.keys()) > 1:
        raise ValueError("Mixed window backends")
    return seen[app]


def validate(native, helper):
    if check_graph(native, "prompthub-native") != check_graph(helper, "prompthub-helper"):
        raise ValueError("Desktop and helper have different release versions")


def graph(directory, *command):
    return subprocess.check_output(
        [*command, "tree", "--locked", "--edges", "normal", "--prefix", "none",
         "--format", "{p}|{f}", "-p", "prompthub-native" if directory == NATIVE else "prompthub-helper"],
        cwd=directory, encoding="utf-8",
    )


if __name__ == "__main__":
    validate(graph(NATIVE, "cargo"), graph(NATIVE.parent, "rustup", "run", "1.90.0", "cargo"))
    print("Locked desktop and helper graphs passed: NSH 0.11.0 on GPUI Fast 0.1.24.")
