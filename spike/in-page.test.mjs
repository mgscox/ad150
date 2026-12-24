// Hiding, scripts and the per-site switch, against real Chrome.
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { describe, test } from "node:test";
import { createWorld } from "./world.mjs";

const inWorld = (settings, run) => async (t) => {
  const world = await createWorld(settings);
  t.after(world.destroy);
  await world.state("filtering");
  await run(world, await world.chrome.openPage());
};
// Resolves when the element is no longer shown. Hiding one changes its size.
const gone = (page, id) => page.evaluate(`new Promise((resolve) => {
  const element = document.getElementById(${JSON.stringify(id)});
  if (!element) return resolve();
  new ResizeObserver(([{ contentRect }], observer) => contentRect.width === 0 && (observer.disconnect(), resolve())).observe(element);
})`);
const shown = (page, id) => page.evaluate(`document.getElementById(${JSON.stringify(id)}).offsetWidth > 0`);

const rules = `||ads.test^
one.test##.promo
##.advert
###sponsor
one.test#@#.kept-ad
##.kept-ad
one.test##.card:has-text(Sponsored)
one.test##.label:has-text(/^Promoted$/):upward(1)
one.test##.drop:remove()
one.test##.tall:style(height: 5px !important)
##.extra-ad
one.test,two.test##+js(set, canRunAds, true)
one.test,two.test##+js(set-cookie, consent, true)`;
const page = `<script>window.seen = window.canRunAds; window.cookies = document.cookie</script>
<div id="promo" class="promo">ad</div><div id="advert" class="advert">ad</div><div id="sponsor">ad</div>
<div id="kept" class="kept-ad">not an ad here</div><div id="news" class="card">News</div>
<div id="card" class="card">Sponsored story</div><div id="box"><span class="label">Promoted</span></div>
<div id="dropped" class="drop">ad</div><div id="tall" class="tall">text</div>
<iframe id="frame" srcdoc="<script>window.seen = window.canRunAds</script>"></iframe>`;
const settings = { rules, pages: { "/page": page } };

// For the extension's own pages.
const ready = `new Promise((resolve) => {
  const check = () => document.body.dataset.ready === "" && resolve();
  new MutationObserver(check).observe(document.body, { attributes: true });
  check();
})`;

describe("in the page", { concurrency: 4, timeout: 50_000 }, () => {
  test("hides what the rules name, and nothing else", inWorld(settings, async ({ url }, tab) => {
    await tab.load(`${url("one.test")}page`);
    for (const id of ["promo", "advert", "sponsor", "card", "box", "dropped"]) await gone(tab, id);
    assert.equal(await tab.evaluate(`document.getElementById("dropped")`), null);
    assert.equal(await tab.evaluate(`document.getElementById("tall").offsetHeight`), 5);
    assert.ok(await shown(tab, "kept"));
    assert.ok(await shown(tab, "news"));
    // An ad that arrives later.
    await tab.evaluate(`document.body.insertAdjacentHTML("beforeend", '<div><p id="late" class="extra-ad">ad</p></div>')`);
    await gone(tab, "late");
  }));

  test("applies only the rules for the site", inWorld(settings, async ({ url }, tab) => {
    await tab.load(`${url("three.test")}page`);
    for (const id of ["advert", "sponsor", "kept"]) await gone(tab, id);
    for (const id of ["promo", "card", "box", "dropped"]) assert.ok(await shown(tab, id), id);
    assert.equal(await tab.evaluate("window.seen"), undefined);
  }));

  test("runs scripts before the page's own", inWorld(settings, async ({ url }, tab) => {
    await tab.load(`${url("two.test")}page`);
    assert.equal(await tab.evaluate("window.seen"), true);
    assert.match(await tab.evaluate("window.cookies"), /consent=true/);
    // A frame without an address of its own follows the page that made it.
    assert.equal(await tab.evaluate(`document.getElementById("frame").contentWindow.seen`), true);
  }));

  const reporting = {
    rules,
    chromeArgs: ["--short-reporting-delay"], // Chrome saves up the newer kind.
    pages: {
      "/page": {
        headers: {
          "content-security-policy": ["script-src 'none'; report-uri /old-report", "img-src 'none'; report-to new"],
          "reporting-endpoints": 'new="/new-report"',
        },
        body: "<script></script><script>1</script><img src=/x.png>",
      },
    },
  };
  test("browser reports are blocked until the setting is turned off", inWorld(reporting, async (world, tab) => {
    const sent = (path, action) => world.app.logged((entry) => entry.method === "POST" && entry.url?.endsWith(path) && entry.action === action);
    await tab.load(`${world.url("one.test")}page`);
    await Promise.all([sent("/old-report", "blocked"), sent("/new-report", "blocked")]);

    const settings = await world.chrome.openPage();
    await settings.load(`chrome-extension://${world.extensionId}/settings.html`);
    await settings.evaluate(ready);
    assert.equal(await settings.evaluate(`document.getElementById("blockReports").checked`), true);
    if (process.env.SHOTS) {
      await settings.send("Emulation.setDeviceMetricsOverride", { width: 560, height: 260, deviceScaleFactor: 2, mobile: false });
      writeFileSync(`${process.env.SHOTS}/settings.png`, Buffer.from((await settings.send("Page.captureScreenshot")).data, "base64"));
    }
    // Checked before the change: Chrome tries again with reports that were refused.
    assert.ok(!world.app.log.some(({ url, method, action }) => method === "POST" && url?.endsWith("-report") && action === "forwarded"));
    await settings.evaluate(`document.getElementById("blockReports").click()`);
    await world.status("(status) => status.blockReports === false");
    await tab.load(`${world.url("one.test")}page`);
    await Promise.all([sent("/old-report", "forwarded"), sent("/new-report", "forwarded")]);
  }));

  const hidden = { appArgs: ["--resolve", "hidden.test=0.0.0.0:443"], pages: { "/page": "<p>hello" } };
  test("answers for a host the network hides", inWorld(hidden, async ({ app, url }, tab) => {
    await tab.load(`${url("one.test")}page`);
    assert.equal(await tab.evaluate(`fetch("https://hidden.test/", { mode: "no-cors" }).then(({ type }) => type)`), "opaque");
    assert.equal((await app.logged(({ host }) => host === "hidden.test")).action, "hidden");
  }));

  const hiding = { rules: "*$ping,third-party\n||tracker.test^", hosts: { "four.test": "x.tracker.test" }, pages: { "/page": "<p>hello" } };
  test("blocks beacons, and trackers behind another name", inWorld(hiding, async ({ app, url }, tab) => {
    await tab.load(`${url("one.test")}page`);
    const action = async (path) => (await app.logged((entry) => entry.url?.endsWith(path))).action;
    await tab.evaluate(`navigator.sendBeacon("${url("two.test")}text", "x"),
      navigator.sendBeacon("${url("two.test")}form", new URLSearchParams("a=1")),
      navigator.sendBeacon("/own", "x")`);
    for (const path of ["/text", "/form"]) assert.equal(await action(path), "blocked", path);
    assert.equal(await action("/own"), "forwarded");

    const loads = (address) => tab.evaluate(`fetch(${JSON.stringify(address)}).then(({ ok }) => ok, () => false)`);
    assert.equal(await loads(url("four.test")), false);
    assert.equal(await loads(url("two.test")), true);
    // A page the user opens is theirs to see, whatever its server is called.
    assert.equal(await tab.load(url("four.test")), "ok");
    assert.match(await tab.text(), /hello from four.test/);
  }));

  // Chrome marks beacons by their priority alone. This says so if that ever changes.
  test("tells every kind of beacon from other requests over HTTP/2", inWorld({ ...hiding, http2: true }, async ({ app, url }, tab) => {
    await tab.load(`${url("one.test")}page`);
    const to = (path) => JSON.stringify(url("two.test") + path);
    await tab.evaluate(`(async () => {
      const json = { method: "POST", body: "{}", headers: { "content-type": "application/json" }, credentials: "include" };
      navigator.sendBeacon(${to("text-beacon")}, "x");
      navigator.sendBeacon(${to("json-beacon")}, new Blob(["{}"], { type: "application/json" }));
      await fetch(${to("fetch")}, json);
      await fetch(${to("keepalive-fetch")}, { ...json, keepalive: true });
      await fetch(${to("low-fetch")}, { ...json, priority: "low" });
      await fetch(${to("blind-fetch")}, { method: "POST", body: "x", mode: "no-cors" });
    })()`);
    const first = async (path) => (await app.logged((entry) => entry.url?.endsWith(path))).action;
    for (const path of ["/text-beacon", "/json-beacon"]) assert.equal(await first(path), "blocked", path);
    for (const path of ["/fetch", "/keepalive-fetch", "/low-fetch", "/blind-fetch"]) assert.equal(await first(path), "forwarded", path);
  }));

  test("the switch turns everything off for one site, and on again", inWorld(settings, async (world, tab) => {
    const { chrome, url, extensionId } = world;
    // Clicks, then waits for the popup to describe the new state.
    const press = (id) => popup.evaluate(`new Promise((resolve) => {
      const note = document.getElementById("note");
      new MutationObserver((_, observer) => (observer.disconnect(), resolve(note.textContent))).observe(note, { childList: true });
      document.getElementById(${JSON.stringify(id)}).click();
    })`);
    const loadsAd = () => tab.evaluate(`fetch(${JSON.stringify(url("ads.test"))}).then(() => true, () => false)`);
    await tab.load(`${url("one.test")}page`);
    await gone(tab, "promo");
    const popup = await chrome.openPage();
    await popup.load(`chrome-extension://${extensionId}/popup.html?site=one.test`);
    await popup.evaluate(ready);
    assert.equal(await loadsAd(), false);

    const reload = async () => {
      const done = tab.loaded();
      await popup.evaluate(`document.getElementById("reload").click()`);
      await done;
      await tab.send("Page.bringToFront");
    };
    // Pressing it would close the popup.
    await popup.evaluate("window.close = () => {}");
    assert.match(await press("on"), /^Off here/);
    // The page may be kept by Chrome for ten minutes, scripts and all. The button
    // must fetch it afresh.
    await reload();
    assert.equal(await tab.evaluate("window.seen"), undefined);
    assert.equal(await loadsAd(), true);
    // Another site is still filtered. By then this one has had its chance too.
    const other = await chrome.openPage();
    await other.load(`${url("two.test")}page`);
    await gone(other, "advert");
    assert.ok(await shown(tab, "advert"));

    assert.match(await press("on"), /blocked since the app started/);
    await reload();
    await gone(tab, "promo");
    assert.equal(await loadsAd(), false);

    assert.match(await press("pause"), /^Paused/);
    await reload();
    assert.equal(await tab.evaluate("window.seen"), undefined);
    assert.equal(await loadsAd(), true);
    if (process.env.SHOTS) {
      await press("pause");
      for (const [name, site] of [["on", "one.test"], ["bank", "chase.com"]]) {
        await popup.load(`chrome-extension://${extensionId}/popup.html?site=${site}`);
        await popup.evaluate(ready);
        for (const scheme of ["light", "dark"]) {
          await popup.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: scheme }] });
          await popup.send("Emulation.setDeviceMetricsOverride", { width: 280, height: 230, deviceScaleFactor: 2, mobile: false });
          const { data } = await popup.send("Page.captureScreenshot");
          writeFileSync(`${process.env.SHOTS}/popup-${name}-${scheme}.png`, Buffer.from(data, "base64"));
        }
      }
    }
  }));
});
