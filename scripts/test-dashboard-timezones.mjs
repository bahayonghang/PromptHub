import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const vitest = fileURLToPath(new URL("../node_modules/vitest/vitest.mjs", import.meta.url));
const zones = ["UTC", "America/Chicago", "Asia/Shanghai"];
let failed = false;

for (const zone of zones) {
  console.log(`\nDashboard date regression: TZ=${zone}`);
  // Verify the child timezone before Vitest; unsupported zones must not skip cases.
  const env = { ...process.env, TZ: zone };
  const probe = spawnSync(
    process.execPath,
    ["-e", "process.stdout.write(Intl.DateTimeFormat().resolvedOptions().timeZone)"],
    { cwd: root, env, encoding: "utf8" },
  );
  if (probe.error || probe.status !== 0 || probe.stdout !== zone) {
    console.error(`Timezone selection failed: expected ${zone}, received ${probe.stdout}`);
    console.error(probe.error ?? probe.stderr);
    failed = true;
    continue;
  }
  const result = spawnSync(
    process.execPath,
    [vitest, "run", "src/features/dashboard/dates.test.ts"],
    { cwd: root, env, stdio: "inherit" },
  );
  if (result.error) console.error(result.error);
  if (result.error || result.status !== 0) failed = true;
}

process.exitCode = failed ? 1 : 0;
