// Answering cookie banners, against real Chrome. The Safari
// trial's tests use the same banners.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, test } from "node:test";
import { buildStore } from "../tools/build-store.mjs";
import { pages } from "./cookie-banner-pages.mjs";
import { createWorld } from "./world.mjs";

// The page's choice, once there is one.
const choice = (tab) => tab.evaluate(`new Promise((resolve) => {
  const check = () => document.body.dataset.choice && resolve(JSON.parse(document.body.dataset.choice));
  new MutationObserver(check).observe(document.body, { attributes: true });
  check();
})`);
// Resolves once the element is no longer shown.
const gone = (tab, selector) => tab.evaluate(`new Promise((resolve) => {
  new ResizeObserver(([{ contentRect }], observer) => contentRect.width === 0 && (observer.disconnect(), resolve())).observe(document.querySelector(${JSON.stringify(selector)}));
})`);
const says = (tab, text) => tab.event("Runtime.consoleAPICalled", ({ args }) => args[0]?.value === text);

// The store's version works by itself, and the other with ad150-app.
const store = mkdtempSync(join(tmpdir(), "ad150-store-"));
buildStore(store, { keyed: true });
process.once("exit", () => rmSync(store, { recursive: true, force: true }));

for (const version of ["with ad150-app", "from the store"]) {
const fromStore = version === "from the store";
const rejecting = (on, run) => async (t) => {
  const world = await createWorld(fromStore ? { pages, app: false, extension: store } : { pages });
  t.after(world.destroy);
  if (!fromStore) await world.state("filtering");
  if (!on) await world.worker.evaluate("chrome.storage.local.set({ rejectCookies: false })");
  const tab = await world.chrome.openPage();
  await tab.send("Runtime.enable");
  await run(world, tab);
};

describe(`cookie banners, ${version}`, { concurrency: 4, timeout: 50_000 }, () => {
  for (const kind of ["onetrust", "cookiebot", "didomi", "quantcast", "sourcepoint"]) {
    test(`refuses everything on ${kind}`, rejecting(true, async ({ url }, tab) => {
      await tab.load(url("one.test") + kind);
      assert.deepEqual(await choice(tab), []);
    }));
  }

  // None has a free way to refuse.
  for (const [kind, holder, accepted] of [
    ["onetrust-notice", "#onetrust-banner-sdk", "everything"],
    ["didomi-subscribe", "#didomi-popup", "everything"],
    ["google-notice", ".glue-cookie-notification-bar", "everything"],
    ["pay", "#sp_message_container_7", "everything"],
    ["pay-options", "#sp_message_container_7", { ads: true, profiles: true, social: false }],
  ]) {
    test(`hides ${kind} without an answer`, rejecting(true, async ({ url }, tab) => {
      await tab.load(url("one.test") + kind);
      await gone(tab, holder);
      assert.deepEqual(await tab.evaluate(`({ choice: document.body.dataset.choice, overflow: getComputedStyle(document.body).overflow,
        fixed: getComputedStyle(document.body).position === "fixed" })`), { overflow: "visible", fixed: false });
    }));

    test(`accepts ${kind} on a site that breaks without it`, rejecting(true, async ({ url, worker }, tab) => {
      await worker.evaluate(`chrome.storage.local.set({ acceptOn: ["one.test"] })`);
      await tab.load(url("one.test") + kind);
      assert.deepEqual(await choice(tab), accepted);
    }));
  }

  test("a hidden didomi banner's options can still be opened", rejecting(true, async ({ url }, tab) => {
    await tab.load(`${url("one.test")}didomi-subscribe`);
    await gone(tab, "#didomi-popup");
    // What the site's own link to its cookie choices does.
    await tab.evaluate(`document.getElementById("didomi-host").insertAdjacentHTML("beforeend", '<div id="didomi-consent-popup">options</div>')`);
    assert.deepEqual(await tab.evaluate(`({ options: document.getElementById("didomi-consent-popup").checkVisibility(), overflow: getComputedStyle(document.body).overflow })`),
      { options: true, overflow: "hidden" });
  }));

  for (const kind of ["onetrust", "cookiebot", "didomi", "sourcepoint", "google"]) {
    test(`presses the button that refuses on ${kind}`, rejecting(true, async ({ url }, tab) => {
      await tab.load(`${url("one.test")}${kind}-refuse`);
      assert.equal(await choice(tab), "refused");
    }));
  }

  test("accepts nothing in options that no accept-or-pay banner led to", rejecting(true, async ({ url }, tab) => {
    const ended = says(tab, "ad150 finished with the sourcepoint_frame_2022 cookie banner");
    // The frame is on the same site here, so that its messages arrive with the page's.
    await tab.load(`${url("two.test")}options`);
    await ended;
    assert.equal(await tab.evaluate("document.body.dataset.choice"), undefined);
  }));

  const stopped = "ad150 stopped looking for a cookie banner";
  for (const [kind, end] of [
    ["quantcast-unknown", "ad150 finished with the quantcast2b cookie banner"],
    ...["pay-options-other", "pay-link", "pay-folded"].map((kind) => [kind, stopped]),
  ]) {
    test(`leaves ${kind} for the user, who could refuse`, rejecting(true, async ({ url }, tab) => {
      const ended = says(tab, end);
      await tab.load(url("one.test") + kind);
      await ended;
      assert.equal(await tab.evaluate("document.body.dataset.choice"), undefined);
      assert.ok(await tab.evaluate(`document.querySelector("#banner button").checkVisibility({ opacityProperty: true })`));
    }));
  }

  // Loads the page, then asks the worker again as the extension's own script there. The
  // worker answers only after running the engine, and the engine says that it started before
  // the answer can come back. What it says is counted by the document it ran in, so an
  // engine that was late starting in the page before this one is not taken for this one's.
  const started = async ({ url, extensionId }, tab) => {
    const looking = new Set();
    const stop = tab.on("Runtime.consoleAPICalled", ({ args, executionContextId }) =>
      args[0]?.value === "ad150 is looking for a cookie banner" && looking.add(executionContextId));
    const context = tab.event("Runtime.executionContextCreated", ({ context: { origin } }) => origin === `chrome-extension://${extensionId}`);
    await tab.load(`${url("one.test")}onetrust`);
    const { id } = (await context).context;
    const { result } = await tab.send("Runtime.evaluate", {
      expression: `chrome.runtime.sendMessage({ ask: "page" })`, contextId: id, awaitPromise: true, returnByValue: true,
    });
    stop();
    return { answered: result.value !== null, looking: looking.has(id) };
  };

  if (!fromStore) test("does nothing while the setting is off", rejecting(false, async (world, tab) => {
    assert.deepEqual(await started(world, tab), { answered: true, looking: false });

    const settings = await world.chrome.openPage();
    await settings.load(`chrome-extension://${world.extensionId}/settings.html`);
    await settings.evaluate(`new Promise((resolve) => {
      const check = () => document.body.dataset.ready === "" && resolve();
      new MutationObserver(check).observe(document.body, { attributes: true });
      check();
    })`);
    assert.equal(await settings.evaluate(`document.getElementById("rejectCookies").checked`), false);
    if (process.env.SHOTS) {
      await settings.send("Emulation.setDeviceMetricsOverride", { width: 560, height: 400, deviceScaleFactor: 2, mobile: false });
      writeFileSync(`${process.env.SHOTS}/settings-cookies.png`, Buffer.from((await settings.send("Page.captureScreenshot")).data, "base64"));
    }
    await settings.evaluate(`new Promise((resolve) => {
      chrome.storage.local.onChanged.addListener(({ rejectCookies }) => rejectCookies?.newValue && resolve());
      document.getElementById("rejectCookies").click();
    })`);
    await tab.load(`${world.url("one.test")}onetrust`);
    assert.deepEqual(await choice(tab), []);
  }));

  if (!fromStore) test("leaves a site alone when ad150 is off there", rejecting(true, async (world, tab) => {
    await world.neverDecrypt("one.test");
    assert.deepEqual(await started(world, tab), { answered: false, looking: false });
  }));

  if (fromStore) test("can be switched off for a site, and paused, from its menu", rejecting(true, async (world, tab) => {
    const menu = await world.chrome.openPage();
    const press = async (id) => {
      await tab.load(`${world.url("one.test")}onetrust`);
      await menu.load(`chrome-extension://${world.extensionId}/popup.html?site=one.test`);
      await menu.evaluate(`new Promise((resolve) => {
        const check = () => document.body.dataset.ready === "" && resolve();
        new MutationObserver(check).observe(document.body, { attributes: true });
        check();
      })`);
      // The reload button shows once the choice is saved.
      await menu.evaluate(`new Promise((resolve) => {
        new MutationObserver(() => resolve()).observe(document.getElementById("reload"), { attributes: true });
        document.getElementById(${JSON.stringify(id)}).click();
      })`);
      return menu.text();
    };
    assert.match(await press("on"), /Off here/);
    assert.equal((await started(world, tab)).looking, false);
    await press("on");
    assert.equal((await started(world, tab)).looking, true);
    assert.match(await press("pause"), /Paused on every site/);
    assert.equal((await started(world, tab)).looking, false);
  }));
});
}
