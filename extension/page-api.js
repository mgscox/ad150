// What the worker does to a page.

// "USER" styles win over the page's own, and the page cannot see or remove them.
export const addStyles = ({ tab, documentId }, css) =>
  chrome.scripting.insertCSS({ target: { tabId: tab.id, documentIds: [documentId] }, css, origin: "USER" });

export const addStylesToTop = ({ tab }, css) =>
  chrome.scripting.insertCSS({ target: { tabId: tab.id, frameIds: [0] }, css, origin: "USER" });

// Resolves once the script has run.
export const runScript = ({ tab, documentId }, file) =>
  chrome.scripting.executeScript({ target: { tabId: tab.id, documentIds: [documentId] }, files: [file], injectImmediately: true });
