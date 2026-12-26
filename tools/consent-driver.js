// Runs Consent-O-Matic's engine in one page. tools/build-consent.mjs puts the engine's
// classes and `rules` above this. Every kind of consent is refused, unless a banner has no
// free way to refuse: then it is hidden, or accepted on sites that need an answer.
const REFUSED = { A: false, B: false, D: false, E: false, F: false, X: false };

// Some rules fall back to these when they do not recognise a banner. The engine never
// presses them; only clear() may.
const ACCEPTS = [
  "#onetrust-accept-btn-handler", "#accept-recommended-btn-handler", ".optanon-allow-all",
  "#CybotCookiebotDialogBodyButtonAccept", "#CybotCookiebotDialogBodyLevelButtonLevelOptinAllowAll", ".h-dtcookie-accept",
  "#didomi-notice-agree-button",
  ".qc-cmp2-summary-buttons button[mode=primary]",
  ".sp_choice_type_11", ".sp_choice_type_ACCEPT_ALL",
  ".glue-cookie-notification-bar__accept",
].join();
const click = ClickAction.prototype.execute;
ClickAction.prototype.execute = async function (...args) {
  const { target } = Tools.find(this.config);
  if (target?.closest(ACCEPTS)) return console.info("ad150 would not accept cookies");
  // Nor lead the user off to subscribe: a rule can take that button for another.
  const button = target?.closest("button, a, [role=button]");
  if (button && pays(button)) return console.info("ad150 would not pay or log in");
  await click.apply(this, args);
};

ConsentEngine.debugValues = {};
ConsentEngine.generalSettings = { hideInsteadOfPIP: true };
ConsentEngine.prototype.showProgressDialog = () => {};
ConsentEngine.prototype.hideProgressDialog = () => {};

const BANNERS = {
  onetrust: "#onetrust-banner-sdk",
  cookiebot: "#CybotCookiebotDialog",
  didomi: "#didomi-notice, .didomi-notice-banner, #didomi-popup",
  quantcast: ".qc-cmp2-container",
  sourcepoint: ".message-container",
  google: ".glue-cookie-notification-bar", // On Google's own sites. The engine has no rules for it.
};
const PAY = /\bpay|subscri|\babo\b|abonn|\blog ?in\b|\bsign ?in\b|anmelden|einloggen|connecter/i;
const FREE = /reject|refus|declin|deny|setting|preferenc|option|manage|customi|choice|without|necessary|essential|ablehn|einstell|ohne|notwendig|param[eè]tr|sans|g[eé]rer|personnalis|rechaz|configur|rifiut|weiger|instell|afvis|indstill/i;

const pays = ({ innerText: text }) => PAY.test(text) && !/without|ohne|sans/i.test(text);

// Buttons that refuse everything at once, tried before the engine's rules. Some sites give
// "refuse and subscribe" the same name, so what the button says counts too.
const REFUSES = [
  "#onetrust-reject-all-handler", "#CybotCookiebotDialogBodyButtonDecline",
  "#didomi-notice-disagree-button", ".didomi-continue-without-agreeing", ".sp_choice_type_13",
  ".glue-cookie-notification-bar__reject",
].join();
// Sourcepoint's options open in a frame of their own, on the same site as the banner.
const OPENED = "ad150-accept-or-pay";
function opened(value) {
  try {
    const before = sessionStorage.getItem(OPENED);
    value ? sessionStorage.setItem(OPENED, value) : sessionStorage.removeItem(OPENED);
    return Boolean(value ?? before);
  } catch {
    return false; // The user has turned storage off.
  }
}

const shown = (element) => element.checkVisibility({ visibilityProperty: true });

// Finds a banner that offers only to accept, or that and paying. Anything it cannot place
// counts as a way to refuse, and leaves the banner to the engine and then the user.
function withoutRefusal() {
  // Didomi's options do not count here: the site has said that refusing means subscribing.
  const subscribe = document.querySelector("#didomi-notice-disagree-button");
  if (subscribe && shown(subscribe) && pays(subscribe)) return { kind: "didomi", accept: document.querySelector("#didomi-notice-agree-button") };

  const [kind, banner] = Object.entries(BANNERS)
    .map(([name, selector]) => [name, [...document.querySelectorAll(selector)].find(shown)]).find(([, found]) => found) ?? [];
  // Choices may be folded away, so these count even when they cannot be seen.
  if (!banner || banner.querySelector("input, select, [role=switch]")) return null;
  const controls = [...banner.querySelectorAll("button, a, [role=button]")].filter(shown);
  const accept = controls.find((control) => control.matches(ACCEPTS));
  const options = controls.find((control) => control.matches("button.sp_choice_type_12"));
  const harmless = (control) => {
    if (control === options || control.matches(ACCEPTS) || pays(control)) return true;
    if (control.matches(".accordion")) return true; // Sourcepoint's explanations.
    // Sourcepoint's type 9 is a link to another page.
    return control.matches("a:not([role=button], [class*=sp_choice_type_]:not(.sp_choice_type_9))") && !FREE.test(control.innerText);
  };
  if (!accept || !controls.every(harmless) || (options && !controls.some(pays))) return null;
  return { kind, accept, options };
}

// Tells ad150 that a banner was dealt with, for its totals. Once a page.
let counted = false;
function count() {
  if (counted) return;
  counted = true;
  chrome.runtime.sendMessage({ ask: "handled" }).catch(() => {});
}

// The worker hides such a banner, or says to accept it, which happens the next time the
// engine looks: by then a banner still being built may have grown a way to refuse.
let verdict;
function clear({ kind, accept, options }) {
  if (verdict === undefined) {
    verdict = "asking";
    const id = new URLSearchParams(location.search).get("message_id"); // Sourcepoint's.
    chrome.runtime.sendMessage({ ask: "banner", kind, id }).catch(() => null).then((answer) => {
      verdict = answer;
      if (answer !== "hidden") return;
      console.info("ad150 hid a cookie banner with no free way to refuse");
      count();
    });
  } else if (verdict === "accept") {
    verdict = "accepted";
    // Where there are options, they are opened to refuse what they allow.
    if (options) return opened("yes") && options.click();
    accept?.click();
    console.info("ad150 accepted a cookie banner with no free way to refuse");
    count();
  }
}

// What the engine is told it can handle. Nothing, once a banner has been dealt with here.
let refused = false;
const findCMP = ConsentEngine.prototype.findCMP;
ConsentEngine.prototype.findCMP = function () {
  const button = [...document.querySelectorAll(REFUSES)].find((each) => shown(each) && !pays(each));
  button?.click(); // Again if it is still there next time: the page may not have been ready.
  if (button && !refused) {
    console.info("ad150 refused a cookie banner");
    count();
  }
  refused ||= Boolean(button);
  if (refused) return [];
  const banner = withoutRefusal();
  if (banner) clear(banner);
  return banner || verdict ? [] : findCMP.call(this);
};

// The options of a banner that said accept or pay. The site will not save them until every
// use has an answer and the ones it insists on are accepted. The engine does not know this
// layout: a pair of buttons for each use, accept and then refuse.
function acceptOnlyWhatIsRequired() {
  const save = document.querySelector("button.sp_choice_type_SAVE_AND_EXIT");
  if (!save || !opened() || !save.disabled) return;
  new MutationObserver((_, observer) => {
    if (save.disabled) return;
    observer.disconnect();
    save.click();
    console.info("ad150 accepted only the cookies this site insists on");
    count();
  }).observe(save, { attributes: true, attributeFilter: ["disabled"] });
  for (const pair of document.querySelectorAll(".pur-buttons-container")) {
    const [accept, refuse] = pair.querySelectorAll("button");
    (pair.closest(".stack-row")?.querySelector(".required-consent") ? accept : refuse)?.click();
  }
}

function start() {
  ConsentEngine.singleton = new ConsentEngine(rules, REFUSED, ({ handled, cmpName }) => {
    // The engine only shows again what its last rule hid.
    document.querySelectorAll(".ConsentOMatic-CMP-Hider").forEach((element) => element.classList.remove("ConsentOMatic-CMP-Hider"));
    acceptOnlyWhatIsRequired();
    if (!handled) return console.debug("ad150 stopped looking for a cookie banner");
    console.info(`ad150 finished with the ${cmpName} cookie banner`);
    count();
  });
}
if (document.contentType === "text/html") {
  console.debug("ad150 is looking for a cookie banner");
  // The engine gives up five seconds after it starts, so not before there is a page.
  if (document.readyState === "loading") addEventListener("DOMContentLoaded", start, { once: true });
  else start();
}
