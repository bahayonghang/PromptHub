import datetime
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

root = Path.cwd().resolve()
evidence = Path(__file__).resolve().parent
runtime = evidence.parent.parent / "09-30-audit-native-acceptance/research/runtime"
node = runtime / "node-v22.23.3-win-x64"
env = os.environ.copy()
env["RUSTUP_HOME"] = str(runtime / "rustup")
env["RUSTUP_TOOLCHAIN"] = "1.88.0"
env["RUSTUP_AUTO_INSTALL"] = "0"
env["CARGO_TARGET_DIR"] = str(runtime / "target-rust-1.88")
env["npm_config_prefix"] = str(node)
env["PATH"] = os.pathsep.join([str(node), str(Path(shutil.which("rustup")).parent), env["PATH"]])
label, *command = sys.argv[1:]
if not command:
    raise SystemExit("usage: run-supported-gate.py LABEL COMMAND [ARGS]")
log_path = evidence / (label + ".log")
receipt_path = evidence / (label + ".json")
if log_path.exists() or receipt_path.exists():
    raise SystemExit("Choose a new label to preserve the previous receipt")
executable = shutil.which(command[0], path=env["PATH"])
if executable is None:
    raise SystemExit("Command is unavailable: " + command[0])
started = datetime.datetime.now(datetime.timezone.utc).isoformat()
files = ["package.json", "package-lock.json", "src-tauri/Cargo.toml", "src-tauri/Cargo.lock", "src-tauri/src/services/portable.rs", "justfile"]
hashes = {name: hashlib.sha256((root / name).read_bytes()).hexdigest() for name in files}
with log_path.open("w", encoding="utf-8") as output:
    result = subprocess.run([executable, *command[1:]], cwd=root, env=env, stdout=output, stderr=subprocess.STDOUT)
receipt = {"command": command, "executable": executable, "cwd": str(root), "started_utc": started, "completed_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(), "exit_code": result.returncode, "revision": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(), "input_sha256": hashes, "evidence_boundary": "local Windows; isolated Node 22.23.3, npm 10.9.9, Rust 1.88.0; no native app/provider/hosted CI", "environment": {key: env[key] for key in ["RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "RUSTUP_AUTO_INSTALL", "CARGO_TARGET_DIR", "npm_config_prefix"]}}
receipt_path.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
print(json.dumps(receipt, indent=2))
print(log_path.read_text(encoding="utf-8", errors="replace")[-3500:])
raise SystemExit(result.returncode)
