// Writes the lists that the Mac app and its network extension carry, from the ones all of
// ad150 shares.
//   node mac/data.mjs APP_FOLDER EXTENSION_FOLDER
//   node mac/data.mjs APP_FOLDER                     for ad150 Lite, which is for Safari alone
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { NEVER_DECRYPT } from "../extension/never-decrypt.js";

const [app, extension] = process.argv.slice(2);
const { macos } = JSON.parse(readFileSync(resolve(import.meta.dirname, "../app/data/browsers.json"), "utf8"));
// Safari comes with macOS, and needs no messaging host here.
const browsers = [{ name: "Safari", team: "Apple", identifiers: ["com.apple.Safari"] }, ...(extension ? macos : [])];
for (const folder of [app, extension].filter(Boolean)) writeFileSync(join(folder, "browsers.json"), JSON.stringify(browsers));
if (extension) writeFileSync(join(extension, "never-decrypt.json"), JSON.stringify(NEVER_DECRYPT));
