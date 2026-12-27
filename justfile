# PromptHub Desktop task runner.
# Run `just` (or `just --list`) to see all recipes.
# GPUI desktop recipes live in native.just. Frontend and fallback checks stay separate.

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

import 'native.just'

# Frontend-only Vite server on http://localhost:5173.
frontend:
    npm run dev

# --- Build ---

# Legacy frontend only: TypeScript checks and Vite production build.
frontend-build:
    npm run build

# --- Test ---

# Legacy frontend Vitest suite.
frontend-test:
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
    python -B -X utf8 scripts/check-fallback-release.py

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

# Project a clean, committed source snapshot into a new external directory.
native-standalone output:
    python -B -X utf8 migration/native/standalone.py "{{output}}"

# --- CI ---

# Keep the React and Tauri fallback checks independent of the GPUI gate.
legacy-ci: test-harness check-harness test-skill test-skills-install test-timezones frontend-build frontend-test fmt-check clippy test-rust
