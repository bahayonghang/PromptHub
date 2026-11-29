// Tauri's beforeBundleCommand. Cargo reports the executable path, including
// custom target directories and profiles. The bundler strips the triple suffix.
import { execFileSync, spawn } from "node:child_process";
import { copyFile, mkdir } from "node:fs/promises";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (\S+)/m)[1];
const target = process.env.TAURI_ENV_TARGET_TRIPLE || host;
const output = join(root, "src-tauri", "target", "sidecars");
const destination = join(output, "prompthub-helper-" + target + (target.includes("-windows-") ? ".exe" : ""));

async function build(triple) {
  const args = [
    "build", "--locked", "--manifest-path", "src-tauri/Cargo.toml",
    "--bin", "prompthub-helper", "--features", "helper-bin", "--message-format=json-render-diagnostics",
  ];
  if (process.env.TAURI_ENV_DEBUG !== "true") args.push("--release");
  if (triple !== host || process.env.CARGO_BUILD_TARGET) args.push("--target", triple);
  const child = spawn("cargo", args, { cwd: root, stdio: ["ignore", "pipe", "inherit"] });
  let executable;
  const lines = createInterface({ input: child.stdout });
  lines.on("line", (line) => {
    const artifact = JSON.parse(line);
    if (artifact.reason === "compiler-artifact" && artifact.target.name === "prompthub-helper") {
      executable = artifact.executable;
    }
  });
  await new Promise((resolve, reject) => {
    child.once("error", reject);
    child.once("close", (code) => code === 0 ? resolve() : reject(new Error("Cargo helper build failed.")));
  });
  if (!executable) throw new Error("Cargo did not report the helper executable.");
  return executable;
}

await mkdir(output, { recursive: true });
if (target === "universal-apple-darwin") {
  const intel = await build("x86_64-apple-darwin");
  const arm = await build("aarch64-apple-darwin");
  execFileSync("lipo", ["-create", intel, arm, "-output", destination]);
} else {
  await copyFile(await build(target), destination);
}
