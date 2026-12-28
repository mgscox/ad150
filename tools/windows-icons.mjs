// Draws the Windows app's icons from the Mac app's, with real Chrome:
//   node tools/windows-icons.mjs
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { drawing } from "./draw-icon.mjs";

const SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256];
// The second is for when nothing is being blocked.
const ICONS = { ad150: undefined, "ad150-off": ["#8a9099", "#5f656d"] };

/** Pictures in one file, each a PNG, which Windows has read since Vista. */
function ico(pictures) {
  const header = Buffer.alloc(6 + 16 * pictures.length);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(pictures.length, 4);
  let at = header.length;
  pictures.forEach(({ size, png }, index) => {
    const entry = 6 + 16 * index;
    header.writeUInt8(size % 256, entry); // 0 stands for 256.
    header.writeUInt8(size % 256, entry + 1);
    header.writeUInt16LE(1, entry + 4);
    header.writeUInt16LE(32, entry + 6);
    header.writeUInt32LE(png.length, entry + 8);
    header.writeUInt32LE(at, entry + 12);
    at += png.length;
  });
  return Buffer.concat([header, ...pictures.map(({ png }) => png)]);
}

await drawing(async (draw) => {
  for (const [name, colors] of Object.entries(ICONS)) {
    const pictures = [];
    for (const size of SIZES) pictures.push({ size, png: await draw(size, size, colors) });
    writeFileSync(join(import.meta.dirname, "../windows/icon", `${name}.ico`), ico(pictures));
  }
});
