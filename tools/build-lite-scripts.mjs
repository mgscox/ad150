// Tells the app which scripts ad150 Lite has, from the scripts themselves:
//   node tools/build-lite-scripts.mjs
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { ALIASES, runInPage, TRUSTED } from "../mac/Extensions/Safari/lite/page-scripts.js";

// Lists may or may not end the names with `.js`.
const dotted = (name) => `${name}.js`;
const table = runInPage().map((name) => ({ name, aliases: [dotted(name), ...(ALIASES[name] ?? []).flatMap((alias) => [alias, dotted(alias)])], trusted: TRUSTED.includes(name) }));
writeFileSync(join(import.meta.dirname, "../app/data/lite-scripts.json"), `${JSON.stringify(table, null, 1)}\n`);
