#!/usr/bin/env node
// Renders the built frontend (frontend/dist) in a headless browser with a mocked Tauri IPC
// bridge and saves a screenshot of every page. Also reports page errors and console errors,
// so it doubles as a UI smoke test.
//
//   node scripts/ui-preview/preview.mjs [--out docs/screenshots] [--light]
//
// Requires: `npm ci --prefix frontend && npm run build --prefix frontend`, the `agent-browser`
// CLI (`npm install -g agent-browser && agent-browser install`) and Node 20+.
import { cp, mkdir, readFile, writeFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { execFile } from "node:child_process";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";


/** Runs one agent-browser command asynchronously (the static server lives in this process, so
 * the event loop must keep running while the browser talks to it). */
function browser(...a) {
  return new Promise((resolve, reject) => {
    execFile("agent-browser", a, { timeout: 90000, maxBuffer: 1 << 26 }, (err, stdout, stderr) => {
      const text = String(stdout) + String(stderr);
      if (err) return reject(new Error(text.trim() || `agent-browser ${a[0]} failed`));
      if (/^[✗]/m.test(text)) return reject(new Error(text.trim()));
      resolve(text.trim());
    });
  });
}

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const dist = join(root, "frontend/dist");
const previewDir = join(root, "frontend/.preview");
const args = process.argv.slice(2);
const out = resolve(args.includes("--out") ? args[args.indexOf("--out") + 1] : join(root, "docs/screenshots"));
const light = args.includes("--light");
const distDir = args.includes("--dist") ? resolve(args[args.indexOf("--dist") + 1]) : dist;
const width = 1380;
const height = 900;

const PAGES = [
  ["home", "Home"],
  ["drive", "My Drive"],
  ["photos", "My Drive"], // second pass: folder view
  ["recent", "Recent"],
  ["favorites", "Favorites"],
  ["transfers", "Transfers"],
  ["sync", "Sync"],
  ["devices", "Devices"],
  ["storage", "Storage Analytics"],
  ["settings", "Settings"],
  ["help", "Help & Diagnostics"],
];



try {
  await readFile(join(distDir, "index.html"));
} catch {
  console.error("frontend/dist/index.html missing: run `npm ci --prefix frontend && npm run build --prefix frontend` first");
  process.exit(2);
}

await rm(previewDir, { recursive: true, force: true });
await cp(distDir, previewDir, { recursive: true });
let html = await readFile(join(previewDir, "index.html"), "utf8");
html = html.replace("<title>", '<script src="/mock.js"></script>\n    <title>');
await writeFile(join(previewDir, "index.html"), html);
await cp(join(root, "scripts/ui-preview/mock.js"), join(previewDir, "mock.js"));
await mkdir(out, { recursive: true });

const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png" };
const server = createServer(async (req, res) => {
  try {
    const path = join(previewDir, req.url.split("?")[0] === "/" ? "/index.html" : req.url.split("?")[0]);
    const body = await readFile(path);
    res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" });
    res.end(body);
  } catch {
    res.writeHead(404);
    res.end("not found");
  }
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const url = `http://127.0.0.1:${server.address().port}/`;

let failed = false;
try {
  await browser("set", "viewport", String(width), String(height));
  await browser("open", url);
  await browser("wait", "--load", "networkidle");
  await browser("wait", "1200");
  if (light) {
    await browser("eval", "document.documentElement.dataset.theme='light'");
    await browser("wait", "300");
  }
  for (const [name, label] of PAGES) {
    if (name !== "home") {
      try {
        await browser("find", "text", label, "click");
      } catch {
        console.error(`! could not open page "${label}"`);
        failed = true;
        continue;
      }
      if (name === "photos") {
        try {
          await browser("find", "text", "Photos", "click");
        } catch {
          console.error("! could not open the Photos folder");
        }
      }
      await browser("wait", "700");
    }
    const file = join(out, `${name}${light ? "-light" : ""}.png`);
    await browser("screenshot", file);
    console.log("screenshot", file);
  }
  const errors = await browser("errors");
  if (errors) {
    console.error("page errors:\n" + errors);
    failed = true;
  }
  const warnings = (await browser("console")).split("\n").filter((l) => /\[preview\] unmocked|error|warn/i.test(l));
  if (warnings.length) console.error("console:\n" + warnings.join("\n"));
  const unmocked = warnings.filter((l) => l.includes("unmocked"));
  if (unmocked.length) failed = true;
} finally {
  try {
    await browser("close");
  } catch {}
  server.close();
}
console.log(failed ? "UI preview finished WITH problems" : "UI preview finished cleanly");
process.exit(failed ? 1 : 0);
