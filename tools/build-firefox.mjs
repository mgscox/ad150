// Puts together the extension as Firefox takes it:
//   node tools/build-firefox.mjs FOLDER [--zip] [--version VERSION]
// It is extension/ with another manifest. Firefox has no service worker for an extension, and knows an
// extension by a name in its manifest, not by a key. --zip also makes FOLDER.xpi. --version gives it another
// version than extension/ has: Mozilla signs each version once, so a release has it be its own.
import { execFileSync } from "node:child_process";
import { cpSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const root = join(import.meta.dirname, "..");
/** The name that linux/firefox-host.json lets in. */
export const ID = "ad150@ad150.app";
// The oldest that has all of it: the last to arrive was naming one document of a tab, to style it.
const OLDEST = "153.0";

export function buildFirefox(folder, version) {
  rmSync(folder, { recursive: true, force: true });
  cpSync(join(root, "extension"), folder, { recursive: true });
  const file = join(folder, "manifest.json");
  const { key, minimum_chrome_version, background, ...manifest } = JSON.parse(readFileSync(file, "utf8"));
  const firefox = {
    ...manifest,
    ...(version ? { version } : {}),
    background: { scripts: [background.service_worker], type: background.type },
    browser_specific_settings: {
      // ad150 itself is on the same computer, and the extension tells nobody else anything.
      gecko: { id: ID, strict_min_version: OLDEST, data_collection_permissions: { required: ["none"] } },
    },
  };
  writeFileSync(file, `${JSON.stringify(firefox, null, 2)}\n`);
}

if (import.meta.filename === process.argv[1]) {
  const [folder, ...options] = process.argv.slice(2);
  if (!folder) throw new Error("usage: node tools/build-firefox.mjs FOLDER [--zip] [--version VERSION]");
  const at = options.indexOf("--version");
  buildFirefox(folder, at < 0 ? undefined : options[at + 1]);
  if (options.includes("--zip")) {
    const xpi = `${resolve(folder)}.xpi`;
    rmSync(xpi, { force: true });
    execFileSync("zip", ["-qrX", xpi, "."], { cwd: folder });
  }
}
