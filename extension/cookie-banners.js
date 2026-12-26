// What to do with a cookie banner that has no free way to refuse: hide it without an
// answer, or accept it on sites that do not work with it hidden.

// Sites that break when the banner is hidden, with their subdomains. None found so far.
export const ACCEPT_ON = [];

// Out of sight while a banner is being answered, without getting in the way of the page.
export const ANSWERING = ".ConsentOMatic-CMP-Hider{opacity:0!important;pointer-events:none!important}";

// Hides one kind of banner, and undoes what it does to stop the page scrolling. A site's own
// link to its cookie choices still works: those open in another element.
const HIDING = {
  onetrust: () => "#onetrust-banner-sdk,.onetrust-pc-dark-filter{display:none!important}",
  cookiebot: () => "#CybotCookiebotDialog,#CybotCookiebotDialogBodyUnderlay{display:none!important}",
  google: () => ".glue-cookie-notification-bar{display:none!important}",
  quantcast: () => ".qc-cmp2-container{display:none!important}",
  didomi: () => `#didomi-host :is(#didomi-popup,#didomi-notice){display:none!important}
body.didomi-popup-open:not(:has(#didomi-consent-popup)){overflow:visible!important}`,
  sourcepoint: (id) => {
    const box = `[id="sp_message_container_${id}"]`;
    const open = `html.sp-message-open:not(:has([id^="sp_message_container_"]:not(${box})))`;
    return `${box}{display:none!important}
${open}{height:auto!important;width:auto!important}
${open} body{overflow:visible!important;position:relative!important}`;
  },
};

export function hidingStyles({ kind, id }) {
  if (!Object.hasOwn(HIDING, kind) || (kind === "sourcepoint" && !/^\d+$/.test(id))) return null;
  return HIDING[kind](id);
}
