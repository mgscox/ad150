// Loads real sites in Safari's engine with the built extension. Safari and the Mac's
// settings are not touched.
//   (cd app && cargo build --release --example safari_trial)
//   node spike/safari/run.mjs plain|ad150 SITE...
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { lists } from "../block-rate/lists.mjs";

process.env.AD150_BUILD ??= "release";
const { makeRoot, prepare, startBrowser, startProxy } = await import("./harness.mjs");
const [mode, ...sites] = process.argv.slice(2);
const dir = mkdtempSync(join(tmpdir(), "ad150-sites-"));
process.once("exit", () => rmSync(dir, { recursive: true, force: true }));
makeRoot(dir, 2);
const browser = await startBrowser(prepare(), dir, mode === "ad150" && dir);
const proxy = mode === "ad150" ? await startProxy(dir, ["--app-of", String(browser.pid), ...lists]) : { log: [] };
if (proxy.port) browser.use(proxy.port);

const within = (ms, promise) => Promise.race([promise, new Promise((resolve) => setTimeout(resolve, ms))]);
for (const site of sites) {
  const from = proxy.log.length;
  const began = performance.now();
  const loading = browser.go(`https://${site}/`);
  const result = await within(12_000, loading);
  const took = Math.round(performance.now() - began);
  if (!result) console.log(mode, site, "still loading after 12 s");
  if (!result) break; // Its answer would be mistaken for the next site's.
  await within(2500, new Promise(() => {})); // Ads arrive after the page does.
  const seen = await browser.run(`return document.body.innerText.length + " letters | " + document.title.slice(0, 40)`);
  const count = (action) => proxy.log.slice(from).filter((entry) => entry.action === action).length;
  console.log(mode.padEnd(6), site.padEnd(22), result.event, `${took} ms`, ...["forwarded", "blocked", "decrypted", "tunnelled"].map((action) => `${action} ${count(action)}`), "|", seen);
}
process.exit(0);
