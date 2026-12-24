// Rebuilds app/data/chrome-pins.json from Chromium's source:
//   node tools/update-chrome-pins.mjs
//
// Chromium's maintainers ask other projects to contact hstspreload@chromium.org
// before using this list. See docs/milestone-2-decryption.md.
import { createHash, createPublicKey, X509Certificate } from "node:crypto";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

const source = "https://chromium.googlesource.com/chromium/src/+/HEAD/";
const data = join(import.meta.dirname, "../app/data");

async function read(path) {
  const reply = await fetch(`${source}${path}?format=TEXT`);
  if (!reply.ok) throw new Error(`${path}: ${reply.status}`);
  return Buffer.from(await reply.text(), "base64").toString("utf8");
}

const [pins, json, licence] = await Promise.all([
  read("net/http/transport_security_state_static.pins"),
  read("net/http/transport_security_state_static_pins.json"),
  read("LICENSE"),
]);

const hashOfKey = (key) => createHash("sha256").update(key.export({ type: "spki", format: "der" })).digest("hex");
const keys = {};
let updated;
// Entries are a name line followed by a hash, a certificate or a public key.
const entry = /^([A-Za-z0-9_]+)\n(sha256\/\S+|\d+|-----BEGIN (CERTIFICATE|PUBLIC KEY)-----[^-]+-----END \3-----)/gm;
for (const [, name, value, kind] of pins.replace(/^#.*\n/gm, "").matchAll(entry)) {
  if (name === "PinsListTimestamp") updated = new Date(Number(value) * 1000).toISOString().slice(0, 10);
  else if (kind === "CERTIFICATE") keys[name] = hashOfKey(new X509Certificate(value).publicKey);
  else if (kind) keys[name] = hashOfKey(createPublicKey(value));
  else keys[name] = Buffer.from(value.slice("sha256/".length), "base64").toString("hex");
}

const { pinsets, entries } = JSON.parse(json.replace(/^\s*\/\/.*$/gm, ""));
const hashes = (names = []) => names.map((name) => keys[name] ?? (() => { throw new Error(`no key called ${name}`); })());
const sets = Object.fromEntries(pinsets.map((set) => [
  set.name, { expected: hashes(set.static_spki_hashes), refused: hashes(set.bad_static_spki_hashes) },
]));
const hosts = Object.fromEntries(entries.filter(({ pins }) => pins).map((host) => {
  if (!sets[host.pins]) throw new Error(`no pinset called ${host.pins}`);
  return [host.name, { set: host.pins, subdomains: host.include_subdomains === true }];
}));
if (!updated || Object.keys(hosts).length === 0) throw new Error("the format has changed");

writeFileSync(join(data, "chrome-pins.json"), `${JSON.stringify({ updated, sets, hosts }, null, 1)}\n`);
writeFileSync(join(data, "chrome-pins.LICENSE"), licence);
console.log(`${Object.keys(hosts).length} hosts, ${Object.keys(keys).length} keys, list dated ${updated}`);
