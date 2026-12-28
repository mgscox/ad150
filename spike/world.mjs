// Everything one scenario needs: a local website, the app, and Chrome with the
// extension. Each world is separate, so scenarios can run side by side.
import { execFileSync, spawn } from "node:child_process";
import { createHash, X509Certificate } from "node:crypto";
import { once } from "node:events";
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import http2 from "node:http2";
import https from "node:https";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { startChrome } from "./chrome.mjs";

const root = resolve(import.meta.dirname, "..");
const ownExtension = join(root, "extension");
// AD150_BUILD=release measures the optimised build.
const bin = (name) => join(root, "app/target", process.env.AD150_BUILD ?? "debug", name);

const { key } = JSON.parse(readFileSync(join(ownExtension, "manifest.json")));
const extensionId = createHash("sha256").update(Buffer.from(key, "base64")).digest("hex")
  .slice(0, 32).replace(/./g, (digit) => String.fromCharCode(97 + parseInt(digit, 16)));

const listen = async (server) => {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return server.address().port;
};

function startApp(dir, args) {
  const child = spawn(bin("ad150-app"), ["--log-requests", ...args], {
    env: { ...process.env, AD150_DIR: dir }, stdio: ["ignore", "pipe", "inherit"],
  });
  process.once("exit", () => child.kill("SIGKILL"));
  const log = [];
  const waiting = new Set();
  createInterface({ input: child.stdout }).on("line", (line) => {
    const entry = JSON.parse(line);
    log.push(entry);
    for (const waiter of [...waiting]) if (waiter.matches(entry)) (waiting.delete(waiter), waiter.resolve(entry));
  });
  const logged = (matches) => {
    const found = log.find(matches);
    return found ? Promise.resolve(found) : new Promise((resolve) => waiting.add({ matches, resolve }));
  };
  return {
    child, log, logged,
    actions: (host) => log.filter((entry) => entry.host === host).map((entry) => entry.action),
    signal: (name) => child.kill(name),
    kill: async () => {
      if (child.exitCode !== null || child.signalCode !== null) return;
      const gone = once(child, "exit");
      child.kill("SIGKILL");
      await gone;
    },
  };
}

// The extension with nothing to run in pages: it only sends Chrome's connections to the app.
export function routingOnly() {
  const folder = mkdtempSync(join(tmpdir(), "ad150-routing-"));
  process.once("exit", () => rmSync(folder, { recursive: true, force: true }));
  cpSync(ownExtension, folder, { recursive: true });
  const { content_scripts: _, ...manifest } = JSON.parse(readFileSync(join(ownExtension, "manifest.json"), "utf8"));
  writeFileSync(join(folder, "manifest.json"), JSON.stringify(manifest));
  return folder;
}

// Each app and Chrome is killed if the test process dies first.
process.setMaxListeners(50);

export async function createWorld({ appArgs = [], chromeArgs = [], rules = "||ads.test^\n/ads/*", trustedRules = "", pages = {}, hosts: aliases = {}, http2: useHttp2 = false, app: withApp = true, chrome: withChrome = true, extension = ownExtension, inPage } = {}) {
  const cleanup = [];
  const dir = mkdtempSync(join(tmpdir(), "ad150-"));
  cleanup.push(() => rmSync(dir, { recursive: true, force: true, maxRetries: 5 }));
  const destroy = async () => {
    for (const step of cleanup.reverse()) await step();
  };
  try {
    // Made-up hostnames; Chrome and the app are both told where they live.
    const hosts = ["one.test", "two.test", "three.test", "four.test", "bank.test", "ads.test", "private.test", "chromewebstore.google.com"];
    const openssl = (...args) => execFileSync("openssl", args, { cwd: dir, stdio: "ignore" });
    const newKey = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"];
    const authority = (name) => openssl("req", "-x509", ...newKey, "-keyout", `${name}-key.pem`, "-out", `${name}.pem`,
      "-days", "30", "-subj", `/CN=${name}`, "-addext", "keyUsage=critical,keyCertSign");
    // "root" is the app's own, made in advance so that Chrome can be told about it.
    // "site-ca" vouches for the test website.
    authority("root");
    authority("site-ca");
    chmodSync(join(dir, "root-key.pem"), 0o600);
    openssl("req", "-new", ...newKey, "-keyout", "key.pem", "-out", "site.csr", "-subj", "/CN=site");
    writeFileSync(join(dir, "ext"), `subjectAltName=${hosts.map((host) => `DNS:${host}`).join()}\nextendedKeyUsage=serverAuth`);
    openssl("x509", "-req", "-in", "site.csr", "-CA", "site-ca.pem", "-CAkey", "site-ca-key.pem", "-days", "7",
      "-extfile", "ext", "-out", "site.pem");
    // Made by nobody anyone trusts.
    openssl("req", "-x509", ...newKey, "-keyout", "bad-key.pem", "-out", "bad.pem", "-days", "7", "-subj", "/CN=bad.test",
      "-addext", "subjectAltName=DNS:bad.test");
    const read = (name) => readFileSync(join(dir, name), "utf8");
    // Chrome accepts a chain holding one of these keys. It stands in for installing
    // the root on this machine, which tests must not do. The site sends its
    // authority along for the same reason.
    const trusted = ["root.pem", "site-ca.pem"].map((name) =>
      createHash("sha256").update(new X509Certificate(read(name)).publicKey.export({ type: "spki", format: "der" })).digest("base64"));

    const answer = (request, response) => {
      response.setHeader("content-type", "text/html");
      // No reuse, so every page load has to choose a route afresh.
      if (request.httpVersionMajor === 1) response.setHeader("connection", "close");
      response.setHeader("access-control-allow-origin", request.headers.origin ?? "*");
      response.setHeader("access-control-allow-credentials", "true");
      response.setHeader("access-control-allow-headers", "content-type");
      const page = pages[request.url];
      if (typeof page === "function") return page(request, response);
      if (page) response.setHeader("cache-control", "max-age=600");
      for (const [name, value] of Object.entries(page?.headers ?? {})) response.appendHeader(name, value);
      if (page) return response.end(`<!doctype html>${page.body ?? page}`);
      response.end(`hello from ${(request.headers.host ?? request.headers[":authority"]).split(":")[0]}`);
    };
    const web = http.createServer(answer);
    const identity = { key: read("key.pem"), cert: read("site.pem") + read("site-ca.pem") };
    const secure = useHttp2 ? http2.createSecureServer(identity, answer)
      : https.createServer({ ...identity, ALPNProtocols: ["http/1.1"] }, answer);
    // A server of its own: as a second identity on the one above, it would be sent along
    // with "site-ca", which Chrome is told to accept.
    const bad = https.createServer({ key: read("bad-key.pem"), cert: read("bad.pem"), ALPNProtocols: ["http/1.1"] }, answer);
    const connections = new Set();
    for (const server of [secure, bad]) {
      server.on("connection", (socket) => connections.add(socket.once("close", () => connections.delete(socket))));
    }
    cleanup.push(() => (web.closeAllConnections(), web.close()));
    cleanup.push(() => (secure.close(), bad.close(), connections.forEach((socket) => socket.destroy())));
    const ports = { http: await listen(web), https: await listen(secure), bad: await listen(bad) };
    const portOf = (host) => (host === "bad.test" ? ports.bad : ports.https);

    writeFileSync(join(dir, "rules.txt"), rules);
    // These may use the scripts that others may not, as uBlock's own lists do.
    writeFileSync(join(dir, "trusted.txt"), trustedRules);
    // The app's own settings for putting scripts into pages, with these changes. Without `inPage` it puts
    // none in, so that what a test sees is the extension's doing.
    const settings = JSON.parse(readFileSync(join(root, "app/data/in-page.json"), "utf8"));
    writeFileSync(join(dir, "in-page.json"), JSON.stringify({ ...settings, ...(inPage ?? { enabled: false }) }));
    const resolveArgs = [...hosts, "bad.test"].flatMap((host) => ["--resolve", `${host}=127.0.0.1:${portOf(host)}${aliases[host] ? `=${aliases[host]}` : ""}`]);
    const plainArgs = ["--resolve", `plain.test=127.0.0.1:${ports.http}`];
    const launchApp = async (extra = []) => {
      const app = startApp(dir, ["--filter-list", join(dir, "rules.txt"), "--trusted-list", join(dir, "trusted.txt"), "--trust-root", join(dir, "site-ca.pem"), ...resolveArgs, ...plainArgs, ...appArgs, ...extra]);
      cleanup.push(app.kill);
      app.port = (await app.logged(({ event }) => event === "listening")).port;
      return app;
    };
    const app = withApp ? await launchApp() : null;

    const url = (host) => `https://${host}:${portOf(host)}/`;
    // For browsers other than Chrome, and apps other than ad150's.
    const trustArgs = ["--host-resolver-rules=MAP *.test 127.0.0.1", `--ignore-certificate-errors-spki-list=${trusted}`];
    if (!withChrome) return { app, dir, url, resolveArgs, trustArgs, destroy };

    const profile = join(dir, "profile");
    mkdirSync(join(profile, "NativeMessagingHosts"), { recursive: true });
    writeFileSync(join(profile, "NativeMessagingHosts/com.ad150.host.json"), JSON.stringify({
      name: "com.ad150.host", description: "ad150", type: "stdio", path: bin("ad150-host"),
      allowed_origins: [`chrome-extension://${extensionId}/`],
    }));
    const chrome = await startChrome({
      profile, env: { AD150_DIR: dir },
      args: [...trustArgs, ...chromeArgs],
    });
    cleanup.push(chrome.close);
    const worker = await chrome.loadExtension(extension, extensionId);
    // Waits for a status after change number `after` that satisfies `condition`.
    const status = (condition, after = 0) => worker.evaluate(`new Promise(async (resolve) => {
      const check = (status) => status && status.change > ${after} && (${condition})(status) && resolve(status);
      chrome.storage.session.onChanged.addListener(({ status }) => check(status?.newValue));
      check((await chrome.storage.session.get("status")).status);
    })`);
    const state = (name, after) => status(`(status) => status.state === ${JSON.stringify(name)}`, after);
    return {
      // Changes the never-decrypt list and waits for it to take effect.
      neverDecrypt: async (...added) => {
        const { status: before } = await worker.evaluate(`chrome.storage.session.get("status")`);
        await worker.evaluate(`chrome.storage.local.set({ added: ${JSON.stringify(added)} })`);
        await status(`(status) => ${JSON.stringify(added)}.every((host) => status.neverDecrypt.includes(host))`, before.change);
      },
      app, launchApp, extensionId, chrome, worker, status, state, dir, ports, destroy,
      url,
      plainUrl: `http://plain.test:${ports.http}/`,
    };
  } catch (error) {
    await destroy();
    throw error;
  }
}
