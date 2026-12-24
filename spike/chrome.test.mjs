// Routing, fail-open and decryption, against real Chrome. Every wait is for an event. The
// timeout below only stops a hung run; durations are printed, never asserted.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import dgram from "node:dgram";
import { once } from "node:events";
import net from "node:net";
import { networkInterfaces } from "node:os";
import { join } from "node:path";
import { describe, test } from "node:test";
import { createWorld } from "./world.mjs";

const options = { concurrency: 4, timeout: 50_000 };
const inWorld = (settings, run) => async (t) => {
  const world = await createWorld(settings);
  t.after(world.destroy);
  await run(world, t);
};
const since = (start) => `${Math.round(performance.now() - start)} ms`;

const loads = (page, address) =>
  page.evaluate(`fetch(${JSON.stringify(address)}).then(() => true, () => false)`);

describe("real Chrome", options, () => {
  test("decrypts everything, and blocks by host and by path", inWorld({}, async (world) => {
    const { app, chrome, url } = world;
    await world.state("filtering");
    const page = await chrome.openPage();

    assert.equal(await page.goto(url("one.test")), "ok");
    assert.equal(await page.text(), "hello from one.test");
    // Chrome may open a spare connection, so there can be several before the request.
    const [first, ...rest] = app.actions("one.test");
    assert.equal(first, "decrypted");
    assert.ok(rest.includes("forwarded"));
    assert.ok(!app.actions("one.test").includes("tunnelled"));

    const load = (address) => page.evaluate(`fetch(${JSON.stringify(address)}).then((reply) => reply.status)`);
    assert.equal(await load(`${url("two.test")}news`), 200);
    // The refusal carries no permission to read it, so to the page it is a failed load.
    await assert.rejects(load(`${url("two.test")}ads/banner.js`));
    await assert.rejects(load(url("ads.test")));
    const outcome = (path) => app.log.find((entry) => entry.url?.endsWith(path))?.action;
    assert.equal(outcome("/news"), "forwarded");
    assert.equal(outcome("/ads/banner.js"), "blocked");

    assert.equal(await page.goto(world.plainUrl), "ok");
    assert.ok(app.actions("plain.test").includes("forwarded"));
    // Nothing Chrome sent, its own background requests included, was turned away.
    assert.ok(!app.log.some(({ event }) => event === "refused"));
  }));

  test("never sees a site on the never-decrypt list", inWorld({}, async (world) => {
    await world.state("filtering");
    const page = await world.chrome.openPage();
    assert.equal(await page.goto(world.url("bank.test")), "ok");
    assert.ok(world.app.actions("bank.test").includes("decrypted"));
    await world.neverDecrypt("bank.test");
    assert.equal(await page.goto(`${world.url("bank.test")}private`), "ok");
    // A later request that does arrive shows that the earlier one never will.
    assert.equal(await page.goto(world.url("two.test")), "ok");
    assert.ok(!world.app.log.some(({ url }) => url?.endsWith("/private")));
  }));

  test("lets Chrome judge a bad certificate itself", inWorld({}, async (world) => {
    await world.state("filtering");
    const page = await world.chrome.openPage();
    assert.equal(await page.goto(world.url("bad.test")), "net::ERR_CERT_AUTHORITY_INVALID");
    assert.ok(world.app.actions("bad.test").includes("tunnelled"));
    assert.ok(!world.app.actions("bad.test").includes("decrypted"));
  }));

  test("serves Chrome's hidden requests: the Web Store as the very first page", inWorld({}, async (world) => {
    await world.state("filtering");
    const page = await world.chrome.openPage();
    // Chrome hides this host from extensions. The app sends it to the test server.
    assert.equal(await page.goto("https://chromewebstore.google.com/"), "ok");
    assert.equal(await page.text(), "hello from chromewebstore.google.com");
    // It got through to the app, which will not decrypt it: Chrome expects one of
    // Google's keys here, and the test server has none.
    const connection = world.app.log.find(({ event, host }) => event === "connection" && host === "chromewebstore.google.com");
    assert.equal(connection.reason, "not a key Chrome expects");
  }));

  test("turns away other programs, on the proxy and on the control link", inWorld({}, async (world) => {
    await world.state("filtering");
    const talk = async (to, line) => {
      const socket = net.connect(to);
      let reply = "";
      socket.on("data", (data) => (reply += data)).on("error", () => {});
      socket.write(line);
      await new Promise((resolve) => socket.once("close", resolve));
      return reply;
    };
    const request = "CONNECT one.test:443 HTTP/1.1\r\nHost: one.test:443\r\n\r\n";
    assert.equal(await talk({ host: "127.0.0.1", port: world.app.port }, request), "");
    await world.app.logged(({ event }) => event === "refused");
    // This process is not a child of Chrome, so it cannot pose as the messaging host.
    assert.equal(await talk({ path: join(world.dir, "control.sock") }, "{}\n"), "");
    await world.app.logged(({ event }) => event === "pairing refused");
    assert.deepEqual(world.app.actions("one.test"), []);
  }));

  test("a never-decrypt page still has its third-party requests decrypted", inWorld({}, async (world) => {
    await world.state("filtering");
    await world.neverDecrypt("bank.test");
    const page = await world.chrome.openPage();
    await page.goto(world.url("bank.test"));
    await page.evaluate(`fetch(${JSON.stringify(world.url("two.test"))}, { mode: "no-cors" }).then(() => 1)`);
    assert.deepEqual(world.app.actions("bank.test"), []);
    assert.ok(world.app.actions("two.test").includes("decrypted"));
  }));

  test("leaves Incognito alone", inWorld({}, async (world) => {
    await world.state("filtering");
    const { browserContextId } = await world.chrome.send("Target.createBrowserContext");
    const page = await world.chrome.openPage(browserContextId);
    assert.equal(await page.goto(world.url("private.test")), "ok");
    assert.deepEqual(world.app.actions("private.test"), []);
  }));

  test("recovers when the app is killed, and filters again when it returns", inWorld({}, async (world, t) => {
    const up = await world.state("filtering");
    const page = await world.chrome.openPage();
    assert.equal(await page.goto(world.url("one.test")), "ok");

    const killed = performance.now();
    await world.app.kill();
    assert.equal(await page.goto(world.url("two.test")), "ok");
    t.diagnostic(`page loaded ${since(killed)} after the kill`);
    const down = await world.state("direct", up.change);
    t.diagnostic(`extension went direct ${since(killed)} after the kill`);
    assert.equal(await loads(page, world.url("ads.test")), true);

    const again = await world.launchApp();
    await world.state("filtering", down.change);
    assert.equal(await page.goto(world.url("three.test")), "ok");
    assert.ok(again.actions("three.test").includes("decrypted"));
    assert.equal(await loads(page, world.url("ads.test")), false);
  }));

  test("kills an app that hangs, which frees the pages waiting on it", inWorld({}, async (world, t) => {
    const up = await world.state("filtering");
    const [fresh, trapped] = [await world.chrome.openPage(), await world.chrome.openPage()];
    const died = once(world.app.child, "exit");

    const frozen = performance.now();
    world.app.signal("SIGSTOP");
    const trappedLoad = trapped.goto(world.url("four.test"));
    assert.deepEqual(await died, [null, "SIGKILL"]);
    t.diagnostic(`app killed ${since(frozen)} after the freeze`);
    assert.equal(await trappedLoad, "ok");
    t.diagnostic(`page already loading at the freeze loaded after ${since(frozen)}`);
    const down = await world.state("direct", up.change);
    assert.equal(await fresh.goto(world.url("two.test")), "ok");

    await world.launchApp();
    await world.state("filtering", down.change);
    assert.equal(await loads(fresh, world.url("ads.test")), false);
  }));

  test("Chrome falls back by itself when the extension cannot react", inWorld({}, async (world, t) => {
    await world.state("filtering");
    const page = await world.chrome.openPage();
    assert.equal(await page.goto(world.url("one.test")), "ok");
    const host = Number(execFileSync("pgrep", ["-P", String(world.chrome.child.pid), "-f", "ad150-host"]));
    process.kill(host, "SIGSTOP");
    try {
      await world.app.kill();
      assert.equal(await page.goto(world.url("two.test")), "ok");
      const { state } = await world.state("filtering");
      assert.equal(state, "filtering");

      const again = await world.launchApp(["--port", String(world.app.port)]);
      assert.equal(await page.goto(world.url("three.test")), "ok");
      t.diagnostic(`app back on the same port, settings untouched: ${again.actions("three.test")[0] ?? "Chrome still avoids it"}`);
    } finally {
      // Before Chrome closes, because closing ends the host too.
      process.kill(host, "SIGCONT");
    }
  }));

  test("starts direct when the app is not running", inWorld({ app: false }, async (world) => {
    const { change } = await world.state("direct");
    const page = await world.chrome.openPage();
    assert.equal(await page.goto(world.url("one.test")), "ok");
    const app = await world.launchApp();
    await world.state("filtering", change);
    assert.equal(await page.goto(world.url("two.test")), "ok");
    assert.ok(app.actions("two.test").includes("decrypted"));
  }));

  test("UDP: HTTP/3 and WebTransport stay behind the proxy; WebRTC does not", async (t) => {
    const lan = Object.values(networkInterfaces()).flat().find(({ family, internal }) => family === "IPv4" && !internal);
    const udp = async () => {
      const socket = dgram.createSocket("udp4");
      const seen = { packets: 0, first: once(socket, "message") };
      socket.on("message", () => seen.packets++);
      socket.bind(0, "0.0.0.0");
      await once(socket, "listening");
      t.after(() => socket.close());
      return Object.assign(seen, { port: socket.address().port });
    };
    const [h3, transport, stun] = await Promise.all([udp(), udp(), udp()]);
    const world = await createWorld({
      chromeArgs: [`--origin-to-force-quic-on=h3.test:${h3.port}`],
    });
    t.after(world.destroy);
    await world.state("filtering");
    const page = await world.chrome.openPage();
    await page.goto(world.url("one.test"));
    const openTransport = `new WebTransport("https://wt.test:${transport.port}/").ready.then(() => "open", (error) => String(error))`;

    // Each attempt has finished, so its chance to send a packet has passed.
    assert.notEqual(await page.goto(`https://h3.test:${h3.port}/`), "ok");
    assert.equal(h3.packets, 0);
    await page.goto(world.url("one.test"));
    t.diagnostic(`WebTransport through the proxy: ${await page.evaluate(openTransport)}`);
    assert.equal(transport.packets, 0);

    if (lan) {
      await page.evaluate(`(async () => {
        globalThis.peer = new RTCPeerConnection({ iceServers: [{ urls: "stun:${lan.address}:${stun.port}" }] });
        peer.createDataChannel("x");
        await peer.setLocalDescription();
      })()`);
      await stun.first;
      t.diagnostic("WebRTC sent UDP around the proxy");
    } else t.diagnostic("WebRTC not checked: no network interface");

    // Control: once bypassed, the same requests do reach the same sockets.
    await world.neverDecrypt("h3.test", "wt.test");
    page.evaluate(openTransport).catch(() => {});
    await transport.first;
    const other = await world.chrome.openPage();
    other.goto(`https://h3.test:${h3.port}/`).catch(() => {});
    await h3.first;
  });
});
