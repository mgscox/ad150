// ad150 Lite in Safari's engine: its own Rust code, extension and rules, with no proxy.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { before, describe, test } from "node:test";
import { runInPage } from "../../mac/Extensions/Safari/lite/page-scripts.js";
import { pages as banners } from "../cookie-banner-pages.mjs";
import { prepare, startBrowser } from "../safari/harness.mjs";
import { createWorld } from "../world.mjs";

const here = import.meta.dirname;
const root = resolve(here, "../..");

const rules = `||ads.test^
@@allowed-by-exception$xhr
one.test##.promo
one.test##+js(set-constant, late.flag, true)
one.test##+js(set, evil, alert)
one.test##+js(prevent-fetch, /blocked-by-script/, emptyObj)
one.test##+js(no-xhr-if, method:POST url:/xhr/)
one.test##+js(nostif, detector)
one.test##+js(json-prune, ads.list, ads)
one.test##+js(ra, onclick, #link)
one.test##+js(aeld, click, popup)
one.test##+js(nowoif, pop)
one.test##+js(set-cookie, seen, yes)
one.test##+js(set-cookie, bad, anything I like)
one.test##+js(set-local-storage-item, seen, true)
one.test##+js(remove-cookie, /^track/)
one.test##+js(rmnt, script, /never here/)
one.test##+js(aopr, detectBlocker.run)
one.test##+js(trusted-rpnt, p, news, changed)`;
const pages = {
  ...banners,
  "/page": { body: `<p id="promo" class="promo">ad</p><p id="news">news</p><a id="link" onclick="x()">link</a>` },
};

describe("ad150 Lite", { timeout: 60_000 }, () => {
  let parts, stand;
  before(() => {
    parts = prepare({ lite: true });
    stand = join(parts.browser, "../stand");
    execFileSync("cargo", ["rustc", "--locked", "--release", "--lib", "--crate-type", "staticlib", "--no-default-features", "--target-dir", "target/lite"], { cwd: join(root, "app"), stdio: ["ignore", "ignore", "inherit"] });
    execFileSync("clang", [join(here, "stand.c"), "-mmacosx-version-min=26.0", "-I", join(root, "mac/Sources/CAd150/include"), join(root, "app/target/lite/release/libad150.a"),
      "-framework", "Security", "-framework", "CoreFoundation", "-framework", "SystemConfiguration", "-o", stand], { stdio: "inherit" });
  });

  const inWorld = (run) => async (t) => {
    const world = await createWorld({ app: false, chrome: false, rules, pages });
    t.after(world.destroy);
    const child = spawn(stand, [world.dir], { stdio: ["pipe", "pipe", "inherit"] });
    t.after(() => child.kill("SIGKILL"));
    const heard = [];
    const lines = createInterface({ input: child.stdout }).on("line", (line) => {
      const said = JSON.parse(line);
      if (["started", "status"].includes(said.event)) heard.shift()?.(said);
    });
    const next = () => new Promise((resolve, reject) => (heard.push(resolve), lines.once("close", () => reject(new Error("the stand-in stopped")))));
    assert.equal((await next()).event, "started");
    const report = () => (child.stdin.write("\n"), next());
    // Names that only this test knows: everything goes through a plain relay to the test site.
    const relay = await startRelay(t, world.resolveArgs);
    const browser = await startBrowser(parts, world.dir, world.dir, { root: "site-ca.pem" });
    t.after(browser.close);
    browser.use(relay);
    const go = async (path = "page") => assert.equal((await browser.go(world.url("one.test") + path)).event, "loaded");
    await go();
    await run({ ...world, browser, report, go });
  };

  // No network: every list is there and fresh, but for one with an address that nobody answers.
  test("goes by the user's choice of lists", async (t) => {
    const dir = mkdtempSync(join(tmpdir(), "ad150-choice-"));
    t.after(() => rmSync(dir, { recursive: true }));
    mkdirSync(join(dir, "lists"));
    const put = (name, text) => writeFileSync(join(dir, "lists", `${name}.txt`), text);
    const included = readFileSync(join(root, "app/src/lists.rs"), "utf8").matchAll(/source\(\s*"([^"]+)"/g);
    for (const [, name] of included) put(name, name === "peter-lowe" ? `127.0.0.1 ${name}.test` : `||${name}.test^`);
    const child = spawn(stand, [dir], { stdio: ["pipe", "pipe", "inherit"] });
    t.after(() => child.kill("SIGKILL"));
    const events = [];
    createInterface({ input: child.stdout }).on("line", (line) => events.push(JSON.parse(line)));
    const choose = (choices) => (writeFileSync(join(dir, "lists.json"), JSON.stringify(choices)), child.stdin.write("lists\n"));
    const blocked = () => readFileSync(join(dir, "extension-rules.jsonl"), "utf8");
    const becomes = async (condition, what) => {
      for (let tries = 0; tries < 100; tries++) {
        if (condition()) return;
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
      assert.fail(what);
    };
    const has = (name) => blocked().includes(`"${name}.test"`);
    await becomes(() => events.some(({ event }) => event === "started") && has("easylist") && has("peter-lowe"), "all on at first");
    put("own-file", "0.0.0.0 mine.test");
    const own = [{ id: "own-file", title: "x" }, { id: "own-url", title: "y", address: "https://127.0.0.1:1/list.txt" }];
    choose({ off: ["easylist"], own });
    await becomes(() => !has("easylist") && has("mine") && has("peter-lowe"), "one off and one added");
    await becomes(() => events.some(({ event, list }) => event === "list not updated" && list === "own-url"), "tells of a list it cannot have");
    child.stdin.write("\n");
    await becomes(() => events.some(({ event, lists }) => event === "status" && lists.some(({ name, updated }) => name === "own-url" && updated === null)), "reports it");
    choose({ off: [], own: [] });
    await becomes(() => has("easylist") && !has("mine"), "back to the start");
    assert.ok(!readdirSync(join(dir, "lists")).includes("own-file.txt"));
  });

  test("carries nothing of uBlock Origin's", () => {
    const files = readdirSync(join(parts.appex, "Contents/Resources"), { recursive: true });
    assert.ok(files.includes("page-scripts.js"));
    assert.ok(!files.some((name) => /scriptlets|LICENSE/.test(name)), files.join());
    const manifest = JSON.parse(readFileSync(join(parts.appex, "Contents/Resources/manifest.json")));
    for (const { js } of manifest.content_scripts) for (const name of js) assert.ok(files.includes(name), name);
    const table = JSON.parse(readFileSync(join(root, "app/data/lite-scripts.json")));
    assert.deepEqual(table.map(({ name }) => name), runInPage(), "run tools/build-lite-scripts.mjs");
  });

  test("blocks with Safari's own rules, and hides what is left", inWorld(async ({ browser, url }) => {
    const loads = (address) => browser.run(`return fetch("${address}").then(({ ok }) => ok, () => false)`);
    for (let tries = 0; tries < 50 && await loads(url("ads.test")); tries++) await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(await loads(url("ads.test")), false);
    assert.equal(await loads(`${url("ads.test")}allowed-by-exception`), true);
    assert.equal(await loads(url("two.test")), true);
    await until(browser, `getComputedStyle(document.getElementById("promo")).display === "none"`);
    assert.ok(await browser.run(`return document.getElementById("news").offsetWidth > 0`));
  }));

  test("runs its own scripts in the page", inWorld(async ({ browser }) => {
    await until(browser, `document.cookie.includes("seen=yes")`);
    const is = async (code, expected, message = code) => assert.deepEqual(await browser.run(`return ${code}`), expected, message);
    await is(`(() => { window.late = { flag: false }; return late.flag; })()`, true);
    await is(`typeof window.evil`, "undefined");
    await is(`fetch("/blocked-by-script").then((r) => r.text())`, "{}");
    await is(`fetch("/another").then((r) => r.text())`, "hello from one.test");
    const xhr = (method) => `new Promise((done) => { const x = new XMLHttpRequest(); x.onload = () => done(x.responseText); x.open("${method}", "/xhr/"); x.send(); })`;
    await is(xhr("POST"), "");
    await is(xhr("GET"), "hello from one.test");
    await is(`new Promise((done) => { let ran = false; setTimeout(() => { ran = true; "detector"; }, 1); setTimeout(() => done(ran), 60); })`, false);
    await is(`JSON.parse('{"ads":{"list":[1],"kept":2}}')`, { ads: { kept: 2 } });
    await is(`document.getElementById("link").hasAttribute("onclick")`, false);
    await is(`(() => { let ran = 0; document.body.addEventListener("click", () => { ran++; "popup"; }); document.body.addEventListener("click", () => { ran += 10; }); document.body.click(); return ran; })()`, 10);
    await is(`window.open("https://two.test/pop") === null`, true);
    await is(`localStorage.getItem("seen")`, "true");
    await is(`document.cookie.includes("bad=")`, false);
    await is(`(() => { window.detectBlocker = { run: 1 }; try { return detectBlocker.run; } catch (error) { return error.name; } })()`, "ReferenceError");
    // Only lists that ad150 trusts may call this one, and the test's is not.
    await is(`document.getElementById("news").textContent`, "news");
    await is(`setTimeout.toString().includes("[native code]")`, true);
  }));

  test("counts the cookie banners it deals with, and does nothing while paused", inWorld(async ({ browser, report, go, dir }) => {
    assert.equal((await report()).banners, 0);
    await go("onetrust-refuse");
    for (let tries = 0; tries < 40 && (await report()).banners < 1; tries++) await new Promise((resolve) => setTimeout(resolve, 200));
    assert.equal((await report()).banners, 1);
    writeFileSync(join(dir, "paused"), "");
    await go("page");
    await new Promise((resolve) => setTimeout(resolve, 1000));
    assert.notEqual(await browser.run(`return getComputedStyle(document.getElementById("promo")).display`), "none");
  }));

  test("counts what it blocks, and stops while paused", inWorld(async ({ browser, report, url, go, dir }) => {
    const loads = (address) => browser.run(`return fetch("${address}").then(({ ok }) => ok, () => false)`);
    const becomes = async (condition, what) => {
      for (let tries = 0; tries < 60; tries++) {
        if (await condition()) return;
        await new Promise((resolve) => setTimeout(resolve, 150));
      }
      assert.fail(what);
    };
    await becomes(async () => !(await loads(url("ads.test"))), "blocks");
    await go(); // Counts what came before.
    let before;
    await becomes(async () => (await report()).blocked === before || ((before = (await report()).blocked), await new Promise((resolve) => setTimeout(resolve, 3500)), false), "settles");
    assert.ok(before > 0);
    assert.equal(await loads(`${url("ads.test")}allowed-by-exception`), true);
    assert.equal(await loads(url("two.test")), true);
    for (let count = 0; count < 25; count++) assert.equal(await loads(`${url("ads.test")}${count}`), false);
    await go();
    await becomes(async () => (await report()).blocked >= before + 25, "counts");
    await new Promise((resolve) => setTimeout(resolve, 500));
    assert.equal((await report()).blocked, before + 25);
    writeFileSync(join(dir, "paused"), "");
    await go();
    await becomes(() => loads(url("ads.test")), "stops while paused");
    rmSync(join(dir, "paused"));
    await go();
    await becomes(async () => !(await loads(url("ads.test"))), "blocks again");
  }));
});

async function until(browser, condition) {
  for (let tries = 0; tries < 50; tries++) {
    if (await browser.run(`return ${condition}`)) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  assert.fail(condition);
}

// Passes connections on as they are, to wherever the test's names live.
async function startRelay(t, resolveArgs) {
  const homes = new Map(resolveArgs.filter((arg) => arg !== "--resolve").map((arg) => arg.split("=").slice(0, 2)));
  const server = createServer((client) => client.on("error", () => {}).once("data", (data) => {
    const [, host] = /^CONNECT ([^:]+):/.exec(data) ?? [];
    if (!homes.has(host)) return client.destroy();
    const site = connect(homes.get(host).split(":")[1], "127.0.0.1", () => {
      client.write("HTTP/1.1 200 OK\r\n\r\n");
      client.pipe(site).pipe(client);
    }).on("error", () => client.destroy());
    client.on("close", () => site.destroy());
  })).listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => server.close());
  return server.address().port;
}
