// Draws the Chrome extension's icons from the Mac app's, with real Chrome:
//   node tools/store-icons.mjs
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { drawing } from "./draw-icon.mjs";

// The store wants 96 of the 128 pixels filled. In the toolbar every pixel counts.
const SIZES = { 16: 16, 32: 32, 48: 44, 128: 96 };

await drawing(async (draw) => {
  for (const [size, filled] of Object.entries(SIZES)) {
    writeFileSync(join(import.meta.dirname, "../store/icons", `${size}.png`), await draw(+size, filled));
  }
});
