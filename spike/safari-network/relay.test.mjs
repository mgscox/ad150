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
        if (entry.event === "status") asked.shift()?.(entry);
      });
    });
    const report = () => new Promise((resolve) => (asked.push(resolve), child.stdin.write("report\n")));
    return { port, log, report, child };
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
    const said = (on) => ({ extensions: [entry] }) => entry?.browser === "Google Chrome" && entry.on === on;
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
