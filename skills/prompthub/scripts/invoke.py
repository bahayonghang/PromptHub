"""Invoke the installed PromptHub helper with a single UTF-8 JSON request."""

from contextlib import ExitStack, nullcontext
import errno
import json
import os
from pathlib import Path
import stat
import subprocess
import sys

# This skill ships together with the desktop release that supplies the helper.
HELPER_VERSION = "1.0.0"

# Reject out-of-scope fields before probing the selected library.
ACTION_FIELDS = {
    "status": set(),
    "create": {"title", "userPrompt", "systemPrompt", "tags", "agents", "models"},
    "search": {
        "keyword",
        "tags",
        "agents",
        "models",
        "unassignedAgents",
        "unassignedModels",
        "limit",
        "offset",
    },
    "get": {"id"},
    "tags.add": {"id", "tags"},
    "tags.set": {"id", "tags", "expectedVersion"},
    "classification.add": {"id", "agents", "models"},
    "classification.set": {"id", "agents", "models", "expectedVersion"},
}


MUTATIONS = {"create", "tags.add", "tags.set", "classification.add", "classification.set"}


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
    try:
        directory = install.lstat()
    except FileNotFoundError:
        pass
    else:
        try:
            return appimage_helper(install, directory)
        except (OSError, ValueError):
            raise DiscoveryError("Open your installed PromptHub AppImage to refresh its registration.") from None
    if (system_bin / "prompthub").is_file():
        return checked_helper(system_bin)
    raise DiscoveryError("Install the PromptHub deb or open your installed PromptHub AppImage once.")


def appimage_helper(install, directory):
    if not stat.S_ISDIR(directory.st_mode):
        raise ValueError
    linux = sys.platform.startswith("linux")
    if linux:
        user = os.geteuid()
        if directory.st_uid != user or directory.st_mode & 0o077:
            raise ValueError
        for parent in install.parents:
            info = parent.lstat()
            if (not stat.S_ISDIR(info.st_mode) or info.st_uid not in (user, 0)
                    or (info.st_mode & 0o022 and not info.st_mode & stat.S_ISVTX)):
                raise ValueError

    registration = install / "image-path"
    entry = registration.lstat()
    path = checked_helper(install)
    helper = path.lstat()
    for info in (entry, helper):
        if not stat.S_ISREG(info.st_mode):
            raise ValueError
        if linux and (info.st_uid != user or info.st_mode & 0o6022 or info.st_nlink != 1):
            raise ValueError
    if not 0 < entry.st_size < 4096:
        raise ValueError
    image = Path(os.fsdecode(registration.read_bytes()))
    if not image.is_absolute() or ".." in image.parts:
        raise ValueError
    source = image.lstat()
    if not stat.S_ISREG(source.st_mode) or not os.access(image, os.X_OK):
        raise ValueError
    if linux:
        if source.st_uid not in (user, 0) or source.st_mode & 0o6022:
            raise ValueError
        try:
            pair = os.getxattr(registration, "user.prompthub.pair", follow_symlinks=False)
        except OSError as error:
            # The previous desktop replaces image-path without a native stamp.
            if error.errno != errno.ENODATA:
                raise
        else:
            if json.loads(pair) != [[s.st_dev, s.st_ino, s.st_size, s.st_mtime_ns, s.st_ctime_ns]
                                    for s in (source, helper)]:
                raise ValueError

    # Reject an exchange during discovery. Then keep this exact executable
    # open for both status and dispatch, even if another launch refreshes it.
    with ExitStack() as resources:
        selected = resources.enter_context(path.open("rb"))
        if (not os.path.samestat(helper, os.fstat(selected.fileno()))
                or not os.path.samestat(entry, registration.lstat())
                or not os.path.samestat(directory, install.lstat())):
            raise ValueError
        resources.pop_all()
        return selected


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


def valid_fields(action, payload):
    fields = ACTION_FIELDS[action]
    if action == "create":
        valid = {"title", "userPrompt"} <= payload.keys() <= fields
    elif action == "search":
        valid = payload.keys() <= fields
    elif action == "classification.add":
        valid = (
            "id" in payload
            and payload.keys() <= fields
            and bool(payload.keys() & {"agents", "models"})
        )
    elif action == "classification.set":
        valid = (
            {"id", "expectedVersion"} <= payload.keys() <= fields
            and bool(payload.keys() & {"agents", "models"})
        )
    else:
        valid = payload.keys() == fields
    for key, value in payload.items():
        if value is None and (action == "search" or key == "systemPrompt"):
            continue
        if key in ("id", "keyword", "title", "userPrompt", "systemPrompt"):
            valid = valid and isinstance(value, str)
        elif key in ("tags", "agents", "models"):
            valid = valid and isinstance(value, list) and all(isinstance(item, str) for item in value)
        elif key in ("unassignedAgents", "unassignedModels"):
            valid = valid and type(value) is bool
        elif key in ("limit", "offset"):
            valid = valid and type(value) is int and 0 <= value < 2**32
        elif key == "expectedVersion":
            valid = valid and type(value) is int and -(2**63) <= value < 2**63
    if valid and action == "search":
        if payload.get("unassignedAgents") is True and any(v.strip() for v in (payload.get("agents") or [])):
            return False
        if payload.get("unassignedModels") is True and any(v.strip() for v in (payload.get("models") or [])):
            return False
    return valid


def missing_receipt(action):
    if action in MUTATIONS:
        return failure("IO", "Write outcome unconfirmed. Inspect the library and version history before any retry.",
                       "outcomeUnknown", 2)
    return failure("IO", "PromptHub did not return a complete response. Check the installation.")


def run_helper(helper, request, action, target_id=None):
    inherited = ()
    if not isinstance(helper, Path):
        inherited = (helper.fileno(),)
        helper = f"/proc/self/fd/{helper.fileno()}"
    try:
        process = subprocess.run(
            [helper], input=request, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, pass_fds=inherited,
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
        if reply.get("ok") is True and reply.keys() == {"ok", "data"} and process.returncode == 0:
            data = reply["data"]
            if action in MUTATIONS:
                if not (isinstance(data, dict)
                        and set(data) == {"id", "currentVersion", "tags", "agents", "models"}
                        and isinstance(data["id"], str) and data["id"].strip()
                        and (target_id is None or data["id"] == target_id)
                        and type(data["currentVersion"]) is int and 0 < data["currentVersion"] < 2**63
                        and all(
                            isinstance(data[field], list) and all(isinstance(item, str) for item in data[field])
                            for field in ("tags", "agents", "models")
                        )):
                    return missing_receipt(action)
            return 0, reply
        error = reply.get("error")
        if reply.get("ok") is False and reply.keys() == {"ok", "error"} and isinstance(error, dict) and isinstance(error.get("code"), str) \
                and isinstance(error.get("message"), str) and process.returncode == 1:
            return 1, reply
    return missing_receipt(action)


def invoke(body, request):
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
    if action not in ACTION_FIELDS:
        return failure("VALIDATION", "Unknown protocol v1 action.")
    if not valid_fields(action, body["input"]):
        return failure("VALIDATION", "Invalid input for the requested protocol v1 action.")
    try:
        helper = installed_helper()
    except DiscoveryError as error:
        return failure("CAPABILITY_UNAVAILABLE", str(error))
    except (OSError, RuntimeError):
        return failure("CAPABILITY_UNAVAILABLE", "Could not read the PromptHub installation registration.")
    with nullcontext(helper) if isinstance(helper, Path) else helper:
        return dispatch(helper, request, action, body["input"].get("id"))


def dispatch(helper, request, action, target_id):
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
    return run_helper(helper, request, action, target_id)


def run(request, output):
    try:
        body = json.loads(request.decode("utf-8"))
    except (ValueError, RecursionError):
        body = None
        code, result = failure("VALIDATION", "Expected one UTF-8 JSON object.")
    else:
        code, result = invoke(body, request)
    try:
        output.write((json.dumps(result, ensure_ascii=False) + "\n").encode("utf-8"))
        output.flush()
    except OSError:
        if output is sys.stdout.buffer:
            # Avoid a second buffered flush at interpreter exit changing the code.
            with open(os.devnull, "wb") as discard:
                os.dup2(discard.fileno(), output.fileno())
        if code == 0:
            return 2 if body["action"] in MUTATIONS else 1
    return code


if __name__ == "__main__":
    sys.exit(run(sys.stdin.buffer.read(), sys.stdout.buffer))
