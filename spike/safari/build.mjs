// Builds the Mac app that carries the Safari extension. Nothing is installed: Safari
// learns of the extension only when the app is opened.
//   node spike/safari/build.mjs
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const here = import.meta.dirname;
const product = resolve(here, "../../extension");
const id = "com.ad150.safari-trial";

export const plist = (value) => {
  const xml = (value) => typeof value === "string" ? `<string>${value}</string>`
    : value === true ? "<true/>"
    : Array.isArray(value) ? `<array>${value.map(xml).join("")}</array>`
    : `<dict>${Object.entries(value).map(([key, value]) => `<key>${key}</key>${xml(value)}`).join("")}</dict>`;
  return `<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0">${xml(value)}</plist>\n`;
};

export function build(out = join(here, "build")) {
  const app = join(out, "ad150 Safari trial.app");
  const appex = join(app, "Contents/PlugIns/ad150 Extension.appex");
  rmSync(app, { recursive: true, force: true });
  for (const bundle of [app, appex]) for (const part of ["MacOS", "Resources"]) mkdirSync(join(bundle, "Contents", part), { recursive: true });

  const about = { CFBundleShortVersionString: "0.1.0", CFBundleVersion: "1", CFBundleInfoDictionaryVersion: "6.0", CFBundleDevelopmentRegion: "en", CFBundleSupportedPlatforms: ["MacOSX"], LSMinimumSystemVersion: "26.0" };
  writeFileSync(join(app, "Contents/Info.plist"), plist({
    ...about, CFBundleIdentifier: id, CFBundleName: "ad150 Safari trial", CFBundleExecutable: "trial", CFBundlePackageType: "APPL", NSPrincipalClass: "NSApplication",
  }));
  writeFileSync(join(appex, "Contents/Info.plist"), plist({
    ...about, CFBundleIdentifier: `${id}.Extension`, CFBundleName: "ad150 Extension", CFBundleDisplayName: "ad150 Safari trial", CFBundleExecutable: "extension", CFBundlePackageType: "XPC!",
    NSExtension: { NSExtensionPointIdentifier: "com.apple.Safari.web-extension", NSExtensionPrincipalClass: "ad150_extension.SafariWebExtensionHandler" },
  }));

  const resources = join(appex, "Contents/Resources");
  cpSync(join(here, "extension"), resources, { recursive: true });
  const shared = ["scriptlets", "procedural.js", "hide.js", "consent.js", "cookie-banners.js", "sites.js", "never-decrypt.js", "settings.js", "popup.css", "LICENSE"];
  for (const name of shared) cpSync(join(product, name), join(resources, name), { recursive: true });

  const swift = (...args) => execFileSync("swiftc", ["-O", "-target", `${process.arch === "arm64" ? "arm64" : "x86_64"}-apple-macos26.0`, ...args], { stdio: "inherit" });
  swift(join(here, "app/main.swift"), join(here, "app/Link.swift"), "-o", join(app, "Contents/MacOS/trial"));
  swift("-parse-as-library", "-application-extension", "-module-name", "ad150_extension", "-Xlinker", "-e", "-Xlinker", "_NSExtensionMain",
    join(here, "app/Handler.swift"), join(here, "app/Link.swift"), "-o", join(appex, "Contents/MacOS/extension"));

  // Safari only runs extensions that are sandboxed. This one may reach ad150's socket and nothing else.
  const entitlements = join(out, "entitlements.plist");
  writeFileSync(entitlements, plist({
    "com.apple.security.app-sandbox": true,
    "com.apple.security.temporary-exception.sbpl": [`(allow network-outbound (literal ${JSON.stringify(join(homedir(), "Library/Application Support/ad150-safari-trial/control.sock"))}))`],
  }));
  // "-" signs with no identity, which is why Safari has to be told to allow it.
  for (const bundle of [appex, app]) execFileSync("codesign", ["--force", "--sign", "-", "--entitlements", entitlements, bundle], { stdio: ["ignore", "ignore", "pipe"] });
  return { app, appex };
}

if (import.meta.main) console.log(build().app);
