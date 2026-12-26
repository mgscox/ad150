// The Safari trial's extension and proxy, in Safari's engine.
import assert from "node:assert/strict";
import { before, describe, test } from "node:test";
import { pages as banners } from "../cookie-banner-pages.mjs";
import { createWorld } from "../world.mjs";
import { prepare, startBrowser, startProxy } from "./harness.mjs";

const rules = `||ads.test^
*$ping,third-party
one.test##.promo
##.advert
one.test#@#.kept-ad
##.kept-ad
one.test##.card:has-text(Sponsored)
one.test##.tall:style(height: 5px !important)
##.extra-ad
one.test##+js(set, canRunAds, true)
one.test##+js(set-cookie, consent, true)`;
const page = {
  // The page forbids scripts that are not its own, which must not stop ours.
  headers: { "content-security-policy": "script-src 'nonce-page'" },
  body: `<script nonce="page">window.seen = window.canRunAds; window.cookies = document.cookie</script>
<div id="promo" class="promo">ad</div><div id="advert" class="advert">ad</div><div id="kept" class="kept-ad">not an ad here</div>
<div id="news" class="card">News</div><div id="card" class="card">Sponsored story</div><div id="tall" class="tall">text</div>`,
};

const gone = (browser, id) => browser.run(`return new Promise((resolve) => {
  const element = document.getElementById("${id}");
  new ResizeObserver(([{ contentRect }], observer) => contentRect.width === 0 && (observer.disconnect(), resolve(true))).observe(element);
})`);
const shown = (browser, id) => browser.run(`return document.getElementById("${id}").offsetWidth > 0`);

describe("Safari's engine", { concurrency: 3, timeout: 25_000 }, () => {
  let parts;
  before(() => (parts = prepare()));

  const inWorld = (run, { stranger = false } = {}) => async (t) => {
    const world = await createWorld({ app: false, chrome: false, rules, http2: true, pages: { "/page": page, ...banners } });
    t.after(world.destroy);
    const browser = await startBrowser(parts, world.dir, world.dir);
    t.after(browser.close);
    const proxy = await startProxy(world.dir, ["--app-of", String(stranger ? 1 : browser.pid), "--filter-list", `${world.dir}/rules.txt`, "--trust-root", `${world.dir}/site-ca.pem`, ...world.resolveArgs, "--resolve", "hidden.test=0.0.0.0:443"]);
    t.after(async () => (proxy.child.kill("SIGKILL"), proxy.exited));
    browser.use(proxy.port);
    await run({ ...world, browser, proxy });
  };

  test("hides what the rules name, and nothing else", inWorld(async ({ browser, url }) => {
    assert.equal((await browser.go(`${url("one.test")}page`)).event, "loaded");
    for (const id of ["promo", "advert", "card"]) await gone(browser, id);
    assert.equal(await browser.run(`return document.getElementById("tall").offsetHeight`), 5);
    for (const id of ["kept", "news"]) assert.ok(await shown(browser, id), id);
    await browser.run(`document.body.insertAdjacentHTML("beforeend", '<div><p id="late" class="extra-ad">ad</p></div>')`);
    await gone(browser, "late");
  }));

  test("runs scripts before the page's own", inWorld(async ({ browser, url }) => {
    await browser.go(`${url("one.test")}page`);
    assert.equal(await browser.run("return window.seen"), true);
    assert.match(await browser.run("return window.cookies"), /consent=true/);
  }));

  test("blocks ads and beacons", inWorld(async ({ browser, proxy, url }) => {
    await browser.go(`${url("one.test")}page`);
    const loads = (address) => browser.run(`return fetch("${address}").then(({ ok }) => ok, () => false)`);
    assert.equal(await loads(url("ads.test")), false);
    assert.equal(await loads(url("two.test")), true);
    await browser.run(`navigator.sendBeacon("${url("two.test")}text", "x");
      navigator.sendBeacon("${url("two.test")}json", new Blob(["{}"], { type: "application/json" }));
      await fetch("${url("two.test")}plain", { method: "POST", body: "x", mode: "no-cors" })`);
    const action = async (path) => (await proxy.logged((entry) => entry.url?.endsWith(path))).action;
    for (const path of ["/text", "/json"]) assert.equal(await action(path), "blocked", path);
    assert.equal(await action("/plain"), "forwarded");
  }));

  test("answers at once for a host the network hides", inWorld(async ({ browser, proxy, url }) => {
    await browser.go(`${url("one.test")}page`);
    // A refused connection would fail here, and Safari would try again without ad150.
    assert.equal(await browser.run(`return fetch("https://hidden.test/", { mode: "no-cors" }).then(({ type }) => type)`), "opaque");
    assert.equal((await proxy.logged(({ host }) => host === "hidden.test")).action, "hidden");
  }));

  test("another app is turned away", inWorld(async ({ browser, proxy, url }) => {
    assert.equal((await browser.go(`${url("one.test")}page`)).event, "failed");
    await proxy.logged(({ event }) => event === "refused");
    assert.ok(!proxy.log.some(({ event }) => event === "connection" || event === "request"));
  }, { stranger: true }));

  test("a frozen proxy is stopped", inWorld(async ({ proxy }) => {
    process.kill(proxy.pid, "SIGSTOP");
    assert.equal(await proxy.exited, 1);
  }));

  const flipSwitch = (browser) => browser.inPopup(`
    await new Promise((resolve) => {
      const check = () => document.body.dataset.ready === "" && resolve();
      new MutationObserver(check).observe(document.body, { attributes: true });
      check();
    });
    const box = document.getElementById("rejectCookies");
    const before = box.checked;
    await new Promise((resolve) => {
      browser.storage.local.onChanged.addListener(({ rejectCookies }) => rejectCookies?.newValue === !before && resolve());
      box.click();
    });
    return before;`);
  const choice = (browser) => browser.run(`return new Promise((resolve) => {
    const check = () => document.body.dataset.choice && resolve(document.body.dataset.choice);
    new MutationObserver(check).observe(document.body, { attributes: true });
    check();
  })`).then(JSON.parse);

  // The extension adds a style for this class just before it runs the engine.
  const answering = async (browser) => {
    await browser.run(`document.body.insertAdjacentHTML("beforeend", '<p id="late" class="extra-ad">ad</p><p id="held" class="ConsentOMatic-CMP-Hider">x</p>')`);
    // Asked about only after the engine would have started.
    await gone(browser, "late");
    return await browser.run(`return getComputedStyle(document.getElementById("held")).opacity`) === "0";
  };

  test("refuses cookies from the start, and not once the switch is turned off", inWorld(async ({ browser, url }) => {
    await browser.go(`${url("one.test")}onetrust`);
    assert.equal(await answering(browser), true);
    assert.equal(await flipSwitch(browser), true);
    await browser.go(`${url("one.test")}onetrust`);
    assert.equal(await answering(browser), false);
    assert.equal(await flipSwitch(browser), false);
    // Nor on sites that ad150 never decrypts.
    await browser.inPopup(`await browser.storage.local.set({ added: ["one.test"] })`);
    await browser.go(`${url("one.test")}onetrust`);
    assert.equal(await answering(browser), false);
  }));

  test("refuses cookies", inWorld(async ({ browser, url }) => {
    for (const [kind, expected] of [["onetrust", []], ["cookiebot", []], ["didomi", []], ["quantcast", []], ["sourcepoint", []], ["onetrust-refuse", "refused"], ["sourcepoint-refuse", "refused"], ["google-refuse", "refused"]]) {
      await browser.go(url("one.test") + kind);
      assert.deepEqual(await choice(browser), expected, kind);
    }
  }));

  test("hides a banner with no free way to refuse, without an answer", inWorld(async ({ browser, url }) => {
    for (const [kind, holder] of [["onetrust-notice", "onetrust-banner-sdk"], ["didomi-subscribe", "didomi-popup"], ["google-notice", "glue-cookie-notification-bar-1"], ["pay", "sp_message_container_7"]]) {
      await browser.go(url("one.test") + kind);
      await gone(browser, holder);
      assert.equal(await browser.run("return document.body.dataset.choice ?? null"), null, kind);
      assert.equal(await browser.run("return getComputedStyle(document.body).overflow"), "visible", kind);
    }
  }));
});
