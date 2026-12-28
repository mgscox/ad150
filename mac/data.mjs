// Writes the lists that the Mac app and its network extension carry, from the ones all of
// ad150 shares.
//   node mac/data.mjs APP_FOLDER EXTENSION_FOLDER
//   node mac/data.mjs APP_FOLDER                     for ad150 Lite, which is for Safari alone
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { NEVER_DECRYPT } from "../extension/never-decrypt.js";

// macOS itself accepts only Apple's own certificates here, whatever the user trusts, so Safari
// would refuse ad150's. Whole domains where most of a domain's hosts are like that, or new ones
// turn up. From CertificatePinning.plist, which spike/mac-data.test.mjs compares this with.
const APPLE_ONLY = [
  "apple.com", "cdn-apple.com", "icloud.com", "icloud.com.cn", "apple-cloudkit.com", "itunes.com", "mzstatic.com",
  "appsto.re", "smoot.apple.cn", "apple.channel.support", "apple-programs.com", "apple-studies.com",
  "api-sk.shazam.com", "kit.shazam.com", "kit-cdn.shazam.com",
];

const [app, extension] = process.argv.slice(2);
const { macos } = JSON.parse(readFileSync(resolve(import.meta.dirname, "../app/data/browsers.json"), "utf8"));
// Safari comes with macOS, and needs no messaging host here.
const browsers = [{ name: "Safari", team: "Apple", identifiers: ["com.apple.Safari"] }, ...(extension ? macos : [])];
for (const folder of [app, extension].filter(Boolean)) writeFileSync(join(folder, "browsers.json"), JSON.stringify(browsers));
if (extension) writeFileSync(join(extension, "never-decrypt.json"), JSON.stringify([...NEVER_DECRYPT, ...APPLE_ONLY]));
