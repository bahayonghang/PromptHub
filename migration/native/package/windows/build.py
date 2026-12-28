"""Build and inspect Windows packages without invoking either installer."""

import argparse
import ctypes
from contextlib import ExitStack
import hashlib
import json
import lzma
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
NAMES = ("prompthub.exe", "prompthub-helper.exe", "invoke.py")
KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptHub"
FAMILY = "{EE444147-0F98-5A7B-8173-4FD1973E1CDF}"
TOOLS = {
    "NSIS-3.13/makensis.exe": "4ec390d0f96f9728507fbc2f4e91311dd90bfc6c8ddfe2159357b3651ae151c0",
    "WixTools-3.14.1/candle.exe": "a464676e2a2191d58e6ca643e89505bfb9628d3e721873a14994d3f4667987e5",
    "WixTools-3.14.1/light.exe": "8ee3d7fa5592511152a4d1fc605780eae1b27ac7b41d75d518c958515de39529",
    "WixTools-3.14.1/WixUtilExtension.dll": "bf55a3072b449d0e99a9f9af48bba7f07689833935024c90b2f8a13e167c9e0a",
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def digests(root):
    return {name: digest(root / name) for name in NAMES}


def match(root, expected):
    for name, value in expected.items():
        require(digest(root / name) == value, f"Payload mismatch: {name}")


def check_icons(groups, read_image, artwork):
    # GPUI Fast loads group 1. Explorer and an unqualified shortcut use the
    # first group. Reject a competing default even if group 1 is correct.
    require(groups.keys() == {1}, "Expected a single application icon group with ID 1")
    group = groups[1]
    count, = struct.unpack_from("<H", artwork, 4)
    require(group[:6] == artwork[:6] and len(group) == 6 + count * 14, "Wrong icon directory")
    for i in range(count):
        entry = 6 + i * 16
        width, height, _, _, _, bits, length, offset = struct.unpack_from("<BBBBHHII", artwork, entry)
        w, h, _, _, _, depth, size, resource = struct.unpack_from("<BBBBHHIH", group, 6 + i * 14)
        require((w, h, depth, size) == (width, height, bits, length)
                and read_image(resource) == artwork[offset:offset + length],
                f"Wrong application icon image at {width or 256} px")


def inspect_icons(executable):
    """Map resources without loading code or executing the desktop."""
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    ptr, word = ctypes.c_void_p, ctypes.c_uint32
    enumerate_name = ctypes.WINFUNCTYPE(ctypes.c_int, ptr, ptr, ptr, ptr)
    for name, result, args in (
        ("LoadLibraryExW", ptr, (ctypes.c_wchar_p, ptr, word)),
        ("EnumResourceNamesW", ctypes.c_int, (ptr, ptr, enumerate_name, ptr)),
        ("FindResourceW", ptr, (ptr, ptr, ptr)),
        ("SizeofResource", word, (ptr, ptr)),
        ("LoadResource", ptr, (ptr, ptr)),
        ("LockResource", ptr, (ptr,)),
        ("FreeLibrary", ctypes.c_int, (ptr,)),
    ):
        api = getattr(kernel, name)
        api.argtypes, api.restype = args, result

    def resource(kind, index):
        info = kernel.FindResourceW(module, index, kind)
        require(info, f"Missing icon resource {index}")
        size = kernel.SizeofResource(module, info)
        data = kernel.LoadResource(module, info)
        address = data and kernel.LockResource(data)
        require(size and address, "Unreadable icon resource")
        return ctypes.string_at(address, size)

    ids = []

    @enumerate_name
    def collect(_, kind, name, context):
        ids.append(name)
        return True

    # LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE
    module = kernel.LoadLibraryExW(str(executable.resolve(strict=True)), None, 0x22)
    if not module:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        require(kernel.EnumResourceNamesW(module, 14, collect, None) and ids == [1],
                "Missing or ambiguous application icon group 1")
        check_icons({1: resource(14, 1)}, lambda index: resource(3, index),
                    (REPO / "native/assets/icon.ico").read_bytes())
    finally:
        kernel.FreeLibrary(module)


def check_shortcuts(links, properties):
    targets = [(key, folder, target, icon) for key, folder, target, icon in links
               if key != "UninstallShortcut"]
    require(len(targets) == 2 and {row[1] for row in targets} == {"ApplicationProgramsFolder", "DesktopFolder"},
            "Missing Start or desktop shortcut")
    for key, _, target, icon in targets:
        require(target == "[INSTALLDIR]prompthub.exe" and icon == "ProductIcon", "Wrong shortcut target or icon")
        require([value for ref, name, value in properties if ref == key and name == "System.AppUserModel.ID"]
                == ["com.prompthub.desktop"], "Wrong shortcut AppUserModelID")


def nsis_identity(writes, version):
    values = {}
    for hive, key, field, value in writes:
        if key.lower().startswith(KEY.rsplit("\\", 1)[0].lower() + "\\"):
            require((hive, key) == ("HKCU", KEY), "Unexpected uninstall registration")
            require(field not in values, "Conflicting uninstall record")
            values[field] = value.strip('"')
    wanted = {"DisplayName": "PromptHub", "Publisher": "prompthub", "DisplayVersion": version,
              "InstallLocation": "$INSTDIR", "UninstallString": r"$INSTDIR\uninstall.exe"}
    require(wanted.items() <= values.items(), "Missing NSIS product or location")
    return {"scope": "HKCU", "key": KEY, **wanted}


def nsis(path, version):
    # Inspect the NSIS 3 Unicode solid LZMA header, not the input template.
    # Offsets are relative to the decompressed header after the length word.
    with path.open("rb") as stream:
        stub = stream.read(1024 * 1024)
        start = stub.index(b"\xef\xbe\xad\xdeNullsoftInst") - 4
        size, = struct.unpack_from("<I", stub, start + 20)
        require(0 < size <= 1024 * 1024 and stub[start+28] == 0x5d, "Unexpected NSIS layout")
        stream.seek(start + 33)
        decoder = lzma.LZMADecompressor(format=lzma.FORMAT_RAW,
            filters=[{"id": lzma.FILTER_LZMA1, "dict_size": 1 << 23}])
        data = decoder.decompress(stream.read(2 * 1024 * 1024), size + 4)
    require(len(data) == size + 4 and struct.unpack_from("<I", data)[0] == size, "NSIS header")
    header = data[4:]
    offset, count, strings, _, end = struct.unpack_from("<5I", header, 20)
    require(strings == offset + count * 28 and strings < end <= size, "NSIS blocks")
    table = header[strings:end].decode("utf-16le", "surrogatepass")

    def text(index):
        return table[index:table.index("\0", index)].replace("\x03\u8095", "$INSTDIR")

    writes = []
    view64 = False
    hives = {0: "HKCU", -2147483647: "HKCU", -2147483646: "HKLM"}
    for op, a, b, c, d, _, _ in struct.iter_unpack("<7i", header[offset:strings]):
        if op == 13 and a == 1:  # EW_SETFLAG, all_user_var; SHCTX must remain current user.
            require(text(b) == "0", "Ambiguous shell context")
        if op == 13 and a == 12 and text(b) == "256":
            view64 = True
        if op == 51:  # EW_WRITEREG
            writes.append((hives.get(a), text(b), text(c), text(d)))
    require(view64, "Missing 64-bit registry view")
    return nsis_identity(writes, version), {name: name for name in NAMES}


def msi_identity(props, families, version):
    expected = {"ProductName": "PromptHub", "Manufacturer": "prompthub", "ProductVersion": version,
                "ALLUSERS": "1", "UpgradeCode": FAMILY}
    require(expected.items() <= props.items() and set(families) == {FAMILY}, "Wrong MSI upgrade identity")
    return {"scope": "HKLM", "ProductCode": props["ProductCode"], **expected}


def msi(path, version, native):
    # Windows Installer read-only API. Neither an administrative install nor a repair.
    api = ctypes.WinDLL("msi.dll")
    with ExitStack() as handles:
        def opened(operation, *args):
            handle = ctypes.c_uint()
            result = operation(*args, ctypes.byref(handle))
            require(result == 0, f"{operation.__name__}: {result}")
            handles.callback(api.MsiCloseHandle, handle)
            return handle

        database = opened(api.MsiOpenDatabaseW, str(path), None)

        def query(table, *fields):
            sql = "SELECT " + ", ".join(f"`{field}`" for field in fields) + f" FROM `{table}`"
            view = opened(api.MsiDatabaseOpenViewW, database, sql)
            require(api.MsiViewExecute(view, 0) == 0, "MSI table unavailable")
            while True:
                record = ctypes.c_uint()
                code = api.MsiViewFetch(view, ctypes.byref(record))
                if code == 259:  # ERROR_NO_MORE_ITEMS
                    break
                require(code == 0, "MSI record unavailable")
                try:
                    row = []
                    for i in range(len(fields)):
                        chars = ctypes.c_uint(32768)
                        buf = ctypes.create_unicode_buffer(chars.value)
                        require(api.MsiRecordGetStringW(record, i + 1, buf, ctypes.byref(chars)) == 0, "MSI field")
                        row.append(buf.value)
                    yield row
                finally:
                    api.MsiCloseHandle(record)

        props = dict(query("Property", "Property", "Value"))
        family = [value for value, in query("Upgrade", "UpgradeCode")]
        names = {name.split("|")[-1]: key for key, name in query("File", "File", "FileName")}
        locations = list(query("CustomAction", "Source", "Target"))
        require(["ARPINSTALLLOCATION", "[INSTALLDIR]"] in locations, "Missing ARP location")
        if native:
            check_shortcuts(query("Shortcut", "Shortcut", "Directory_", "Target", "Icon_"),
                            list(query("MsiShortcutProperty", "Shortcut_", "PropertyKey", "PropVariantValue")))
            # Verify the actual cached shortcut artwork, not just its table key.
            view = opened(api.MsiDatabaseOpenViewW, database,
                          "SELECT `Data` FROM `Icon` WHERE `Name` = 'ProductIcon'")
            require(api.MsiViewExecute(view, 0) == 0, "Missing MSI shortcut icon")
            record = opened(api.MsiViewFetch, view)
            artwork = (REPO / "native/assets/icon.ico").read_bytes()
            size = ctypes.c_uint(len(artwork) + 1)
            data = ctypes.create_string_buffer(size.value)
            require(api.MsiRecordReadStream(record, 1, data, ctypes.byref(size)) == 0
                    and data.raw[:size.value] == artwork, "Wrong MSI shortcut artwork")
        return msi_identity(props, family, version), names


def inspect(out, kind, artifact, version, expected):
    native = "invoke.py" in expected
    identity, names = msi(artifact, version, native) if kind == "msi" else nsis(artifact, version)
    if kind == "nsis" and native:
        names = {name: ".prompthub-next\\" + name for name in NAMES}
    root = out / kind
    root.mkdir()
    for name in expected:
        with (root / name).open("xb") as output:
            subprocess.run(["7z", "x", "-so", "-spd", artifact, names[name]], stdout=output, check=True)
    match(root, expected)
    if native:
        inspect_icons(root / NAMES[0])
    return {"package": kind, "file": artifact.name, "size": artifact.stat().st_size,
            "sha256": digest(artifact), "registration": identity, "payload": expected}


def pe_version(path, role, version):
    with path.open("rb") as stream:
        header = stream.read(65536)
    pe, = struct.unpack_from("<I", header, 60)
    machine, count = struct.unpack_from("<HH", header, pe + 4)
    require(header[pe:pe+4] == b"PE\0\0" and machine == 0x8664, "Not a Windows x86-64 image")
    offset = pe + 24 + struct.unpack_from("<H", header, pe + 20)[0]
    expected = f"{role}:{version}".encode()
    sections = [struct.unpack_from("<8sI8xI", header, offset + i * 40) for i in range(count)]
    [(size, start)] = [(size, start) for name, size, start in sections if name.rstrip(b"\0") == b".phid"]
    with path.open("rb") as stream:
        stream.seek(start)
        require(size == len(expected) and stream.read(size) == expected, f"Wrong {role} release")


def build(stage, out, version, tools):
    match(tools, TOOLS)
    makensis, candle, light, util = [tools / tool for tool in TOOLS]
    nsis_path, msi_path = out / "PromptHub-setup.exe", out / "PromptHub.msi"

    def run(*command):
        subprocess.run(command, cwd=stage, check=True)

    run("rustup", "run", "1.100.1", "rustc", "--edition=2021", "--target", "x86_64-pc-windows-msvc",
        "--crate-type=cdylib", "-C", "panic=abort", "-C", "target-feature=+crt-static",
        "-C", "opt-level=s", "--out-dir", stage, HERE / "preflight.rs")
    run(makensis, "/V2", f"/DSource={stage}", f"/DVersion={version}",
        f"/DOutput={nsis_path}", HERE / "installer.nsi")
    run(candle, "-nologo", "-arch", "x64", "-ext", util, f"-dSource={stage}", f"-dVersion={version}",
        "-out", stage / "installer.wixobj", HERE / "installer.wxs")
    run(light, "-nologo", "-ext", util, "-spdb", "-out", msi_path, stage / "installer.wixobj")
    return {"nsis": nsis_path, "msi": msi_path}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--tools", type=Path, default=Path(os.environ["LOCALAPPDATA"]) / "tauri")
    parser.add_argument("--source", type=Path, default=REPO)
    parser.add_argument("--desktop", type=Path, default=REPO / "native/target/release/prompthub-native.exe")
    parser.add_argument("--helper", type=Path, default=REPO / "target/release/prompthub-helper.exe")
    parser.add_argument("--reference", type=Path, help="Inspect the #19 release/bundle directory instead")
    args = parser.parse_args()
    out = args.output.resolve()
    require(not out.is_relative_to(REPO), "Select a new directory outside the checkout")
    out.mkdir()
    if args.reference:
        frozen = json.loads((HERE.parents[1] / "evidence/windows-x86_64-release.json").read_bytes())
        expected = dict(zip(NAMES[:2], [frozen["localBuildOnly"][k] for k in ("exeSha256", "helperSha256")]))
        version = "1.0.0"
        packages = {"nsis": args.reference / "nsis/PromptHub_1.0.0_x64-setup.exe",
                    "msi": args.reference / "msi/PromptHub_1.0.0_x64_en-US.msi"}
    else:
        source = args.source.resolve()
        version = tomllib.loads((source / "native/Cargo.toml").read_text("utf-8"))["package"]["version"]
        require(re.fullmatch(r"\d+\.\d+\.\d+", version), "Expected a stable release")
        with tempfile.TemporaryDirectory(dir=out) as scratch:
            stage = Path(scratch)
            for name, path in zip(NAMES, [args.desktop, args.helper, source / "skills/prompthub/scripts/invoke.py"]):
                shutil.copyfile(path, stage / name)
            shutil.copyfile(REPO / "native/assets/icon.ico", stage / "icon.ico")
            for name, role in zip(NAMES, ("desktop", "helper")):
                pe_version(stage / name, role, version)
            inspect_icons(stage / NAMES[0])
            assignments = [line for line in (stage / NAMES[2]).read_text("utf-8").splitlines()
                           if line.startswith("HELPER_VERSION ")]
            require(assignments == [f'HELPER_VERSION = "{version}"'], "Wrong launcher release")
            expected = digests(stage)
            packages = build(stage, out, version, args.tools.resolve())
    receipts = [inspect(out, kind, path.resolve(), version, expected) for kind, path in packages.items()]
    summary = {"schemaVersion": 1, "reference": bool(args.reference), "version": version, "artifacts": receipts}
    (out / "manifest.json").write_text(json.dumps(summary, indent=2) + "\n", "utf-8")
    print("Verified registrations and payloads:", version, *packages)


if __name__ == "__main__":
    main()
