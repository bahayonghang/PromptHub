import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const justfile = readFileSync(new URL("../justfile", import.meta.url), "utf8").replaceAll("\r\n", "\n");
assert.equal(defaultAgentSignature(justfile), "", "default agent must be selected in the recipe body");
const recipeStart = justfile.indexOf('skills-install agents="" *args:\n');
assert.notEqual(recipeStart, -1, "skills-install recipe must allow an empty default agent");
const scriptStart = justfile.indexOf("\n", recipeStart) + 1;
const script = justfile.slice(scriptStart, justfile.indexOf("\n# --- Dev ---", scriptStart));

function runRecipe(args, failAt = 0) {
  const calls = [];
  let status = 0;
  const exit = Symbol("exit");
  const context = {
    console,
    process: {
      argv: ["node", "skills-install", ...args],
      env: {},
      platform: "linux",
      exit(value) {
        status = value;
        throw { exit };
      },
    },
    require(name) {
      assert.equal(name, "node:child_process");
      return {
        spawnSync(command, commandArgs) {
          calls.push({ command, args: Array.from(commandArgs) });
          return { status: calls.length === failAt ? 1 : 0 };
        },
      };
    },
  };

  try {
    vm.runInNewContext(script, context);
  } catch (error) {
    if (error?.exit !== exit) throw error;
  }
  return { commands: calls.map(({ args }) => args.slice(2)), status };
}

function defaultAgentSignature() {
  const match = justfile.match(/^skills-install agents="([^"]*)" \*args:/m);
  assert.ok(match, "skills-install must declare an agents positional argument");
  return match[1];
}

function commands(args, failAt) {
  return runRecipe(args, failAt).commands;
}

test("default installs locked skills and repository PromptHub into both targets", () => {
  assert.deepEqual(commands([]), [
    ["experimental_install", "-a", "universal", "claude-code"],
    ["install", "./skills/prompthub", "-a", "universal", "claude-code", "-y"],
  ]);
});

test("explicit agents override both default targets", () => {
  assert.deepEqual(commands(["windsurf,codex"]), [
    ["experimental_install", "-a", "windsurf", "codex"],
    ["install", "./skills/prompthub", "-a", "windsurf", "codex", "-y"],
  ]);
});

test("extra flags reach both installation steps", () => {
  assert.deepEqual(commands(["--dry-run", "--force"]), [
    ["experimental_install", "-a", "universal", "claude-code", "--dry-run", "--force"],
    ["install", "./skills/prompthub", "-a", "universal", "claude-code", "-y", "--dry-run", "--force"],
  ]);
});

test("help does not start an installation", () => {
  assert.deepEqual(commands(["--help"]), [["experimental_install", "--help"]]);
});

test("a failed locked-skill restore stops before local installation", () => {
  const result = runRecipe([], 1);
  assert.equal(result.status, 1);
  assert.deepEqual(result.commands, [["experimental_install", "-a", "universal", "claude-code"]]);
});

test("a failed local PromptHub install is reported as a failure", () => {
  const result = runRecipe([], 2);
  assert.equal(result.status, 1);
  assert.deepEqual(result.commands, [
    ["experimental_install", "-a", "universal", "claude-code"],
    ["install", "./skills/prompthub", "-a", "universal", "claude-code", "-y"],
  ]);
});
