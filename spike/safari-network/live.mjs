// The switched-on extension, tried from Safari's engine on real sites.
// It needs mac/build/ad150.app to have been built with profiles, installed, turned on, and
// then opened again with a file named log-requests in the shared folder. That logs the sites
// every app on the Mac connects to, so remove it afterwards and open ad150 once more.
//   node spike/safari-network/live.mjs
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { prepare, startBrowser } from "../safari/harness.mjs";
import { plist } from "../safari/build.mjs";

const about = resolve(import.meta.dirname, "../../mac/build/ad150.app/Contents/Info.plist");
const group = execFileSync("plutil", ["-extract", "Ad150Group", "raw", about], { encoding: "utf8" }).trim();
const shared = join(homedir(), "Library/Group Containers", group, "blocker");
const file = (name) => readFileSync(join(shared, name), "utf8");
const log = () => file("blocker.log").split("\n").filter((line) => line.startsWith("{")).map((line) => JSON.parse(line));
const began = Date.now(), say = (...words) => console.log(((Date.now() - began) / 1000).toFixed(1), ...words);
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
setTimeout(() => (say("gave up"), process.exit(1)), 80_000);

const parts = prepare();
// Here because the sandboxed extension has to read a program to check its signature.
const browserFile = join(shared, "browser");
cpSync(parts.browser, browserFile);
process.once("exit", () => rmSync(browserFile, { force: true }));
const dir = join(parts.browser, "../live");
parts.browser = browserFile;
mkdirSync(dir);
writeFileSync(join(dir, "root.pem"), file("root.pem"));
// Lets the browser use the shared folder, as Safari's extension does.
writeFileSync(join(dir, "rights.plist"), plist({ "com.apple.security.application-groups": [group] }));
execFileSync("codesign", ["--force", "--sign", "Apple Development", "--entitlements", join(dir, "rights.plist"), browserFile], { stdio: "ignore" });

const visit = async (browser, address) => {
  const before = log().length;
  const { event, error } = await browser.go(address);
  await pause(300);
  const all = log().slice(before);
  for (const { app, pid, name, to } of all.filter(({ event, app }) => event === "offered" && /webkit|safari|browser/i.test(app)).slice(0, 5)) say("    offered", app, pid, name, to);
  const seen = all.filter(({ event }) => event === "connection" || event === "request");
  say(`  ${address}: ${event} ${error ?? ""}`, `ad150 saw ${seen.length}:`, [...new Set(seen.map(({ action, host, reason }) => `${action} ${host}${reason ? ` (${reason})` : ""}`))].slice(0, 6).join(", "));
};
const direct = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/_proxy$/i.test(name)));
const curl = (address) => {
  try { return execFileSync("/usr/bin/curl", ["-sk", "-m", "8", "-o", "/dev/null", "-w", "%{http_code}", address], { env: direct, encoding: "utf8" }); } catch ({ status }) { return `curl error ${status}`; }
};
const networking = () => execFileSync("pgrep", ["-f", "com.apple.WebKit.Networking"], { encoding: "utf8" }).trim().split("\n");

say("a program that is not a browser");
say("  a page:", curl("https://example.net/"), "decrypted:", log().some(({ host }) => host === "example.net"));

const others = networking();
say("a browser it knows");
const browser = await startBrowser(parts, dir, shared);
await visit(browser, "https://www.rust-lang.org/");
await pause(1500);
await visit(browser, "https://example.org/");
await visit(browser, "https://www.iana.org/domains");
await visit(browser, "https://cloudflare-quic.com/");
say("  protocol there:", await browser.run(`return performance.getEntriesByType("navigation")[0].nextHopProtocol`));
say("  ad host fetched:", await browser.run(`return fetch("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", { mode: "no-cors" }).then(({ type }) => type, (e) => String(e))`));
await pause(300);
say("  last seen:", (JSON.stringify(log().at(-1)) ?? "nothing").slice(0, 200));

// Only a process macOS lists as this browser's own: the user's Safari has one too.
const mine = networking().filter((pid) => !others.includes(pid));
const owner = String(log().findLast(({ app }) => app === "browser").pid);
const listed = execFileSync("launchctl", ["print", `pid/${owner}`], { encoding: "utf8" }).split("\n").filter((line) => line.includes("WebKit.Networking"));
const sure = mine.length === 1 && listed.some((line) => line.trim().split(/\s+/).includes(mine[0]));
if (sure) process.kill(Number(mine[0]), "SIGKILL");
say("its network process killed:", sure ? mine[0] : `no, cannot tell which it is: ${mine} ${listed}`);
await pause(500);
await visit(browser, "https://www.w3.org/");
await browser.close();
say("the browser opened again");
const again = await startBrowser(parts, dir, shared);
await visit(again, "https://www.ietf.org/");
say("the same browser, signed by someone else");
const stranger = join(shared, "stranger");
cpSync(browserFile, stranger);
process.once("exit", () => rmSync(stranger, { force: true }));
execFileSync("codesign", ["--force", "--sign", "-", "--identifier", "browser", stranger], { stdio: "ignore" });
const other = await startBrowser({ ...parts, browser: stranger }, dir);
await visit(other, "https://www.wikipedia.org/");
await visit(other, "https://cloudflare-quic.com/");
say("  protocol there:", await other.run(`return performance.getEntriesByType("navigation")[0].nextHopProtocol`));
await Promise.all([again.close(), other.close()]);
process.exit(0);
