// Dev launcher for `npm run dev` and `npm run tauri`.
// Windows Hyper-V / WinNAT shifts the TCP dynamic port range to 1024-15000 and
// reserves random 100-port blocks across reboots, so any fixed port in that
// range (including 1420 and 5173) can fail with EACCES.
//
// This launcher prefers the port declared in src-tauri/tauri.conf.json (5173),
// probes loopback bindability before starting Vite/Tauri, and automatically
// falls back to an available port starting at 15173 (keeping Tauri's devUrl
// and Vite's server.port in lockstep via `--config` and PROMPTHUB_DEV_PORT).

import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { dirname, normalize, parse, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const DEFAULT_DEV_URL = "http://localhost:5173";
export const FALLBACK_PORT_START = 15173;
export const FALLBACK_PORT_COUNT = 100;
export const EPHEMERAL_FALLBACK_ATTEMPTS = 5;
export const DEV_PORT_ENV = "PROMPTHUB_DEV_PORT";

const RETRYABLE_PORT_ERRORS = new Set(["EACCES", "EADDRINUSE"]);
const IGNORABLE_IPV6_ERRORS = new Set(["EADDRNOTAVAIL", "EAFNOSUPPORT", "EINVAL"]);
const TAURI_DEV_VALUE_FLAGS = new Set([
  "-r",
  "--runner",
  "-t",
  "--target",
  "-c",
  "--config",
  "--additional-watch-folders",
  "--port",
]);

const ROOT_DIR = fileURLToPath(new URL("../", import.meta.url));

export function parsePortNumber(raw) {
  if (raw === undefined || raw === null) return null;
  const text = String(raw).trim();
  if (!/^\d+$/.test(text)) return null;
  const value = Number.parseInt(text, 10);
  return Number.isInteger(value) && value >= 1 && value <= 65535 ? value : null;
}

export function readDefaultDevUrl(rootDir = ROOT_DIR) {
  const confPath = resolve(rootDir, "src-tauri", "tauri.conf.json");
  try {
    const config = JSON.parse(readFileSync(confPath, "utf8"));
    const devUrl = config?.build?.devUrl;
    if (typeof devUrl === "string" && devUrl.trim()) {
      new URL(devUrl);
      return devUrl.trim();
    }
  } catch {
    // Fall back to the default dev URL if tauri.conf.json is unavailable.
  }
  return DEFAULT_DEV_URL;
}

export function parseDevUrlPort(devUrl) {
  const url = new URL(devUrl);
  if (url.port) {
    const parsed = parsePortNumber(url.port);
    if (parsed !== null) return parsed;
  }
  return url.protocol === "https:" ? 443 : 80;
}

export function replaceDevUrlPort(devUrl, port) {
  const original = String(devUrl).trim();
  const url = new URL(original);
  url.port = String(port);
  const hasExplicitPathOrQuery =
    url.pathname !== "/" || Boolean(url.search) || Boolean(url.hash) || original.endsWith("/");
  return hasExplicitPathOrQuery ? url.toString() : url.origin;
}

export function probePortOnHost(port, host) {
  return new Promise((resolvePromise) => {
    const server = createServer();
    server.unref();
    server.once("error", (err) => {
      resolvePromise({
        ok: false,
        code: err?.code || "UNKNOWN",
        message: err?.message || String(err),
      });
    });
    server.once("listening", () => {
      const address = server.address();
      const boundPort = typeof address === "object" && address ? address.port : port;
      server.close(() => {
        resolvePromise({ ok: true, port: boundPort });
      });
    });
    server.listen({ port, host, exclusive: true });
  });
}

export async function probePort(port, { host = undefined, probeHost = probePortOnHost } = {}) {
  if (host) {
    return probeHost(port, host);
  }

  // Probe sequentially so `localhost` and `127.0.0.1` never collide with each other.
  const localhostResult = await probeHost(port, "localhost");
  if (!localhostResult.ok) return localhostResult;

  const actualPort = localhostResult.port;
  const ipv4Result = await probeHost(actualPort, "127.0.0.1");
  if (!ipv4Result.ok) return ipv4Result;

  const ipv6Result = await probeHost(actualPort, "::1");
  if (!ipv6Result.ok && !IGNORABLE_IPV6_ERRORS.has(ipv6Result.code)) {
    return ipv6Result;
  }

  return { ok: true, port: actualPort };
}

export async function resolveDevPort({
  preferredPort = 5173,
  explicitPort = undefined,
  host = undefined,
  fallbackStart = FALLBACK_PORT_START,
  fallbackCount = FALLBACK_PORT_COUNT,
  ephemeralAttempts = EPHEMERAL_FALLBACK_ATTEMPTS,
  probe = probePort,
} = {}) {
  if (explicitPort !== undefined && explicitPort !== null && String(explicitPort).trim() !== "") {
    const parsed = parsePortNumber(explicitPort);
    if (parsed === null) {
      throw new Error(
        `Invalid ${DEV_PORT_ENV} value "${explicitPort}" (expected an integer between 1 and 65535).`,
      );
    }
    const check = await probe(parsed, { host });
    if (!check.ok) {
      throw new Error(
        `Configured ${DEV_PORT_ENV}=${parsed} is unavailable (${check.code}${check.message ? `: ${check.message}` : ""}).`,
      );
    }
    return {
      port: check.port,
      preferredPort,
      fallback: false,
      fallbackReason: null,
      explicit: true,
    };
  }

  const preferredCheck = await probe(preferredPort, { host });
  if (preferredCheck.ok) {
    return {
      port: preferredCheck.port,
      preferredPort,
      fallback: false,
      fallbackReason: null,
      explicit: false,
    };
  }

  if (!RETRYABLE_PORT_ERRORS.has(preferredCheck.code)) {
    throw new Error(
      `Failed to probe port ${preferredPort} (${preferredCheck.code}${preferredCheck.message ? `: ${preferredCheck.message}` : ""}).`,
    );
  }

  const fallbackReason = preferredCheck.code;
  for (let offset = 0; offset < fallbackCount; offset += 1) {
    const candidate = fallbackStart + offset;
    if (candidate === preferredPort || candidate > 65535) continue;
    const candidateCheck = await probe(candidate, { host });
    if (candidateCheck.ok) {
      return {
        port: candidateCheck.port,
        preferredPort,
        fallback: true,
        fallbackReason,
        explicit: false,
      };
    }
  }

  for (let attempt = 0; attempt < ephemeralAttempts; attempt += 1) {
    const ephemeralCheck = await probe(0, { host });
    if (ephemeralCheck.ok) {
      return {
        port: ephemeralCheck.port,
        preferredPort,
        fallback: true,
        fallbackReason,
        explicit: false,
      };
    }
  }

  throw new Error(
    `Port ${preferredPort} is unavailable (${fallbackReason}) and no fallback port could be bound.`,
  );
}

export function findTauriSubcommand(args) {
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (arg === "--") return null;
    if (arg === "-h" || arg === "--help" || arg === "-V" || arg === "--version") {
      return null;
    }
    if (arg === "--verbose" || /^-v+$/.test(arg)) continue;
    if (arg.startsWith("-")) continue;
    return { name: arg, index: i };
  }
  return null;
}

function readDevUrlFromConfigArg(value, { cwd, rootDir }) {
  const trimmed = value.trim();
  if (trimmed.startsWith("{")) {
    try {
      const parsed = JSON.parse(trimmed);
      if (typeof parsed?.build?.devUrl === "string" && parsed.build.devUrl.trim()) {
        return { overridden: true, devUrl: parsed.build.devUrl.trim() };
      }
      return { overridden: false, devUrl: null };
    } catch {
      return { overridden: /\bdevUrl\b/.test(trimmed), devUrl: null };
    }
  }

  const candidatePaths = [resolve(cwd, trimmed), resolve(rootDir, "src-tauri", trimmed)];
  for (const candidatePath of candidatePaths) {
    if (!existsSync(candidatePath)) continue;
    try {
      const content = readFileSync(candidatePath, "utf8");
      if (candidatePath.toLowerCase().endsWith(".json")) {
        const parsed = JSON.parse(content);
        if (typeof parsed?.build?.devUrl === "string" && parsed.build.devUrl.trim()) {
          return { overridden: true, devUrl: parsed.build.devUrl.trim() };
        }
        return { overridden: false, devUrl: null };
      }
      return { overridden: /\bdevUrl\b/.test(content), devUrl: null };
    } catch {
      return { overridden: true, devUrl: null };
    }
  }

  return { overridden: false, devUrl: null };
}

export function inspectTauriDevArgs(args, subcommandIndex, { cwd = process.cwd(), rootDir = ROOT_DIR } = {}) {
  const ddIndex = args.indexOf("--", subcommandIndex + 1);
  const endIndex = ddIndex === -1 ? args.length : ddIndex;

  let hasHelpOrVersion = false;
  let userDevUrlOverridden = false;
  let userDevUrl = null;

  for (let i = subcommandIndex + 1; i < endIndex; i += 1) {
    const arg = args[i];
    if (arg === "-h" || arg === "--help" || arg === "-V" || arg === "--version") {
      hasHelpOrVersion = true;
      continue;
    }

    if (arg === "-c" || arg === "--config") {
      const next = i + 1 < endIndex ? args[i + 1] : null;
      if (next !== null) {
        const info = readDevUrlFromConfigArg(next, { cwd, rootDir });
        if (info.overridden) {
          userDevUrlOverridden = true;
          userDevUrl = info.devUrl;
        }
        i += 1;
      }
      continue;
    }

    if (arg.startsWith("--config=") || arg.startsWith("-c=")) {
      const value = arg.slice(arg.indexOf("=") + 1);
      const info = readDevUrlFromConfigArg(value, { cwd, rootDir });
      if (info.overridden) {
        userDevUrlOverridden = true;
        userDevUrl = info.devUrl;
      }
      continue;
    }

    if (TAURI_DEV_VALUE_FLAGS.has(arg)) {
      i += 1;
      continue;
    }
  }

  return { hasHelpOrVersion, userDevUrlOverridden, userDevUrl };
}

export async function prepareTauriArgs(
  args,
  { rootDir = ROOT_DIR, cwd = process.cwd(), env = process.env, probe = probePort } = {},
) {
  const subcommand = findTauriSubcommand(args);
  if (!subcommand || subcommand.name !== "dev") {
    return { args, envPatch: {}, notice: null };
  }

  const inspection = inspectTauriDevArgs(args, subcommand.index, { cwd, rootDir });
  if (inspection.hasHelpOrVersion) {
    return { args, envPatch: {}, notice: null };
  }

  if (inspection.userDevUrlOverridden) {
    const envPatch = {};
    if (!env[DEV_PORT_ENV] && inspection.userDevUrl) {
      try {
        envPatch[DEV_PORT_ENV] = String(parseDevUrlPort(inspection.userDevUrl));
      } catch {
        // Leave PROMPTHUB_DEV_PORT unset if the overridden devUrl cannot be parsed.
      }
    }
    return { args, envPatch, notice: null };
  }

  const defaultDevUrl = readDefaultDevUrl(rootDir);
  const preferredPort = parseDevUrlPort(defaultDevUrl);
  const resolved = await resolveDevPort({
    preferredPort,
    explicitPort: env[DEV_PORT_ENV],
    host: env.TAURI_DEV_HOST,
    probe,
  });

  const envPatch = { [DEV_PORT_ENV]: String(resolved.port) };
  if (resolved.port === preferredPort) {
    return { args, envPatch, notice: null };
  }

  const devUrl = replaceDevUrlPort(defaultDevUrl, resolved.port);
  const configOverride = JSON.stringify({ build: { devUrl } });
  const updatedArgs = [
    ...args.slice(0, subcommand.index + 1),
    "--config",
    configOverride,
    ...args.slice(subcommand.index + 1),
  ];

  const notice = resolved.explicit
    ? `[prompthub-dev] Using ${DEV_PORT_ENV}=${resolved.port} (${devUrl}).`
    : `[prompthub-dev] Port ${preferredPort} unavailable (${resolved.fallbackReason}); using ${devUrl}.`;

  return { args: updatedArgs, envPatch, notice };
}

export function inspectViteArgs(args) {
  let hasHelpOrVersion = false;
  let hasExplicitPort = false;
  let host;

  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (arg === "--") break;
    if (arg === "-h" || arg === "--help" || arg === "-v" || arg === "--version") {
      hasHelpOrVersion = true;
    } else if (arg === "--port" || arg.startsWith("--port=")) {
      hasExplicitPort = true;
      if (arg === "--port") i += 1;
    } else if (arg === "--host") {
      const next = args[i + 1];
      if (next && !next.startsWith("-")) {
        host = next;
        i += 1;
      } else {
        host = "0.0.0.0";
      }
    } else if (arg.startsWith("--host=")) {
      const value = arg.slice("--host=".length);
      host = value && value !== "true" ? value : "0.0.0.0";
    }
  }

  return { hasHelpOrVersion, hasExplicitPort, host };
}

function isInsideRawTauriDev(env) {
  return Boolean(env.TAURI_ENV_PLATFORM || env.TAURI_ENV_ARCH || env.TAURI_ENV_DEBUG);
}

export async function prepareViteRun(
  args,
  { rootDir = ROOT_DIR, env = process.env, probe = probePort } = {},
) {
  const inspection = inspectViteArgs(args);
  if (inspection.hasHelpOrVersion || inspection.hasExplicitPort) {
    return { envPatch: {}, notice: null, warning: null };
  }

  if (env[DEV_PORT_ENV] !== undefined && String(env[DEV_PORT_ENV]).trim() !== "") {
    const parsed = parsePortNumber(env[DEV_PORT_ENV]);
    if (parsed === null) {
      throw new Error(
        `Invalid ${DEV_PORT_ENV} value "${env[DEV_PORT_ENV]}" (expected an integer between 1 and 65535).`,
      );
    }
    return { envPatch: {}, notice: null, warning: null };
  }

  const defaultDevUrl = readDefaultDevUrl(rootDir);
  const preferredPort = parseDevUrlPort(defaultDevUrl);
  const host = inspection.host || env.TAURI_DEV_HOST;

  if (isInsideRawTauriDev(env)) {
    const check = await probe(preferredPort, { host });
    const warning = check.ok
      ? null
      : `[prompthub-dev] Port ${preferredPort} is unavailable (${check.code}). Run "just dev" or "npm run tauri dev" for automatic port fallback.`;
    return { envPatch: {}, notice: null, warning };
  }

  const resolved = await resolveDevPort({
    preferredPort,
    host,
    probe,
  });

  const envPatch = { [DEV_PORT_ENV]: String(resolved.port) };
  const notice = resolved.fallback
    ? `[prompthub-dev] Port ${preferredPort} unavailable (${resolved.fallbackReason}); using ${replaceDevUrlPort(defaultDevUrl, resolved.port)}.`
    : null;

  return { envPatch, notice, warning: null };
}

function detectBinName(scriptPath) {
  const binStem = parse(process.execPath).name.toLowerCase();
  const managerStem = process.env.npm_execpath
    ? parse(process.env.npm_execpath).name.toLowerCase()
    : null;

  if (managerStem && process.env.npm_lifecycle_event) {
    const manager = managerStem === "npm-cli" ? "npm" : managerStem;
    return `${manager} run ${process.env.npm_lifecycle_event}`;
  }

  const scriptNormal = normalize(relative(process.cwd(), scriptPath));
  return `${binStem} ${scriptNormal}`;
}

async function runTauri(args) {
  const prepared = await prepareTauriArgs(args);
  Object.assign(process.env, prepared.envPatch);
  if (prepared.notice) {
    console.error(prepared.notice);
  }

  const require = createRequire(import.meta.url);
  const cli = require("@tauri-apps/cli");
  const binName = detectBinName(fileURLToPath(import.meta.url));
  await cli.run(prepared.args, binName).catch((err) => {
    if (typeof cli.logError === "function") {
      cli.logError(err.message);
    } else {
      console.error(err.message);
    }
    process.exit(1);
  });
}

async function runVite(args) {
  const prepared = await prepareViteRun(args);
  Object.assign(process.env, prepared.envPatch);
  if (prepared.warning) {
    console.error(prepared.warning);
  }
  if (prepared.notice) {
    console.error(prepared.notice);
  }

  const require = createRequire(import.meta.url);
  const vitePkgPath = require.resolve("vite/package.json");
  const vitePkg = JSON.parse(readFileSync(vitePkgPath, "utf8"));
  const viteBin = resolve(dirname(vitePkgPath), vitePkg.bin.vite);

  process.argv = [process.execPath, viteBin, ...args];
  await import(pathToFileURL(viteBin).href);
}

async function main() {
  const [mode, ...args] = process.argv.slice(2);
  if (mode === "tauri") {
    await runTauri(args);
    return;
  }
  if (mode === "vite") {
    await runVite(args);
    return;
  }
  console.error('Usage: node scripts/dev-runner.mjs <tauri|vite> [args...]');
  process.exit(1);
}

if (process.argv[1] && resolve(process.argv[1]) === resolve(fileURLToPath(import.meta.url))) {
  main().catch((err) => {
    console.error(`[prompthub-dev] ${err?.message || err}`);
    process.exit(1);
  });
}
