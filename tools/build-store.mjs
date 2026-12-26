// Puts together the extension for the Chrome Web Store, which also comes with the Mac app:
//   node tools/build-store.mjs FOLDER [--keyed] [--zip]
// --keyed gives it the fixed ID that the Mac app knows, for adding it to Chrome by hand. The store
// gives it another, so an upload has no key. --zip also makes FOLDER.zip, to upload.
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const root = join(import.meta.dirname, "..");
const SHARED = ["answer-banners.js", "consent.js", "cookie-banners.js", "mac-app.js", "never-decrypt.js", "page-api.js", "popup.css", "sites.js"];
const OWN = ["background.js", "icons", "manifest.json", "page.js", "popup.html", "popup.js"];

export function buildStore(folder, { keyed = false } = {}) {
  mkdirSync(folder, { recursive: true });
  for (const name of [...SHARED, ...OWN]) rmSync(join(folder, name), { recursive: true, force: true });
  for (const name of SHARED) cpSync(join(root, "extension", name), join(folder, name));
  for (const name of OWN) cpSync(join(root, "store", name), join(folder, name), { recursive: true });
  if (!keyed) return;
  const read = (path) => JSON.parse(readFileSync(path, "utf8"));
  const { key } = read(join(root, "extension/manifest.json"));
  const file = join(folder, "manifest.json");
  writeFileSync(file, `${JSON.stringify({ ...read(file), key }, null, 2)}\n`);
}

if (import.meta.filename === process.argv[1]) {
  const [folder, ...options] = process.argv.slice(2);
  buildStore(folder, { keyed: options.includes("--keyed") });
  if (options.includes("--zip")) {
    const zip = `${resolve(folder)}.zip`;
    rmSync(zip, { force: true });
    execFileSync("zip", ["-qrX", zip, ...SHARED, ...OWN], { cwd: folder });
  }
}
