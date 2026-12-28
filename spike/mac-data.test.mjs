// The lists that the Mac app's network extension carries.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";

const PINS = "/System/Library/Security/Certificates.bundle/Contents/Resources/CertificatePinning.plist";

test("leaves alone the sites where macOS accepts only Apple's certificates", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "mac-data-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  execFileSync(process.execPath, [resolve(import.meta.dirname, "../mac/data.mjs"), dir, dir]);
  const list = JSON.parse(readFileSync(join(dir, "never-decrypt.json"), "utf8"));
  const covered = (host) => list.some((site) => host === site || host.endsWith(`.${site}`));

  for (const host of ["appstoreconnect.apple.com", "idmsa.apple.com", "www.apple.com", "secure.chase.com"]) assert(covered(host), host);
  for (const host of ["example.com", "notapple.com", "www.shazam.com"]) assert(!covered(host), host);

  const pinned = execFileSync("plutil", ["-p", PINS], { encoding: "utf8", maxBuffer: 1e8 });
  const domains = new Set([...pinned.matchAll(/"suffix" => "([^"]+)"/g)].map(([, domain]) => domain));
  assert(domains.has("apple.com"));
  // Where only some of a domain's hosts are pinned, the list may name just those.
  for (const domain of domains) assert(covered(domain) || list.some((site) => site.endsWith(`.${domain}`)), domain);
});
