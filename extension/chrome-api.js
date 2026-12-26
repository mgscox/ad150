// The Chrome APIs most likely to change are touched only here and in page-api.js.

// "regular_only" keeps Incognito out of it; plain "regular" would be inherited.
const scope = "regular_only";

export const route = (pac) =>
  chrome.proxy.settings.set({
    scope,
    value: { mode: "pac_script", pacScript: { data: pac, mandatory: false } },
  });

// Clearing, rather than forcing DIRECT, hands back any proxy the user already had.
export const unroute = () => chrome.proxy.settings.clear({ scope });

export function openHost({ onMessage, onClose }) {
  const port = chrome.runtime.connectNative("com.ad150.host");
  port.onMessage.addListener(onMessage);
  port.onDisconnect.addListener(() => onClose(chrome.runtime.lastError?.message ?? "closed"));
  return (message) => port.postMessage(message);
}
