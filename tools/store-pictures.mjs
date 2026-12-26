// Takes the pictures for the Chrome Web Store and for ad150.app, of the real extension on a
// made-up page:
//   node tools/store-pictures.mjs
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createWorld } from "../spike/world.mjs";
import { buildStore } from "./build-store.mjs";

const out = join(import.meta.dirname, "../store/listing");
mkdirSync(out, { recursive: true });
const extension = mkdtempSync(join(tmpdir(), "ad150-store-"));
buildStore(extension, { keyed: true });

const news = `<style>
  body { margin: 0; font: 17px/1.5 Georgia, serif; color: #222; background: #fff; }
  header { padding: 18px 28px; border-bottom: 3px solid #1c2b3a; font-size: 30px; font-weight: bold; color: #1c2b3a; }
  article { padding: 20px 28px; } h2 { font-size: 27px; line-height: 1.2; margin: 0 0 14px; } p { margin: 0 0 14px; }
  .photo { height: 170px; margin: 0 0 16px; background: linear-gradient(#9cc5dd 55%, #6d9a72 55%); }
  #onetrust-banner-sdk { position: fixed; inset: auto 0 0; padding: 20px 28px; background: #fff; box-shadow: 0 -4px 30px #0006; font: 15px/1.45 system-ui; }
  #onetrust-banner-sdk b { display: block; font-size: 18px; margin-bottom: 6px; } #onetrust-banner-sdk div { display: flex; gap: 10px; margin-top: 14px; }
  #onetrust-banner-sdk button { flex: 1; padding: 11px; border: 1px solid #1c2b3a; background: #fff; font: inherit; } #onetrust-accept-btn-handler { background: #1c2b3a !important; color: #fff; }
</style><header>The Daily Example</header><article><h2>Harbour town opens its longest footbridge</h2><div class="photo"></div>
<p>Hundreds lined the water on Saturday to be the first across.</p><p>The bridge joins the old town to the marshes, and took three years to build.</p></article>
<div id="onetrust-consent-sdk"><div id="onetrust-banner-sdk"><b>We value your privacy</b>We and our 847 partners store and use information on your device for ads, measurement and profiles.
<div><button id="onetrust-reject-all-handler" onclick="document.getElementById('onetrust-consent-sdk').remove()">Reject all</button><button id="onetrust-accept-btn-handler">Accept all</button></div></div></div>`;

const world = await createWorld({ app: false, extension, pages: { "/news": news } });
try {
  const tab = await world.chrome.openPage();
  const size = (page, width, height, deviceScaleFactor = 1) => page.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor, mobile: false });
  const site = (name, data) => writeFileSync(join(import.meta.dirname, "../site", name), Buffer.from(data, "base64"));
  const picture = async (page, options = {}) => (await page.send("Page.captureScreenshot", options)).data;
  const image = (data) => `data:image/png;base64,${data}`;
  const pause = (paused) => world.worker.evaluate(`chrome.storage.local.set({ paused: ${paused} })`);

  await size(tab, 540, 560, 2);
  await pause(true);
  await tab.load(`${world.url("one.test")}news`);
  const before = await picture(tab);
  site("without.webp", await picture(tab, { format: "webp", quality: 80 }));
  await pause(false);
  await tab.load(`${world.url("one.test")}news`);
  await tab.evaluate(`new Promise((resolve) => {
    const check = () => document.getElementById("onetrust-consent-sdk") || resolve();
    new MutationObserver(check).observe(document, { subtree: true, childList: true });
    check();
  })`);
  const after = await picture(tab);
  site("with.webp", await picture(tab, { format: "webp", quality: 80 }));

  const menu = await world.chrome.openPage();
  await size(menu, 280, 230, 3);
  await menu.load(`chrome-extension://${world.extensionId}/popup.html?site=one.test`);
  await menu.evaluate(`new Promise((resolve) => {
    const check = () => document.body.dataset.ready === "" && resolve();
    new MutationObserver(check).observe(document.body, { attributes: true });
    check();
  })`);
  await menu.evaluate(`document.getElementById("site").textContent = "daily.example"`); // Not the test site's name.
  const height = await menu.evaluate("document.body.offsetHeight");
  const popup = await picture(menu, { clip: { x: 0, y: 0, width: 280, height, scale: 1 } });

  const sheet = await world.chrome.openPage();
  const icon = image(readFileSync(join(extension, "icons/128.png")).toString("base64"));
  const draw = async (name, width, height, body) => {
    await size(sheet, width, height);
    await sheet.load("about:blank");
    await sheet.evaluate(`document.write(${JSON.stringify(`<!doctype html><style>
      * { box-sizing: border-box; margin: 0; } body { width: ${width}px; height: ${height}px; background: #eaf3ee; color: #17332a; font: 22px/1.4 system-ui; overflow: hidden; }
      h1 { font-size: 46px; line-height: 1.15; letter-spacing: -.02em; } img { display: block; }
      .shot { border-radius: 12px; box-shadow: 0 10px 40px #17332a33; }
    </style>${body}`)}); document.close(); Promise.all([...document.images].map((each) => each.decode()))`);
    writeFileSync(join(out, name), Buffer.from(await picture(sheet), "base64"));
  };
  const side = (label, data) => `<div><p style="margin-bottom:12px;font-weight:600">${label}</p><img class="shot" width="540" height="560" src="${image(data)}"></div>`;
  await draw("screenshot-1.png", 1280, 800, `<h1 style="padding:44px 80px 28px">Says no to cookie banners for you</h1>
    <div style="display:flex;gap:40px;padding:0 80px">${side("Without ad150", before)}${side("With ad150", after)}</div>`);
  await draw("screenshot-2.png", 1280, 800, `<div style="display:flex;align-items:center;gap:80px;height:100%;padding:0 80px">
    <div style="width:480px"><h1>You choose where</h1><p style="margin-top:20px">Switch it off for one site, or pause it everywhere. Bank, health and government sites are left alone unless you say so.</p></div>
    <img class="shot" width="560" height="${2 * height}" src="${image(popup)}"></div>`);
  await draw("tile-small.png", 440, 280, `<div style="display:grid;place-items:center;align-content:center;height:100%;gap:6px;text-align:center">
    <img width="128" height="128" src="${icon}"><h1 style="font-size:30px">No to cookie banners</h1></div>`);
} finally {
  await world.destroy();
  rmSync(extension, { recursive: true, force: true });
}
