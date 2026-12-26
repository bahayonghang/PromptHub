"""Build offline Debian and Type 2 AppImage candidates from a locked Linux release pair."""

import argparse
import hashlib
import json
import mmap
import os
from pathlib import Path
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
# AppImage/type2-runtime fedfad51acc2860b2916a1eef32ba4a500ff31ef (2026-10-19).
# Cache this release's runtime-x86_64 offline; never resolve the moving continuous tag here.
RUNTIME_SHA256 = "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46"
VERSION = r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}"
EPOCH = "1735689600"
DESKTOP = "usr/share/applications/com.prompthub.desktop"
ICON = "usr/share/icons/hicolor/256x256/apps/prompthub.png"
RUNTIME_DEPS = (
    "python3 (>= 3.8)", "libvulkan1", "libfontconfig1", "libx11-6", "libxcb1", "libxkbcommon0",
    "libxkbcommon-x11-0", "libwayland-client0", "libwayland-cursor0", "xkb-data", "wl-clipboard",
    "xclip", "xdg-utils",
)
PAYLOAD = {
    "prompthub": "usr/bin/prompthub",
    "prompthub-helper": "usr/bin/prompthub-helper",
    "invoke.py": "usr/share/prompt-hub/invoke.py",
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def elf_version(path, role, version):
    """Check the actual Linux release section without launching the candidate."""
    with path.open("rb") as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as image:
        require(len(image) >= 64 and image[:7] == b"\x7fELF\2\1\1"
                and struct.unpack_from("<HHI", image, 16) in ((2, 62, 1), (3, 62, 1)),
                f"Expected an x86-64 ELF {role}")
        offset, = struct.unpack_from("<Q", image, 40)
        stride, count, strings = struct.unpack_from("<HHH", image, 58)
        require(stride == 64 and 0 < strings < count and offset + count * stride <= len(image),
                "Invalid ELF section table")

        def section(index):
            return struct.unpack_from("<II16xQQ", image, offset + index * stride)

        _, kind, base, size = section(strings)
        require(kind == 3 and base + size <= len(image), "Invalid ELF section names")
        expected = f"{role}:{version}".encode()
        found = False
        for i in range(count):
            name, kind, start, length = section(i)
            if name + 6 <= size and image[base + name:base + name + 6] == b".phid\0":
                require(not found and kind == 1 and length == len(expected)
                        and image[start:start + length] == expected, f"Wrong {role} release")
                found = True
        require(found, f"Missing {role} release ID")


def runtime_bytes(path):
    with path.open("rb") as stream:
        data = stream.read(944632 + 1)
    require(hashlib.sha256(data).hexdigest() == RUNTIME_SHA256 and data[8:11] == b"AI\2",
            "Expected pinned Type 2 runtime-x86_64")
    return data


def launcher_version(path, version):
    assignments = [line for line in path.read_text("utf-8").splitlines() if line.startswith("HELPER_VERSION")]
    require(assignments == [f'HELPER_VERSION = "{version}"'], "Wrong launcher release")


def stage_pair(stage, source, desktop=None, helper=None):
    version = tomllib.loads((source / "native/Cargo.toml").read_text("utf-8"))["package"]["version"]
    require(re.fullmatch(VERSION, version), "Expected a stable release")
    if source == REPO:
        desktop = desktop or source / "native/target/release/prompthub-native"
        helper = helper or source / "target/release/prompthub-helper"
    else:
        desktop = desktop or source / "prompthub-native"
        helper = helper or source / "prompthub-helper"
    for name, src in zip(PAYLOAD, (desktop, helper, source / "skills/prompthub/scripts/invoke.py")):
        dest = stage / PAYLOAD[name]
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dest)
        dest.chmod(0o644 if name == "invoke.py" else 0o755)
    elf_version(stage / PAYLOAD["prompthub"], "desktop", version)
    elf_version(stage / PAYLOAD["prompthub-helper"], "helper", version)
    launcher_version(stage / PAYLOAD["invoke.py"], version)
    return version, {name: digest(stage / path) for name, path in PAYLOAD.items()}


def receipt(kind, archive, extracted, expected):
    actual = {}
    for name, relative in PAYLOAD.items():
        file = extracted / relative
        require(file.is_file() and not file.is_symlink(), f"Unsafe payload: {name}")
        actual[name] = digest(file)
        require(actual[name] == expected[name], f"Payload mismatch: {name}")
    target = archive.parent / kind
    target.mkdir()
    for name, relative in PAYLOAD.items():
        (extracted / relative).rename(target / name)
    return {"package": kind, "file": archive.name, "size": archive.stat().st_size,
            "sha256": digest(archive), "payload": actual}


def write(path, content, mode=0o644):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, "utf-8", newline="\n")
    path.chmod(mode)


def desktop_files(stage, version):
    write(stage / DESKTOP, f"""[Desktop Entry]
Type=Application
Name=PromptHub
Exec=prompthub
Icon=prompthub
Terminal=false
Categories=Utility;
X-AppImage-Version={version}
""")
    (stage / ICON).parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(REPO / "src-tauri/icons/128x128@2x.png", stage / ICON)
    (stage / ICON).chmod(0o644)


def debian_files(stage, version, linked):
    deps = ", ".join(dict.fromkeys([*linked.split(", "), *RUNTIME_DEPS]))
    write(stage / "DEBIAN/control", f"""Package: prompt-hub
Version: {version}
Architecture: amd64
Section: utils
Priority: optional
Maintainer: PromptHub <bahayonghang@users.noreply.github.com>
Depends: {deps}
Description: PromptHub native desktop and local skill helper
 Manage prompts and their versions in a local library.
""")
    guard = (HERE / "guard").read_text("utf-8")
    for hook in ("preinst", "prerm"):
        write(stage / "DEBIAN" / hook, guard, 0o755)
    return deps


def image_files(stage):
    shutil.rmtree(stage / "DEBIAN")
    write(stage / "AppRun", (HERE / "AppRun").read_text("utf-8"), 0o755)
    for src, name in ((DESKTOP, "com.prompthub.desktop"), (ICON, "prompthub.png"), (ICON, ".DirIcon")):
        os.link(stage / src, stage / name)


def tool(*args, cwd=None, epoch=False):
    # Use the distribution tools, not overrides from a build shell or checkout.
    env = {"PATH": "/usr/bin:/bin", "LC_ALL": "C"}
    if epoch:
        env["SOURCE_DATE_EPOCH"] = EPOCH
    result = subprocess.run(args, env=env, cwd=cwd, stdout=subprocess.PIPE, text=True)
    # unsquashfs 4.5.1 returns 1 for -version with no image argument.
    if not (args == ("unsquashfs", "-version") and result.returncode == 1):
        result.check_returncode()
    return result.stdout.strip()


def check_tools():
    for program in ("dpkg-deb", "dpkg-shlibdeps"):
        require(re.search(r"\bversion 1\.21\.22(?:\.?$| )", tool(program, "--version").splitlines()[0]),
                f"Use {program} 1.21.22 (Debian 12)")
    for program in ("mksquashfs", "unsquashfs"):
        require(tool(program, "-version").startswith(f"{program} version 4.5.1 "),
                f"Use {program} 4.5.1")


def shared_libraries(stage):
    # dpkg-dev is needed only on the builder. Resolve versions from the actual linked libraries.
    write(stage.parent / "debian/control", """Source: prompt-hub
Section: utils

Package: prompt-hub
Architecture: amd64
Description: PromptHub
""")
    output = tool("dpkg-shlibdeps", "-O", stage / "usr/bin/prompthub",
                  stage / "usr/bin/prompthub-helper", cwd=stage.parent)
    prefix = "shlibs:Depends="
    deps, = [line.removeprefix(prefix) for line in output.splitlines() if line.startswith(prefix)]
    require(deps, "Missing linked runtime dependencies")
    return deps


def verify_files(stage, extracted):
    # Verify controls, guards, icons and launch metadata too, not just the receipt trio.
    for file in stage.rglob("*"):
        if file.is_dir():
            continue
        name = file.relative_to(stage)
        copy = extracted / name
        require(stat.S_ISREG(copy.lstat().st_mode) and copy.stat().st_mode == file.stat().st_mode,
                f"Wrong extracted type or permissions: {name}")
        if name.as_posix() not in PAYLOAD.values():
            require(digest(copy) == digest(file), f"Wrong extracted file: {name}")


def package(output, runtime, source, desktop, helper):
    require(sys.platform == "linux" and os.uname().machine == "x86_64", "Use an x86_64 Linux builder")
    require(not output.is_relative_to(REPO) and not output.is_relative_to(source),
            "Choose a new directory outside the checkout and patch copy")
    check_tools()
    prefix = runtime_bytes(runtime)
    output.mkdir()
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        stage = work / "AppDir"
        version, expected = stage_pair(stage, source, desktop, helper)
        desktop_files(stage, version)
        deps = debian_files(stage, version, shared_libraries(stage))
        write(output / "runtime-dependencies.txt", f"Both: {deps}\nAppImage additionally: fuse3 (/dev/fuse)\n")
        for directory in (stage, *stage.rglob("*")):
            if directory.is_dir():
                directory.chmod(0o755)
            os.utime(directory, (int(EPOCH), int(EPOCH)))

        deb = output / "PromptHub.deb"
        unpacked = work / "deb"
        tool("dpkg-deb", "--root-owner-group", "--threads-max=1", "-Zxz", "-z6",
             "--build", stage, deb, epoch=True)
        tool("dpkg-deb", "--raw-extract", deb, unpacked)
        verify_files(stage, unpacked)
        records = [receipt("deb", deb, unpacked, expected)]

        image_files(stage)
        squashfs = work / "payload.squashfs"
        tool("mksquashfs", stage, squashfs, "-noappend", "-comp", "xz", "-processors", "1",
             "-all-root", "-no-xattrs", "-mkfs-time", EPOCH, "-all-time", EPOCH, "-no-progress")
        image = output / "PromptHub.AppImage"
        with image.open("xb") as dest, squashfs.open("rb") as data:
            dest.write(prefix)
            shutil.copyfileobj(data, dest)
        image.chmod(0o755)
        with image.open("rb") as stream:
            require(stream.read(len(prefix)) == prefix and stream.read(4) == b"hsqs",
                    "Invalid Type 2 runtime or SquashFS offset")
        unpacked = work / "image"
        tool("unsquashfs", "-processors", "1", "-no-progress", "-offset", str(len(prefix)),
             "-dest", unpacked, image)
        verify_files(stage, unpacked)
        records.append(receipt("appimage", image, unpacked, expected))

    manifest = {"schemaVersion": 1, "reference": False, "version": version, "artifacts": records}
    write(output / "manifest.json", json.dumps(manifest, indent=2) + "\n")
    print("Verified prompt-hub amd64 and Type 2 AppImage:", version)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--runtime", type=Path, required=True, help="Offline pinned runtime-x86_64")
    parser.add_argument("--source", type=Path, default=REPO, help="Directory produced by patch_pair.py")
    parser.add_argument("--desktop", type=Path, help="Override the prebuilt prompthub-native")
    parser.add_argument("--helper", type=Path, help="Override the prebuilt prompthub-helper")
    args = parser.parse_args()
    package(args.output.resolve(), args.runtime, args.source.resolve(), args.desktop, args.helper)
