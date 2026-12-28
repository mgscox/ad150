// The network extension's own code in Safari's engine, with a stand-in for macOS.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { before, describe, test } from "node:test";
import { connect as startTls } from "node:tls";
import { buildStore } from "../../tools/build-store.mjs";
import { startChrome } from "../chrome.mjs";
import { pages as banners } from "../cookie-banner-pages.mjs";
import { prepare, startBrowser } from "../safari/harness.mjs";
import { createWorld } from "../world.mjs";

const here = import.meta.dirname;
const root = resolve(here, "../..");

// Far more than any buffer on the way holds. The test site cancels requests once it has
// some 10 MB waiting on one connection, with or without ad150, so those at once are smaller.
const text = (kilobytes) => "0123456789abcdef".repeat(kilobytes * 64);
const pages = {
  ...banners,
  "/page": { body: `<p id="promo" class="promo">ad</p><p id="news">news</p>` },
  "/8192": { body: text(8192) },
  "/512": { body: text(512) },
};

describe("the network extension's relay", { timeout: 60_000 }, () => {
  let parts, stand;
  before(() => {
    parts = prepare();
    stand = join(parts.browser, "../stand");
    execFileSync("cargo", ["rustc", "--locked", "--release", "--lib", "--crate-type", "staticlib"], { cwd: join(root, "app"), stdio: ["ignore", "ignore", "inherit"] });
    const network = join(root, "mac/Extensions/Network");
    execFileSync("swiftc", ["-O", "-swift-version", "5", join(network, "Relay.swift"), join(here, "test/main.swift"), "-o", stand,
      "-import-objc-header", join(root, "mac/Sources/CAd150/include/ad150.h"), join(root, "app/target/release/libad150.a"),
      "-framework", "Security", "-framework", "CoreFoundation", "-framework", "SystemConfiguration"], { stdio: "inherit" });
  });

  const startStand = async (t, world, ...args) => {
    writeFileSync(join(world.dir, "hosts.txt"), (world.resolveArgs ?? []).filter((arg) => arg !== "--resolve").join("\n"));
    writeFileSync(join(world.dir, "log-requests"), "");
    const child = spawn(stand, [world.dir, ...args], { stdio: ["pipe", "pipe", "inherit"] });
    t.after(() => child.kill("SIGKILL"));
    const log = [], asked = [];
    const port = await new Promise((resolve, reject) => {
      child.once("exit", () => reject(new Error("the stand-in did not start")));
      createInterface({ input: child.stdout }).on("line", (line) => {
        const entry = JSON.parse(line);
        log.push(entry);
        if (entry.event === "listening") resolve(entry.port);
        if (["status", "chosen"].includes(entry.event)) asked.shift()?.(entry);
      });
    });
    const report = () => new Promise((resolve) => (asked.push(resolve), child.stdin.write("report\n")));
    const choose = (choice) => new Promise((resolve) => (asked.push(resolve), child.stdin.write(`choose ${JSON.stringify(choice)}\n`)));
    return { port, log, report, choose, child };
  };

  const inWorld = (run) => async (t) => {
    const world = await createWorld({ app: false, chrome: false, rules: "||ads.test^\none.test##.promo", http2: true, pages });
    t.after(world.destroy);
    const { port, log, report } = await startStand(t, world);
    const browser = await startBrowser(parts, world.dir, world.dir);
    t.after(browser.close);
    browser.use(port);
    assert.equal((await browser.go(`${world.url("one.test")}page`)).event, "loaded");
    await run({ ...world, browser, log, report });
  };

  test("decrypts, blocks and hides", inWorld(async ({ browser, log, url }) => {
    const loads = (address) => browser.run(`return fetch("${address}").then(({ ok }) => ok, () => false)`);
    assert.equal(await loads(url("ads.test")), false);
    assert.equal(await loads(`${url("one.test")}page`), true);
    assert.ok(log.some(({ url }) => url?.endsWith("/page")));
    await browser.run(`return new Promise((resolve) => new ResizeObserver(([{ contentRect }]) => contentRect.width === 0 && resolve(true)).observe(document.getElementById("promo")))`);
    assert.ok(await browser.run(`return document.getElementById("news").offsetWidth > 0`));
  }));

  test("counts the cookie banners it deals with, and not pages without one", inWorld(async ({ browser, report, url }) => {
    assert.equal((await report()).banners, 0);
    let expected = 0;
    // One refused by its button, one through its choices, and one hidden.
    for (const kind of ["onetrust-refuse", "sourcepoint", "onetrust-notice"]) {
      await browser.go(url("one.test") + kind);
      expected++;
      for (let tries = 0; tries < 40 && (await report()).banners < expected; tries++) await new Promise((resolve) => setTimeout(resolve, 200));
      assert.equal((await report()).banners, expected, kind);
    }
  }));

  test("hears from Chrome's extension, and from nobody else", async (t) => {
    const spare = createServer().listen(0, "127.0.0.1");
    await once(spare, "listening");
    const { port } = spare.address();
    spare.close();
    // Only what is not for the test sites goes to the stand-in, which is not up yet.
    const extension = mkdtempSync(join(tmpdir(), "ad150-store-"));
    t.after(() => rmSync(extension, { recursive: true, force: true }));
    buildStore(extension, { keyed: true });
    const world = await createWorld({ app: false, extension, pages, chromeArgs: [`--proxy-server=127.0.0.1:${port}`, "--proxy-bypass-list=*.test"] });
    t.after(world.destroy);
    // In a folder of its own, or Chrome's messaging host would find its socket.
    const dir = join(world.dir, "stand");
    mkdirSync(dir);
    for (const name of ["root.pem", "root-key.pem", "rules.txt"]) copyFileSync(join(world.dir, name), join(dir, name));
    const { report } = await startStand(t, { dir }, String(port));
    const until = async (condition) => {
      for (let tries = 0; tries < 50; tries++) {
        const heard = await report();
        if (condition(heard)) return heard;
        await new Promise((resolve) => setTimeout(resolve, 200));
      }
      assert.fail(JSON.stringify(await report()));
    };
    const choose = (on) => world.worker.evaluate(`chrome.storage.local.set({ rejectCookies: ${on} })`);
    // The extension says "Google Chrome" in Brave too, and the network extension knows better.
    const said = (on) => ({ extensions: [entry] }) => entry?.browser === "Brave" && entry.on === on;
    await choose(false);
    await until(said(false));
    await choose(true);
    await until(said(true));

    const tab = await world.chrome.openPage();
    await tab.load(`${world.url("one.test")}onetrust-refuse`);
    await until(({ banners }) => banners === 1);
    // A page cannot pass for the extension.
    await tab.evaluate(`fetch("https://192.0.2.150/", { method: "POST", mode: "no-cors", body: '{"ask":"handled"}' }).catch(() => {})`);
    assert.equal((await report()).banners, 1);
  });

  // As in the Mac app, but for macOS handing over the connections.
  test("blocks in Chrome without any extension, and puts scripts into pages if told to", async (t) => {
    const seen = "<script>window.seen = window.canRunAds</script>";
    for (const inPage of [undefined, {}]) {
      const world = await createWorld({ app: false, chrome: false, http2: true, pages: { "/seen": seen }, rules: "||ads.test^\none.test##+js(set, canRunAds, true)", inPage });
      t.after(world.destroy);
      const { port, log } = await startStand(t, world);
      const chrome = await startChrome({ profile: join(world.dir, "profile"), args: [...world.trustArgs, `--proxy-server=127.0.0.1:${port}`] });
      t.after(chrome.close);
      const tab = await chrome.openPage();
      assert.equal(await tab.load(`${world.url("one.test")}seen`), "ok");
      assert.equal(await tab.evaluate("window.seen"), inPage && true);
      const loads = (host) => tab.evaluate(`fetch("${world.url(host)}").then(({ ok }) => ok, () => false)`);
      assert.deepEqual([await loads("ads.test"), await loads("two.test")], [false, true]);
      assert.ok(log.some(({ host, action }) => host === "ads.test" && action === "blocked"));
    }
  });

  // With ad150's Safari extension on, whose scripts would run as well as the app's.
  test("runs each script once, and none on sites that the user takes off", async (t) => {
    // Each time that the script runs halves the wait.
    const waiting = `<script>window.seen = window.canRunAds; const start = performance.now();
      window.waited = new Promise((resolve) => setTimeout(() => resolve(performance.now() - start), 4000))</script>`;
    const body = `${waiting}<p id="promo" class="promo">ad</p><iframe id="frame"></iframe>`;
    const world = await createWorld({ app: false, chrome: false, http2: true, pages: { "/page": body }, inPage: {},
      rules: "one.test,two.test##+js(set, canRunAds, true)\none.test##+js(adjust-setTimeout, , *, 0.5)\none.test##.promo" });
    t.after(world.destroy);
    const { port, choose } = await startStand(t, world);
    const browser = await startBrowser(parts, world.dir, world.dir);
    t.after(browser.close);
    browser.use(port);
    const open = async (host) => assert.equal((await browser.go(`${world.url(host)}page`)).event, "loaded");
    const seen = () => browser.run(`return [window.seen === true, document.getElementById("frame").contentWindow.canRunAds === true]`);
    // The frame has no address of its own, so there it is the extension that runs them.
    const waited = () => browser.run(`const start = performance.now(), { contentWindow } = document.getElementById("frame");
      return Promise.all([window.waited, new Promise((resolve) => contentWindow.setTimeout(() => resolve(performance.now() - start), 4000))])`);

    await open("one.test");
    assert.deepEqual(await seen(), [true, true]);
    for (const time of await waited()) assert.ok(time > 1900 && time < 3900, `${time} ms`);

    // At once, without a new start, and from neither the app nor the extension. Hiding goes on.
    assert.equal((await choose({ on: true, off: ["one.test"] })).wrong, 0);
    await open("one.test");
    assert.deepEqual(await seen(), [false, false]);
    assert.ok((await waited()).every((time) => time > 3900));
    assert.equal(await browser.run(`return document.getElementById("promo").offsetWidth`), 0);
    await open("two.test");
    assert.deepEqual(await seen(), [true, true]);
    assert.equal((await choose({ on: false, off: [] })).wrong, 0);
    await open("two.test");
    assert.deepEqual(await seen(), [false, false]);
    assert.equal((await choose({ on: true, off: [] })).wrong, 0);
    // The browser kept this one from before, and shows it as it was until it is loaded again.
    await open("one.test");
    assert.deepEqual(await seen(), [false, false]);
    await open("one.test");
    assert.deepEqual(await seen(), [true, true]);
    assert.equal((await choose({ on: true })).wrong, 1);
  });

  test("carries large pages whole, many at once", inWorld(async ({ browser, url }) => {
    // Two sites, so that there are several connections as well as several requests.
    const whole = (count, kilobytes) => browser.run(`const wanted = "<!doctype html>" + "0123456789abcdef".repeat(${kilobytes * 64});
      return Promise.all(Array.from({ length: ${count} }, (_, i) => fetch((i % 2 ? "${url("two.test")}" : "${url("one.test")}") + "${kilobytes}", { cache: "no-store" })
        .then((page) => page.text()).then((text) => text === wanted)))`);
    assert.deepEqual(await whole(1, 8192), [true]);
    for (let round = 0; round < 5; round++) assert.deepEqual(await whole(24, 512), Array(24).fill(true));
  }));

  test("outlives connections that close while it writes to them", async (t) => {
    const world = await createWorld({ app: false, chrome: false, rules: "", http2: true, pages });
    t.after(world.destroy);
    const { port, child, report } = await startStand(t, world);
    const { hostname, port: site } = new URL(world.url("one.test"));
    const hangUp = async (delay) => {
      const socket = connect(port, "127.0.0.1").on("error", () => {});
      const closed = once(socket, "close");
      socket.write(`CONNECT ${hostname}:${site || 443} HTTP/1.1\r\n\r\n`);
      await once(socket, "data");
      const secure = startTls({ socket, servername: hostname, rejectUnauthorized: false, ALPNProtocols: ["http/1.1"] }).on("error", () => {});
      secure.once("secureConnect", () => secure.write(`GET /8192 HTTP/1.1\r\nhost: ${hostname}\r\n\r\n`));
      setTimeout(() => socket.resetAndDestroy(), delay);
      await closed;
    };
    for (let round = 0; round < 20 && child.signalCode === null; round++) await Promise.all(Array.from({ length: 20 }, (_, i) => hangUp(i * 2)));
    assert.equal(child.signalCode, null);
    assert.equal((await report()).event, "status");
  });

  test("carries large uploads", inWorld(async ({ browser, url }) => {
    assert.equal(await browser.run(`return fetch("${url("one.test")}page", { method: "POST", body: "x".repeat(5e6) }).then(({ status }) => status)`), 200);
  }));
});
