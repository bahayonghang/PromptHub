import assert from "node:assert/strict";
import { createServer } from "node:net";
import test from "node:test";
import {
  DEV_PORT_ENV,
  FALLBACK_PORT_START,
  findTauriSubcommand,
  inspectTauriDevArgs,
  inspectViteArgs,
  parseDevUrlPort,
  parsePortNumber,
  prepareTauriArgs,
  prepareViteRun,
  probePort,
  replaceDevUrlPort,
  resolveDevPort,
} from "./dev-runner.mjs";

test("parsePortNumber validates TCP port bounds strictly", () => {
  assert.equal(parsePortNumber("5173"), 5173);
  assert.equal(parsePortNumber(" 15173 "), 15173);
  assert.equal(parsePortNumber("0"), null);
  assert.equal(parsePortNumber("65536"), null);
  assert.equal(parsePortNumber("5173abc"), null);
  assert.equal(parsePortNumber(""), null);
});

test("replaceDevUrlPort preserves URL formatting", () => {
  assert.equal(parseDevUrlPort("http://localhost:5173"), 5173);
  assert.equal(replaceDevUrlPort("http://localhost:5173", 15173), "http://localhost:15173");
  assert.equal(replaceDevUrlPort("http://localhost:5173/app", 15173), "http://localhost:15173/app");
});

test("resolveDevPort falls back from EACCES on preferred port to fallback range", async () => {
  const probed = [];
  const result = await resolveDevPort({
    preferredPort: 5173,
    fallbackStart: 15173,
    fallbackCount: 5,
    probe: async (port) => {
      probed.push(port);
      if (port === 5173) return { ok: false, code: "EACCES", message: "permission denied" };
      if (port === 15173) return { ok: false, code: "EADDRINUSE", message: "in use" };
      return { ok: true, port };
    },
  });

  assert.deepEqual(probed, [5173, 15173, 15174]);
  assert.equal(result.port, 15174);
  assert.equal(result.fallback, true);
  assert.equal(result.fallbackReason, "EACCES");
});

test("resolveDevPort falls back to OS ephemeral port when fallback range is exhausted", async () => {
  const result = await resolveDevPort({
    preferredPort: 5173,
    fallbackStart: 15173,
    fallbackCount: 2,
    probe: async (port) => {
      if (port === 0) return { ok: true, port: 44123 };
      return { ok: false, code: "EACCES", message: "reserved" };
    },
  });

  assert.equal(result.port, 44123);
  assert.equal(result.fallback, true);
  assert.equal(result.fallbackReason, "EACCES");
});

test("resolveDevPort rejects unavailable explicit PROMPTHUB_DEV_PORT instead of silently falling back", async () => {
  await assert.rejects(
    () =>
      resolveDevPort({
        preferredPort: 5173,
        explicitPort: "16000",
        probe: async () => ({ ok: false, code: "EACCES", message: "blocked" }),
      }),
    /PROMPTHUB_DEV_PORT=16000 is unavailable \(EACCES: blocked\)/,
  );
});

test("probePort checks loopback hosts sequentially and tolerates disabled IPv6", async () => {
  const calls = [];
  const res = await probePort(15173, {
    probeHost: async (port, host) => {
      calls.push([port, host]);
      if (host === "::1") return { ok: false, code: "EAFNOSUPPORT", message: "no ipv6" };
      return { ok: true, port };
    },
  });

  assert.deepEqual(res, { ok: true, port: 15173 });
  assert.deepEqual(calls, [
    [15173, "localhost"],
    [15173, "127.0.0.1"],
    [15173, "::1"],
  ]);
});

test("probePort detects a real occupied loopback port via EADDRINUSE", async () => {
  const blocker = createServer();
  await new Promise((resolvePromise) => blocker.listen({ host: "127.0.0.1", port: 0 }, resolvePromise));
  const { port: occupiedPort } = blocker.address();

  try {
    const blocked = await probePort(occupiedPort);
    assert.equal(blocked.ok, false);
    assert.equal(blocked.code, "EADDRINUSE");

    const resolved = await resolveDevPort({
      preferredPort: occupiedPort,
      fallbackStart: FALLBACK_PORT_START,
    });
    assert.notEqual(resolved.port, occupiedPort);
    assert.equal(resolved.fallback, true);
    assert.equal(resolved.fallbackReason, "EADDRINUSE");
  } finally {
    await new Promise((resolvePromise) => blocker.close(resolvePromise));
  }
});

test("findTauriSubcommand handles verbose flags and help/separator boundaries", () => {
  assert.deepEqual(findTauriSubcommand(["dev", "--release"]), { name: "dev", index: 0 });
  assert.deepEqual(findTauriSubcommand(["-vv", "dev"]), { name: "dev", index: 1 });
  assert.deepEqual(findTauriSubcommand(["build"]), { name: "build", index: 0 });
  assert.equal(findTauriSubcommand(["--help"]), null);
  assert.equal(findTauriSubcommand(["--", "dev"]), null);
});

test("prepareTauriArgs injects --config and PROMPTHUB_DEV_PORT only when dev port changes", async () => {
  const unchanged = await prepareTauriArgs(["dev", "--release"], {
    env: {},
    probe: async (port) => ({ ok: true, port }),
  });
  assert.deepEqual(unchanged.args, ["dev", "--release"]);
  assert.deepEqual(unchanged.envPatch, { [DEV_PORT_ENV]: "5173" });
  assert.equal(unchanged.notice, null);

  const fallback = await prepareTauriArgs(["dev", "--release", "--", "--help"], {
    env: {},
    probe: async (port) =>
      port === 5173 ? { ok: false, code: "EACCES", message: "denied" } : { ok: true, port },
  });
  assert.deepEqual(fallback.args, [
    "dev",
    "--config",
    JSON.stringify({ build: { devUrl: "http://localhost:15173" } }),
    "--release",
    "--",
    "--help",
  ]);
  assert.deepEqual(fallback.envPatch, { [DEV_PORT_ENV]: "15173" });
  assert.match(fallback.notice, /Port 5173 unavailable \(EACCES\); using http:\/\/localhost:15173/);
});

test("prepareTauriArgs leaves non-dev commands, dev --help, and user devUrl overrides untouched", async () => {
  let probeCalled = false;
  const probe = async (port) => {
    probeCalled = true;
    return { ok: true, port };
  };

  const buildRes = await prepareTauriArgs(["build"], { env: {}, probe });
  assert.deepEqual(buildRes.args, ["build"]);
  assert.deepEqual(buildRes.envPatch, {});

  const helpRes = await prepareTauriArgs(["dev", "--help"], { env: {}, probe });
  assert.deepEqual(helpRes.args, ["dev", "--help"]);

  const customCfg = JSON.stringify({ build: { devUrl: "http://localhost:19000" } });
  const customRes = await prepareTauriArgs(["dev", "--config", customCfg], { env: {}, probe });
  assert.deepEqual(customRes.args, ["dev", "--config", customCfg]);
  assert.deepEqual(customRes.envPatch, { [DEV_PORT_ENV]: "19000" });
  assert.equal(probeCalled, false);
});

test("inspectTauriDevArgs keeps unrelated --config overrides eligible for port fallback", () => {
  const inspection = inspectTauriDevArgs(
    ["dev", "-c", JSON.stringify({ productName: "Custom" }), "--", "--help"],
    0,
  );
  assert.equal(inspection.hasHelpOrVersion, false);
  assert.equal(inspection.userDevUrlOverridden, false);
});

test("prepareViteRun falls back standalone, honors PROMPTHUB_DEV_PORT, and warns inside raw tauri dev", async () => {
  assert.deepEqual(inspectViteArgs(["--port", "3000"]), {
    hasHelpOrVersion: false,
    hasExplicitPort: true,
    host: undefined,
  });

  const standalone = await prepareViteRun([], {
    env: {},
    probe: async (port) =>
      port === 5173 ? { ok: false, code: "EACCES", message: "denied" } : { ok: true, port },
  });
  assert.deepEqual(standalone.envPatch, { [DEV_PORT_ENV]: "15173" });
  assert.match(standalone.notice, /15173/);

  const alreadySet = await prepareViteRun([], {
    env: { [DEV_PORT_ENV]: "15173" },
    probe: async () => {
      throw new Error("should not re-probe when PROMPTHUB_DEV_PORT is already set");
    },
  });
  assert.deepEqual(alreadySet.envPatch, {});

  const rawTauri = await prepareViteRun([], {
    env: { TAURI_ENV_PLATFORM: "windows" },
    probe: async () => ({ ok: false, code: "EACCES", message: "denied" }),
  });
  assert.deepEqual(rawTauri.envPatch, {});
  assert.match(rawTauri.warning, /Run "npm run tauri dev" for automatic port fallback/);
});
