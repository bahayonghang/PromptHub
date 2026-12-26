"""Build local universal PromptHub archives, or audit a matched macOS installation."""

import argparse
import hashlib
import json
import mmap
import os
from pathlib import Path
import plistlib
import re
import runpy
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import tomllib


REPO = Path(__file__).resolve().parents[4]
APP = "PromptHub.app"
NAMES = ("prompthub", "prompthub-helper", "invoke.py")
PACKAGES = {"app": "PromptHub.app.zip", "dmg": "PromptHub.dmg"}
LAUNCHER = "skills/prompthub/scripts/invoke.py"
ICON = "src-tauri/icons/icon.icns"
MINIMUM = "12.0"
CPUS = {(0x01000007, 3): "x86_64", (0x0100000C, 0): "arm64"}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def check_slice(image, start, size, cpu, expected):
    # Mach-O file offsets are relative to this architecture, not the fat file.
    magic, actual, subtype, kind, count, length = struct.unpack_from("<6I", image, start)
    require(magic == 0xFEEDFACF and (actual, subtype) == cpu and kind == 2,
            "Expected a matching 64-bit Mach-O executable")
    pos = start + 32
    end = pos + length
    require(count and end <= start + size, "Invalid Mach-O load command table")
    found = False
    for _ in range(count):
        require(pos + 8 <= end, "Truncated Mach-O command")
        command, width = struct.unpack_from("<II", image, pos)
        require(width >= 8 and width % 8 == 0 and pos + width <= end, "Invalid Mach-O command")
        if command == 0x19:  # LC_SEGMENT_64
            require(width >= 72, "Missing segment header")
            sections, = struct.unpack_from("<I", image, pos + 64)
            require(width == 72 + sections * 80, "Invalid section table")
            for entry in range(pos + 72, pos + width, 80):
                if image[entry:entry + 16] != b"__phid".ljust(16, b"\0"):
                    continue
                text = b"__TEXT".ljust(16, b"\0")
                offset, span = struct.unpack_from("<QQ", image, pos + 40)
                n, at = struct.unpack_from("<QI", image, entry + 40)
                require(not found and image[pos + 8:pos + 24] == image[entry + 16:entry + 32] == text
                        and not image[entry + 64] and end <= start + at
                        and offset <= at < at + n <= offset + span <= size, "Invalid release section")
                require(expected is not None and n == len(expected)
                        and image[start + at:start + at + n] == expected, "Wrong role or release")
                found = True
        elif command in (0xC, 0x80000018, 0x8000001F, 0x20, 0x80000023):  # dylib load commands
            require(width >= 24, "Truncated library command")
            name, = struct.unpack_from("<I", image, pos + 8)
            require(24 <= name < width, "Invalid library name")
            library = image[pos + name:pos + width].partition(b"\0")[0]
            require(library.startswith((b"/usr/lib/", b"/System/Library/")) and b"/../" not in library,
                    "Non-system library dependency")
        pos += width
    # The unchanged Tauri reference predates the native release marker.
    require(pos == end and found == (expected is not None), "Missing or unexpected release identity")


def macho(path, role, version, *, reference=False):
    expected = None if reference else f"{role}:{version}".encode("ascii")
    with path.open("rb") as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as image:
        require(len(image) >= 48 and struct.unpack_from(">II", image) == (0xCAFEBABE, 2),
                "Expected a two-slice universal binary")
        arches = set()
        previous_end = 48
        slices = [struct.unpack_from(">5I", image, at) for at in (8, 28)]
        for cpu, subtype, start, size, align in sorted(slices, key=lambda row: row[2]):
            arch = CPUS.get((cpu, subtype))
            require(arch and arch not in arches and 0 <= align <= 31 and start % (1 << align) == 0
                    and start >= previous_end and size >= 32 and start + size <= len(image),
                    "Invalid universal slice")
            check_slice(image, start, size, (cpu, subtype), expected)
            previous_end = start + size
            arches.add(arch)
        return arches


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def identity(version):
    original = json.loads((REPO / "src-tauri/tauri.conf.json").read_bytes())
    require(original["identifier"] == "com.prompthub.desktop" and original["productName"] + ".app" == APP
            and original["bundle"]["externalBin"] == ["target/sidecars/prompthub-helper"],
            "Original application identity changed")
    return {"CFBundleIdentifier": original["identifier"], "CFBundleName": original["productName"],
            "CFBundlePackageType": "APPL", "CFBundleExecutable": NAMES[0],
            "CFBundleShortVersionString": version}


def check_launcher(path, version):
    original = (REPO / LAUNCHER).read_text("utf-8")
    expected, count = re.subn(r'^HELPER_VERSION = "[^"]+"$', f'HELPER_VERSION = "{version}"',
                              original, flags=re.MULTILINE)
    require(count == 1 and path.read_text("utf-8") == expected, "Wrong skill launcher or release")


def release_version(source):
    workspace = tomllib.loads((source / "Cargo.toml").read_text("utf-8"))
    desktop = tomllib.loads((source / "native/Cargo.toml").read_text("utf-8"))
    version = workspace["workspace"]["package"]["version"]
    require(version == desktop["package"]["version"] and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version),
            "Expected matching desktop and helper releases")
    check_launcher(source / LAUNCHER, version)
    return version


def stage_resources(contents, source, version):
    resources = contents / "Resources"
    resources.mkdir(parents=True)
    (contents / "MacOS").mkdir()
    shutil.copyfile(source / ICON, resources / "icon.icns")
    shutil.copyfile(source / LAUNCHER, contents / "MacOS" / NAMES[2])
    info = identity(version)
    info.update(CFBundleVersion=version, CFBundleDisplayName="PromptHub", CFBundleIconFile="icon.icns",
                CFBundleInfoDictionaryVersion="6.0", LSMinimumSystemVersion=MINIMUM,
                LSApplicationCategoryType="public.app-category.productivity", NSHighResolutionCapable=True)
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))


def audit_bundle(app, version, *, reference=False):
    contents = app / "Contents"
    binary = contents / "MacOS"
    resources = contents / "Resources"
    require(app.name == APP and all(stat.S_ISDIR(p.lstat().st_mode)
                                    for p in (app, contents, binary, resources)), "Wrong bundle layout")

    def regular(path):
        info = path.lstat()
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size, "Unsafe bundle entry")
        return path

    info = plistlib.loads(regular(contents / "Info.plist").read_bytes())
    expected = identity(version)
    if reference:
        require(version == "1.0.0", "Expected the original 1.0.0 release")
    else:
        expected.update(CFBundleVersion=version, CFBundleIconFile="icon.icns")
        require(digest(regular(resources / "icon.icns")) == digest(REPO / ICON), "Incorrect bundle icon")
    require(expected.items() <= info.items(), "Wrong bundle metadata")
    names = NAMES[:2] if reference else NAMES
    require({p.name for p in binary.iterdir()} == set(names), "Wrong Contents/MacOS files")
    for name, role in zip(names, ("desktop", "helper")):
        executable = regular(binary / name)
        require(os.access(executable, os.X_OK), "Missing executable mode")
        macho(executable, role, version, reference=reference)
    if not reference:
        check_launcher(regular(binary / NAMES[2]), version)
    return {name: digest(binary / name) for name in names}


def receipt(app, artifact, kind, version, reference, expected):
    payload = audit_bundle(app, version, reference=reference)
    require(artifact.name == PACKAGES[kind] and payload == expected, "Package payload mismatch")
    root = artifact.parent / kind
    root.mkdir()
    for name, sha in payload.items():
        shutil.copy(app / "Contents/MacOS" / name, root / name)
        require(digest(root / name) == sha, "Extracted payload changed")
    return {"package": kind, "file": artifact.name, "sha256": digest(artifact),
            "size": artifact.stat().st_size, "payload": payload}


def match_installation(app, manifest, kind):
    data = json.loads(manifest.read_bytes())
    version = data["version"]
    reference = data["reference"]
    require(data["schemaVersion"] == 1 and isinstance(reference, bool)
            and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version), "Wrong manifest format")
    row, = [item for item in data["artifacts"] if item["package"] == kind]
    payload = audit_bundle(app, version, reference=reference)
    require(row["file"] == PACKAGES[kind] and row["payload"] == payload, "Installed payload mismatch")
    return {"package": kind, "version": version, "reference": reference, "payload": payload}


def check_context(cwd, env):
    require(not any(key.startswith("PROMPTHUB_") for key in env), "Remove all PromptHub overrides")
    require(not cwd.resolve().is_relative_to(REPO), "Run outside the checkout")


def installed(manifest, kind):
    import pwd

    check_context(Path.cwd(), os.environ)
    require(sys.flags.isolated and sys.flags.no_site and sys.flags.dont_write_bytecode,
            "Run with python -I -S -B")
    home = Path(pwd.getpwuid(os.getuid()).pw_dir)
    require(home == Path.home(), "Remove HOME override")
    candidates = (home / "Applications" / APP, Path("/Applications") / APP)
    app, = [path for path in candidates if path.exists() or path.is_symlink()]
    require(app.resolve() == app and not app.is_relative_to(REPO) and not Path.cwd().is_relative_to(app),
            "Use a standalone installation outside the checkout and working directory")
    report = match_installation(app, manifest, kind)
    # Only the trusted checkout's discovery function runs, never installed code.
    skill = runpy.run_path(str(REPO / LAUNCHER))
    try:
        helper = skill["installed_helper"]()
    except skill["DiscoveryError"] as exc:
        raise ValueError("Installed helper discovery failed") from exc
    require(helper == app / "Contents/MacOS" / NAMES[1], "Non-adjacent helper selected")
    report.update(discovery="adjacent", scope="user" if app == candidates[0] else "system")
    return report


def build_environment():
    def output(*command):
        return subprocess.check_output(command, text=True).strip()

    # The OS build pins ditto, hdiutil and codesign. Xcode supplies lipo and Metal.
    require(sys.version_info[:3] == (3, 14, 7), "Build with Python 3.14.7")
    require(output("/usr/bin/sw_vers", "-buildVersion") == "24F74", "Build on macOS 15.5 (24F74)")
    require(output("/usr/bin/xcodebuild", "-version") == "Xcode 16.4\nBuild version 16F6",
            "Select Xcode 16.4 (16F6)")
    sdk = ("/usr/bin/xcrun", "--sdk", "macosx")
    require(output(*sdk, "--show-sdk-version") == "15.5", "Select macOS SDK 15.5")
    env = {key: value for key, value in os.environ.items()
           if not key.startswith(("PROMPTHUB_", "CARGO_TARGET_"))
           and key not in {"RUSTUP_TOOLCHAIN", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC"}}
    env.update(SDKROOT=output(*sdk, "--show-sdk-path"), MACOSX_DEPLOYMENT_TARGET=MINIMUM)
    return env


def build_universal(source, scratch, version, env):
    app = scratch / "image" / APP
    stage_resources(app / "Contents", source, version)
    binary = app / "Contents/MacOS"
    for name, package, toolchain, cwd in (
        (NAMES[0], "prompthub-native", "1.100.1", source / "native"),
        (NAMES[1], "prompthub-helper", "1.90.0", source),
    ):
        target_dir = scratch / "cargo" / package
        slices = []
        for target in ("x86_64-apple-darwin", "aarch64-apple-darwin"):
            subprocess.run(["rustup", "run", toolchain, "cargo", "build", "--locked", "--offline",
                            "--release", "-p", package, "--bin", package, "--target", target,
                            "--target-dir", target_dir], cwd=cwd, env=env, check=True)
            slices.append(target_dir / target / "release" / package)
        path = binary / name
        subprocess.run(["/usr/bin/lipo", "-create", *slices, "-output", path], check=True)
        subprocess.run(["/usr/bin/lipo", path, "-verify_arch", "x86_64", "arm64"], check=True)
        path.chmod(0o755)

    # Local ad-hoc seals only. No keychain identity, timestamp service or notarization.
    # A script in MacOS carries its signature in xattrs, so preserve them via ditto and HFS+.
    for path in (binary / NAMES[1], binary / NAMES[2], app):
        subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none", path], check=True)
    return app


def inspect_archive(root, artifact, kind, version, reference, expected):
    app = root / APP
    if not reference:
        subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict",
                        "--all-architectures", app], check=True)
    return receipt(app, artifact, kind, version, reference, expected)


def archives(out, scratch, app, version, reference_dmg):
    reference = reference_dmg is not None
    expected = audit_bundle(app, version, reference=reference)
    archive, disk = (out / name for name in PACKAGES.values())
    expanded = scratch / "expanded"
    subprocess.run(["/usr/bin/ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", app, archive],
                   check=True)
    subprocess.run(["/usr/bin/ditto", "-x", "-k", archive, expanded], check=True)
    zipped = inspect_archive(expanded, archive, "app", version, reference, expected)

    if reference:
        shutil.copyfile(reference_dmg, disk)
    else:
        (app.parent / "Applications").symlink_to("/Applications", target_is_directory=True)
        subprocess.run(["/usr/bin/hdiutil", "create", "-quiet", "-fs", "HFS+", "-format", "UDZO",
                        "-volname", "PromptHub", "-srcfolder", app.parent, disk], check=True)
    mounted = scratch / "mounted"
    mounted.mkdir()
    subprocess.run(["/usr/bin/hdiutil", "attach", "-quiet", "-readonly", "-nobrowse", "-noautoopen",
                    "-mountpoint", mounted, disk], stdin=subprocess.DEVNULL, check=True)
    try:
        image = inspect_archive(mounted, disk, "dmg", version, reference, expected)
    finally:
        subprocess.run(["/usr/bin/hdiutil", "detach", "-quiet", mounted], check=True)
    return [zipped, image]


def publish(out, version, reference, artifacts):
    require([row["package"] for row in artifacts] == ["app", "dmg"]
            and artifacts[0]["payload"] == artifacts[1]["payload"], "Expected a matched app and DMG")
    summary = {"schemaVersion": 1, "reference": reference, "version": version, "artifacts": artifacts}
    with (out / "manifest.json").open("x", encoding="utf-8") as stream:
        json.dump(summary, stream, indent=2)
        stream.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("output", type=Path, nargs="?", help="New directory outside the checkout")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--source", type=Path, help="Source tree from patch_pair.py (default: this checkout)")
    mode.add_argument("--reference", type=Path, help="Audit the original Tauri PromptHub.app instead")
    mode.add_argument("--installed", type=Path, metavar="MANIFEST", help="Audit an installation, read-only")
    parser.add_argument("--reference-dmg", type=Path, help="Original DMG paired with --reference")
    parser.add_argument("--package", choices=PACKAGES)
    parser.add_argument("--disposable-account", action="store_true")
    args = parser.parse_args()
    if bool(args.reference) != bool(args.reference_dmg):
        parser.error("--reference and --reference-dmg must be supplied together")
    if sys.platform != "darwin":
        parser.error("Run on macOS")
    if args.installed:
        if args.output or not args.package or not args.disposable_account:
            parser.error("Use --installed MANIFEST --package app|dmg --disposable-account without an output")
        try:
            print(json.dumps(installed(args.installed, args.package), sort_keys=True))
        except (OSError, ValueError, KeyError, TypeError, plistlib.InvalidFileException):
            parser.error("Installed audit rejected; check discovery, overrides, layout and matched receipt")
        return
    if not args.output or args.package or args.disposable_account:
        parser.error("Expected an output directory; --package and --disposable-account are installed-only")
    env = build_environment()
    out = args.output.resolve()
    source = (args.source or REPO).resolve()
    require(not out.is_relative_to(REPO) and not out.is_relative_to(source),
            "Use a new directory outside the checkout and patch source")
    version = "1.0.0" if args.reference else release_version(source)
    out.mkdir()
    with tempfile.TemporaryDirectory(dir=out) as scratch:
        root = Path(scratch)
        app = args.reference.absolute() if args.reference else build_universal(source, root, version, env)
        artifacts = archives(out, root, app, version, args.reference_dmg)
    publish(out, version, bool(args.reference), artifacts)
    print("Verified universal app and DMG payloads:", version)


if __name__ == "__main__":
    main()
