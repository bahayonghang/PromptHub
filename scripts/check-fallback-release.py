"""Keep the fallback bundle paired with the shipped skill while it is supported."""

import json
from pathlib import Path
import runpy


ROOT = Path(__file__).resolve().parents[1]


if __name__ == "__main__":
    launcher = runpy.run_path(str(ROOT / "skills/prompthub/scripts/invoke.py"))
    config = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    if config["version"] != launcher["HELPER_VERSION"]:
        raise SystemExit(
            f"Fallback bundle {config['version']} does not match skill helper {launcher['HELPER_VERSION']}"
        )
