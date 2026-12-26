# --- Opt-in Rust desktop (native/rust-toolchain.toml) ---

[working-directory: "native"]
native-graph:
    python -B -X utf8 release_graph.py

# The matching helper stays in the shared Rust 1.90 workspace.
native-helper:
    rustup run 1.90.0 cargo build --locked --release -p prompthub-helper

[working-directory: "native"]
native-build: native-graph native-helper
    cargo build --locked --release

[working-directory: "native"]
native-lint:
    cargo fmt --all --check
    cargo clippy --locked --all-targets -- -D warnings

[working-directory: "native"]
native-test:
    python -B -X utf8 -m unittest discover -s tests
    python -B -X utf8 -m unittest discover -s ../migration/native/window
    python -B -X utf8 -m unittest discover -s ../migration/native -p "test_*.py"
    python -B -X utf8 -m unittest discover -s ../migration/native/package/windows
    python -B -X utf8 -m unittest discover -s ../migration/native/package/macos
    python -B -X utf8 -m unittest discover -s ../migration/native/package/linux
    cargo test --locked
    cargo test --locked --example package_replay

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

native-shared:
    python -B -X utf8 scripts/check-harness-contracts.py --native-only
    python -B -X utf8 -m unittest discover -s .trellis/scripts/tests
    python -B -X utf8 -m unittest discover -s scripts/tests -p "test_skill_launcher.py"
    rustup run 1.90.0 cargo fmt -p prompthub-core -p prompthub-helper --check
    rustup run 1.90.0 cargo clippy --locked -p prompthub-core -p prompthub-helper --all-targets -- -D warnings
    rustup run 1.90.0 cargo test --locked -p prompthub-core -p prompthub-helper

native-ci: native-shared native-timezones native-check

# Build for a debugger; this recipe never opens a library.
[working-directory: "native"]
native-debug: native-graph
    rustup run 1.90.0 cargo build --locked --manifest-path ../Cargo.toml -p prompthub-helper
    cargo build --locked

# Never let a developer launch implicitly attach to the real library.
[working-directory: "native"]
[script("python")]
native-run: native-build
    import os, subprocess, tempfile
    root = tempfile.mkdtemp(prefix="prompthub-native-")
    print("New isolated library (retained after Quit):", root, flush=True)
    env = dict(os.environ, PROMPTHUB_TEST_APP_DATA_ROOT=root)
    subprocess.run(["cargo", "run", "--release", "--locked"], check=True, env=env)
