#!/usr/bin/env python3
"""Install or replace the local PromptHub desktop and helper from target/release."""

from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes
import hashlib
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
import tomllib


REPO = Path(__file__).resolve().parents[1]
APP_ID = "com.prompthub.desktop"
LAUNCHER_REL = Path("skills/prompthub/scripts/invoke.py")
VERSION_RE = re.compile(r"^\d+\.\d+\.\d+$")

WINDOWS_UNINSTALL_KEY = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
WINDOWS_PRODUCT_SUBKEY = "PromptHub"
WINDOWS_BACKUP_SUBKEY = "PromptHub.previous"
WINDOWS_HISTORY_KEY = r"Software\prompthub\PromptHub"
WINDOWS_MSI_UPGRADE_CODE = "{EE444147-0F98-5A7B-8173-4FD1973E1CDF}"
WINDOWS_STAGE_DIR = ".prompthub-next"
WINDOWS_ACTIVE_PROCESSES = frozenset(
    {"prompthub.exe", "prompthub-native.exe", "prompthub-helper.exe"}
)
WINDOWS_FILE_SUPPORTS_TRANSACTIONS = 0x00200000
WINDOWS_MOVEFILE_REPLACE_EXISTING = 0x00000001
WINDOWS_DRIVE_FIXED = 3
WINDOWS_TH32CS_SNAPPROCESS = 0x00000002
WINDOWS_ERROR_NO_MORE_FILES = 18
WINDOWS_INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value


class InstallError(RuntimeError):
    """Raised when an installation precondition or atomic switch fails."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise InstallError(message)


def sha256_file(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def workspace_version(repo: Path = REPO) -> str:
    cargo = tomllib.loads((repo / "Cargo.toml").read_text(encoding="utf-8"))
    version = cargo["workspace"]["package"]["version"]
    require(bool(VERSION_RE.fullmatch(version)), f"Expected a stable semver release, got {version!r}.")
    return version


def verify_launcher_version(launcher: Path, version: str) -> None:
    require(launcher.is_file(), f"Missing skill launcher: {launcher}")
    assignments = [
        line.strip()
        for line in launcher.read_text(encoding="utf-8").splitlines()
        if line.startswith("HELPER_VERSION")
    ]
    require(
        assignments == [f'HELPER_VERSION = "{version}"'],
        f"Skill launcher version in {launcher} does not match workspace version {version}.",
    )


def verify_pe_release_id(path: Path, role: str, version: str) -> None:
    require(path.is_file(), f"Missing release binary: {path}. Run `just build` first.")
    with path.open("rb") as stream:
        header = stream.read(65536)
    require(len(header) >= 64 and header[:2] == b"MZ", f"Not a valid PE binary: {path}")
    (pe,) = struct.unpack_from("<I", header, 60)
    require(pe + 24 <= len(header) and header[pe : pe + 4] == b"PE\0\0", f"Invalid PE header: {path}")
    machine, count = struct.unpack_from("<HH", header, pe + 4)
    require(machine == 0x8664, f"Expected an x86-64 Windows executable: {path}")
    (optional_size,) = struct.unpack_from("<H", header, pe + 20)
    offset = pe + 24 + optional_size
    require(offset + count * 40 <= len(header), f"Truncated PE section table: {path}")
    sections = [struct.unpack_from("<8sI8xI", header, offset + i * 40) for i in range(count)]
    matches = [(size, start) for name, size, start in sections if name.rstrip(b"\0") == b".phid"]
    require(len(matches) == 1, f"Missing release identity section (.phid) in {path}")
    size, start = matches[0]
    expected = f"{role}:{version}".encode("ascii")
    with path.open("rb") as stream:
        stream.seek(start)
        actual = stream.read(size)
    require(
        size == len(expected) and actual == expected,
        f"Release identity mismatch in {path}: expected {expected!r}, got {actual!r}.",
    )


def resolve_release_sources(repo: Path = REPO, *, windows: bool | None = None) -> dict[str, Path]:
    is_windows = (os.name == "nt") if windows is None else windows
    suffix = ".exe" if is_windows else ""
    release = repo / "target" / "release"
    desktop = release / f"prompthub-native{suffix}"
    helper = release / f"prompthub-helper{suffix}"
    launcher = repo / LAUNCHER_REL
    require(desktop.is_file(), f"Missing Release desktop binary: {desktop}. Run `just build` first.")
    require(helper.is_file(), f"Missing Release helper binary: {helper}. Run `just build` first.")
    require(launcher.is_file(), f"Missing skill launcher: {launcher}.")
    return {"desktop": desktop, "helper": helper, "launcher": launcher}


def install_isolated_prefix(output: Path, repo: Path = REPO, *, windows: bool | None = None) -> Path:
    is_windows = (os.name == "nt") if windows is None else windows
    version = workspace_version(repo)
    sources = resolve_release_sources(repo, windows=is_windows)
    verify_launcher_version(sources["launcher"], version)
    if is_windows:
        verify_pe_release_id(sources["desktop"], "desktop", version)
        verify_pe_release_id(sources["helper"], "helper", version)

    prefix = output.resolve()
    repo_resolved = repo.resolve()
    require(
        not prefix.is_relative_to(repo_resolved) and not repo_resolved.is_relative_to(prefix),
        "Choose a new installation directory outside the checkout.",
    )
    try:
        prefix.mkdir()
    except FileExistsError:
        raise InstallError(f"Installation path already exists: {prefix}") from None
    dest = prefix / "bin"
    dest.mkdir()
    for key in ("desktop", "helper"):
        src = sources[key]
        shutil.copy2(src, dest / src.name)
    return dest


# ---------------------------------------------------------------------------
# Windows local installation / in-place replacement
# ---------------------------------------------------------------------------


def _reg_query_optional(winreg_mod, key, name: str):
    try:
        return winreg_mod.QueryValueEx(key, name)[0]
    except FileNotFoundError:
        return None


def _scan_windows_uninstall(winreg_mod, hive, view: int) -> dict[str, dict[str, object]]:
    records: dict[str, dict[str, object]] = {}
    try:
        parent = winreg_mod.OpenKey(hive, WINDOWS_UNINSTALL_KEY, access=winreg_mod.KEY_READ | view)
    except FileNotFoundError:
        return records
    with parent:
        count = winreg_mod.QueryInfoKey(parent)[0]
        for index in range(count):
            subkey = winreg_mod.EnumKey(parent, index)
            try:
                with winreg_mod.OpenKey(parent, subkey, access=winreg_mod.KEY_READ | view) as entry:
                    display_name = _reg_query_optional(winreg_mod, entry, "DisplayName")
                    publisher = _reg_query_optional(winreg_mod, entry, "Publisher")
                    matched = (
                        subkey.casefold()
                        in {WINDOWS_PRODUCT_SUBKEY.casefold(), WINDOWS_BACKUP_SUBKEY.casefold()}
                        or str(display_name or "").strip() == "PromptHub"
                        or str(publisher or "").strip().casefold() == "prompthub"
                    )
                    if not matched:
                        continue
                    records[subkey] = {
                        "DisplayName": display_name,
                        "Publisher": publisher,
                        "DisplayVersion": _reg_query_optional(winreg_mod, entry, "DisplayVersion"),
                        "InstallLocation": _reg_query_optional(winreg_mod, entry, "InstallLocation"),
                        "UninstallString": _reg_query_optional(winreg_mod, entry, "UninstallString"),
                        "WindowsInstaller": _reg_query_optional(winreg_mod, entry, "WindowsInstaller"),
                    }
            except PermissionError:
                continue
    return records


def _windows_msi_related_products() -> list[str]:
    enum = ctypes.WinDLL("msi.dll", winmode=0x800).MsiEnumRelatedProductsW
    enum.argtypes = (ctypes.c_wchar_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_wchar_p)
    enum.restype = ctypes.c_uint
    buf = ctypes.create_unicode_buffer(39)
    products: list[str] = []
    while True:
        result = enum(WINDOWS_MSI_UPGRADE_CODE, 0, len(products), buf)
        if result == 259:  # ERROR_NO_MORE_ITEMS
            return products
        require(result == 0, f"Cannot enumerate Windows Installer products (code {result}).")
        products.append(buf.value.upper())


def _windows_history_dir(winreg_mod) -> str | None:
    try:
        with winreg_mod.OpenKey(
            winreg_mod.HKEY_CURRENT_USER,
            WINDOWS_HISTORY_KEY,
            access=winreg_mod.KEY_READ | winreg_mod.KEY_WOW64_64KEY,
        ) as key:
            value = _reg_query_optional(winreg_mod, key, "")
            return str(value) if isinstance(value, str) and value.strip() else None
    except FileNotFoundError:
        return None


def _parse_registered_dir(raw: object, label: str) -> Path:
    require(isinstance(raw, str) and bool(raw.strip()), f"PromptHub registration has an empty {label}.")
    cleaned = raw.strip().strip('"')
    path = Path(cleaned)
    require(path.is_absolute(), f"PromptHub registration {label} must be an absolute path: {raw!r}")
    return path


def resolve_windows_install_dir(
    *,
    winreg_mod=None,
    related_products_fn=None,
    local_app_data: str | None = None,
) -> tuple[Path, bool]:
    """Return (install_dir, existed_in_registry) for the current user's PromptHub."""
    if winreg_mod is None:
        import winreg as winreg_mod  # type: ignore[no-redef]
    if related_products_fn is None:
        related_products_fn = _windows_msi_related_products

    related = related_products_fn()
    lm64 = _scan_windows_uninstall(winreg_mod, winreg_mod.HKEY_LOCAL_MACHINE, winreg_mod.KEY_WOW64_64KEY)
    lm32 = _scan_windows_uninstall(winreg_mod, winreg_mod.HKEY_LOCAL_MACHINE, winreg_mod.KEY_WOW64_32KEY)
    if related or lm64 or lm32:
        locations = [
            str(row.get("InstallLocation") or "").strip('"')
            for row in (*lm64.values(), *lm32.values())
            if row.get("InstallLocation")
        ]
        detail = f" ({', '.join(locations)})" if locations else ""
        raise InstallError(
            f"Detected a machine-wide or MSI PromptHub installation{detail}. "
            "Uninstall it in Windows Settings before running `just install`, "
            "or install an isolated copy with `just install <OUTPUT>`."
        )

    cu = _scan_windows_uninstall(winreg_mod, winreg_mod.HKEY_CURRENT_USER, winreg_mod.KEY_WOW64_64KEY)
    lower_keys = {k.casefold(): (k, v) for k, v in cu.items()}
    require(
        WINDOWS_BACKUP_SUBKEY.casefold() not in lower_keys,
        "Found an incomplete PromptHub.previous uninstall backup in HKCU. "
        "Repair or remove the installation in Windows Settings before continuing.",
    )
    foreign_keys = [k for k in cu if k.casefold() != WINDOWS_PRODUCT_SUBKEY.casefold()]
    require(
        not foreign_keys,
        f"Found unexpected PromptHub HKCU uninstall entries: {', '.join(sorted(foreign_keys))}.",
    )

    history_raw = _windows_history_dir(winreg_mod)
    if WINDOWS_PRODUCT_SUBKEY.casefold() in lower_keys:
        _, row = lower_keys[WINDOWS_PRODUCT_SUBKEY.casefold()]
        install_dir = _parse_registered_dir(row.get("InstallLocation"), "InstallLocation")
        if history_raw is not None:
            history_dir = _parse_registered_dir(history_raw, "Software\\prompthub\\PromptHub")
            require(
                os.path.normcase(str(install_dir.resolve(strict=False)))
                == os.path.normcase(str(history_dir.resolve(strict=False))),
                f"Conflicting PromptHub installation paths in HKCU: {install_dir} vs {history_dir}.",
            )
        return install_dir, True

    if history_raw is not None:
        return _parse_registered_dir(history_raw, "Software\\prompthub\\PromptHub"), False

    base = os.environ.get("LOCALAPPDATA") if local_app_data is None else local_app_data
    require(bool(base), "LOCALAPPDATA is not set; cannot determine the default PromptHub directory.")
    return Path(base) / "PromptHub", False


def _is_reparse_point(info: os.stat_result) -> bool:
    reparse_attr = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400)
    return stat.S_ISLNK(info.st_mode) or bool(getattr(info, "st_file_attributes", 0) & reparse_attr)


def validate_windows_install_dir(dest: Path, repo: Path = REPO) -> Path:
    text = str(dest)
    require(
        dest.is_absolute() and bool(dest.name) and ".." not in dest.parts,
        f"Installation directory must be an absolute non-root path: {dest}",
    )
    require(
        bool(re.fullmatch(r"[A-Za-z]:", dest.drive))
        and all(":" not in part and not part.endswith((" ", ".")) for part in dest.parts[1:]),
        f"Invalid Windows installation directory path: {dest}",
    )
    require(
        len(text) < 216,
        f"Installation directory path must be shorter than 216 characters: {dest}",
    )

    repo_resolved = repo.resolve()
    dest_resolved = dest.resolve(strict=False)
    require(
        not dest_resolved.is_relative_to(repo_resolved)
        and not repo_resolved.is_relative_to(dest_resolved),
        f"Installation directory must stay outside the repository checkout: {dest}",
    )

    for ancestor in (*reversed(dest.parents), dest):
        try:
            info = ancestor.lstat()
        except FileNotFoundError:
            continue
        require(not _is_reparse_point(info), f"Links and reparse points are not allowed in path: {ancestor}")
        require(stat.S_ISDIR(info.st_mode), f"Installation path component is not a directory: {ancestor}")

    stage = dest / WINDOWS_STAGE_DIR
    require(
        not stage.exists(),
        f"Found an existing staging directory ({stage}). "
        "Make sure no other PromptHub installer is running and remove the stale staging folder first.",
    )
    for name in ("prompthub.exe", "prompthub-helper.exe", "invoke.py"):
        target = dest / name
        try:
            info = target.lstat()
        except FileNotFoundError:
            continue
        require(
            not _is_reparse_point(info) and stat.S_ISREG(info.st_mode),
            f"Refusing to overwrite non-regular file or link: {target}",
        )
    return dest


class _PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [
        ("dwSize", wintypes.DWORD),
        ("cntUsage", wintypes.DWORD),
        ("th32ProcessID", wintypes.DWORD),
        ("th32DefaultHeapID", ctypes.c_size_t),
        ("th32ModuleID", wintypes.DWORD),
        ("cntThreads", wintypes.DWORD),
        ("th32ParentProcessID", wintypes.DWORD),
        ("pcPriClassBase", wintypes.LONG),
        ("dwFlags", wintypes.DWORD),
        ("szExeFile", wintypes.WCHAR * 260),
    ]


def running_windows_prompthub_processes() -> list[tuple[str, int]]:
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateToolhelp32Snapshot.argtypes = (wintypes.DWORD, wintypes.DWORD)
    kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    kernel32.Process32FirstW.argtypes = (wintypes.HANDLE, ctypes.POINTER(_PROCESSENTRY32W))
    kernel32.Process32FirstW.restype = wintypes.BOOL
    kernel32.Process32NextW.argtypes = (wintypes.HANDLE, ctypes.POINTER(_PROCESSENTRY32W))
    kernel32.Process32NextW.restype = wintypes.BOOL
    kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel32.CloseHandle.restype = wintypes.BOOL

    snap = kernel32.CreateToolhelp32Snapshot(WINDOWS_TH32CS_SNAPPROCESS, 0)
    if not snap or snap == WINDOWS_INVALID_HANDLE_VALUE:
        raise InstallError(f"Cannot inspect running Windows processes (Win32 error {ctypes.get_last_error()}).")

    running: list[tuple[str, int]] = []
    try:
        entry = _PROCESSENTRY32W()
        entry.dwSize = ctypes.sizeof(_PROCESSENTRY32W)
        if not kernel32.Process32FirstW(snap, ctypes.byref(entry)):
            raise InstallError(f"Cannot enumerate running Windows processes (Win32 error {ctypes.get_last_error()}).")
        while True:
            if entry.szExeFile.casefold() in WINDOWS_ACTIVE_PROCESSES:
                running.append((entry.szExeFile, int(entry.th32ProcessID)))
            if not kernel32.Process32NextW(snap, ctypes.byref(entry)):
                err = ctypes.get_last_error()
                if err != WINDOWS_ERROR_NO_MORE_FILES:
                    raise InstallError(f"Incomplete process enumeration (Win32 error {err}).")
                break
    finally:
        kernel32.CloseHandle(snap)
    return running


def ensure_windows_processes_stopped(probe_fn=None) -> None:
    probe = running_windows_prompthub_processes if probe_fn is None else probe_fn
    active = probe()
    if active:
        summary = ", ".join(f"{name} (PID {pid})" for name, pid in active)
        raise InstallError(
            f"Exit PromptHub (including the tray) and its helper before running `just install`. "
            f"Still running: {summary}."
        )


def check_windows_ntfs_transactions(dest: Path) -> None:
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.GetVolumePathNameW.argtypes = (wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.DWORD)
    kernel32.GetVolumePathNameW.restype = wintypes.BOOL
    kernel32.GetDriveTypeW.argtypes = (wintypes.LPCWSTR,)
    kernel32.GetDriveTypeW.restype = wintypes.UINT
    kernel32.GetVolumeInformationW.argtypes = (
        wintypes.LPCWSTR,
        wintypes.LPWSTR,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.DWORD),
        ctypes.POINTER(wintypes.DWORD),
        ctypes.POINTER(wintypes.DWORD),
        wintypes.LPWSTR,
        wintypes.DWORD,
    )
    kernel32.GetVolumeInformationW.restype = wintypes.BOOL

    probe_path = dest
    while not probe_path.exists() and probe_path.parent != probe_path:
        probe_path = probe_path.parent
    volume = ctypes.create_unicode_buffer(260)
    require(
        bool(kernel32.GetVolumePathNameW(str(probe_path), volume, len(volume))),
        f"Cannot determine volume for {dest}.",
    )
    require(
        kernel32.GetDriveTypeW(volume.value) == WINDOWS_DRIVE_FIXED,
        f"PromptHub must be installed on a local fixed NTFS drive: {dest}",
    )
    flags = wintypes.DWORD()
    fs_name = ctypes.create_unicode_buffer(64)
    require(
        bool(
            kernel32.GetVolumeInformationW(
                volume.value, None, 0, None, None, ctypes.byref(flags), fs_name, len(fs_name)
            )
        ),
        f"Cannot inspect filesystem capabilities for {volume.value}.",
    )
    require(
        fs_name.value == "NTFS" and bool(flags.value & WINDOWS_FILE_SUPPORTS_TRANSACTIONS),
        f"Volume {volume.value} ({fs_name.value}) does not support NTFS file transactions.",
    )


def _discard_stage(stage: Path) -> None:
    if not stage.exists():
        return
    for item in list(stage.iterdir()):
        try:
            if item.is_file() or item.is_symlink():
                item.unlink()
        except OSError:
            pass
    try:
        stage.rmdir()
    except OSError:
        pass


def replace_windows_files_transacted(
    dest: Path,
    payload: dict[str, Path],
    *,
    process_probe_fn=None,
) -> None:
    """Stage all files in dest/.prompthub-next and commit them in one NTFS transaction."""
    ensure_windows_processes_stopped(process_probe_fn)
    dest.mkdir(parents=True, exist_ok=True)
    check_windows_ntfs_transactions(dest)

    stage = dest / WINDOWS_STAGE_DIR
    try:
        stage.mkdir()
    except FileExistsError:
        raise InstallError(f"Staging directory already exists: {stage}") from None

    ktmw32 = ctypes.WinDLL("KtmW32", use_last_error=True)
    ktmw32.CreateTransaction.argtypes = (
        ctypes.c_void_p,
        ctypes.c_void_p,
        wintypes.DWORD,
        wintypes.DWORD,
        wintypes.DWORD,
        wintypes.DWORD,
        wintypes.LPWSTR,
    )
    ktmw32.CreateTransaction.restype = wintypes.HANDLE
    ktmw32.CommitTransaction.argtypes = (wintypes.HANDLE,)
    ktmw32.CommitTransaction.restype = wintypes.BOOL
    ktmw32.RollbackTransaction.argtypes = (wintypes.HANDLE,)
    ktmw32.RollbackTransaction.restype = wintypes.BOOL

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.MoveFileTransactedW.argtypes = (
        wintypes.LPCWSTR,
        wintypes.LPCWSTR,
        ctypes.c_void_p,
        ctypes.c_void_p,
        wintypes.DWORD,
        wintypes.HANDLE,
    )
    kernel32.MoveFileTransactedW.restype = wintypes.BOOL
    kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel32.CloseHandle.restype = wintypes.BOOL

    tx = None
    committed = False
    try:
        for dest_name, src_path in payload.items():
            shutil.copyfile(src_path, stage / dest_name)

        ensure_windows_processes_stopped(process_probe_fn)
        tx = ktmw32.CreateTransaction(None, None, 0, 0, 0, 0, None)
        if not tx or tx == WINDOWS_INVALID_HANDLE_VALUE:
            raise InstallError(f"Could not start NTFS transaction (Win32 error {ctypes.get_last_error()}).")

        for dest_name in payload:
            ok = kernel32.MoveFileTransactedW(
                str(stage / dest_name),
                str(dest / dest_name),
                None,
                None,
                WINDOWS_MOVEFILE_REPLACE_EXISTING,
                tx,
            )
            if not ok:
                raise InstallError(
                    f"Could not stage transactional move for {dest_name} "
                    f"(Win32 error {ctypes.get_last_error()})."
                )

        ensure_windows_processes_stopped(process_probe_fn)
        if not ktmw32.CommitTransaction(tx):
            raise InstallError(
                f"Could not commit the PromptHub file switch (Win32 error {ctypes.get_last_error()}). "
                "Check that PromptHub is closed and no process holds its files."
            )
        committed = True
    except Exception:
        if tx and tx != WINDOWS_INVALID_HANDLE_VALUE and not committed:
            ktmw32.RollbackTransaction(tx)
        raise
    finally:
        if tx and tx != WINDOWS_INVALID_HANDLE_VALUE:
            kernel32.CloseHandle(tx)
        _discard_stage(stage)


def update_windows_registration(dest: Path, version: str, *, winreg_mod=None) -> None:
    if winreg_mod is None:
        import winreg as winreg_mod  # type: ignore[no-redef]

    total_bytes = 0
    for name in ("prompthub.exe", "prompthub-helper.exe", "invoke.py", "uninstall.exe"):
        candidate = dest / name
        if candidate.is_file():
            total_bytes += candidate.stat().st_size
    estimated_kb = max(1, (total_bytes + 1023) // 1024)

    access = winreg_mod.KEY_SET_VALUE | winreg_mod.KEY_QUERY_VALUE | winreg_mod.KEY_WOW64_64KEY
    with winreg_mod.CreateKeyEx(winreg_mod.HKEY_CURRENT_USER, WINDOWS_HISTORY_KEY, 0, access) as key:
        winreg_mod.SetValueEx(key, "", 0, winreg_mod.REG_SZ, str(dest))

    product_key = f"{WINDOWS_UNINSTALL_KEY}\\{WINDOWS_PRODUCT_SUBKEY}"
    with winreg_mod.CreateKeyEx(winreg_mod.HKEY_CURRENT_USER, product_key, 0, access) as key:
        winreg_mod.SetValueEx(key, "DisplayName", 0, winreg_mod.REG_SZ, "PromptHub")
        winreg_mod.SetValueEx(key, "Publisher", 0, winreg_mod.REG_SZ, "prompthub")
        winreg_mod.SetValueEx(key, "DisplayVersion", 0, winreg_mod.REG_SZ, version)
        winreg_mod.SetValueEx(key, "MainBinaryName", 0, winreg_mod.REG_SZ, "prompthub.exe")
        winreg_mod.SetValueEx(key, "PromptHubLauncher", 0, winreg_mod.REG_SZ, "invoke.py")
        winreg_mod.SetValueEx(key, "DisplayIcon", 0, winreg_mod.REG_SZ, f'"{dest / "prompthub.exe"}"')
        winreg_mod.SetValueEx(key, "InstallLocation", 0, winreg_mod.REG_SZ, f'"{dest}"')
        winreg_mod.SetValueEx(key, "NoModify", 0, winreg_mod.REG_DWORD, 1)
        winreg_mod.SetValueEx(key, "NoRepair", 0, winreg_mod.REG_DWORD, 1)
        winreg_mod.SetValueEx(key, "EstimatedSize", 0, winreg_mod.REG_DWORD, estimated_kb)
        uninstaller = dest / "uninstall.exe"
        if uninstaller.is_file():
            winreg_mod.SetValueEx(key, "UninstallString", 0, winreg_mod.REG_SZ, f'"{uninstaller}"')


class _GUID(ctypes.Structure):
    _fields_ = [
        ("Data1", wintypes.DWORD),
        ("Data2", wintypes.WORD),
        ("Data3", wintypes.WORD),
        ("Data4", ctypes.c_ubyte * 8),
    ]


class _PROPERTYKEY(ctypes.Structure):
    _fields_ = [("fmtid", _GUID), ("pid", wintypes.DWORD)]


class _PROPVARIANT(ctypes.Structure):
    _fields_ = [
        ("vt", wintypes.WORD),
        ("wReserved1", wintypes.WORD),
        ("wReserved2", wintypes.WORD),
        ("wReserved3", wintypes.WORD),
        ("val", ctypes.c_void_p),
        ("pad", ctypes.c_void_p),
    ]


def create_windows_shortcut(link_path: Path, target_exe: Path, working_dir: Path) -> None:
    """Create a Windows .lnk shortcut with System.AppUserModel.ID = com.prompthub.desktop."""
    ole32 = ctypes.WinDLL("ole32", use_last_error=True)
    shlwapi = ctypes.WinDLL("shlwapi", use_last_error=True)

    ole32.CoInitialize.argtypes = (ctypes.c_void_p,)
    ole32.CoInitialize.restype = ctypes.c_long
    ole32.CoUninitialize.argtypes = ()
    ole32.CoUninitialize.restype = None
    ole32.CoCreateInstance.argtypes = (
        ctypes.POINTER(_GUID),
        ctypes.c_void_p,
        wintypes.DWORD,
        ctypes.POINTER(_GUID),
        ctypes.POINTER(ctypes.c_void_p),
    )
    ole32.CoCreateInstance.restype = ctypes.c_long
    ole32.CoTaskMemFree.argtypes = (ctypes.c_void_p,)
    ole32.CoTaskMemFree.restype = None
    shlwapi.SHStrDupW.argtypes = (wintypes.LPCWSTR, ctypes.POINTER(ctypes.c_void_p))
    shlwapi.SHStrDupW.restype = ctypes.c_long

    clsid_shell_link = _GUID(0x00021401, 0x0000, 0x0000, (ctypes.c_ubyte * 8)(0xC0, 0, 0, 0, 0, 0, 0, 0x46))
    iid_ishell_link_w = _GUID(0x000214F9, 0x0000, 0x0000, (ctypes.c_ubyte * 8)(0xC0, 0, 0, 0, 0, 0, 0, 0x46))
    iid_iproperty_store = _GUID(0x886D8EEB, 0x8CF2, 0x4446, (ctypes.c_ubyte * 8)(0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99))
    iid_ipersist_file = _GUID(0x0000010B, 0x0000, 0x0000, (ctypes.c_ubyte * 8)(0xC0, 0, 0, 0, 0, 0, 0, 0x46))
    pkey_app_user_model_id = _PROPERTYKEY(
        _GUID(0x9F4C2855, 0x9F79, 0x4B39, (ctypes.c_ubyte * 8)(0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3)),
        5,
    )

    def vtable(ptr: ctypes.c_void_p):
        return ctypes.cast(ptr, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents

    def release(ptr: ctypes.c_void_p) -> None:
        if ptr and ptr.value:
            fn = ctypes.WINFUNCTYPE(wintypes.ULONG, ctypes.c_void_p)(vtable(ptr)[2])
            fn(ptr)

    hr_init = ole32.CoInitialize(None)
    # S_OK (0) or S_FALSE (1) require matching CoUninitialize.
    co_inited = hr_init in (0, 1)
    require(hr_init >= 0 or hr_init == -2147417850, f"CoInitialize failed (0x{hr_init & 0xFFFFFFFF:08X}).")

    link = ctypes.c_void_p()
    prop_store = ctypes.c_void_p()
    persist = ctypes.c_void_p()
    dup_str = ctypes.c_void_p()
    try:
        link_path.parent.mkdir(parents=True, exist_ok=True)
        hr = ole32.CoCreateInstance(
            ctypes.byref(clsid_shell_link),
            None,
            1,  # CLSCTX_INPROC_SERVER
            ctypes.byref(iid_ishell_link_w),
            ctypes.byref(link),
        )
        require(hr >= 0, f"Cannot create IShellLinkW instance (0x{hr & 0xFFFFFFFF:08X}).")

        vt = vtable(link)
        query_interface = ctypes.WINFUNCTYPE(
            ctypes.c_long, ctypes.c_void_p, ctypes.POINTER(_GUID), ctypes.POINTER(ctypes.c_void_p)
        )(vt[0])
        set_working_dir = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, wintypes.LPCWSTR)(vt[9])
        set_path = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, wintypes.LPCWSTR)(vt[20])

        require(set_path(link, str(target_exe)) >= 0, "Cannot set shortcut target path.")
        require(set_working_dir(link, str(working_dir)) >= 0, "Cannot set shortcut working directory.")

        hr = query_interface(link, ctypes.byref(iid_iproperty_store), ctypes.byref(prop_store))
        require(hr >= 0, "Cannot query IPropertyStore on shortcut.")
        require(shlwapi.SHStrDupW(APP_ID, ctypes.byref(dup_str)) >= 0, "Cannot allocate AppUserModelID string.")

        pv = _PROPVARIANT()
        pv.vt = 31  # VT_LPWSTR
        pv.val = dup_str.value
        p_vt = vtable(prop_store)
        set_value = ctypes.WINFUNCTYPE(
            ctypes.c_long, ctypes.c_void_p, ctypes.POINTER(_PROPERTYKEY), ctypes.POINTER(_PROPVARIANT)
        )(p_vt[6])
        commit = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p)(p_vt[7])
        require(set_value(prop_store, ctypes.byref(pkey_app_user_model_id), ctypes.byref(pv)) >= 0, "Cannot set shortcut AppUserModelID.")
        require(commit(prop_store) >= 0, "Cannot commit shortcut properties.")

        hr = query_interface(link, ctypes.byref(iid_ipersist_file), ctypes.byref(persist))
        require(hr >= 0, "Cannot query IPersistFile on shortcut.")
        pf_vt = vtable(persist)
        save = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, wintypes.LPCWSTR, wintypes.BOOL)(pf_vt[6])
        require(save(persist, str(link_path), True) >= 0, f"Cannot save shortcut: {link_path}")
    finally:
        if dup_str.value:
            ole32.CoTaskMemFree(dup_str)
        release(persist)
        release(prop_store)
        release(link)
        if co_inited:
            ole32.CoUninitialize()


def ensure_windows_start_menu_shortcut(dest: Path) -> Path | None:
    appdata = os.environ.get("APPDATA")
    if not appdata:
        return None
    shortcut = Path(appdata) / "Microsoft" / "Windows" / "Start Menu" / "Programs" / "PromptHub.lnk"
    if not shortcut.exists():
        create_windows_shortcut(shortcut, dest / "prompthub.exe", dest)
    return shortcut


def verify_windows_install(dest: Path, payload: dict[str, Path], repo: Path = REPO) -> None:
    for dest_name, src_path in payload.items():
        installed_file = dest / dest_name
        require(installed_file.is_file(), f"Installed file missing after commit: {installed_file}")
        require(
            sha256_file(installed_file) == sha256_file(src_path),
            f"Installed file checksum mismatch: {installed_file}",
        )

    previous_override = os.environ.pop("PROMPTHUB_TEST_INSTALL_ROOT", None)
    try:
        skill = runpy.run_path(str(repo / LAUNCHER_REL))
        discovered = skill["installed_helper"]()
    finally:
        if previous_override is not None:
            os.environ["PROMPTHUB_TEST_INSTALL_ROOT"] = previous_override

    expected_helper = (dest / "prompthub-helper.exe").resolve()
    require(
        Path(discovered).resolve() == expected_helper,
        f"Skill helper discovery resolved to {discovered} instead of {expected_helper}.",
    )


def install_windows_local(repo: Path = REPO) -> Path:
    version = workspace_version(repo)
    sources = resolve_release_sources(repo, windows=True)
    verify_launcher_version(sources["launcher"], version)
    verify_pe_release_id(sources["desktop"], "desktop", version)
    verify_pe_release_id(sources["helper"], "helper", version)

    dest, _ = resolve_windows_install_dir()
    validate_windows_install_dir(dest, repo=repo)

    payload = {
        "prompthub.exe": sources["desktop"],
        "prompthub-helper.exe": sources["helper"],
        "invoke.py": sources["launcher"],
    }
    replace_windows_files_transacted(dest, payload)
    update_windows_registration(dest, version)
    ensure_windows_start_menu_shortcut(dest)
    verify_windows_install(dest, payload, repo=repo)
    return dest


# ---------------------------------------------------------------------------
# macOS / Linux local installation
# ---------------------------------------------------------------------------


def _ensure_unix_processes_stopped() -> None:
    result = subprocess.run(["ps", "-Ao", "pid=,comm="], capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise InstallError("Cannot inspect running PromptHub processes.")
    active: list[str] = []
    for line in result.stdout.splitlines():
        parts = line.strip().split(None, 1)
        if len(parts) != 2:
            continue
        pid, comm = parts
        name = Path(comm).name
        if name in {"prompthub", "prompthub-native", "prompthub-helper"}:
            active.append(f"{name} (PID {pid})")
    if active:
        raise InstallError(
            "Exit PromptHub and its helper before running `just install`. "
            f"Still running: {', '.join(active)}."
        )


def install_macos_local(repo: Path = REPO) -> Path:
    version = workspace_version(repo)
    sources = resolve_release_sources(repo, windows=False)
    verify_launcher_version(sources["launcher"], version)
    _ensure_unix_processes_stopped()

    user_app = Path.home() / "Applications" / "PromptHub.app"
    system_app = Path("/Applications/PromptHub.app")
    app = user_app if user_app.exists() else (system_app if system_app.exists() else user_app)
    macos_dir = app / "Contents" / "MacOS"
    resources_dir = app / "Contents" / "Resources"
    try:
        macos_dir.mkdir(parents=True, exist_ok=True)
        resources_dir.mkdir(parents=True, exist_ok=True)
    except PermissionError as exc:
        raise InstallError(
            f"Insufficient permissions to update {app}. "
            "Install to a user-writable Applications folder or pass `just install <OUTPUT>`."
        ) from exc

    info_plist = app / "Contents" / "Info.plist"
    plist_data = {
        "CFBundleIdentifier": APP_ID,
        "CFBundleName": "PromptHub",
        "CFBundleDisplayName": "PromptHub",
        "CFBundlePackageType": "APPL",
        "CFBundleExecutable": "prompthub",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "CFBundleIconFile": "icon.icns",
        "LSMinimumSystemVersion": "12.0",
        "NSHighResolutionCapable": True,
    }
    tmp_plist = info_plist.with_suffix(".plist.tmp")
    tmp_plist.write_bytes(plistlib.dumps(plist_data))
    os.replace(tmp_plist, info_plist)

    icon_src = repo / "native/assets/icon.icns"
    if icon_src.is_file():
        tmp_icon = resources_dir / ".icon.icns.tmp"
        shutil.copyfile(icon_src, tmp_icon)
        os.replace(tmp_icon, resources_dir / "icon.icns")

    targets = (
        (sources["desktop"], macos_dir / "prompthub", 0o755),
        (sources["helper"], macos_dir / "prompthub-helper", 0o755),
        (sources["launcher"], resources_dir / "invoke.py", 0o644),
    )
    for src, dst, mode in targets:
        tmp = dst.with_name(f".{dst.name}.tmp")
        shutil.copyfile(src, tmp)
        tmp.chmod(mode)
        os.replace(tmp, dst)
    return app


def install_local(repo: Path = REPO) -> Path:
    if sys.platform == "win32":
        return install_windows_local(repo)
    if sys.platform == "darwin":
        return install_macos_local(repo)
    raise InstallError(
        "Direct local replacement via `just install` is supported on Windows and macOS. "
        "On Linux, build a package with `just package-linux OUTPUT RUNTIME` or install "
        "an isolated copy with `just install <OUTPUT>`."
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output",
        default="",
        help="Optional new external directory for an isolated bin/ copy without modifying the local desktop installation.",
    )
    args = parser.parse_args(argv)
    try:
        if args.output:
            dest = install_isolated_prefix(Path(args.output))
            print("Installed isolated PromptHub desktop and helper in:", dest)
        else:
            dest = install_local()
            print("Installed PromptHub desktop and helper in:", dest)
    except InstallError as exc:
        print(f"Install failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
