// Tries the update check (app/src/releases.rs) against a copy of https://ad150.app on this computer, with
// `windows.json` as each upload would have it. Nothing goes to the real site. Needs openssl.
//   node tools/emulated-updates.mjs
import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import https from "node:https";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { promisify } from "node:util";

const app = resolve(import.meta.dirname, "../app");
const folder = mkdtempSync(join(tmpdir(), "ad150-updates-"));
const inFolder = (name) => join(folder, name);
const openssl = (...args) => execFileSync("openssl", args, { cwd: folder, stdio: "ignore" });

const uploaded = new Map();
const upload = (version) => uploaded.set("/windows.json", JSON.stringify({ version, download: `https://ad150.app/download/ad150-setup-${version}-x64.exe`, size: 4, sha256: "ab" }));
const heard = [];
let site;
try {
  // The app only speaks HTTPS, to a server whose certificate it has checked.
  openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-keyout", "root.key", "-out", "root.pem", "-days", "2", "-subj", "/CN=emulated", "-addext", "keyUsage=critical,keyCertSign");
  openssl("req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-keyout", "site.key", "-out", "site.csr", "-subj", "/CN=ad150.app");
  writeFileSync(inFolder("site.ext"), "subjectAltName=DNS:ad150.app\nextendedKeyUsage=serverAuth\n");
  openssl("x509", "-req", "-in", "site.csr", "-CA", "root.pem", "-CAkey", "root.key", "-CAcreateserial", "-days", "2", "-extfile", "site.ext", "-out", "site.pem");
  site = https.createServer({ key: readFileSync(inFolder("site.key")), cert: readFileSync(inFolder("site.pem")) }, ({ method, url, headers }, answer) => {
    heard.push({ method, url, headers });
    answer.statusCode = uploaded.has(url) ? 200 : 404;
    answer.end(uploaded.get(url));
  }).listen(0, "127.0.0.1");
  await once(site, "listening");

  const ask = async () => {
    const { stdout } = await promisify(execFile)("cargo", ["test", "--quiet", "--lib", "--", "--ignored", "--nocapture", "asks_an_emulated_site"], { cwd: app, env: { ...process.env, AD150_EMULATED: `127.0.0.1:${site.address().port}`, AD150_EMULATED_ROOT: inFolder("root.pem") } });
    return stdout.match(/^newer: (.*)$/m)[1];
  };

  assert.match(await ask(), /^Err\(.*404/, "nothing uploaded yet");
  upload("0.0.1");
  assert.equal(await ask(), "Ok(None)", "older than this one");
  upload("99.0.0");
  assert.equal(await ask(), 'Ok(Some("99.0.0"))');
  uploaded.set("/windows.json", "<!doctype html>");
  assert.match(await ask(), /^Err\(/, "a page in its place");
  uploaded.clear();
  assert.match(await ask(), /^Err\(.*404/, "it was withdrawn");

  for (const { method, url, headers } of heard) {
    assert.deepEqual([method, url], ["GET", "/windows.json"]);
    assert.deepEqual(Object.keys(headers).sort(), ["connection", "host", "user-agent"]);
    assert.equal(headers["user-agent"], "ad150");
  }
  console.log(`all as it should be, in ${heard.length} requests`);
} finally {
  site?.close();
  rmSync(folder, { recursive: true, force: true });
}
