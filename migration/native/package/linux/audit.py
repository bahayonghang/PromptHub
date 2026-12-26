"""Audit one installed Linux pair from outside the checkout in a disposable account only."""

import argparse
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import uuid

if __name__ == "__main__":
    # -I excludes the script directory. Use the auditor's sibling, never the caller's cwd.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
from build import PAYLOAD, REPO, VERSION, digest, launcher_version, require

LEGACY_LAUNCHER = "e21b0c76eeba164f871de196540bece8cd78e699bbc2989a5bc8c01aa896a895"
SYSTEM = {name: Path("/") / path for name, path in PAYLOAD.items()}


def deb_identity(packages, owners, version, native):
    installed = []
    for line in packages.splitlines():
        name, release, arch, status = line.split("\t")
        if name in ("prompt-hub", "prompthub", "prompthub-native", "prompt-hub-native"):
            if not status.endswith((" not-installed", " config-files")):
                installed.append((name, release, arch, status))
    require(len(installed) == 1, "Missing or parallel PromptHub deb")
    name, release, arch, status = installed[0]
    require(name == "prompt-hub" and arch == "amd64" and status in ("install ok installed", "hold ok installed")
            and re.fullmatch(VERSION, release) and (version is None or version == release), "Wrong installed deb")
    paths = [f"prompt-hub: /{path}" for key, path in PAYLOAD.items() if native or key != "invoke.py"]
    rows = [row.replace("prompt-hub:amd64: ", "prompt-hub: ") for row in owners.splitlines()]
    require(sorted(rows) == sorted(paths), "Wrong dpkg file owners")
    return release


def safe_file(path, owner, executable=True):
    info = path.lstat()
    require(path.resolve() == path and stat.S_ISREG(info.st_mode) and info.st_nlink == 1
            and info.st_uid == owner and not info.st_mode & 0o6022 and info.st_size > 0
            and (not executable or os.access(path, os.X_OK)), "Unsafe installed file")


def installed_deb(version=None, payload=None):
    def query(*args):
        return subprocess.check_output(["/usr/bin/dpkg-query", *args], env={"LC_ALL": "C"},
                                       stderr=subprocess.DEVNULL, text=True)

    packages = query("-W", "-f=${Package}\\t${Version}\\t${Architecture}\\t${Status}\\n")
    native = payload is not None and "invoke.py" in payload
    paths = {k: p for k, p in SYSTEM.items() if native or k != "invoke.py"}
    release = deb_identity(packages, query("-S", *paths.values()), version, native)
    require(not os.path.lexists("/usr/bin/prompthub-native"), "Unexpected parallel desktop")
    if payload is not None and not native:
        require(not os.path.lexists(SYSTEM["invoke.py"]), "Stale native launcher after rollback")
    for name, path in paths.items():
        safe_file(path, 0, name != "invoke.py")
        if payload is not None:
            require(digest(path) == payload[name], f"Wrong installed {name} digest")
    return release


def external_launcher(path, expected):
    require(path.is_absolute() and path == path.resolve() and not path.is_relative_to(REPO)
            and path != SYSTEM["invoke.py"], "Use an absolute launcher outside the checkout and installation")
    require(path.is_file() and digest(path) == expected, "Wrong external launcher digest")


def candidate(manifest, kind, launcher):
    data = json.loads(manifest.read_bytes())
    require(data["schemaVersion"] == 1 and data["reference"] is False and re.fullmatch(VERSION, data["version"]),
            "Wrong native receipt")
    row, = [item for item in data["artifacts"] if item["package"] == kind]
    require(set(row["payload"]) == set(PAYLOAD) and row["size"] > 0
            and all(re.fullmatch("[a-f0-9]{64}", h) for h in [*row["payload"].values(), row["sha256"]]),
            "Invalid package receipt")
    external_launcher(launcher, row["payload"]["invoke.py"])
    launcher_version(launcher, data["version"])
    return {**row, "version": data["version"]}


def mounted_appdirs():
    mounts = []
    for line in Path("/proc/self/mountinfo").read_bytes().splitlines():
        fields, fs = line.split(b" - ", 1)
        point = fields.split()[4]
        if fs.startswith(b"fuse") and b"/.mount_" in point:
            raw = re.sub(rb"\\([0-7]{3})", lambda m: bytes([int(m[1], 8)]), point)
            mounts.append(Path(os.fsdecode(raw)))
    return mounts


def registration():
    home = Path(os.environ.get("XDG_DATA_HOME", ""))
    if not home.is_absolute():
        home = Path.home() / ".local/share"
    return home / "prompthub-appimage"


def installed_image(args, record):
    image = args.image
    require(image.is_absolute() and image.resolve() == image and not image.is_relative_to(REPO),
            "Use the canonical installed AppImage path")
    install = registration()
    info = install.lstat()
    require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
            and stat.S_IMODE(info.st_mode) == 0o700, "Expected private per-user registration")
    pointer = install / "image-path"
    helper = install / "prompthub-helper"
    safe_file(pointer, os.getuid(), False)
    safe_file(helper, os.getuid())
    require(pointer.read_bytes() == os.fsencode(image), "Wrong AppImage registration")
    require(digest(helper) == record["payload"]["prompthub-helper"], "Wrong persistent helper")
    if args.state == "native":
        launcher = install / "invoke.py"
        safe_file(launcher, os.getuid(), False)
        require(digest(launcher) == record["payload"]["invoke.py"], "Wrong persistent launcher")
    if args.stale:
        require(not os.path.lexists(image), "Move the AppImage aside first, without deleting its registration")
    else:
        safe_file(image, os.getuid())
        require(digest(image) == record["sha256"], "Wrong installed AppImage")
    mounts = mounted_appdirs()
    if args.mode == "offline":
        require(not mounts, "Wait for all AppImages to unmount in the disposable session")
    else:
        require(len(mounts) == 1, "Expected one live AppImage mount")
        for name, expected in record["payload"].items():
            require(digest(mounts[0] / PAYLOAD[name]) == expected, f"Unexpected mounted {name}")
    return helper


def invoke(launcher, action, data=None):
    body = {"protocolVersion": 1, "action": action, "input": data or {}}
    result = subprocess.run([sys.executable, "-ISB", launcher], input=json.dumps(body).encode(),
                            capture_output=True, timeout=70)
    reply = json.loads(result.stdout)
    require(not result.stderr and ((result.returncode == 0 and reply["ok"] is True)
                                   or (result.returncode == 1 and reply["ok"] is False)),
            "Invalid external launcher response")
    return reply


def mismatch(reply):
    require(reply["ok"] is False and reply["error"]["code"] == "CAPABILITY_UNAVAILABLE"
            and reply["error"].get("details", {}).get("reason") == "versionMismatch",
            "Wrong launcher did not refuse the version mismatch")


def selected_helper(launcher):
    # Only probe the already hash-checked external launcher. Archived versions
    # return a Path; the current AppImage keeps an open file across dispatch.
    probe = ("import os,runpy,sys; "
             "entry = runpy.run_path(sys.argv[1])['installed_helper'](); "
             "sys.stdout.buffer.write(os.fsencode(entry.name if hasattr(entry, 'fileno') else entry))")
    selected = subprocess.check_output([sys.executable, "-ISB", "-c", probe, launcher],
                                       timeout=10, stderr=subprocess.DEVNULL)
    return Path(os.fsdecode(selected))


def exercise(args, helper, version):
    status = invoke(args.launcher, "status")
    if args.stale:
        require(status["ok"] is False and status["error"]["code"] == "CAPABILITY_UNAVAILABLE"
                and "AppImage" in status["error"]["message"], "Stale registration did not refuse discovery")
        return "stale-refused"
    require(status == {"ok": True, "data": {"protocolVersion": 1, "mode": args.mode, "helperVersion": version}},
            "Unexpected installed helper version or mode")
    require(selected_helper(args.launcher) == helper, "Wrong helper precedence")
    title = "Qualification-46-" + uuid.uuid4().hex

    def absent():
        reply = invoke(args.launcher, "search", {"keyword": title})
        require(reply["ok"] and reply["data"]["total"] == 0, "Unexpected mismatch write")

    mismatch(invoke(args.wrong_launcher, "status"))
    absent()
    mismatch(invoke(args.wrong_launcher, "create", {"title": title, "userPrompt": "Synthetic mismatch probe"}))
    absent()
    return "versionMismatch"


def audit(args):
    require(sys.platform == "linux" and os.uname().machine == "x86_64" and os.getuid() != 0,
            "Use an unprivileged disposable Linux x86_64 account")
    require(sys.flags.isolated and sys.flags.no_site and sys.flags.dont_write_bytecode, "Use python3 -ISB")
    require(not Path.cwd().resolve().is_relative_to(REPO)
            and not any(k.startswith("PROMPTHUB_TEST_") for k in os.environ),
            "Run outside the checkout with all test overrides unset")
    is_image = args.format == "appimage"
    require(is_image == (args.image is not None) and (not args.require_deb or is_image)
            and (not args.stale or (is_image and args.mode == "offline")), "Inconsistent AppImage options")
    if args.state == "native":
        require(args.manifest and not (args.exe_sha256 or args.helper_sha256 or args.launcher_sha256),
                "Supply the trusted native manifest only")
        record = candidate(args.manifest, args.format, args.launcher)
    else:
        require(not args.manifest and args.exe_sha256 and args.helper_sha256,
                "Pin the archived reference desktop (whole AppImage) and helper hashes")
        external_launcher(args.launcher, args.launcher_sha256 or LEGACY_LAUNCHER)
        record = {"version": "1.0.0", "payload": {"prompthub-helper": args.helper_sha256}}
        if is_image:
            record["sha256"] = args.exe_sha256
        else:
            record["payload"]["prompthub"] = args.exe_sha256
    wrong = candidate(args.wrong_manifest, args.format, args.wrong_launcher)
    require(wrong["version"] != record["version"], "Select another release's launcher")
    report = {"format": args.format, "state": args.state, "version": record["version"],
              "mode": args.mode, "helperSha256": record["payload"]["prompthub-helper"],
              "launcherSha256": digest(args.launcher), "otherVersion": wrong["version"]}
    if is_image:
        helper = installed_image(args, record)
        report.update(mounted=args.mode == "online", registration="private", imageSha256=record["sha256"])
        if args.require_deb:
            report["debVersion"] = installed_deb()
    else:
        require(not os.path.lexists(registration() / "image-path"), "An AppImage registration takes precedence")
        report["debVersion"] = installed_deb(record["version"], record["payload"])
        report.update(package="prompt-hub", architecture="amd64", exeSha256=record["payload"]["prompthub"])
        helper = SYSTEM["prompthub-helper"]
    report["discovery"] = exercise(args, helper, record["version"])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--disposable-account", action="store_true", required=True,
                        help="No real data; a synthetic write must be refused by the incompatible launcher")
    parser.add_argument("--format", choices=["deb", "appimage"], required=True)
    parser.add_argument("--state", choices=["native", "reference"], required=True)
    parser.add_argument("--mode", choices=["online", "offline"], required=True)
    parser.add_argument("--launcher", type=Path, required=True)
    parser.add_argument("--wrong-launcher", type=Path, required=True)
    parser.add_argument("--manifest", type=Path, help="Current native manifest.json")
    parser.add_argument("--wrong-manifest", type=Path, required=True, help="Different native release's manifest")
    parser.add_argument("--exe-sha256", help="Reference desktop executable or entire AppImage digest")
    parser.add_argument("--helper-sha256", help="Reference helper digest")
    parser.add_argument("--launcher-sha256", help="Reference launcher digest (defaults to archived #19 bytes)")
    parser.add_argument("--image", type=Path, help="Installed image, not its ephemeral mount")
    parser.add_argument("--require-deb", action="store_true", help="Prove coexistence with prompt-hub")
    parser.add_argument("--stale", action="store_true", help="Require refusal after temporarily moving the image")
    args = parser.parse_args()
    try:
        print(json.dumps(audit(args), sort_keys=True))
    except (OSError, subprocess.SubprocessError, KeyError, TypeError, ValueError) as error:
        reason = str(error) if type(error) is ValueError else "invalid receipt, installation or launcher response"
        parser.exit(1, f"Audit rejected: {reason}\n")


if __name__ == "__main__":
    main()
