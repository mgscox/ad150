// Asks the worker to deal with this page's cookie banner. It decides whether to, by the site.
chrome.runtime.sendMessage({ ask: "page" }).catch(() => {}); // Nobody answers once the extension has been removed.
