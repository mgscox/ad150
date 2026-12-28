// Scripts that the app puts into pages itself, in real Chrome. The extension is there only to route:
// it has nothing to run in pages (see routingOnly).
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { gzipSync } from "node:zlib";
import { createWorld, routingOnly } from "./world.mjs";

const extension = routingOnly();
const rules = `one.test,two.test##+js(set, canRunAds, true)
one.test##+js(json-prune, ads)`;
const first = "window.seen = window.canRunAds; window.parsed = JSON.parse('{\"ads\":1,\"video\":2}')";
const hash = (script) => `'sha256-${createHash("sha256").update(script).digest("base64")}'`;
const page = (policy, head) => ({
  headers: policy ? { "content-security-policy": policy } : {},
  body: `<html><head><meta charset=utf-8>${head}</head><body><p>é</p></body></html>`,
});
const pages = {
  "/nonce": page("script-src 'nonce-r4nd' 'strict-dynamic'; object-src 'none'",
    `<script nonce="r4nd">${first}</script><script>window.loose = true</script>`),
  "/hash": page([`script-src ${hash(first)}`, `script-src-elem 'self' ${hash(first)}`],
    `<script>${first}</script><script>window.loose = true</script>`),
  "/default": page(`default-src 'none' ${hash(first)}`, `<script>${first}</script><script>window.loose = true</script>`),
  "/meta": page(null, `<meta http-equiv=Content-Security-Policy content="script-src ${hash(first)}"><script>${first}</script>
    <script>window.loose = true</script>`),
  "/unsafe-inline": page("default-src 'self'; script-src 'self' 'unsafe-inline'", `<script>${first}</script><script>window.own = true</script>`),
  "/plain": `<script>${first}</script>`,
};
pages["/frame"] = `<script>addEventListener("message", ({ data }) => window.told = data)</script><iframe src="/framed"></iframe>`;
pages["/framed"] = `<script>parent.postMessage(window.canRunAds === true, "*")</script>`;

const inWorld = (settings, run) => async (t) => {
  const world = await createWorld({ rules, pages, extension, ...settings });
  t.after(world.destroy);
  await world.state("filtering");
  await run(world, await world.chrome.openPage());
};

describe("scripts from the app itself", { concurrency: 4, timeout: 50_000 }, () => {
  for (const http2 of [false, true]) {
    test(`run before the page's own, whatever its policy, over HTTP/${http2 ? 2 : 1.1}`, inWorld({ inPage: {}, http2 }, async ({ url }, tab) => {
      for (const path of ["nonce", "hash", "default", "meta", "plain"]) {
        await tab.load(url("one.test") + path);
        assert.equal(await tab.evaluate("window.seen"), true, path);
        assert.deepEqual(await tab.evaluate("window.parsed"), { video: 2 }, path);
        // What the site forbids stays forbidden.
        assert.equal(await tab.evaluate("window.loose"), undefined, path);
        // The page is as its site wrote it.
        assert.ok(await tab.evaluate("document.scripts[0].textContent.startsWith('window.seen')"), path);
        assert.equal(await tab.evaluate("document.compatMode"), "CSS1Compat", path);
        assert.equal(await tab.evaluate("performance.getEntriesByType('navigation')[0].serverTiming[0].name"), "ad150-done", path);
      }
      await tab.load(`${url("one.test")}hash`);
      assert.equal(await tab.text(), "é");
    }));
  }

  test("leave the site's own scripts running where its policy allows them all", inWorld({ inPage: {} }, async ({ url }, tab) => {
    await tab.load(`${url("one.test")}unsafe-inline`);
    assert.equal(await tab.evaluate("window.own"), true);
    assert.equal(await tab.evaluate("window.seen"), true);
  }));

  test("run in frames, and only where the rules say", inWorld({ inPage: {} }, async ({ url }, tab) => {
    await tab.load(`${url("two.test")}frame`);
    assert.equal(await tab.evaluate("window.told"), true);
    await tab.load(`${url("three.test")}plain`);
    assert.equal(await tab.evaluate("window.seen"), undefined);
    assert.deepEqual(await tab.evaluate("window.parsed"), { ads: 1, video: 2 });
  }));

  // Shows that the above is the app's doing.
  test("are not there when switched off", inWorld({}, async ({ url }, tab) => {
    await tab.load(`${url("one.test")}plain`);
    assert.equal(await tab.evaluate("window.seen"), undefined);
    assert.equal(await tab.evaluate("performance.getEntriesByType('navigation')[0].serverTiming[0].name"), "ad150");
  }));
});

// The whole extension this time, whose scripts would run as well as the app's.
describe("scripts from the app, with the extension on", { concurrency: 4, timeout: 50_000 }, () => {
  // Each time that the script runs halves the wait.
  const halving = `one.test##+js(set, canRunAds, true)
one.test##+js(adjust-setTimeout, , *, 0.5)
one.test##.promo`;
  const waiting = `<script>window.seen = window.canRunAds; const start = performance.now();
    window.waited = new Promise((resolve) => setTimeout(() => resolve(performance.now() - start), 4000))</script>`;
  const body = `${waiting}<p id="promo" class="promo">ad</p><iframe id="frame" srcdoc="${waiting.replaceAll('"', "&quot;")}"></iframe>`;
  const pages = {
    "/page": body,
    // Compressed, whatever was asked for, so the app cannot put anything in.
    "/packed": (request, response) => {
      response.setHeader("content-encoding", "gzip");
      response.end(gzipSync(`<!doctype html>${body}`));
    },
  };
  const once = (waited, where) => assert.ok(waited > 1900 && waited < 3900, `${where}: ${waited} ms`);
  const frame = `document.getElementById("frame").contentWindow`;
  for (const [name, inPage, path, header] of [
    ["the app's in the page, and the extension's in a frame without an address", {}, "page", "ad150-done"],
    ["the extension's in a page that comes compressed", {}, "packed", "ad150"],
    ["the extension's while the app puts none in", undefined, "page", "ad150"],
  ]) {
    test(`run once: ${name}`, inWorld({ rules: halving, pages, extension: undefined, inPage }, async ({ url }, tab) => {
      await tab.load(url("one.test") + path);
      assert.equal(await tab.evaluate("window.seen"), true);
      assert.equal(await tab.evaluate(`${frame}.seen`), true);
      once(await tab.evaluate("window.waited"), "page");
      once(await tab.evaluate(`${frame}.waited`), "frame");
      assert.equal(await tab.evaluate("performance.getEntriesByType('navigation')[0].serverTiming[0].name"), header);
      assert.equal(await tab.evaluate(`document.getElementById("promo").offsetWidth`), 0);
    }));
  }
});

// Going from one video to the next loads no page: the page asks for the player's data itself. The
// rules are uBlock's for YouTube, as its lists have them, so this covers how the app reads them too.
describe("uBlock's scripts for YouTube, put into a page by the app", { concurrency: 2, timeout: 50_000 }, () => {
  const lines = readFileSync(new URL("youtube-rules.txt", import.meta.url), "utf8").split("\n").filter((line) => line.includes("##+js("));
  // The rules on a made-up site, all or only those that call one script.
  const on = (site, name) => lines
    .map((line) => line.slice(line.indexOf("##")))
    .filter((rule) => !name || rule.startsWith(`##+js(${name},`))
    .map((rule) => site + rule).join("\n");
  // Each script that changes the player's data is alone on a site, as they would cover for each other.
  // One only works on text, and its rules only take out the placements.
  const alone = {
    "two.test": { name: "trusted-rpfr", way: "fetch" },
    "three.test": { name: "json-prune-fetch-response", way: "fetch" },
    "four.test": { name: "json-prune-xhr-response", way: "xhr" },
    "private.test": { name: "trusted-replace-xhr-response", way: "xhr", textOnly: true },
  };
  const trustedRules = [on("one.test"), ...Object.entries(alone).map(([site, { name }]) => on(site, name))].join("\n");

  const player = { adPlacements: [{ config: { kind: "AD_PLACEMENT_KIND_START" } }], adSlots: [{ slot: 1 }], playerAds: [1], videoDetails: { videoId: "v" } };
  const answers = (body) => (request, response) => {
    request.resume();
    response.setHeader("content-type", "application/json");
    response.end(JSON.stringify(body));
  };
  const address = "/youtubei/v1/player?prettyPrint=false";
  const pages = {
    "/watch": {
      headers: { "content-security-policy": ["script-src 'nonce-r4nd' 'unsafe-inline' 'strict-dynamic' https:; object-src 'none'", "require-trusted-types-for 'script'"] },
      body: `<html><head><script nonce="r4nd">var ytcfg = { data_: { INNERTUBE_CONTEXT: { client: { userAgent: "Mozilla/5.0 (X)" } } } };</script></head>
        <body><script nonce="r4nd">window.removable = [window,"fetch"]</script>
        <script nonce="r4nd">(function serverContract() { window.contract = true })();</script></body></html>`,
    },
    [address]: answers(player),
    "/youtubei/v1/player": answers([{ playerResponse: player }]),
    "/api/stats/atr": answers("sent"),
  };
  const inWatch = (settings, run) => inWorld({ rules: "", trustedRules, pages, ...settings }, run);

  // What the page gets, in each way that it can ask.
  const ask = (address) => `Promise.all([
    fetch("${address}", { method: "POST", body: "{}" }).then((response) => response.text()),
    fetch(new Request("${address}", { method: "POST", body: "{}" })).then((response) => response.text()),
    fetch(new URL("${address}", location)).then((response) => response.text()),
  ])`;
  const askOld = (address) => `Promise.all(["", "text", "json"].map((type) => new Promise((resolve) => {
    const request = new XMLHttpRequest();
    request.open("POST", "${address}");
    request.responseType = type;
    request.onload = () => resolve(type === "json" ? JSON.stringify(request.response) : request.responseText);
    request.send("{}");
  })))`;
  const hasAds = (text) => /"(adPlacements|adSlots)"/.test(text);
  const clean = (texts, why, dirty = hasAds) => {
    for (const text of texts) {
      assert.ok(!dirty(text), `${why}: ${text}`);
      assert.ok(text.includes('"videoDetails":{"videoId":"v"}') && JSON.parse(text), `${why}: ${text}`);
    }
  };

  test("take the ads out of what the page asks for later", inWatch({ inPage: {} }, async ({ url }, tab) => {
    // The app gives the calls in another order each time.
    for (let load = 0; load < 5; load++) {
      await tab.load(`${url("one.test")}watch`);
      for (const from of [address, "/youtubei/v1/player"]) {
        clean(await tab.evaluate(ask(from)), `fetch ${from}`);
        clean(await tab.evaluate(askOld(from)), `XMLHttpRequest ${from}`);
      }
    }
  }));

  test("each do their part", inWatch({ inPage: {} }, async ({ url }, tab) => {
    for (const [site, { name, way, textOnly }] of Object.entries(alone)) {
      await tab.load(`${url(site)}watch`);
      const answers = await tab.evaluate((way === "fetch" ? ask : askOld)(address));
      if (textOnly) clean(answers.slice(0, 2), name, (text) => text.includes('"adPlacements"'));
      else clean(answers, name);
      // The other way is not theirs, which shows that they are alone.
      assert.ok((await tab.evaluate((way === "fetch" ? askOld : ask)(address))).every(hasAds), name);
    }
  }));

  const effects = {
    "trusted-edit-inbound-object": `JSON.parse(JSON.stringify({ attestationRequest: {}, context: { client: { clientName: "WEB", userAgent: "x; channel" } },
      playbackContext: { contentPlaybackContext: { referer: "r" } } }))`,
    "trusted-prevent-dom-bypass": `(() => {
      const { contentWindow } = document.body.appendChild(document.createElement("iframe"));
      return [contentWindow.fetch === fetch, contentWindow.Request === Request];
    })()`,
    "adjust-setTimeout": `new Promise((resolve) => {
      setTimeout(resolve.bind(null, "early"), 17000);
      setTimeout(() => resolve("late"), 3000);
    })`,
    "prevent-xhr": `new Promise((resolve) => {
      const request = new XMLHttpRequest();
      request.open("POST", "/api/stats/atr?a&rt=1.23&b&volume=5&cbr=C&fexp=v1%${"2C1".repeat(120)}&c&muted=0&docid=1");
      request.onloadend = () => resolve(request.responseText.includes("hello"));
      request.send();
    })`,
    // The script that it adds puts itself in front of this one.
    "trusted-replace-node-text": `[window.contract, Map.prototype.has.toString().includes("has")]`,
    "remove-node-text": `"removable" in window`,
  };
  const seen = async (tab) => {
    const found = {};
    for (const [name, effect] of Object.entries(effects)) found[name] = await tab.evaluate(effect);
    return found;
  };

  test("do the rest of their work", inWatch({ inPage: {} }, async ({ url }, tab) => {
    await tab.load(`${url("one.test")}watch`);
    assert.deepEqual(await seen(tab), {
      "trusted-edit-inbound-object": { attestationRequest: {}, context: { client: { clientName: "WEB", userAgent: "x; channel", clientScreen: "CHANNEL" } },
        playbackContext: { contentPlaybackContext: { referer: "r#reloadxhr" } } },
      "trusted-prevent-dom-bypass": [true, true],
      "adjust-setTimeout": "early",
      "prevent-xhr": false,
      "trusted-replace-node-text": [true, false],
      "remove-node-text": false,
    });
  }));

  // Shows that the page would otherwise get the ads, and that none of the above happens by itself.
  test("are what makes the difference", inWatch({}, async ({ url }, tab) => {
    await tab.load(`${url("one.test")}watch`);
    assert.ok((await tab.evaluate(ask(address))).every(hasAds));
    assert.ok((await tab.evaluate(askOld(address))).every(hasAds));
    assert.deepEqual(await seen(tab), {
      "trusted-edit-inbound-object": { attestationRequest: {}, context: { client: { clientName: "WEB", userAgent: "x; channel" } },
        playbackContext: { contentPlaybackContext: { referer: "r" } } },
      "trusted-prevent-dom-bypass": [false, false],
      "adjust-setTimeout": "late",
      "prevent-xhr": true,
      "trusted-replace-node-text": [true, true],
      "remove-node-text": true,
    });
  }));
});
