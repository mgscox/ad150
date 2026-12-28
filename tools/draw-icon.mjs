// Draws the app's icon at any size, from the Mac app's shapes, with real Chrome.
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startChrome } from "../spike/chrome.mjs";

const root = join(import.meta.dirname, "..");
// The banner alone, taller and with a heavier cross: what a small icon shows.
const SMALL =
  "M280 292H744A104 104 0 0 1 848 396V628A104 104 0 0 1 744 732H280A104 104 0 0 1 176 628V396A104 104 0 0 1 280 292Z M565.7 407.3A36 36 0 0 1 616.7 458.3L562.9 512L616.7 565.7A36 36 0 0 1 565.7 616.7L512 562.9L458.3 616.7A36 36 0 0 1 407.3 565.7L461.1 512L407.3 458.3A36 36 0 0 1 458.3 407.3L512 461.1Z";
const shape = (name) => readFileSync(join(root, "mac/Icon/AppIcon.icon/Assets", `${name}.svg`), "utf8").match(/ d="([^"]+)"/)[1];

/** Gives `use` a function that returns the icon as a PNG, with `filled` of its `size` pixels in use. */
export async function drawing(use) {
  const profile = mkdtempSync(join(tmpdir(), "ad150-icons-"));
  const chrome = await startChrome({ profile });
  try {
    const tab = await chrome.openPage();
    await tab.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
    await use(async (size, filled, colors = ["#2f9a64", "#1b6b43"]) => {
      const edge = (size - filled) / 2;
      await tab.send("Emulation.setDeviceMetricsOverride", { width: size, height: size, deviceScaleFactor: 1, mobile: false });
      // A small icon has no room for the page's lines.
      const small = size < 48;
      const zoom = small ? 1.2 : 1.05;
      await tab.load(`data:text/html,${encodeURIComponent(`<!doctype html><style>*{margin:0}svg{position:fixed;inset:${edge}px;width:${filled}px;height:${filled}px}</style>
      <svg viewBox="0 0 1024 1024"><defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="${colors[0]}"/><stop offset="1" stop-color="${colors[1]}"/></linearGradient></defs>
      <rect width="1024" height="1024" rx="230" fill="url(#g)"/><g fill="#fff" transform="translate(512 512) scale(${zoom}) translate(-512 -512)">${small ? "" : `<path opacity=".45" d="${shape("page")}"/>`}<path fill-rule="evenodd" d="${small ? SMALL : shape("banner")}"/></g></svg>`)}`);
      const { data } = await tab.send("Page.captureScreenshot");
      return Buffer.from(data, "base64");
    });
  } finally {
    await chrome.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
}
