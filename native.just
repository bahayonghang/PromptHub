# --- GPUI Fast desktop (native/rust-toolchain.toml) ---

alias deps := native-deps
alias dev := native-run
alias gpui-dev := native-run
alias gdev := native-run
alias build := native-build
alias gpui-build := native-build
alias fmt := native-fmt
alias fmt-check := native-fmt-check
alias clippy := native-clippy
alias test-rust := native-test-rust
alias test-timezones := native-timezones
alias check-shared := native-shared
alias test := native-test
alias ci := native-ci
alias install := gpui-install
alias ginstall := gpui-install

# Fetch the locked GPUI dependencies and resolve the matching helper graph.
[working-directory: "native"]
native-deps: native-graph
    cargo fetch --locked

[working-directory: "native"]
native-graph:
    python -B -X utf8 release_graph.py

# The matching helper stays in the shared Rust 1.90 workspace.
native-helper:
    rustup run 1.90.0 cargo build --locked --release -p prompthub-helper

# Build the GPUI Release desktop and its matching helper.
[working-directory: "native"]
native-build: native-graph native-helper
    cargo build --locked --release

# Install the GPUI pair in a new private prefix, without replacing a system installation.
[positional-arguments]
[script("python")]
gpui-install output="": native-graph
    from pathlib import Path
    import subprocess, sys, tempfile

    if sys.argv[1]:
        prefix = Path(sys.argv[1]).resolve()
        if prefix.is_relative_to(Path.cwd()):
            sys.exit("Choose a new installation directory outside the checkout.")
        try:
            prefix.mkdir()
        except FileExistsError:
            sys.exit(f"Installation path already exists: {prefix}")
    else:
        prefix = Path(tempfile.mkdtemp(prefix="prompthub-gpui-"))
    # A shared CARGO_TARGET_DIR may still contain a different patch's same-named helper.
    args = ["install", "--locked", "--no-track", "--target-dir", "target", "--root", str(prefix)]
    subprocess.run(["rustup", "run", "1.90.0", "cargo", *args, "--path", "crates/helper",
                    "--bin", "prompthub-helper"], check=True)
    subprocess.run(["cargo", *args, "--path", ".", "--bin", "prompthub-native"],
                   cwd="native", check=True)
    print("GPUI desktop and helper installed in:", prefix / "bin")

# Format only the GPUI workspace.
[working-directory: "native"]
native-fmt:
    cargo fmt -p prompthub-native

[working-directory: "native"]
native-fmt-check:
    cargo fmt -p prompthub-native --check

[working-directory: "native"]
native-clippy:
    cargo clippy --locked --all-targets -- -D warnings

native-lint: native-fmt-check native-clippy

[working-directory: "native"]
_native-python-tests:
    python -B -X utf8 -m unittest discover -s tests
    python -B -X utf8 -m unittest discover -s ../migration/native/window
    python -B -X utf8 -m unittest discover -s ../migration/native -p "test_*.py"
    python -B -X utf8 -m unittest discover -s ../migration/native/package/windows
    python -B -X utf8 -m unittest discover -s ../migration/native/package/macos
    python -B -X utf8 -m unittest discover -s ../migration/native/package/linux

# Run only the GPUI Rust tests, including package replay.
[working-directory: "native"]
native-test-rust:
    cargo test --locked
    cargo test --locked --example package_replay

# Run GPUI desktop, migration and packaging tests without the legacy frontend.
native-test: _native-python-tests native-test-rust

native-check: native-lint native-test native-build

# External build directory only; no install, signing or default-host switch.
native-windows output: native-build
    python -B -X utf8 migration/native/package/windows/build.py "{{output}}"

# Builds both slices in a temporary, locked target directory on macOS.
native-macos output: native-graph
    python3 -B migration/native/package/macos/build.py "{{output}}"

# Supply the independently pinned Type 2 runtime; never download it during assembly.
native-linux output runtime: native-build
    python3 -B migration/native/package/linux/build.py "{{output}}" --runtime "{{runtime}}"

# Keep the Git checkout and the exported build on exactly the same gates.
native-timezones:
    python -B -X utf8 scripts/test-native-timezones.py

# Check instruction imports and links required by the native source tree.
check-harness:
    python -B -X utf8 scripts/check-harness-contracts.py --native-only

# Deterministic Trellis adapter, phase, and instruction regression tests.
test-harness:
    python -B -X utf8 -m unittest discover -s .trellis/scripts/tests

# Exercise the standalone launcher without the fallback's packaging inputs.
test-skill:
    python -B -X utf8 -m unittest discover -s scripts/tests -p "test_skill_launcher.py"

# Check the native guidance, launcher, shared Rust core and matching helper.
native-shared: check-harness test-harness test-skill
    rustup run 1.90.0 cargo fmt -p prompthub-core -p prompthub-helper --check
    rustup run 1.90.0 cargo clippy --locked -p prompthub-core -p prompthub-helper --all-targets -- -D warnings
    rustup run 1.90.0 cargo test --locked -p prompthub-core -p prompthub-helper

# Check the GPUI desktop, shared core and helper, then build the Release pair.
native-ci: native-shared native-timezones native-check

# Build for a debugger; this recipe never opens a library.
[working-directory: "native"]
native-debug: native-graph
    rustup run 1.90.0 cargo build --locked --manifest-path ../Cargo.toml -p prompthub-helper
    cargo build --locked

# Start GPUI Release with a fresh temporary library, retained after Quit. Use dev-live for Tauri data.
[working-directory: "native"]
[script("python", "-B", "-X", "utf8")]
native-run: native-build
    import os, subprocess, tempfile
    root = tempfile.mkdtemp(prefix="prompthub-native-")
    print("New temporary library (retained after Quit):", root, flush=True)
    print("To open the existing Tauri library instead: just dev-live", flush=True)
    env = dict(os.environ, PROMPTHUB_TEST_APP_DATA_ROOT=root)
    subprocess.run(["cargo", "run", "--release", "--locked", "--", "--dev-temporary"], check=True, env=env)

# Open the existing Tauri library in place. GPUI can write data and upgrade its schema.
[working-directory: "native"]
[script("python", "-B", "-X", "utf8")]
dev-live: native-build
    import os, subprocess, sys
    if "PROMPTHUB_TEST_APP_DATA_ROOT" in os.environ:
        sys.exit("Unset PROMPTHUB_TEST_APP_DATA_ROOT before running just dev-live.")
    print("Warning: GPUI can write to your existing Tauri library and may upgrade its schema after a safety backup.", flush=True)
    env = os.environ.copy()
    env.pop("PROMPTHUB_TEST_INSTALL_ROOT", None)
    result = subprocess.run(["cargo", "run", "--release", "--locked", "--", "--dev-live"], env=env)
    if result.returncode == 73:
        print("Activated the desktop that owns this library. To switch hosts, quit it fully, including the tray, then run just dev-live again.")
    elif result.returncode:
        sys.exit("Could not launch PromptHub or activate its owner. Check the error and quit any running desktop, including the tray.")
