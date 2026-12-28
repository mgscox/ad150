// Draws the icon of the window for Linux from the Mac app's, with real Chrome:
//   node tools/linux-icon.mjs
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { drawing } from "./draw-icon.mjs";

// One size, which desktops scale. A little room around it, as GNOME's own icons have.
await drawing(async (draw) => {
  writeFileSync(join(import.meta.dirname, "../linux/app.ad150.App.png"), await draw(256, 232));
});
