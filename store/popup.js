const element = (id) => document.getElementById(id);
// Tests open this page in a tab of its own, so they name the site.
const named = new URLSearchParams(location.search).get("site");
const [tab] = await chrome.tabs.query(named ? { url: `*://${named}/*` } : { active: true, currentWindow: true });
// Chrome keeps extensions out of its own store, so there is nothing to switch there.
const STORE = /^https:\/\/(chromewebstore\.google\.com|chrome\.google\.com\/webstore)(\/|$)/;
const url = tab?.url ?? "";
const web = /^https?:/.test(url) && !STORE.test(url);
const host = web ? new URL(url).hostname.replace(/^www\./, "") : "";

const ask = (question) => chrome.runtime.sendMessage({ host, ...question });

function note({ paused, on, protected: isProtected }) {
  if (paused) return "Paused on every site.";
  if (STORE.test(url)) return "Chrome doesn\u2019t let extensions work on the Chrome Web Store.";
  if (!web) return "There are no cookie banners on this page.";
  if (isProtected) return "This is a bank, health or government site, so ad150 leaves it alone unless you turn it on.";
  if (!on) return "Off here. You answer the banners yourself.";
  return "Refuses cookies on common banners. If a banner only lets you accept or pay, ad150 hides it without answering.";
}

function show(state) {
  const { paused } = state;
  element("site").textContent = host || "ad150";
  element("where").hidden = !web;
  element("switch").hidden = !web;
  element("on").checked = state.on;
  element("on").disabled = paused;
  element("note").textContent = note(state);
  element("pause").checked = paused;
}

async function change(question) {
  show(await ask(question));
  element("reload").hidden = !web;
}

element("on").addEventListener("change", ({ target }) => change({ ask: "set", on: target.checked }));
element("pause").addEventListener("change", ({ target }) => change({ ask: "pause", paused: target.checked }));
element("reload").addEventListener("click", async () => {
  await chrome.tabs.reload(tab.id);
  window.close();
});
show(await ask({ ask: "state" }));
document.body.dataset.ready = "";
