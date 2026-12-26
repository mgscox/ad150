// Carries questions from pages to ad150. Safari passes them to the Mac app this
// extension came in, which is the only program an extension may talk to.
import { ANSWERING, hidingStyles } from "./cookie-banners.js";
import { covers, describe, hostOf, settings } from "./sites.js";

const ask = (question) => browser.runtime.sendNativeMessage("ad150", question);

const hiding = (selectors) => selectors.map((selector) => `${selector}{display:none!important}`).join("\n");
const addStyles = async ({ tab, frameId }, css) =>
  css && browser.scripting.insertCSS({ target: { tabId: tab.id, frameIds: [frameId] }, css, origin: "USER" });

// Only ad150 Lite's app names any, and only its extension has the file. In the full version the page
// brings its own list (tools/build-scriptlets.mjs).
async function runScripts({ tab, frameId }, calls) {
  const { runInPage } = await import("./page-scripts.js");
  await browser.scripting.executeScript({ target: { tabId: tab.id, frameIds: [frameId] }, world: "MAIN", injectImmediately: true, func: runInPage, args: [calls] });
}

// Not on sites that ad150 never decrypts.
async function rejectCookies(sender, url) {
  const [page, top] = await Promise.all([describe(hostOf(url)), describe(hostOf(sender.tab.url))]);
  if (!page.on || !top.on || !(await settings()).rejectCookies) return;
  await addStyles(sender, ANSWERING);
  await browser.scripting.executeScript({ target: { tabId: sender.tab.id, frameIds: [sender.frameId] }, files: ["consent.js"], injectImmediately: true });
}

// For a banner with no free way to refuse. It can be in a frame, but what holds it is in the page.
async function clearBanner(message, sender) {
  const { acceptOn } = await settings();
  if (acceptOn.some((site) => covers(site, hostOf(sender.tab.url)))) return "accept";
  const css = hidingStyles(message);
  if (!css) return null;
  await addStyles({ tab: sender.tab, frameId: 0 }, css);
  return "hidden";
}

async function answer(message, sender) {
  if (message.ask === "styles") return addStyles(sender, message.css).then(() => ({}));
  if (message.ask === "banner") return clearBanner(message, sender);
  if (message.ask === "handled") return ask({ ask: "handled" }); // Only that there was one, not where.
  // A frame with no address of its own belongs to the page that made it.
  const url = /^https?:/.test(sender.url) ? sender.url : sender.tab.url;
  const { classes, ids, exceptions } = message;
  const found = await ask(message.ask === "page" ? { ask: "page", url } : { ask: "names", classes, ids, exceptions });
  if (!found) return null; // ad150 is not running.
  if (found.scripts?.length) runScripts(sender, found.scripts).catch((error) => console.warn("page scripts:", error));
  await addStyles(sender, hiding(found.hide));
  if (message.ask === "page") await rejectCookies(sender, url).catch((error) => console.warn("cookie banners:", error)); // Hiding ads must go on.
  return { procedural: found.procedural, exceptions: found.exceptions, generic: found.generic };
}

browser.runtime.onMessage.addListener((message, sender, reply) => {
  answer(message, sender).then(reply, (error) => (console.error(error), reply(null)));
  return true;
});
