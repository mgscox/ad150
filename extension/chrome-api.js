// The only module that touches the Chrome APIs most likely to change.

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

// "USER" styles win over the page's own, and the page cannot see or remove them.
export const addStyles = ({ tab, documentId }, css) =>
  chrome.scripting.insertCSS({ target: { tabId: tab.id, documentIds: [documentId] }, css, origin: "USER" });

export const addStylesToTop = ({ tab }, css) =>
  chrome.scripting.insertCSS({ target: { tabId: tab.id, frameIds: [0] }, css, origin: "USER" });

// Resolves once the script has run.
export const runScript = ({ tab, documentId }, file) =>
  chrome.scripting.executeScript({ target: { tabId: tab.id, documentIds: [documentId] }, files: [file], injectImmediately: true });
