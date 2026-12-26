// Builds the network extension trial. Installs nothing.
//   node spike/safari-network/build.mjs [BROWSER...]   only these, such as Safari
// macOS starts a network extension only if a provisioning profile allows it. Put them in
// profiles/ as app and Network.provisionprofile. Without them the app is built, but
// cannot be switched on.
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { NEVER_DECRYPT } from "../../extension/never-decrypt.js";
import { build as buildFirst, plist } from "../safari/build.mjs";
import { join, resolve } from "node:path";

const here = import.meta.dirname;
const root = resolve(here, "../..");
export const swift = (...args) => execFileSync("swiftc", ["-O", "-swift-version", "5", "-target", `${process.arch === "arm64" ? "arm64" : "x86_64"}-apple-macos26.0`, ...args], { stdio: "inherit" });

/** The blocker as a library, and what linking it takes. */
export function blocker() {
  execFileSync("cargo", ["build", "--locked", "--release", "--example", "network_extension"], { cwd: join(root, "app"), stdio: ["ignore", "ignore", "inherit"] });
  return ["-import-objc-header", join(here, "provider/ad150.h"), join(root, "app/target/release/examples/libnetwork_extension.a"),
    "-framework", "Security", "-framework", "CoreFoundation", "-framework", "SystemConfiguration"];
}

export const provider = (...names) => names.map((name) => join(here, "provider", name));

const id = "com.ad150.network-trial";

export const group = () => `${team()}.com.ad150`;

/** The developer team in the signing certificate, which names the shared folder. */
function team() {
  const certificate = execFileSync("security", ["find-certificate", "-c", "Apple Development", "-p"], { encoding: "utf8" });
  return /OU ?= ?(\w{10})/.exec(execFileSync("openssl", ["x509", "-noout", "-subject"], { input: certificate, encoding: "utf8" }))[1];
}

export function build(out = join(here, "build"), only = []) {
  const [shared, app] = [group(), join(out, "ad150 network trial.app")];
  rmSync(app, { recursive: true, force: true });
  const about = { CFBundleShortVersionString: "0.1.0", CFBundleVersion: "1", CFBundleInfoDictionaryVersion: "6.0", CFBundleDevelopmentRegion: "en", CFBundleSupportedPlatforms: ["MacOSX"], LSMinimumSystemVersion: "26.0", Ad150Group: shared };
  const bundle = (path, name, info) => {
    for (const part of ["MacOS", "Resources"]) mkdirSync(join(path, "Contents", part), { recursive: true });
    writeFileSync(join(path, "Contents/Info.plist"), plist({ ...about, CFBundleExecutable: name, ...info }));
    return join(path, "Contents/MacOS", name);
  };
  const inside = (name) => join(app, `Contents/PlugIns/${name}.appex`);
  const asExtension = ["-parse-as-library", "-application-extension", "-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"];

  swift(join(here, "app/Settings.swift"), join(here, "app/Setup.swift"), join(here, "app/main.swift"), ...provider("Browser.swift", "Shared.swift", "Trust.swift"), "-o", bundle(app, "trial", { CFBundleIdentifier: id, CFBundleName: "ad150 network trial", CFBundlePackageType: "APPL", NSPrincipalClass: "NSApplication" }));

  const network = bundle(inside("Network"), "network", {
    CFBundleIdentifier: `${id}.Network`, CFBundleName: "ad150 Network", CFBundlePackageType: "XPC!",
    NSExtension: { NSExtensionPointIdentifier: "com.apple.networkextension.app-proxy", NSExtensionPrincipalClass: "ad150_network.Provider" },
  });
  swift(...asExtension, "-module-name", "ad150_network", ...provider("Browser.swift", "Browsers.swift", "Provider.swift", "Relay.swift", "RootKey.swift", "Shared.swift", "Trust.swift"), "-lbsm", "-o", network, ...blocker());
  writeFileSync(join(inside("Network"), "Contents/Resources/never-decrypt.json"), JSON.stringify(NEVER_DECRYPT));
  // The product's list, and Safari, which needs no messaging host here.
  const { macos } = JSON.parse(readFileSync(join(root, "app/data/browsers.json"), "utf8"));
  const browsers = JSON.stringify([{ name: "Safari", team: "Apple", identifiers: ["com.apple.Safari"] }, ...macos]
    .filter(({ name }) => only.length === 0 || only.includes(name)));
  for (const part of [app, inside("Network")]) writeFileSync(join(part, "Contents/Resources/browsers.json"), browsers);

  const safari = bundle(inside("Extension"), "extension", {
    CFBundleIdentifier: `${id}.Extension`, CFBundleName: "ad150 Extension", CFBundleDisplayName: "ad150 network trial", CFBundlePackageType: "XPC!",
    NSExtension: { NSExtensionPointIdentifier: "com.apple.Safari.web-extension", NSExtensionPrincipalClass: "ad150_extension.SafariWebExtensionHandler" },
  });
  swift(...asExtension, "-module-name", "ad150_extension", join(here, "safari/Handler.swift"), ...provider("Shared.swift"), join(here, "../safari/app/Link.swift"), "-o", safari);
  // The pages and scripts are the first trial's.
  cpSync(join(buildFirst(out).appex, "Contents/Resources"), join(inside("Extension"), "Contents/Resources"), { recursive: true });

  const profile = (name) => join(here, "profiles", `${name}.provisionprofile`);
  const signed = ["app", "Network"].every((name) => existsSync(profile(name)));
  const sandbox = { "com.apple.security.app-sandbox": true, "com.apple.security.application-groups": [shared] };
  const web = { "com.apple.security.network.client": true };
  const proxies = { "com.apple.developer.networking.networkextension": ["app-proxy-provider"] };
  const parts = [["Extension", inside("Extension"), `${id}.Extension`, sandbox], ["Network", inside("Network"), `${id}.Network`, { ...sandbox, ...web, ...proxies, "keychain-access-groups": [`${team()}.${id}.Network`] }], ["app", app, id, { ...sandbox, ...proxies }]];
  for (const [name, path, identifier, wants] of parts) {
    const allowed = signed && name !== "Extension"; // Which asks for nothing that needs one.
    if (allowed) cpSync(profile(name), join(path, "Contents/embedded.provisionprofile"));
    const entitlements = join(out, `${name}.plist`);
    const who = { "com.apple.application-identifier": `${team()}.${identifier}`, "com.apple.developer.team-identifier": team() };
    writeFileSync(entitlements, plist(signed ? { ...wants, ...(allowed ? who : {}) } : { "com.apple.security.app-sandbox": true }));
    execFileSync("codesign", ["--force", "--sign", signed ? "Apple Development" : "-", "--entitlements", entitlements, path], { stdio: ["ignore", "ignore", "pipe"] });
  }
  return { app, signed };
}

if (import.meta.main) {
  const { app, signed } = build(undefined, process.argv.slice(2));
  console.log(app, signed ? "" : "(no profiles, so it cannot be switched on)");
}
