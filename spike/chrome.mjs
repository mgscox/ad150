// Starts real Chrome with a throwaway profile and speaks DevTools protocol to it
// over a pipe, which is the only way branded Chrome accepts an unpacked extension.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { openSync } from "node:fs";

export const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

export async function startChrome({ profile, env, args = [] }) {
  const child = spawn(
    CHROME,
    [
      "--headless=new", `--user-data-dir=${profile}`, "--remote-debugging-pipe",
      "--enable-unsafe-extension-debugging", "--no-first-run", "--no-default-browser-check",
      "--use-mock-keychain", "--password-store=basic", ...args, "about:blank",
    ],
    { stdio: ["ignore", "ignore", process.env.CHROME_STDERR ? openSync(process.env.CHROME_STDERR, "a") : "ignore", "pipe", "pipe"], env: { ...process.env, ...env } },
  );
  const exited = once(child, "exit");
  process.once("exit", () => child.kill("SIGKILL"));
  const [, , , input, output] = child.stdio;
  const pending = new Map();
  const listeners = new Set();
  let nextId = 0;
  let buffer = "";
  output.setEncoding("utf8");
  output.on("data", (chunk) => {
    const parts = (buffer + chunk).split("\0");
    buffer = parts.pop();
    for (const message of parts.map((part) => JSON.parse(part))) {
      if (message.id) {
        const { resolve, reject, method } = pending.get(message.id);
        pending.delete(message.id);
        message.error ? reject(new Error(`${method}: ${message.error.message}`)) : resolve(message.result);
      } else for (const listener of [...listeners]) listener(message);
    }
  });
  let gone; // Why Chrome can no longer answer.
  exited.then(([code, signal]) => {
    gone = `Chrome exited (${signal ?? code})`;
    pending.forEach(({ reject, method }) => reject(new Error(`${method}: ${gone}`)));
  });
  input.on("error", () => {}); // The exit says it better.

  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      if (gone) return reject(new Error(`${method}: ${gone}`));
      const id = ++nextId;
      pending.set(id, { resolve, reject, method });
      input.write(JSON.stringify({ id, method, params, sessionId }) + "\0");
    });
  // Must be called before whatever causes the event.
  const event = (matches) =>
    new Promise((resolve) => {
      const listener = (message) => matches(message) && (listeners.delete(listener), resolve(message.params));
      listeners.add(listener);
    });
  const attach = async (targetId) => {
    const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
    const evaluate = async (expression) => {
      const { result, exceptionDetails } = await send(
        "Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }, sessionId);
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    };
    return { sessionId, evaluate, send: (method, params) => send(method, params, sessionId) };
  };
  const openPage = async (browserContextId) => {
    const { targetId } = await send("Target.createTarget", { url: "about:blank", browserContextId });
    const page = await attach(targetId);
    await page.send("Page.enable");
    // Resolves when the navigation has committed or failed, with Chrome's error if any.
    page.goto = async (url) => (await page.send("Page.navigate", { url })).errorText ?? "ok";
    page.load = async (url) => {
      // Background tabs do not lay out or draw, so nothing visual would ever happen.
      await page.send("Page.bringToFront");
      const result = await page.goto(url);
      await page.evaluate(`new Promise((resolve) => document.readyState === "complete" ? resolve() : addEventListener("load", resolve))`);
      return result;
    };
    // Call before whatever loads the page.
    page.loaded = () => event(({ method, sessionId }) => method === "Page.loadEventFired" && sessionId === page.sessionId);
    // The next event from this page. Call before whatever causes it.
    page.event = (method, matches = () => true) =>
      event((message) => message.method === method && message.sessionId === page.sessionId && matches(message.params));
    // Every such event from this page, as it arrives, until the returned function is called.
    // Unlike asking for the next one again and again, it misses none that arrive together.
    page.on = (method, handler) => {
      const listener = (message) => void (message.method === method && message.sessionId === page.sessionId && handler(message.params));
      listeners.add(listener);
      return () => listeners.delete(listener);
    };
    page.text = () => page.evaluate("document.body.innerText");
    return page;
  };
  const loadExtension = async (path, id) => {
    await send("Target.setDiscoverTargets", { discover: true });
    const worker = event(
      ({ method, params }) => method === "Target.targetCreated" && params.targetInfo.type === "service_worker" &&
        params.targetInfo.url.startsWith(`chrome-extension://${id}/`));
    await send("Extensions.loadUnpacked", { path });
    const session = await attach((await worker).targetInfo.targetId);
    // Attaching can win the race against the worker's own script. Chrome replays
    // earlier console messages, so this is seen whichever came first.
    const started = event(
      ({ method, params, sessionId }) => method === "Runtime.consoleAPICalled" &&
        sessionId === session.sessionId && params.args[0]?.value === "ad150 worker started");
    await session.send("Runtime.enable");
    await started;
    return session;
  };
  const close = async () => {
    await send("Browser.close").catch(() => {});
    await exited;
  };
  return { send, openPage, loadExtension, close, child };
}
