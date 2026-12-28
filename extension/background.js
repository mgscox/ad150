import { clearBanner, rejectCookies, reportHere } from "./answer-banners.js";
import { openHost, route, unroute } from "./chrome-api.js";
import { tellMacApp } from "./mac-app.js";
import { addStyles } from "./page-api.js";
import { buildPac } from "./pac.js";
import { describe, hostOf, setPaused, setSite, settings } from "./sites.js";

const RETRY = "reconnect-host";

let app; // The running app's port; null when down; undefined until first heard.
let heard; // Resolves when the first word about the app arrives.
const firstWord = new Promise((resolve) => (heard = resolve));

// Questions to the app, by number.
let send = null;
let lastQuestion = 0;
const waiting = new Map();

// Resolves to null when the app is not there to answer.
async function ask(question) {
  await firstWord;
  if (!app || !send) return null;
  return new Promise((resolve) => {
    const id = ++lastQuestion;
    waiting.set(id, resolve);
    send({ type: "ask", id, ...question });
  });
}

function giveUpWaiting() {
  waiting.forEach((resolve) => resolve(null));
  waiting.clear();
}

// Changes apply one at a time, so a quick down-then-up cannot finish out of order.
let queue = Promise.resolve();
const apply = () => (queue = queue.then(applyNow).catch((error) => console.error("apply failed", error)));

async function applyNow() {
  if (app === undefined) return;
  const current = app;
  const { paused, blockReports, switchedOff, neverDecrypt } = await settings();
  const filtering = current && !paused;
  if (current) await ask({ ask: "settings", off: switchedOff, blockReports });
  if (filtering) await route(buildPac({ port: current.port, neverDecrypt }));
  else await unroute();
  await chrome.action.setBadgeText({ text: filtering ? "" : "off" });
  const { status } = await chrome.storage.session.get("status");
  await chrome.storage.session.set({
    status: { state: filtering ? "filtering" : "direct", neverDecrypt, blockReports, change: (status?.change ?? 0) + 1 },
  });
}

function setApp(next) {
  if (!next) giveUpWaiting();
  app = next;
  heard();
  return apply();
}

function connect() {
  send = openHost({
    onMessage: (message) => {
      if (message.type !== "answer") return setApp(message.type === "up" ? message : null);
      waiting.get(message.id)?.(message.answer);
      waiting.delete(message.id);
    },
    onClose: (reason) => {
      console.warn("messaging host closed:", reason);
      send = null;
      setApp(null);
      reportHere();
      chrome.alarms.create(RETRY, { delayInMinutes: 0.5 });
    },
  });
}

const hiding = (selectors) => selectors.map((selector) => `${selector}{display:none!important}`).join("\n");

// Pages ask what to hide. Chrome vouches for `sender`; the message is only a request.
async function answerPage(message, sender) {
  if (message.ask === "handled") return app ? ask({ ask: "handled" }) : tellMacApp({ ask: "handled" }); // Only that there was one, not where.
  // A frame with no address of its own belongs to the page that made it.
  const url = /^https?:/.test(sender.url) ? sender.url : `${sender.origin}/`;
  const [page, top] = await Promise.all([describe(hostOf(url)), describe(hostOf(sender.tab.url))]);
  if (!hostOf(url) || page.paused || !page.on || !top.on) return null;

  if (message.ask === "page") {
    const found = await ask({ ask: "page", url });
    if (found?.hide.length) await addStyles(sender, hiding(found.hide));
    await rejectCookies(sender).catch((error) => console.warn("cookie banners:", error)); // Hiding ads must go on.
    return found && { procedural: found.procedural, exceptions: found.exceptions, generic: found.generic };
  }
  if (message.ask === "names") {
    const { classes, ids, exceptions } = message;
    const found = await ask({ ask: "names", classes, ids, exceptions });
    if (found?.hide.length) await addStyles(sender, hiding(found.hide));
    return {};
  }
  if (message.ask === "banner") return clearBanner(message, sender);
  if (message.ask === "styles") await addStyles(sender, message.css);
  return {};
}

async function answerPopup({ ask: question, host, on, paused }) {
  if (question === "set") await setSite(host, on);
  if (question === "pause") await setPaused(paused);
  if (question !== "state") await apply();
  await firstWord;
  const count = host ? await ask({ ask: "count", site: host }) : null;
  return { running: Boolean(app), blocked: count?.blocked ?? 0, rejectCookies: (await settings()).rejectCookies, ...(await describe(host)) };
}

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (sender.id !== chrome.runtime.id) return;
  // The page may have gone by the time there is an answer.
  const popup = sender.url.startsWith(chrome.runtime.getURL(""));
  (popup ? answerPopup(message) : answerPage(message, sender)).then(reply, () => reply(null));
  return true;
});
chrome.alarms.onAlarm.addListener(({ name }) => name === RETRY && connect());
chrome.runtime.onStartup.addListener(() => {}); // Wakes this worker when Chrome starts.
chrome.storage.local.onChanged.addListener(() => (apply(), app || reportHere()));
connect();
console.info("ad150 worker started");
