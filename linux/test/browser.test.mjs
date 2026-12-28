// What a real browser makes of ad150 as install.sh or the package leaves it. test.sh runs this in its
// container, for each browser: before installing, after, and once it has been removed. Needs the internet.
//   CHROME=/opt/google/chrome/chrome PROFILE=google-chrome PHASE=before|installed|removed node --test …
// AD150 is the folder that it is installed in, if not install.sh's.
//
// Nothing here tells the browser to accept a certificate. Two things differ from use by hand:
// the browser has no window, and the extension is loaded over DevTools, not in chrome://extensions.
// The browsers refuse DevTools on a profile in its usual place, so inside.sh keeps the profiles in
// ~/profiles, with links to them where install.sh and the browsers expect them.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { X509Certificate } from "node:crypto";
import { once } from "node:events";
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import https from "node:https";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { startChrome } from "../../spike/chrome.mjs";

const { PROFILE, PHASE } = process.env;
const id = "pfedeoecjpfjgopomffknlahalchkbdl";
const lib = process.env.AD150 ?? join(homedir(), ".local/lib/ad150");
const data = join(homedir(), ".local/share/ad150");
// What test.sh keeps of the certificate, to see whether a browser still accepts it afterwards.
const kept = join(homedir(), "kept");
const ours = /ad150 local root/;

let chrome, worker, page, impostor;

before(async () => {
  chrome = await startChrome({ profile: join(homedir(), "profiles", PROFILE) });
  if (PHASE === "installed") {
    worker = await chrome.loadExtension(join(lib, "extension"), id);
    // Waits for ad150 to answer, and for its lists.
    await worker.evaluate(`new Promise((resolve) => {
      const check = async () => (await chrome.storage.session.get("status")).status?.state === "filtering" ? resolve() : setTimeout(check, 200);
      check();
    })`);
  }
  page = await chrome.openPage();
  await page.send("Network.enable");
  // What it kept from an earlier phase would pass for this one's.
  await page.send("Network.setCacheDisabled", { cacheDisabled: true });
}, { timeout: 120_000 });
after(async () => {
  impostor?.close();
  await chrome?.close();
});

/** Goes to an address. Resolves to the browser's error or "ok", and whose certificate it was shown. */
async function visit(url) {
  const reply = page.event("Network.responseReceived", ({ type }) => type === "Document");
  const outcome = await page.goto(url);
  if (outcome !== "ok") return { outcome };
  const { response } = await reply;
  const { tableNames } = await page.send("Network.getCertificate", { origin: new URL(response.url).origin });
  const chain = tableNames.map((der) => new X509Certificate(Buffer.from(der, "base64")));
  return { outcome, status: response.status, security: response.securityState, issuer: chain[0].issuer.replaceAll("\n", ", "), chain };
}
const describeVisit = ({ outcome, status, security, issuer }) => `${outcome}, ${status}, ${security}, issued by ${issuer}`;

/** Whether the page can load a script. */
const loads = (url) => page.evaluate(`new Promise((resolve) => {
  const script = Object.assign(document.createElement("script"), { src: ${JSON.stringify(url)} });
  script.onload = () => resolve(true);
  script.onerror = () => resolve(false);
  document.head.append(script);
})`);
// Both from one host, so only the address inside the encryption tells them apart. It is a host that no
// network blocks by name, as that would pass for ad150's work.
const AD = "https://cdn.jsdelivr.net/npm/prebid-universal-creative@1.16.0/dist/creative.js";
const NOT_AD = "https://cdn.jsdelivr.net/npm/jquery@3.7.1/dist/jquery.min.js";

test("a site that ad150 may decrypt", { timeout: 60_000 }, async (t) => {
  const seen = await visit("https://example.com/");
  t.diagnostic(describeVisit(seen));
  assert.equal(seen.outcome, "ok");
  assert.equal(seen.security, "secure");
  if (PHASE !== "installed") return assert.doesNotMatch(seen.issuer, ours);
  assert.match(seen.issuer, ours);
  // Not just the same name: signed by the root made here.
  const root = new X509Certificate(readFileSync(join(data, "root.pem")));
  assert.ok(seen.chain[0].verify(root.publicKey));
});

test("an ad, and a script that is none", { timeout: 60_000 }, async (t) => {
  await visit("https://example.com/");
  const [ad, other] = [await loads(AD), await loads(NOT_AD)];
  t.diagnostic(`${AD} ${ad ? "loaded" : "did not load"}; ${NOT_AD} ${other ? "loaded" : "did not load"}`);
  assert.equal(other, true);
  assert.equal(ad, PHASE !== "installed");
  if (PHASE !== "installed") return;
  const popup = await chrome.openPage();
  await popup.goto(`chrome-extension://${id}/popup.html?site=example.com`);
  const note = await popup.evaluate(`new Promise((resolve) => {
    const check = () => "ready" in document.body.dataset ? resolve(document.getElementById("note").textContent) : setTimeout(check, 50);
    check();
  })`);
  t.diagnostic(`the extension's button says: ${note}`);
  assert.match(note, /^[1-9]\d* requests? blocked/);
});

test("a site that ad150 never decrypts", { timeout: 60_000 }, async (t) => {
  const seen = await visit("https://www.gov.uk/");
  t.diagnostic(describeVisit(seen));
  assert.equal(seen.outcome, "ok");
  assert.doesNotMatch(seen.issuer, ours);
});

test("sites with bad certificates are still turned away", { timeout: 900_000 }, async (t) => {
  for (const host of ["expired", "self-signed", "untrusted-root", "wrong.host"]) {
    let outcome;
    // That server is often too busy to answer, for a minute or so at a time.
    for (let tries = 0; tries < 15 && !/^net::ERR_CERT_/.test(outcome); tries++) {
      if (tries) await sleep(5000);
      ({ outcome } = await visit(`https://${host}.badssl.com/`));
    }
    t.diagnostic(`${host}: ${outcome}`);
    assert.match(outcome, /^net::ERR_CERT_/);
  }
});

test("a site with a certificate from ad150's root, without ad150", { timeout: 60_000, skip: PHASE === "before" }, async (t) => {
  const folder = mkdtempSync(join(tmpdir(), "impostor-"));
  const root = PHASE === "installed" ? data : kept;
  assert.ok(existsSync(join(root, "root-key.pem")));
  const openssl = (...args) => execFileSync("openssl", args, { cwd: folder, stdio: "ignore" });
  openssl("req", "-new", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-keyout", "key.pem", "-out", "site.csr", "-subj", "/CN=localhost");
  writeFileSync(join(folder, "ext"), "subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth");
  openssl("x509", "-req", "-in", "site.csr", "-CA", join(root, "root.pem"), "-CAkey", join(root, "root-key.pem"), "-CAcreateserial",
    "-CAserial", "serial", "-days", "7", "-extfile", "ext", "-out", "site.pem");
  const read = (name) => readFileSync(join(folder, name));
  impostor = https.createServer({ key: read("key.pem"), cert: read("site.pem") }, (_, response) => response.end("hello"));
  impostor.listen(0, "127.0.0.1");
  await once(impostor, "listening");
  const outcome = await page.goto(`https://localhost:${impostor.address().port}/`);
  t.diagnostic(outcome);
  assert.equal(outcome, PHASE === "installed" ? "ok" : "net::ERR_CERT_AUTHORITY_INVALID");
});
