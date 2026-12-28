// A browser that is open, with ad150 at work in it, while the package is removed. deb.sh runs this:
//   CHROME=… PROFILE=… AD150=/opt/ad150 node open.mjs FOLDER
// It makes FOLDER/ready once a page has gone through ad150, and waits for FOLDER/gone.
import assert from "node:assert/strict";
import { existsSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { startChrome } from "../../spike/chrome.mjs";

const [folder] = process.argv.slice(2);
const chrome = await startChrome({ profile: join(homedir(), "profiles", process.env.PROFILE) });
const worker = await chrome.loadExtension(join(process.env.AD150, "extension"), "pfedeoecjpfjgopomffknlahalchkbdl");
await worker.evaluate(`new Promise((resolve) => {
  const check = async () => (await chrome.storage.session.get("status")).status?.state === "filtering" ? resolve() : setTimeout(check, 200);
  check();
})`);
const page = await chrome.openPage();
await page.send("Network.enable");
await page.send("Network.setCacheDisabled", { cacheDisabled: true });
const issuer = async () => {
  const reply = page.event("Network.responseReceived", ({ type }) => type === "Document");
  const outcome = await page.goto("https://example.com/");
  return outcome === "ok" ? (await reply).response.securityDetails.issuer : outcome;
};
assert.equal(await issuer(), "ad150 local root");
writeFileSync(join(folder, "ready"), "");
for (let tries = 0; !existsSync(join(folder, "gone")); tries++) {
  assert.ok(tries < 1200, "the package was not removed");
  await sleep(100);
}
const started = Date.now();
let seen;
// The pages of an open browser still come from connections that were made before, for a moment.
do seen = await issuer(); while (/^net::|ad150/.test(seen) && Date.now() - started < 30_000 && (await sleep(500), true));
console.log(`After removing: a page from ${seen}, ${Date.now() - started} ms later`);
assert.doesNotMatch(seen, /^net::|ad150/);
await chrome.close();
process.exit(0);
