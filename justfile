set windows-shell := ["cmd.exe", "/c"]

# List desktop commands.
help:
    @just --list --unsorted

# Run Release against the installed library (writes and upgrades possible).
[script("python", "-B", "-X", "utf8")]
dev: build
    import os, subprocess, sys
    from pathlib import Path

    if "PROMPTHUB_TEST_APP_DATA_ROOT" in os.environ:
        sys.exit("Unset PROMPTHUB_TEST_APP_DATA_ROOT before running just dev.")
    env = os.environ.copy()
    env.pop("PROMPTHUB_TEST_INSTALL_ROOT", None)
    print("Warning: PromptHub can write to your installed library and may upgrade its schema after a safety backup.", flush=True)
    desktop = Path("target/release") / ("prompthub-native.exe" if os.name == "nt" else "prompthub-native")
    result = subprocess.run([str(desktop), "--existing-library"], env=env)
    if result.returncode == 73:
        print("Activated the running desktop. To restart, quit it fully, including the tray, then run just dev again.")
    elif result.returncode:
        sys.exit("Could not open the installed library or activate its owner. Check the startup error and quit any running desktop, including the tray.")

# Build the Release desktop and matching helper.
[script("python", "-B", "-X", "utf8")]
build: _graph
    import json, subprocess, sys
    from pathlib import Path

    # An explicit --target-dir disables managed target repair in wrappers such as mbx.
    # Pin the output only when Cargo would put it outside the path used by dev and packaging.
    metadata = subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"])
    command = ["cargo", "build", "--locked", "--release", "--workspace", "--bins"]
    if Path(json.loads(metadata)["target_directory"]) != Path.cwd() / "target":
        command.extend(["--target-dir", "target"])
    sys.exit(subprocess.run(command).returncode)

# Install both Release binaries into a new private prefix outside the checkout.
[positional-arguments]
[script("python", "-B", "-X", "utf8")]
install output="": build
    import os, shutil, sys, tempfile
    from pathlib import Path

    if sys.argv[1]:
        prefix = Path(sys.argv[1]).resolve()
        if prefix.is_relative_to(Path.cwd()):
            sys.exit("Choose a new installation directory outside the checkout.")
        prefix.mkdir()
    else:
        prefix = Path(tempfile.mkdtemp(prefix="prompthub-"))
    dest = prefix / "bin"
    dest.mkdir()
    for name in ("prompthub-native", "prompthub-helper"):
        shutil.copy2(Path("target/release") / (name + (".exe" if os.name == "nt" else "")), dest)
    print("Installed PromptHub desktop and helper in:", dest)

# Format all Rust packages.
fmt:
    cargo fmt --all

# Check dependencies, instructions, formatting and all Rust targets.
check: _graph
    python -B -X utf8 scripts/check-harness-contracts.py
    cargo fmt --all --check
    cargo clippy --locked --workspace --all-targets -- -D warnings

# Run core, helper, desktop and package replay tests.
test:
    cargo test --locked --workspace

# Run all checks, isolated integration tests and the Release build.
ci: check test _integration build

# Build Windows x64 NSIS and MSI packages.
package-windows output: build
    python -B -X utf8 native/package/windows/build.py "{{output}}"

# Build the universal macOS app and DMG.
package-macos output: _graph
    python3 -B native/package/macos/build.py "{{output}}"

# Build Linux deb and AppImage packages with a pinned Type 2 runtime.
package-linux output runtime: build
    python3 -B native/package/linux/build.py "{{output}}" --runtime "{{runtime}}"

_graph:
    python -B -X utf8 native/release_graph.py

_integration:
    python -B -X utf8 scripts/test-native-timezones.py
    python -B -X utf8 -m unittest discover -s .trellis/scripts/tests
    python -B -X utf8 -m unittest discover -s scripts/tests
    python -B -X utf8 -m unittest discover -s native/tests
    python -B -X utf8 -m unittest discover -s native/fixtures
    python -B -X utf8 -m unittest discover -s native/capture
    python -B -X utf8 -m unittest discover -s native/package/windows
    python -B -X utf8 -m unittest discover -s native/package/macos
    python -B -X utf8 -m unittest discover -s native/package/linux
    python -B -X utf8 native/tests/desktop_pair.py
