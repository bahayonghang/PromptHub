"""Build the next real, untrusted patch pair in a fresh external checkout copy."""

import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tomllib

REPO = Path(__file__).resolve().parents[2]


def build(dest):
    dest = dest.resolve()
    if dest.is_relative_to(REPO):
        raise ValueError("Use an empty path outside Git")
    dest.mkdir()
    launcher = "skills/prompthub/scripts/invoke.py"
    for name in ["crates/core", "crates/helper", "native/src", "native/locales", "native/assets",
                 "native/vendor", "native/examples"]:
        shutil.copytree(REPO / name, dest / name)
    for name in ["rust-toolchain.toml", "native/Cargo.toml", "native/build.rs"]:
        shutil.copyfile(REPO / name, dest / name)
    version = tomllib.loads((REPO / "Cargo.toml").read_text("utf-8"))["workspace"]["package"]["version"]
    major, minor, patch = version.split(".")
    newer = f"{major}.{minor}.{int(patch) + 1}"
    for name, prefix, expected in [
        ("Cargo.toml", r'^\[workspace\.package\]\n(?:[^\[\n]*\n)*?version', 1),
        ("Cargo.lock", r'^name = "prompthub-(?:core|native|helper)"\nversion', 3),
        (launcher, '^HELPER_VERSION', 1),
    ]:
        data = (REPO / name).read_text("utf-8")
        data, count = re.subn('(' + prefix + ' = ")' + re.escape(version) + '"$',
                              lambda m: m[1] + newer + '"', data, flags=re.MULTILINE)
        if count != expected:
            raise ValueError(f"Expected {expected} release markers for {version} in {name}")
        (dest / name).parent.mkdir(exist_ok=True, parents=True)
        (dest / name).write_text(data, "utf-8", newline="\n")
    # The macOS builder compiles both Darwin slices from this source tree.
    if sys.platform == "darwin":
        print("Prepared disposable patch source", newer)
        return
    env = {k: v for k, v in os.environ.items() if not k.startswith("PROMPTHUB_") and k != "RUSTUP_TOOLCHAIN"}
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline", "--target-dir", "target",
                    "-p", "prompthub-native", "-p", "prompthub-helper",
                    "--bin", "prompthub-native", "--bin", "prompthub-helper"],
                   cwd=dest, env=env, check=True)
    print("Built disposable patch pair", newer)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dest", type=Path)
    build(parser.parse_args().dest)
