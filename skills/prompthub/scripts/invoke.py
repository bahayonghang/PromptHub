"""Invoke the installed PromptHub helper with a single UTF-8 JSON request."""

import json
import os
from pathlib import Path
import subprocess
import sys

# This skill ships together with the desktop release that supplies the helper.
HELPER_VERSION = "1.0.0"

# Remove the query entries when #15 ships and the tag entries when #16 ships.
# These declarations reject unavailable requests without probing a library or
# sending a write to an unchecked installation. Search fields are optional.
DEFERRED_FIELDS = {
    "search": {"keyword", "tags", "limit", "offset"},
    "get": {"id"},
    "tags.add": {"id", "tags"},
    "tags.set": {"id", "tags", "expectedVersion"},
}


class DiscoveryError(Exception):
    pass


def checked_helper(directory, name="prompthub-helper"):
    helper = directory / name
    if helper.is_file() and os.access(helper, os.X_OK):
        return helper
    raise DiscoveryError("Repair or reinstall PromptHub Desktop. The selected installation is missing its helper.")


def mac_helper(home, system):
    for root in (home, system):
        app = root / "Applications" / "PromptHub.app"
        if app.exists():
            return checked_helper(app / "Contents" / "MacOS")
    raise DiscoveryError("Install a compatible PromptHub Desktop application.")


def linux_helper(data_home, system_bin):
    install = data_home / "prompthub-appimage"
    registration = install / "image-path"
    if registration.exists():
        image = Path(os.fsdecode(registration.read_bytes()))
        if not image.is_absolute() or not image.is_file():
            raise DiscoveryError("Open your installed PromptHub AppImage to refresh its registration.")
        return checked_helper(install)
    if (system_bin / "prompthub").is_file():
        return checked_helper(system_bin)
    raise DiscoveryError("Install the PromptHub deb or open your installed PromptHub AppImage once.")


def registry_candidate(winreg, parent, key):
    # The NSIS uninstall key itself identifies the product. MSI keys use GUIDs.
    identified = key.casefold() == "prompthub"
    try:
        with winreg.OpenKey(parent, key) as entry:
            name = winreg.QueryValueEx(entry, "DisplayName")[0]
            if name != "PromptHub":
                return None
            identified = True
            publisher = winreg.QueryValueEx(entry, "Publisher")[0]
            if str(publisher).casefold() != "prompthub":
                return None
            return key, winreg.QueryValueEx(entry, "InstallLocation")[0]
    except (PermissionError, FileNotFoundError):
        # Keep a damaged matching install in its normal selection position.
        return (key, "") if identified else None


def registry_entries(scope):
    import winreg

    hive = winreg.HKEY_CURRENT_USER if scope == "user" else winreg.HKEY_LOCAL_MACHINE
    uninstall = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
    for view in (winreg.KEY_WOW64_64KEY, winreg.KEY_WOW64_32KEY):
        try:
            with winreg.OpenKey(hive, uninstall, access=winreg.KEY_READ | view) as parent:
                for index in range(winreg.QueryInfoKey(parent)[0]):
                    key = winreg.EnumKey(parent, index)
                    candidate = registry_candidate(winreg, parent, key)
                    if candidate is not None:
                        yield candidate
        except (PermissionError, FileNotFoundError):
            continue


def windows_helper(entries):
    for scope in ("user", "machine"):
        # NSIS uses a named uninstall key, MSI uses its product GUID.
        matched = sorted(entries(scope))
        if matched:
            directory = Path(str(matched[0][1]).strip('"'))
            if not directory.is_absolute():
                raise DiscoveryError("Repair the PromptHub Desktop installation registration.")
            return checked_helper(directory, "prompthub-helper.exe")
    raise DiscoveryError("Install a compatible PromptHub Desktop MSI or NSIS package.")


def installed_helper():
    if "PROMPTHUB_TEST_INSTALL_ROOT" in os.environ:
        root = Path(os.environ["PROMPTHUB_TEST_INSTALL_ROOT"])
        if not root.is_absolute():
            raise DiscoveryError("The fixture installation directory must be absolute.")
        return checked_helper(root, "prompthub-helper.exe" if os.name == "nt" else "prompthub-helper")
    if sys.platform == "win32":
        return windows_helper(registry_entries)
    if sys.platform == "darwin":
        return mac_helper(Path.home(), Path("/"))
    if sys.platform.startswith("linux"):
        data_home = Path(os.environ.get("XDG_DATA_HOME", ""))
        if not data_home.is_absolute():
            data_home = Path.home() / ".local/share"
        return linux_helper(data_home, Path("/usr/bin"))
    raise DiscoveryError("PromptHub Desktop requires Windows, macOS or Linux.")


def failure(code, message, reason=None, exit_code=1):
    error = {"code": code, "message": message}
    if reason:
        error["details"] = {"reason": reason}
    return exit_code, {"ok": False, "error": error}


def version_mismatch():
    return failure("CAPABILITY_UNAVAILABLE", "Update PromptHub Desktop and its skill together.", "versionMismatch")


def deferred_action(action, payload):
    fields = DEFERRED_FIELDS[action]
    valid = payload.keys() <= fields if action == "search" else payload.keys() == fields
    for key, value in payload.items():
        if action == "search" and value is None:
            continue
        if key in ("id", "keyword"):
            valid = valid and isinstance(value, str)
        elif key == "tags":
            valid = valid and isinstance(value, list) and all(isinstance(tag, str) for tag in value)
        elif key in ("limit", "offset"):
            valid = valid and type(value) is int and 0 <= value < 2**32
        elif key == "expectedVersion":
            valid = valid and type(value) is int and -(2**63) <= value < 2**63
    if not valid:
        return failure("VALIDATION", "Invalid input for the requested protocol v1 action.")
    return failure("CAPABILITY_UNAVAILABLE", "This action requires a later release of PromptHub Desktop and its skill.")


def missing_receipt(action):
    if action in ("create", "tags.add", "tags.set"):
        return failure("IO", "Write outcome unconfirmed. Inspect the library and version history before any retry.",
                       "outcomeUnknown", 2)
    return failure("IO", "PromptHub did not return a complete response. Check the installation.")


def run_helper(helper, request, action):
    try:
        process = subprocess.run(
            [helper], input=request, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            timeout=60, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except subprocess.TimeoutExpired:
        return missing_receipt(action)
    except OSError:
        return failure("CAPABILITY_UNAVAILABLE", "Repair the PromptHub Desktop helper installation.")
    try:
        reply = json.loads(process.stdout.decode("utf-8"))
    except (ValueError, RecursionError):
        return missing_receipt(action)
    if isinstance(reply, dict):
        if reply.get("ok") is True and "data" in reply and process.returncode == 0:
            data = reply["data"]
            if action in ("create", "tags.add", "tags.set"):
                if not (isinstance(data, dict) and set(data) == {"id", "currentVersion", "tags"}
                        and isinstance(data["id"], str) and data["id"]
                        and type(data["currentVersion"]) is int and data["currentVersion"] > 0
                        and isinstance(data["tags"], list) and all(isinstance(t, str) for t in data["tags"])):
                    return missing_receipt(action)
            return 0, reply
        error = reply.get("error")
        if reply.get("ok") is False and isinstance(error, dict) and isinstance(error.get("code"), str) \
                and isinstance(error.get("message"), str) and process.returncode == 1:
            return 1, reply
    return missing_receipt(action)


def invoke(request):
    try:
        body = json.loads(request.decode("utf-8"))
    except (ValueError, RecursionError):
        return failure("VALIDATION", "Expected one UTF-8 JSON object.")
    if not isinstance(body, dict) or not isinstance(body.get("action"), str):
        return failure("VALIDATION", "Expected a PromptHub request with an action.")
    version = body.get("protocolVersion")
    if type(version) is not int or version < 0:
        return failure("VALIDATION", "Expected an unsigned integer protocolVersion.")
    if version != 1:
        return version_mismatch()
    action = body["action"]
    if body.keys() != {"protocolVersion", "action", "input"} or not isinstance(body["input"], dict):
        return failure("VALIDATION", "Expected protocolVersion, action and an input object.")
    if action in DEFERRED_FIELDS:
        return deferred_action(action, body["input"])
    if action not in ("status", "create"):
        return failure("VALIDATION", "Unknown protocol v1 action.")
    try:
        helper = installed_helper()
    except DiscoveryError as error:
        return failure("CAPABILITY_UNAVAILABLE", str(error))
    except (OSError, RuntimeError):
        return failure("CAPABILITY_UNAVAILABLE", "Could not read the PromptHub installation registration.")
    probe = b'{"protocolVersion":1,"action":"status","input":{}}'
    code, status = run_helper(helper, request if action == "status" else probe, "status")
    if code:
        return code, status
    data = status["data"]
    if not (isinstance(data, dict) and type(data.get("protocolVersion")) is int and data["protocolVersion"] == 1
            and data.get("helperVersion") == HELPER_VERSION
            and data.get("mode") in ("offline", "online")):
        return version_mismatch()
    if action == "status":
        return 0, {"ok": True, "data": {k: data[k] for k in ("protocolVersion", "helperVersion", "mode")}}
    return run_helper(helper, request, action)


if __name__ == "__main__":
    code, result = invoke(sys.stdin.buffer.read())
    try:
        sys.stdout.buffer.write((json.dumps(result, ensure_ascii=False) + "\n").encode("utf-8"))
        sys.stdout.buffer.flush()
    except OSError:
        # Avoid a second buffered flush at interpreter exit changing the code.
        with open(os.devnull, "wb") as discard:
            os.dup2(discard.fileno(), sys.stdout.fileno())
        if code == 0:
            data = result["data"]
            code = 2 if isinstance(data, dict) and set(data) == {"id", "currentVersion", "tags"} else 1
    sys.exit(code)
