// Makes the extension's manifest ad150 Lite's: without the files of uBlock's scripts.
//   node manifest.mjs manifest.json
import { readFileSync, writeFileSync } from "node:fs";

const [file] = process.argv.slice(2);
const manifest = JSON.parse(readFileSync(file, "utf8"));
manifest.name = "ad150 Lite";
manifest.description = "Blocks ads, and answers cookie banners. Needs the ad150 Lite app.";
manifest.content_scripts = manifest.content_scripts
  .map((entry) => ({ ...entry, js: entry.js.filter((path) => !path.startsWith("scriptlets/")) }))
  .filter(({ js }) => js.length);
manifest.permissions.push("alarms", "declarativeNetRequest", "declarativeNetRequestFeedback");
manifest.background.scripts.push("blocking.js");
writeFileSync(file, `${JSON.stringify(manifest, null, 2)}\n`);
