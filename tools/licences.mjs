// Writes the notices that other people's code in the apps asks for: Licences.txt, with the
// licences in full, and Credits.html, which macOS shows under About.
//   node tools/licences.mjs FOLDER              the Mac app
//   node tools/licences.mjs FOLDER --lite       ad150 Lite
//   node tools/licences.mjs FOLDER --linux      the programs for Linux: other libraries, and no Credits.html
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const [folder, edition] = process.argv.slice(2);
const [lite, linux] = [edition === "--lite", edition === "--linux"];
const root = resolve(import.meta.dirname, "..");
const { packages, resolve: tree } = JSON.parse(execFileSync("cargo", ["metadata", "--locked", "--format-version", "1",
  "--filter-platform", linux ? "x86_64-unknown-linux-gnu" : "aarch64-apple-darwin", ...(lite ? ["--no-default-features"] : [])], { cwd: join(root, "app"), maxBuffer: 1e9, stdio: ["ignore", "pipe", "inherit"] }));
const nodes = new Map(tree.nodes.map((node) => [node.id, node]));
const used = new Set();
const use = (id) => {
  if (used.has(id)) return;
  used.add(id);
  // Not what only tests or the build itself need.
  for (const { pkg, dep_kinds } of nodes.get(id).deps) if (dep_kinds.some(({ kind }) => kind === null)) use(pkg);
};
use(tree.root);
used.delete(tree.root);

const texts = new Map();
const add = (text, name) => texts.set(text, [...(texts.get(text) ?? []), name]);
for (const { id, name, version, license, repository, manifest_path } of packages) {
  if (!used.has(id)) continue;
  const home = dirname(manifest_path);
  const files = readdirSync(home).filter((file) => /^(un)?licen[cs]e|^copying|^notice/i.test(file)).sort();
  const title = `${name} ${version} (${license}), ${repository ?? `https://crates.io/crates/${name}`}`;
  if (!files.length) add(`Under ${license}. The source is at https://crates.io/crates/${name}/${version}.`, title);
  for (const file of files) add(readFileSync(join(home, file), "utf8").trim(), title);
}
add(readFileSync(join(root, "vendor/consent-o-matic/LICENSE"), "utf8").trim(), "Consent-O-Matic, https://github.com/cavi-au/Consent-O-Matic");
if (!lite) {
  add(readFileSync(join(root, "extension/LICENSE"), "utf8").trim(), "uBlock Origin's script library, https://github.com/gorhill/uBlock");
  add(readFileSync(join(root, "app/data/chrome-pins.LICENSE"), "utf8").trim(), "Chromium's list of pinned keys, https://chromium.googlesource.com/chromium/src");
}

const line = "=".repeat(80);
writeFileSync(join(folder, "Licences.txt"), `${lite ? "ad150 Lite is under the MIT licence" : "ad150's own code is under the MIT licence. With uBlock Origin's scripts, the app as a whole is under the GPLv3"}. The source is at https://github.com/mgscox/ad150.
It contains the code below, by others. None of it was changed. What is under the MPL-2.0 can be had
as source from the address beside it.

${[...texts].map(([text, names]) => `${line}\n${names.join("\n")}\n${line}\n\n${text}\n`).join("\n")}`);
if (!linux) writeFileSync(join(folder, "Credits.html"), `<meta charset="utf-8"><style>body { font: 11px -apple-system; text-align: center; }</style>
<p><a href="https://github.com/mgscox/ad150">Open source</a>, under the ${lite ? "MIT licence" : "GPLv3"}. Blocks with adblock-rust, by Brave, and
answers cookie banners with Consent-O-Matic, by Aarhus University.${lite ? "" : " Has uBlock Origin’s page scripts."}</p>
<p>All licences are in Licences.txt, inside the app.</p>
`);
