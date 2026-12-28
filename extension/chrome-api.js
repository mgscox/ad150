// The browser APIs most likely to change, and those that Chrome and Firefox do differently, are touched
// only here and in page-api.js.
import { buildPac, proxiesFor } from "./pac.js";

// "regular_only" keeps Incognito out of it; plain "regular" would be inherited.
const scope = "regular_only";

// Firefox has no proxy script that an extension can set without the user's leave for private windows.
// It asks about each request instead, and never about one from a private window.
const asksEachTime = Boolean(chrome.proxy.onRequest);
// Where to: undefined until the worker has said, then null for "as without ad150".
let routing;
let said;
const first = new Promise((resolve) => (said = resolve));
function decide(next) {
  routing = next;
  said();
}
// Firefox may have stopped this worker, and started it again for this request. Then the app answers within
// a moment. If it does not, the request goes as it would without ad150, as it does when the app is down.
const SOON = 2000;
if (asksEachTime) {
  chrome.proxy.onRequest.addListener(async ({ url }) => {
    if (routing === undefined) await Promise.race([first, new Promise((resolve) => setTimeout(resolve, SOON))]);
    return routing ? proxiesFor(url, routing) : { type: "direct" };
  }, { urls: ["<all_urls>"] });
}

/** Sends pages through the app at `port`, but for the sites in `neverDecrypt`. */
export const route = async ({ port, neverDecrypt }) =>
  asksEachTime
    ? decide({ port, neverDecrypt })
    : chrome.proxy.settings.set({
        scope,
        value: { mode: "pac_script", pacScript: { data: buildPac({ port, neverDecrypt }), mandatory: false } },
      });

// Clearing, rather than forcing DIRECT, hands back any proxy the user already had.
export const unroute = async () => (asksEachTime ? decide(null) : chrome.proxy.settings.clear({ scope }));

export function openHost({ onMessage, onClose }) {
  const port = chrome.runtime.connectNative("com.ad150.host");
  port.onMessage.addListener(onMessage);
  // Chrome keeps the reason in one place, and Firefox in another.
  port.onDisconnect.addListener((closed) => onClose(chrome.runtime.lastError?.message ?? closed?.error?.message ?? "closed"));
  return (message) => port.postMessage(message);
}
