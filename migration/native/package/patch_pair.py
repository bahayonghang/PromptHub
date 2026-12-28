"""Build the next real, untrusted patch pair in a fresh external checkout copy."""

import argparse
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tomllib

REPO = Path(__file__).resolve().parents[3]


def build(dest):
    dest = dest.resolve()
    if dest.is_relative_to(REPO):
        raise ValueError("Use an empty path outside Git")
    dest.mkdir()
    launcher = "skills/prompthub/scripts/invoke.py"
    for name in ["crates/core", "crates/helper", "native/src", "native/locales", "native/assets",
                 "native/vendor"]:
        shutil.copytree(REPO / name, dest / name)
    for name in ["native/rust-toolchain.toml", "native/build.rs"]:
        shutil.copyfile(REPO / name, dest / name)
    version = tomllib.loads((REPO / "Cargo.toml").read_text("utf-8"))["workspace"]["package"]["version"]
    major, minor, patch = version.split(".")
    newer = f"{major}.{minor}.{int(patch) + 1}"
    for name in ["Cargo.toml", "Cargo.lock", "native/Cargo.toml", "native/Cargo.lock", launcher]:
        data = (REPO / name).read_text("utf-8")
        prefix = (r'^name = "prompthub(?:-core|-native|-helper)?"\nversion' if name.endswith("lock")
                  else '^HELPER_VERSION' if name == launcher else '^version')
        data, count = re.subn('(' + prefix + ' = ")' + re.escape(version) + '"$',
                              lambda m: m[1] + newer + '"', data, flags=re.MULTILINE)
        if not count:
            raise ValueError(f"Missing {version} in {name}")
        (dest / name).parent.mkdir(exist_ok=True, parents=True)
        (dest / name).write_text(data, "utf-8", newline="\n")
    project = runpy.run_path(str(REPO / "migration/native/standalone.py"))["project_workspace"]
    project(dest)
    env = {k: v for k, v in os.environ.items() if not k.startswith("PROMPTHUB_") and k != "RUSTUP_TOOLCHAIN"}
    target = Path(env.get("CARGO_TARGET_DIR", dest / "target")).resolve()
    env["CARGO_TARGET_DIR"] = str(target)
    for toolchain, cwd, package in [("1.90.0", dest, "prompthub-helper"),
                                    ("1.100.1", dest / "native", "prompthub-native")]:
        subprocess.run(["rustup", "run", toolchain, "cargo", "build", "--release", "--locked", "--offline",
                        "-p", package, "--bin", package], cwd=cwd, env=env, check=True)
        name = package + (".exe" if os.name == "nt" else "")
        shutil.copyfile(target / "release" / name, dest / name)
    print("Built disposable patch pair", newer)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dest", type=Path)
    build(parser.parse_args().dest)
