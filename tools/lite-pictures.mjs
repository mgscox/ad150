// Takes ad150 Lite's pictures for the App Store, from the app's own drawings of itself:
//   node tools/lite-pictures.mjs
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const out = join(root, "store/lite");
const chrome = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const work = mkdtempSync(join(tmpdir(), "ad150-lite-"));
mkdirSync(out, { recursive: true });
try {
  execFileSync(join(root, "mac/build.sh"), ["--debug", "--lite"], { stdio: ["ignore", "ignore", "inherit"] });
  const built = join(root, "mac/build/ad150 Lite.app");
  // The store's own pictures leave out the card about the full version.
  execFileSync(join(built, "Contents/MacOS/ad150Lite"), ["-hidesPromo", "YES"], { env: { ...process.env, AD150_PICTURES: work }, timeout: 60_000 });
  // Safari would pick its extension up.
  rmSync(built, { recursive: true, force: true });

  const data = (file, type) => `data:image/${type};base64,${readFileSync(file).toString("base64")}`;
  const drawn = (name) => data(join(work, `${name}.png`), "png");
  const page = (name) => data(join(root, "site", `${name}.webp`), "webp");
  // The app's pictures are without the colours of a window in front.
  const app = (name, width, style = "") => `<div class="window" style="width:${width}px;${style}"><img src="${drawn(name)}"><i></i><i></i><i></i></div>`;
  const shots = [
    ["blocks", "light", "Blocks ads and trackers in&nbsp;Safari", "Safari does the blocking. Your browsing stays on your&nbsp;Mac.", app("window-blocking-light", 400)],
    ["banners", "light", "Says no to cookie banners", "It presses “Reject all”, so you don’t have&nbsp;to.",
      `<div class="pair"><figure><img src="${page("without")}"><figcaption>Without</figcaption></figure><figure><img src="${page("with")}"><figcaption>With ad150 Lite</figcaption></figure></div>`],
    ["bar", "dark", "Out of the way", "It lives in the system bar. Pause it there, or see how much it&nbsp;blocked.", app("panel-blocking-dark", 520, "--bar:52px")],
    ["lists", "light", "Your choice of filter&nbsp;lists", "They update by themselves. Switch any off, or add your&nbsp;own.", app("settings-lists-light", 440)],
  ];
  for (const [index, [name, look, title, text, picture]] of shots.entries()) {
    const html = join(work, "shot.html");
    writeFileSync(html, `<!doctype html><meta charset="utf-8"><style>
      * { box-sizing: border-box; margin: 0; }
      body { width: 1440px; height: 900px; overflow: hidden; display: grid; grid-template-columns: 1fr ${name === "banners" ? 760 : 620}px; align-items: center; gap: 40px; padding: 0 80px 0 110px; font-family: system-ui;
        background: ${look === "dark" ? "linear-gradient(150deg, #1d3a2d, #101513 65%)" : "linear-gradient(150deg, #cfe5d9, #f4f6f5 65%)"}; color: ${look === "dark" ? "#eef5f1" : "#14231c"}; }
      h1 { font-size: 64px; line-height: 1.06; letter-spacing: -.03em; font-weight: 700; } p { margin-top: 22px; font-size: 26px; line-height: 1.4; opacity: .75; }
      .window { position: relative; justify-self: center; border-radius: 14px; overflow: hidden; box-shadow: 0 30px 70px #0005, 0 0 0 1px #0002; } .window img { display: block; width: 100%; }
      .window i { position: absolute; top: calc(var(--unit, 1) * 8.5px); width: 15px; height: 15px; border-radius: 50%; } .window i:nth-of-type(1) { left: 8.5px; background: #ff5f57; } .window i:nth-of-type(2) { left: 31.5px; background: #febc2e; } .window i:nth-of-type(3) { left: 54.5px; background: #28c840; }
      .pair { display: flex; gap: 24px; } figure { flex: 1; } figure img { width: 100%; display: block; border-radius: 12px; box-shadow: 0 20px 50px #0003; } figcaption { margin-top: 16px; text-align: center; font-size: 20px; font-weight: 600; opacity: .8; }
      ${name === "bar" ? ".window i { display: none; } .window img { margin-top: -53px; }" : ""}
    </style><div><h1>${title}</h1><p>${text}</p></div>${picture}`);
    const png = join(work, "shot.png");
    execFileSync(chrome, ["--headless=new", `--user-data-dir=${join(work, "chrome")}`, "--no-first-run", "--hide-scrollbars", "--force-device-scale-factor=2", "--window-size=1440,900", `--screenshot=${png}`, `file://${html}`], { stdio: "ignore", timeout: 30_000 });
    // The store takes no transparency.
    execFileSync("sips", ["-s", "format", "jpeg", "-s", "formatOptions", "92", png, "--out", join(out, `${index + 1}-${name}.jpg`)], { stdio: "ignore" });
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
