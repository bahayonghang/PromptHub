# PromptHub Desktop task runner.
# Run `just` (or `just --list`) to see all recipes.
# Frontend tooling uses the root package.json; the Rust workspace includes core, helper and Tauri.

set windows-shell := ["cmd.exe", "/c"]



# List available recipes.
default:
    @just --list

# Show available recipes.
help:
    @just --list

# --- Setup ---

# Install frontend dependencies.
deps:
    npm install

# Restore locked project skills into .agents/skills/ and .claude/skills/ by default.
[positional-arguments]
[script("node")]
skills-install agents="" *args:
    const { spawnSync } = require("node:child_process");

    const defaultAgents = ["universal", "claude-code"];
    const rawArgs = process.argv.slice(2);
    const selectedAgents = [];
    const flags = [];
    let expectingAgentValue = false;

    function pushAgents(value) {
      const normalized = value.replace(/^agents?=/i, "");
      let added = 0;
      for (const part of normalized.split(/[\s,]+/)) {
        if (part) {
          if (!selectedAgents.includes(part)) selectedAgents.push(part);
          added += 1;
        }
      }
      return added;
    }

    for (const arg of rawArgs) {
      if (arg === "-a" || arg === "--agent") {
        if (expectingAgentValue) {
          console.error("Missing agent name after -a/--agent");
          process.exit(1);
        }
        expectingAgentValue = true;
        continue;
      }
      if (/^(-a|--agent)=/.test(arg)) {
        if (expectingAgentValue) {
          console.error("Missing agent name after -a/--agent");
          process.exit(1);
        }
        if (pushAgents(arg.slice(arg.indexOf("=") + 1)) === 0) {
          console.error("Missing agent name in " + arg);
          process.exit(1);
        }
        continue;
      }
      if (arg.startsWith("-")) {
        if (expectingAgentValue) {
          console.error("Missing agent name after -a/--agent");
          process.exit(1);
        }
        flags.push(arg);
        continue;
      }
      if (pushAgents(arg) === 0 && expectingAgentValue) {
        console.error("Missing agent name after -a/--agent");
        process.exit(1);
      }
      expectingAgentValue = false;
    }

    if (expectingAgentValue) {
      console.error("Missing agent name after -a/--agent");
      process.exit(1);
    }

    const showHelp = flags.includes("--help") || flags.includes("-h");
    const targetAgents = selectedAgents.length > 0 ? selectedAgents : defaultAgents;
    const command = process.platform === "win32" ? (process.env.ComSpec || "cmd.exe") : "npx";

    function runSkills(args) {
      const npxArgs = ["-y", "skills", ...args];
      const commandArgs = process.platform === "win32" ? ["/d", "/c", "npx", ...npxArgs] : npxArgs;
      const result = spawnSync(command, commandArgs, { stdio: "inherit" });
      if (result.error) throw result.error;
      if (result.status !== 0) process.exit(result.status ?? 1);
    }

    if (showHelp) {
      runSkills(["experimental_install", ...flags]);
      process.exit(0);
    }

    // Repository skills live outside skills-lock.json, so restore them separately.
    runSkills(["experimental_install", "-a", ...targetAgents, ...flags]);
    runSkills(["install", "./skills/prompthub", "-a", ...targetAgents, "-y", ...flags]);

# --- Dev ---

# Full desktop dev environment (Vite + native window + Rust backend).
dev:
    npm run tauri dev

# Frontend-only Vite server on http://localhost:5173.
frontend:
    npm run dev

# Backward-compatible aliases for `dev`.
alias tauri-dev := dev
alias tdev := dev

# --- Build ---

# Frontend gate: tsc typecheck + Vite production build.
build:
    npm run build

# Package desktop installers into target/release/bundle/.
tauri-build:
    npm run tauri build

# Build and install PromptHub on this machine.
[script("node")]
install: tauri-build
    const { existsSync, readdirSync, statSync } = require("node:fs");
    const { basename, join, resolve } = require("node:path");
    const { execFileSync, spawnSync } = require("node:child_process");

    const metadata = JSON.parse(execFileSync("cargo", ["metadata", "--manifest-path", "src-tauri/Cargo.toml", "--format-version", "1", "--no-deps"], { encoding: "utf8" }));
    const bundleRoot = resolve(metadata.target_directory, "release", "bundle");

    function newestEntry(directory, predicate) {
      if (!existsSync(directory)) return null;
      return readdirSync(directory)
        .map((name) => join(directory, name))
        .filter(predicate)
        .sort((left, right) => statSync(right).mtimeMs - statSync(left).mtimeMs)[0] ?? null;
    }

    function run(command, args) {
      const result = spawnSync(command, args, { stdio: "inherit" });
      if (result.error) throw result.error;
      if (result.status !== 0) process.exit(result.status ?? 1);
    }

    if (process.platform === "win32") {
      const nsis = newestEntry(join(bundleRoot, "nsis"), (path) => path.endsWith(".exe"));
      if (nsis) {
        run(nsis, []);
        process.exit(0);
      }

      const msi = newestEntry(join(bundleRoot, "msi"), (path) => path.endsWith(".msi"));
      if (msi) {
        run("msiexec.exe", ["/i", msi]);
        process.exit(0);
      }

      throw new Error("No Windows installer was produced by tauri-build");
    }

    if (process.platform === "darwin") {
      const app = newestEntry(
        join(bundleRoot, "macos"),
        (path) => path.endsWith(".app") && statSync(path).isDirectory(),
      );
      if (!app) throw new Error("No macOS app bundle was produced by tauri-build");
      run("sudo", ["ditto", app, join("/Applications", basename(app))]);
      process.exit(0);
    }

    if (process.platform === "linux") {
      const deb = newestEntry(join(bundleRoot, "deb"), (path) => path.endsWith(".deb"));
      if (!deb) throw new Error("No Debian package was produced by tauri-build");
      run("sudo", ["apt-get", "install", "-y", deb]);
      process.exit(0);
    }

    throw new Error("Unsupported platform: " + process.platform);

# Backward-compatible alias for `install`.
alias tinstall := install

# --- Test ---

# Frontend Vitest suite.
test:
    npm run test

# Independent, locked builds: the helper must not pull a desktop build script.
[script("node")]
check-shared:
    const { execFileSync } = require("node:child_process");
    for (const name of ["prompthub-core", "prompthub-helper"]) {
      const args = ["--locked", "-p", name];
      const graph = execFileSync("cargo", ["tree", ...args, "--edges", "normal,build", "--prefix", "none", "--format", "{p}"], { encoding: "utf8" });
      const ui = graph.split(/\r?\n/).find(line => /^(tauri|wry|gpui|nsh|webview2|webkit2gtk)(-| |$)/.test(line));
      if (ui) throw new Error(name + " must build without a UI runtime: " + ui);
      execFileSync("cargo", ["build", ...args], { stdio: "inherit" });
    }

# Include standalone helper processes, core properties and legacy wire tests.
test-rust: check-shared
    cargo test --locked --workspace

# Standalone skill discovery, compatibility and write receipt handling.
test-skill:
    python -B -X utf8 -m unittest discover -s scripts/tests

# Skill installation recipe argument and failure handling.
test-skills-install:
    node --test scripts/skills-install.test.mjs

# Deterministic Trellis adapter, phase, and instruction regression tests.
test-harness:
    python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p "test_*.py"

# Check instruction imports and documented repository paths.
check-harness:
    python -B -X utf8 scripts/check-harness-contracts.py

# Run dashboard date regressions in three separate timezone processes.
test-timezones:
    node scripts/test-dashboard-timezones.mjs

# Static GitHub Actions validation; CI provisions actionlint 1.7.12.
check-workflows:
    actionlint

# --- Lint / Format (backend) ---

# Format Rust code in place.
fmt:
    cargo fmt --all

# Verify Rust formatting without writing (CI-friendly).
fmt-check:
    cargo fmt --all --check

# Lint Rust code; warnings fail the build.
clippy:
    cargo clippy --locked --workspace --all-targets -- -D warnings

# --- Opt-in Rust desktop (native/rust-toolchain.toml) ---

[working-directory: "native"]
native-graph:
    python -B -X utf8 release_graph.py

# The matching helper stays in the legacy-compatible workspace.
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

[working-directory: "native"]
native-run: native-build
    cargo run --locked --release

# --- CI ---

# Full deterministic gate; online audits run in separate security jobs.
ci: test-harness check-harness test-skill test-skills-install test-timezones build test fmt-check clippy test-rust
