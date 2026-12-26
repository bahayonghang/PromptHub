"""Read-only Windows install snapshot. Run with python -I -S -B from an unrelated directory."""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import stat
import sys


REPO = Path(__file__).resolve().parents[4]
UNINSTALL = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
HISTORY = r"Software\prompthub\PromptHub"
UPGRADE = "{EE444147-0F98-5A7B-8173-4FD1973E1CDF}"
EXE, HELPER, LAUNCHER = "prompthub.exe", "prompthub-helper.exe", "invoke.py"


class Invalid(ValueError):
    pass


def require(condition, reason):
    if not condition:
        raise Invalid(reason)


def arguments(argv):
    parser = argparse.ArgumentParser(
        description=__doc__, allow_abbrev=False,
        epilog="Use the same absolute installation directory before and after a switch. "
               "Reference requires the desktop and helper SHA-256 values; native also requires "
               "the launcher. Pin installed MSI ProductCode from the selected package. "
               "For clean and uninstalled, omit all digests.",
    )
    parser.add_argument("--disposable-account", action="store_true", required=True,
                        help="I am auditing an isolated, disposable Windows account")
    parser.add_argument("--format", choices=("nsis", "msi"), required=True)
    parser.add_argument("--state", choices=("clean", "reference", "native", "uninstalled"), required=True)
    parser.add_argument("--install-dir", type=Path, required=True)
    parser.add_argument("--version", default="1.0.0")
    parser.add_argument("--product-code", type=str.upper, help="MSI ProductCode including braces")
    for role in ("exe", "helper", "launcher"):
        parser.add_argument(f"--{role}-sha256")
    args = parser.parse_args(argv)
    flags = [item.partition("=")[0] for item in argv if item.startswith("--")]
    require(len(flags) == len(set(flags)), "each option must be given only once")
    args.installed = args.state in ("reference", "native")
    require(re.fullmatch(r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}", args.version),
            "expected a three-part version")
    if args.product_code is not None:
        require(args.format == "msi" and re.fullmatch(
            r"\{[A-F0-9]{8}(?:-[A-F0-9]{4}){3}-[A-F0-9]{12}\}", args.product_code), "invalid MSI ProductCode")
    elif args.format == "msi" and args.installed:
        raise Invalid("installed MSI requires --product-code")
    args.digests = {}
    for name, digest, needed in ((EXE, args.exe_sha256, args.installed),
                                 (HELPER, args.helper_sha256, args.installed),
                                 (LAUNCHER, args.launcher_sha256, args.state == "native")):
        if needed:
            require(digest and re.fullmatch(r"[0-9a-fA-F]{64}", digest), f"missing or invalid {name} digest")
            args.digests[name] = digest.lower()
        else:
            require(digest is None, f"unexpected {name} digest")
    check_paths(args.install_dir)
    return args


def metadata(path):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return None
    require(not stat.S_ISLNK(info.st_mode)
            and not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
            "links and reparse points are not allowed")
    return info


def check_paths(root):
    require(not any(key.startswith("PROMPTHUB_TEST_") for key in os.environ), "remove all test overrides")
    require(root.is_absolute() and root.name and ".." not in root.parts, "expected an absolute installation directory")
    if os.name == "nt":
        require(re.fullmatch("[a-zA-Z]:", root.drive)
                and all(":" not in part and not part.endswith((" ", ".")) for part in root.parts[1:])
                and ctypes.windll.kernel32.GetDriveTypeW(root.anchor) == 3, "expected a local fixed drive")
    for path in (*reversed(root.parents), root):
        info = metadata(path)
        require(info is None or stat.S_ISDIR(info.st_mode), "installation path is not a directory")
    cwd = Path.cwd().resolve()
    require(not cwd.is_relative_to(REPO) and not cwd.is_relative_to(root.resolve()),
            "run outside the checkout and installation")
    require(not root.is_relative_to(REPO) and not REPO.is_relative_to(root), "use a separate installation")


def value(reg, entry, name):
    try:
        return reg.QueryValueEx(entry, name)[0]
    except FileNotFoundError:
        return None


def registrations(reg, hive, view, root, product):
    try:
        parent = reg.OpenKey(hive, UNINSTALL, access=reg.KEY_READ | view)
    except FileNotFoundError:
        return {}
    records = {}
    with parent as key:
        for index in range(reg.QueryInfoKey(key)[0]):
            name = reg.EnumKey(key, index)
            with reg.OpenKey(key, name, access=reg.KEY_READ | view) as item:
                row = {field: value(reg, item, field) for field in ("DisplayName", "Publisher", "InstallLocation")}
                if (name.upper() not in ("PROMPTHUB", product)
                        and not any(str(row[field]).strip().lower() == "prompthub" for field in ("DisplayName", "Publisher"))
                        and Path(str(row["InstallLocation"]).strip('"')) != root):
                    continue
                for field in ("DisplayVersion", "MainBinaryName", "UninstallString", "WindowsInstaller"):
                    row[field] = value(reg, item, field)
                records[name.upper()] = row
    return records


def related_products():
    # Windows Installer exposes the upgrade relationship, not just the ARP entry.
    enum = ctypes.WinDLL("msi.dll", winmode=0x800).MsiEnumRelatedProductsW  # System32 only
    enum.argtypes = (ctypes.c_wchar_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_wchar_p)
    enum.restype = ctypes.c_uint
    code = ctypes.create_unicode_buffer(39)
    products = []
    while True:
        result = enum(UPGRADE, 0, len(products), code)
        if result == 259:  # ERROR_NO_MORE_ITEMS
            return products
        require(result == 0, "cannot enumerate MSI upgrade products")
        products.append(code.value.upper())


def registration(reg, args, related):
    root = args.install_dir
    product = args.product_code
    user, machine = reg.HKEY_CURRENT_USER, reg.HKEY_LOCAL_MACHINE
    v64, v32 = reg.KEY_WOW64_64KEY, reg.KEY_WOW64_32KEY
    cu = registrations(reg, user, v64, root, product)
    cu32 = registrations(reg, user, v32, root, product)
    lm = registrations(reg, machine, v64, root, product)
    lm32 = registrations(reg, machine, v32, root, product)
    # HKCU\Software is shared on x64 Windows. HKLM\Software is redirected.
    require(not lm32 and (not cu32 or cu32 == cu), "unexpected 32-bit registration")
    if args.installed and args.format == "msi":
        require(not cu and lm.keys() == {product}, "wrong or duplicate MSI registration")
        require(related == [product], "wrong or duplicate MSI upgrade product")
        return lm[product]
    try:
        with reg.OpenKey(user, HISTORY, access=reg.KEY_READ | v64) as key:
            previous = value(reg, key, "")
    except FileNotFoundError:
        previous = None
    same = isinstance(previous, str) and Path(previous) == root
    if not args.installed:
        require(not cu and not lm and not related, "stale uninstall entry or MSI upgrade product")
        # Tauri's ordinary NSIS uninstall retains this preference, not an ARP registration.
        require(previous is None or (args.format == "nsis" and args.state == "uninstalled" and same),
                "unexpected NSIS upgrade directory")
        return None
    require(not lm and not related and cu.keys() == {"PROMPTHUB"}, "wrong or duplicate NSIS registration")
    require(same, "wrong NSIS upgrade directory")
    return cu["PROMPTHUB"]


def verify_row(args, row):
    root = args.install_dir
    require(row["DisplayName"] == "PromptHub", "wrong DisplayName")
    require(row["Publisher"] == "prompthub", "wrong Publisher")
    require(row["DisplayVersion"] == args.version, "wrong DisplayVersion")
    location = row["InstallLocation"]
    command = row["UninstallString"]
    if args.format == "msi":
        require(isinstance(location, str) and Path(location) == root, "wrong InstallLocation")
        require(row["WindowsInstaller"] == 1, "not a Windows Installer product")
        require(isinstance(command, str) and re.fullmatch(
            r"msiexec\.exe /[IX]\s*" + re.escape(args.product_code), command, re.I), "wrong MSI UninstallString")
    else:
        require(row["MainBinaryName"] == EXE and not row["WindowsInstaller"], "wrong NSIS identity")
        for field, path in (("InstallLocation", root), ("UninstallString", root / "uninstall.exe")):
            text = row[field]
            require(isinstance(text, str) and text.startswith('"') and text.endswith('"')
                    and Path(text[1:-1]) == path, f"wrong {field}")


def inspect_installation(args, related):
    import winreg

    root = args.install_dir
    row = registration(winreg, args, related)
    if args.installed:
        verify_row(args, row)
    for name in (EXE, HELPER, LAUNCHER, "uninstall.exe", "prompthub-native.exe"):
        path = root / name
        info = metadata(path)
        if name not in args.digests and not (args.installed and args.format == "nsis" and name == "uninstall.exe"):
            require(info is None, f"unexpected {name}")
            continue
        require(info and stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size, f"missing or unsafe {name}")
        if name in args.digests:
            with path.open("rb") as handle:
                require(hashlib.file_digest(handle, "sha256").hexdigest() == args.digests[name], f"wrong {name} digest")

    # Use only the trusted skill beside this audit, never a program from InstallLocation.
    skill = runpy.run_path(str(REPO / "skills/prompthub/scripts/invoke.py"))
    try:
        helper = skill["installed_helper"]()
    except skill["DiscoveryError"]:
        require(not args.installed, "helper discovery failed")
    else:
        require(args.installed and helper == root / HELPER, "unexpected helper selected")
    report = {"format": args.format, "state": args.state, "sha256": args.digests,
              "discovery": "adjacent" if args.installed else "absent"}
    if args.installed:
        report.update(displayName=row["DisplayName"], publisher=row["Publisher"], version=row["DisplayVersion"],
                      installLocation="matched", registryView=64)
        if args.format == "msi":
            report.update(scope="HKLM", productCode=args.product_code, upgradeCode=UPGRADE)
        else:
            report.update(scope="HKCU", uninstallKey="PromptHub")
    return report


def main(argv):
    try:
        args = arguments(argv)
        require(sys.platform == "win32" and sys.maxsize > 2**32, "use 64-bit Windows Python")
        require(sys.flags.isolated and sys.flags.no_site and sys.flags.dont_write_bytecode,
                "run with python -I -S -B")
        report = inspect_installation(args, related_products())
    except Invalid as error:
        print(f"Audit rejected: {error}", file=sys.stderr)
        return 1
    except OSError:
        print("Audit rejected: unable to read installation or registration", file=sys.stderr)
        return 1
    print(json.dumps(report, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
