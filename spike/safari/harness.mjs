// The trial's parts, run together without Safari: the proxy, the built extension,
// and a throwaway app with Safari's engine.
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { NEVER_DECRYPT } from "../../extension/never-decrypt.js";
import { buildPac } from "../../extension/pac.js";
import { build } from "./build.mjs";

const here = import.meta.dirname;
export const proxyBinary = resolve(here, "../../app/target", process.env.AD150_BUILD ?? "debug", "examples/safari_trial");

const children = new Set();
process.once("exit", () => children.forEach((child) => child.kill("SIGKILL")));

function start(command, args, heard) {
  const child = spawn(command, args, { stdio: ["pipe", "pipe", "inherit"] });
  children.add(child);
  child.stdin.on("error", () => {}); // It has gone. Its exit says so.
  const exited = new Promise((resolve) => child.once("exit", (code) => (children.delete(child), resolve(code))));
  createInterface({ input: child.stdout }).on("line", (line) => heard(JSON.parse(line)));
  return { child, exited, tell: (line) => child.stdin.write(line + "\n") };
}

/** A root certificate nobody trusts yet, good for `days`. */
export function makeRoot(dir, days) {
  execFileSync("openssl", ["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", String(days),
    "-keyout", "root-key.pem", "-out", "root.pem", "-subj", "/CN=ad150 Safari trial", "-addext", "keyUsage=critical,keyCertSign",
    "-addext", "basicConstraints=critical,CA:TRUE,pathlen:0"], { cwd: dir, stdio: "ignore" });
  chmodSync(join(dir, "root-key.pem"), 0o600);
}

// The proxy fills in its own port. Other apps read these rules too, and ad150 hangs up
// on them. They then connect directly, except for http: addresses, where Apple's
// networking gives up instead. So those are never sent here.
export const writePac = (dir) => writeFileSync(join(dir, "proxy.pac"), `${buildPac({ port: 0, neverDecrypt: NEVER_DECRYPT })}
const route = FindProxyForURL;
FindProxyForURL = (url, host) => (url.startsWith("http:") ? "DIRECT" : route(url, host));
`);

/** Builds the extension and the browser, once for any number of worlds. */
export function prepare(options) {
  const dir = mkdtempSync(join(tmpdir(), "ad150-safari-"));
  process.once("exit", () => rmSync(dir, { recursive: true, force: true }));
  const { appex } = build(dir, options);
  const browser = join(dir, "browser");
  execFileSync("swiftc", ["-O", join(here, "browser/main.swift"), join(here, "../../mac/Extensions/Safari/Link.swift"), "-o", browser], { stdio: "inherit" });
  return { appex, browser };
}

export async function startProxy(dir, args) {
  writePac(dir);
  const log = [];
  const waiting = new Set();
  const proxy = start(proxyBinary, ["--dir", dir, "--pac", join(dir, "proxy.pac"), "--log-requests", ...args], (entry) => {
    log.push(entry);
    for (const waiter of [...waiting]) if (waiter.matches(entry)) (waiting.delete(waiter), waiter.resolve(entry));
  });
  const logged = (matches) => {
    const found = log.find(matches);
    return found ? Promise.resolve(found) : new Promise((resolve) => waiting.add({ matches, resolve }));
  };
  const listening = await Promise.race([
    logged(({ event }) => event === "listening"),
    proxy.exited.then(() => Promise.reject(new Error("the proxy did not start"))),
  ]);
  return { ...proxy, ...listening, log, logged };
}

/** Pass `link`, the proxy's folder, to load the extension. */
export async function startBrowser({ browser, appex }, dir, link, { root = "root.pem" } = {}) {
  execFileSync("openssl", ["x509", "-in", join(dir, root), "-outform", "der", "-out", join(dir, "root.der")]);
  const replies = [];
  const app = start(browser, [join(dir, "root.der"), ...(link ? [appex, link] : [])], (message) => {
    if (message.event.endsWith("error")) return console.error(message);
    replies.shift()?.(message);
  });
  const next = () => Promise.race([
    new Promise((resolve) => replies.push(resolve)),
    app.exited.then(() => Promise.reject(new Error("the browser closed"))),
  ]);
  const ready = await next();
  if (ready.event !== "ready") throw new Error(ready.error);
  const run = (verb) => async (code) => {
    app.tell(`${verb} ${code.replace(/\s*\n\s*/g, " ")}`);
    const { value, error } = await next();
    if (error) throw new Error(error);
    return value;
  };
  return {
    pid: ready.pid,
    use: (port) => app.tell(`proxy ${port}`),
    go: (url) => (app.tell(`go ${url}`), next()),
    run: run("js"),
    inPopup: run("popup"),
    close: async () => (app.child.kill("SIGKILL"), app.exited),
  };
}
