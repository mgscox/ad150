// The worker's part in dealing with cookie banners, for both of Chrome's extensions.
import { ANSWERING, hidingStyles } from "./cookie-banners.js";
import { tellMacApp } from "./mac-app.js";
import { addStyles, addStylesToTop, runScript } from "./page-api.js";
import { covers, hostOf, settings } from "./sites.js";

// The Mac app blocks without this extension, so it has to be told that it is here.
export const reportHere = async () => {
  const { rejectCookies, paused } = await settings();
  return tellMacApp({ ask: "here", on: rejectCookies && !paused });
};

export async function rejectCookies(sender) {
  if (!(await settings()).rejectCookies) return;
  await addStyles(sender, ANSWERING);
  await runScript(sender, "consent.js");
}

// For a banner with no free way to refuse. It can be in a frame, but what holds it is in the page.
export async function clearBanner(message, sender) {
  const { acceptOn } = await settings();
  if (acceptOn.some((site) => covers(site, hostOf(sender.tab.url)))) return "accept";
  const css = hidingStyles(message);
  if (!css) return null;
  await addStylesToTop(sender, css);
  return "hidden";
}
