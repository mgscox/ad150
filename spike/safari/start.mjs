// Runs ad150 for the Safari trial, in this window, until Control-C.
//   node spike/safari/start.mjs [--log-requests]
import { spawn } from "node:child_process";
import { createHash, X509Certificate } from "node:crypto";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";

process.env.AD150_BUILD ??= "release";
const { makeRoot, proxyBinary, writePac } = await import("./harness.mjs");
const stop = (why) => (console.error(why), process.exit(1));

if (!existsSync(proxyBinary)) stop("Build it first: (cd app && cargo build --release --example safari_trial)");
const dir = join(homedir(), "Library/Application Support/ad150-safari-trial");
mkdirSync(dir, { recursive: true, mode: 0o700 });
const root = join(dir, "root.pem");
if (!existsSync(root)) makeRoot(dir, 14);
// A new one would need trusting all over again, so that is left to the person.
const { validTo } = new X509Certificate(readFileSync(root));
if (new Date(validTo) < new Date()) stop(`The trial's certificate ran out on ${validTo}. Undo the trial, then start again.`);
writePac(dir);
// macOS remembers a rules file by its address, so other rules need another address.
const version = createHash("sha256").update(readFileSync(join(dir, "proxy.pac"))).digest("hex").slice(0, 6);

// Fixed ports, because the Mac's proxy setting has to name one of them.
const child = spawn(proxyBinary, ["--dir", dir, "--pac", join(dir, "proxy.pac"), "--port", "15015", "--pac-port", "15016", "--lists", join(import.meta.dirname, "../../app/lists"), ...process.argv.slice(2)], { stdio: ["ignore", "pipe", "inherit"] });
createInterface({ input: child.stdout }).on("line", (line) => {
  const entry = JSON.parse(line);
  if (entry.event === "listening") {
    console.log(`ad150 is running for Safari.\nRules file: http://127.0.0.1:${entry.pacPort}/${version}.pac\nCertificate good until ${validTo}\nPress Control-C to stop.`);
  } else if (entry.event === "stopped") console.log("ad150 stopped. Safari now connects directly.");
  else if (entry.event === "lists updated") console.log(`Updated lists: ${entry.lists.join(", ")}`);
  else if (entry.event === "list not updated") console.log(`Could not update ${entry.list} (${entry.why}). Still using the copy from before, if there is one.`);
  else console.log(line);
});
child.once("exit", (code) => process.exit(code ?? 0));
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => child.kill(signal));
