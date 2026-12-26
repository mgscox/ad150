// What the user has chosen, and which sites are left alone: the built-in list, less what the user took off it,
// plus what the user switched off.
import { ACCEPT_ON } from "./cookie-banners.js";
import { NEVER_DECRYPT } from "./never-decrypt.js";

export const hostOf = (url) => (URL.canParse(url ?? "") ? new URL(url).hostname : "");
export const covers = (site, host) => host === site || host.endsWith(`.${site}`);

const saved = () => chrome.storage.local.get({ added: [], removed: [], paused: false, blockReports: true, rejectCookies: true, acceptOn: [] });

export async function settings() {
  const { added, removed, paused, blockReports, rejectCookies, acceptOn } = await saved();
  const builtIn = NEVER_DECRYPT.filter((site) => !removed.includes(site));
  return {
    paused, blockReports, rejectCookies, switchedOff: added,
    acceptOn: [...ACCEPT_ON, ...acceptOn],
    neverDecrypt: [...new Set([...builtIn, ...added])],
  };
}

export async function describe(host) {
  const { paused, switchedOff, neverDecrypt } = await settings();
  const listed = (sites) => sites.some((site) => covers(site, host));
  return { paused, on: !listed(neverDecrypt), protected: listed(neverDecrypt) && !listed(switchedOff) };
}

export async function setSite(host, on) {
  let { added, removed } = await saved();
  if (on) {
    added = added.filter((site) => !covers(site, host));
    removed = [...new Set([...removed, ...NEVER_DECRYPT.filter((site) => covers(site, host))])];
  } else {
    added = [...new Set([...added, host])];
  }
  await chrome.storage.local.set({ added, removed });
}

export const setPaused = (paused) => chrome.storage.local.set({ paused });
