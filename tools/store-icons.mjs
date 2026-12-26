// Draws the Chrome extension's icons from the Mac app's, with real Chrome:
//   node tools/store-icons.mjs
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startChrome } from "../spike/chrome.mjs";

const root = join(import.meta.dirname, "..");
const shape = (name) => readFileSync(join(root, "mac/Icon/AppIcon.icon/Assets", `${name}.svg`), "utf8").match(/ d="([^"]+)"/)[1];
// The store wants 96 of the 128 pixels filled. In the toolbar every pixel counts.
const SIZES = { 16: 16, 32: 32, 48: 44, 128: 96 };

const profile = mkdtempSync(join(tmpdir(), "ad150-icons-"));
const chrome = await startChrome({ profile });
try {
  const tab = await chrome.openPage();
  await tab.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
  for (const [size, filled] of Object.entries(SIZES)) {
    const edge = (size - filled) / 2;
    await tab.send("Emulation.setDeviceMetricsOverride", { width: +size, height: +size, deviceScaleFactor: 1, mobile: false });
    // A small icon needs a larger shield.
    const zoom = size < 48 ? 1.2 : 1.05;
    await tab.load(`data:text/html,${encodeURIComponent(`<!doctype html><style>*{margin:0}svg{position:fixed;inset:${edge}px;width:${filled}px;height:${filled}px}</style>
      <svg viewBox="0 0 1024 1024"><defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="#2f9a64"/><stop offset="1" stop-color="#1b6b43"/></linearGradient></defs>
      <rect width="1024" height="1024" rx="230" fill="url(#g)"/><g fill="#fff" transform="translate(512 520) scale(${zoom}) translate(-512 -520)"><path opacity=".45" d="${shape("shield")}"/><path d="${shape("half")}"/></g></svg>`)}`);
    const { data } = await tab.send("Page.captureScreenshot");
    writeFileSync(join(root, "store/icons", `${size}.png`), Buffer.from(data, "base64"));
  }
} finally {
  await chrome.close();
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
