// Fails unless the version is identical in the workspace manifest, the Tauri manifest source
// (frontend/package.json) and the Inno Setup include template.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const pkg = JSON.parse(readFileSync(join(root, "frontend/package.json"), "utf8")).version;
const cargo = readFileSync(join(root, "Cargo.toml"), "utf8").match(/^version\s*=\s*"([^"]+)"/m)?.[1];
const iss = readFileSync(join(root, "installer/version.iss"), "utf8").match(/#define\s+FallbackVersion\s+"([^"]+)"/)?.[1];
const versions = { "frontend/package.json": pkg, "Cargo.toml": cargo, "installer/version.iss": iss };
const unique = new Set(Object.values(versions));
if (unique.size !== 1) {
  console.error("Version mismatch:", versions);
  process.exit(1);
}
if (!/^\d+\.\d+\.\d+$/.test(pkg)) {
  console.error("Version must be plain SemVer (X.Y.Z):", pkg);
  process.exit(1);
}
console.log("Version consistent:", pkg);
