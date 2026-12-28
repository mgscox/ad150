// The Chrome Web Store's version of ad150: cookie banners only. The rest of its files are
// shared with ../extension, and tools/build-store.mjs puts them together.
import { clearBanner, rejectCookies, reportHere } from "./answer-banners.js";
import { tellMacApp } from "./mac-app.js";
import { describe, hostOf, setPaused, setSite } from "./sites.js";

// ad150 for Mac and for Windows block ads, and show whether this extension is on. Elsewhere there is nobody to tell.
const onMac = chrome.runtime.getPlatformInfo().then(({ os }) => os === "mac" || os === "win");
const report = async () => (await onMac) && reportHere();

async function answerPage(message, sender) {
  if (message.ask === "handled") return (await onMac) && tellMacApp({ ask: "handled" }); // Only that there was one, not where.
  // A frame with no address of its own belongs to the page that made it.
  const url = /^https?:/.test(sender.url) ? sender.url : sender.origin;
  const [page, top] = await Promise.all([describe(hostOf(url)), describe(hostOf(sender.tab.url))]);
  if (!hostOf(url) || page.paused || !page.on || !top.on) return null;
  if (message.ask === "page") return rejectCookies(sender);
  if (message.ask === "banner") return clearBanner(message, sender);
  return null;
}

async function answerPopup({ ask: question, host, on, paused }) {
  if (question === "set") await setSite(host, on);
  if (question === "pause") await setPaused(paused);
  return describe(host);
}

async function showPaused() {
  const { paused } = await describe("");
  await chrome.action.setBadgeText({ text: paused ? "off" : "" });
}

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (sender.id !== chrome.runtime.id) return;
  const popup = sender.url.startsWith(chrome.runtime.getURL(""));
  // The page may have gone by the time there is an answer.
  (popup ? answerPopup(message) : answerPage(message, sender)).then((answer) => reply(answer ?? null), () => reply(null));
  return true;
});
chrome.storage.local.onChanged.addListener(() => (showPaused(), report()));
chrome.alarms.onAlarm.addListener(report);
chrome.runtime.onStartup.addListener(() => {}); // Wakes this worker when Chrome starts.
onMac.then((mac) => mac && chrome.alarms.create("report", { periodInMinutes: 1 }));
showPaused();
report();
console.info("ad150 worker started");
