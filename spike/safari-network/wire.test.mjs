// The line between the Mac app and its system extension, without installing either. It needs a
// Mac with a Secure Enclave, for the certificate's key.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";

const root = resolve(import.meta.dirname, "../..");

test("the app's line to the system extension", { timeout: 90_000 }, (t) => {
  // Short, as the blocker's socket goes in it.
  const dir = mkdtempSync(join(tmpdir(), "wire-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  // Its own rules, so that it fetches no lists.
  writeFileSync(join(dir, "rules.txt"), "news.test##.promo\n");
  execFileSync("cargo", ["rustc", "--locked", "--release", "--lib", "--crate-type", "staticlib"], { cwd: join(root, "app"), stdio: ["ignore", "ignore", "inherit"] });
  const from = (folder, ...names) => names.map((name) => join(root, "mac", folder, `${name}.swift`));
  const program = join(dir, "wire");
  execFileSync("swiftc", ["-swift-version", "5", "-suppress-warnings", join(import.meta.dirname, "wire/main.swift"),
    ...from("Extensions/Network", "Reception", "RootKey"), ...from("Extensions/Safari", "Link"),
    ...from("Sources/Ad150Kit", "ListChoices", "PageScripts", "Wire"), "-o", program,
    "-import-objc-header", join(root, "mac/Sources/CAd150/include/ad150.h"), join(root, "app/target/release/libad150.a"),
    "-framework", "Security", "-framework", "CoreFoundation", "-framework", "SystemConfiguration"], { stdio: "inherit" });
  const { status, stdout, stderr } = spawnSync(program, [dir], { encoding: "utf8", timeout: 30_000 });
  for (const line of stdout.split("\n").filter((line) => /^(ok|WRONG) /.test(line))) t.diagnostic(line);
  // It could also have ended early, and well.
  assert.match(stdout, /^done$/m);
  assert.equal(status, 0, `${stdout}\n${stderr}`);
});
