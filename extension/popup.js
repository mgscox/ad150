const element = (id) => document.getElementById(id);
// Tests open this page in a tab of its own, so they name the site.
const named = new URLSearchParams(location.search).get("site");
const [tab] = await chrome.tabs.query(named ? { url: `*://${named}/*` } : { active: true, currentWindow: true });
const web = /^https?:/.test(tab?.url ?? "");
const host = web ? new URL(tab.url).hostname.replace(/^www\./, "") : "";

const ask = (question) => chrome.runtime.sendMessage({ host, ...question });

function note({ running, paused, on, blocked, rejectCookies, protected: isProtected }) {
  if (paused) return "Paused on every site.";
  // Then ads are up to ad150 for Mac, which works without this extension.
  if (!running) return rejectCookies ? "Cookie banners are refused, or hidden if they only accept. The ad150 app blocks ads." : "Cookie banners are left alone. You can change that in Settings.";
  if (!web) return "There’s nothing to block on this page.";
  if (isProtected) return "This is a bank, health or government site, so ad150 never decrypts it. Turning blocking on lets the app read its traffic.";
  if (!on) return "Off here. The app doesn’t decrypt this site.";
  return blocked === 1 ? "1 request blocked since the app started." : `${blocked} requests blocked since the app started.`;
}

let paused = false;
function show(state) {
  paused = state.paused;
  element("site").textContent = host || "ad150";
  element("where").hidden = !web;
  element("switch").hidden = !web;
  element("on").checked = state.on;
  element("on").disabled = paused || (!state.running && !state.rejectCookies);
  element("what").textContent = state.running ? "Block ads on this site" : "Refuse cookie banners here";
  element("note").textContent = note(state);
  element("pause").textContent = paused ? "Resume on every site" : "Pause on every site";
}

async function change(question) {
  show(await ask(question));
  element("reload").hidden = !web;
}

element("on").addEventListener("change", ({ target }) => change({ ask: "set", on: target.checked }));
element("pause").addEventListener("click", () => change({ ask: "pause", paused: !paused }));
element("reload").addEventListener("click", async () => {
  // Chrome's saved copy of the page still carries the scripts from before.
  await chrome.tabs.reload(tab.id, { bypassCache: true });
  window.close();
});
element("settings").addEventListener("click", () => chrome.runtime.openOptionsPage());
show(await ask({ ask: "state" }));
document.body.dataset.ready = "";
