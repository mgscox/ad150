// Small copies of real cookie banners, for the tests in either browser. Every choice starts
// switched on, so that only refusing passes.
// Banners call save() with what was agreed to, which the page keeps.
const banner = (html) => `<body><p>news</p><script>
  const save = (choice) => { document.body.dataset.choice = JSON.stringify(choice); document.getElementById("banner").remove(); };
  const ticked = () => [...document.querySelectorAll("input:checked")].map(({ name }) => name);
  const show = (id) => document.getElementById(id).hidden = false;
</script><div id="banner">${html}</div>`;

const quantcast = (more) => banner(`<div class="qc-cmp-cleanslate"><div class="qc-cmp2-container"><div id="qc-cmp2-ui">
  <div class="qc-cmp2-footer"><div class="qc-cmp2-summary-buttons">
    <button mode="secondary" onclick="this.closest('.qc-cmp2-footer').remove(); show('options')">${more}</button>
    <button mode="primary" onclick="save('everything')">AGREE</button></div></div>
  <div id="options" hidden>
    ${["Store and/or access information on a device", "Select personalised ads"].map((title) => `<div class="qc-cmp2-list-item">
      <button><p class="qc-cmp2-list-item-title">${title}</p></button>
      <div class="qc-cmp2-toggle-switch"><button role="switch" aria-checked="true" name="${title}"
        onclick="this.ariaChecked = this.ariaChecked !== 'true'">x</button></div></div>`).join("")}
    <div class="qc-cmp2-footer"><button mode="primary"
      onclick="save([...document.querySelectorAll('[aria-checked=true]')].map(({ name }) => name))">SAVE &amp; EXIT</button></div>
  </div></div></div></div>`);

const oneTrust = (options, extra = "") => banner(`<div id="onetrust-consent-sdk"><div id="onetrust-banner-sdk">We use cookies
  ${options ? `<button id="onetrust-pc-btn-handler" onclick="show('options')">Settings</button>` : ""}
  <button id="onetrust-accept-btn-handler" onclick="save('everything')">OK</button>${extra}</div>
  ${options ? `<div id="onetrust-pc-sdk" class="otPcCenter"><div id="options" hidden>
    ${["Performance Cookies", "Targeting Cookies"].map((title) => `<div class="category-item"><h4 class="category-header">${title}</h4>
      <input type="checkbox" class="category-switch-handler" name="${title}" checked></div>`).join("")}
    <button class="save-preference-btn-handler" onclick="save(ticked())">Confirm</button></div></div>` : ""}</div>`);

const google = (refuse) => banner(`<div class="glue-cookie-notification-bar" id="glue-cookie-notification-bar-1" role="region">
  <p>We use cookies <a href="https://policies.google.com/technologies/cookies">Learn more</a></p>
  <button class="glue-cookie-notification-bar__accept" onclick="save('everything')">Agree</button>${refuse}</div>`);

// Sourcepoint's banner is a frame from another site, which tells the page when it is done.
// It keeps the page from scrolling meanwhile.
const sourcepoint = (path) => `<html class="sp-message-open"><style>
  .sp-message-open { height: 100vh !important; } .sp-message-open body { overflow: hidden !important; position: fixed !important; }
</style><body><p>news</p><div style="height: 5000px"></div><div id="sp_message_container_7"></div><script>
  addEventListener("message", ({ data }) => { if (data.choice) document.body.dataset.choice = JSON.stringify(data.choice); });
  const open = (path, id) => {
    const frame = document.createElement("iframe");
    frame.src = "https://two.test:" + location.port + path + "?message_id=" + id;
    document.getElementById("sp_message_container_" + id).append(frame);
  };
  open("${path}", 7);
  addEventListener("message", ({ data }) => {
    if (!data.open) return;
    document.getElementById("sp_message_container_7").remove();
    document.body.insertAdjacentHTML("beforeend", '<div id="sp_message_container_8"></div>');
    open(data.open, 8);
  });
</script>`;
// "Accept or pay", and whatever else is offered. Works in a frame or as a page.
const wall = (extra) => banner(`<div class="message-container"><div class="message type-modal">
  <a href="/privacy">privacy policy</a><button class="accordion">Store information on a device</button>
  <button class="message-button sp_choice_type_9" onclick="save('paid')">Reject all and subscribe</button>
  <button class="message-button sp_choice_type_11" onclick="save('everything'); parent.postMessage({ choice: 'everything' }, '*')">Accept all</button>
  ${extra}</div></div>`);

// The engine's rule takes the first button here for the one that opens the options.
const didomi = (refuse) => banner(`<style>body.didomi-popup-open { overflow: hidden !important; height: 5000px }</style><script>document.body.className = "didomi-popup-open"</script>
  <div id="didomi-host"><div id="didomi-popup" class="didomi-popup-notice-buttons">
  <button id="didomi-notice-disagree-button" class="didomi-button" onclick="save('refused')">${refuse}</button>
  <button id="didomi-notice-agree-button" onclick="save('everything')">Accepter</button></div></div>`);

export const pages = {
  "/onetrust": oneTrust(true),
  "/onetrust-notice": oneTrust(false),
  "/onetrust-refuse": oneTrust(true, `<button id="onetrust-reject-all-handler" onclick="save('refused')">Reject all</button>`),
  "/google-refuse": google(`<button class="glue-cookie-notification-bar__reject" onclick="save('refused')">No thanks</button>`),
  "/google-notice": google(""),
  "/cookiebot-refuse": banner(`<div id="CybotCookiebotDialog"><button id="CybotCookiebotDialogBodyLevelButtonLevelOptinAllowAll" onclick="save('everything')">Allow all</button>
    <button id="CybotCookiebotDialogBodyButtonDecline" onclick="save('refused')">Deny</button></div>`),
  "/didomi-refuse": didomi("Refuser"),
  "/didomi-subscribe": didomi("Refuser et s’abonner"),
  "/sourcepoint-refuse": sourcepoint("/pay-essential"),
  "/cookiebot": banner(`<div id="CybotCookiebotDialog">
    ${["Preferences", "Statistics", "Marketing"].map((name) => `<input type="checkbox" id="CybotCookiebotDialogBodyLevelButton${name}" name="${name}" checked>`).join("")}
    <button id="CybotCookiebotDialogBodyLevelButtonLevelOptinAllowAll" onclick="save('everything')">Allow all</button>
    <button id="CybotCookiebotDialogBodyLevelButtonLevelOptinAllowallSelection" onclick="save(ticked())">Allow selection</button></div>`),
  "/didomi": banner(`<div id="didomi-host"><div class="didomi-notice-banner">
      <button class="didomi-learn-more-button" onclick="show('options')">Learn more</button>
      <button id="didomi-notice-agree-button" onclick="save('everything')">Agree</button></div>
    <div id="options" hidden><div id="didomi-purpose-cookies"></div>
      ${["Select personalised ads", "Analytics"].map((title) => `<div class="didomi-consent-popup-data-processing">
        <div class="didomi-components-accordion">${title}</div><div class="didomi-consent-popup-data-processing__buttons">
        <button class="didomi-components-radio__option" onclick="this.parentNode.dataset.agreed = false">Disagree</button>
        <button class="didomi-components-radio__option" onclick="this.parentNode.dataset.agreed = true">Agree</button></div></div>`).join("")}
      <div class="didomi-consent-popup-footer"><div class="didomi-consent-popup-actions"><button class="didomi-components-button"
        onclick="save([...document.querySelectorAll('.didomi-consent-popup-data-processing__buttons:not([data-agreed=false])')].map(() => 'agreed'))">Save</button></div></div>
    </div></div>`),
  "/quantcast": quantcast("MORE OPTIONS"),
  "/quantcast-unknown": quantcast("WEITERE OPTIONEN"),
  "/sourcepoint": sourcepoint("/sourcepoint-frame"),
  "/pay": sourcepoint("/pay-frame"),
  "/pay-frame": wall(""),
  "/pay-options": sourcepoint("/pay-options-frame"),
  "/pay-options-frame": wall(`<button class="message-button sp_choice_type_12" onclick="parent.postMessage({ open: '/options-frame' }, '*')">Preferences</button>`),
  // Reached without a banner that says accept or pay.
  "/options": sourcepoint("/options-frame"),
  "/options-frame": `<body><script>
      const agreed = {};
      const pick = (button, value) => {
        agreed[button.parentNode.dataset.use] = value;
        button.parentNode.querySelectorAll("button").forEach((each) => each.ariaPressed = each === button);
        document.querySelector(".sp_choice_type_SAVE_AND_EXIT").disabled = !(agreed.ads && agreed.profiles && "social" in agreed);
      };
    </script><div class="message-container"><div class="message type-modal">
    ${[["ads", true], ["social", false], ["profiles", true]].map(([use, needed]) => `<div class="tcfv2-stack"><div class="stack-row">
      <div class="accordion active"><div class="stack-title">${use}${needed ? `<span class="required-consent">(consent required)</span>` : ""}</div></div>
      <div class="pur-buttons-container" data-use="${use}"><button onclick="pick(this, true)">Accept</button>
      <button onclick="pick(this, false)">Reject</button></div></div></div>`).join("")}
    <button class="message-button sp_choice_type_SAVE_AND_EXIT" disabled onclick="parent.postMessage({ choice: agreed }, '*')">Apply settings</button>
    <button class="message-button sp_choice_type_ACCEPT_ALL" onclick="parent.postMessage({ choice: 'everything' }, '*')">Accept all</button></div></div>`,
  "/pay-options-other": wall(`<button class="message-button sp_choice_type_12" onclick="save('opened')">Preferences</button>
    <button class="message-button">Something else</button>`),
  "/pay-essential": wall(`<button class="message-button sp_choice_type_13" onclick="parent.postMessage({ choice: 'refused' }, '*')">Essential cookies only</button>`),
  "/pay-link": wall(`<a href="#">Continue without accepting</a>`),
  "/pay-folded": wall(`<div hidden><button role="switch" aria-checked="true">Ads</button></div>`),
  "/sourcepoint-frame": `<body><div class="message-container"><div class="message type-modal"><div class="tcfv2-stack"><div class="accordion active">Purposes</div>
    ${["one", "two"].map((name) => `<div class="stack-row"><button role="switch" aria-checked="true" name="${name}"
      onclick="this.ariaChecked = this.ariaChecked !== 'true'"><span class="slider">x</span></button></div>`).join("")}</div>
    <button class="sp_choice_type_ACCEPT_ALL" onclick="parent.postMessage({ choice: 'everything' }, '*')">Accept</button>
    <button class="sp_choice_type_SAVE_AND_EXIT"
      onclick="parent.postMessage({ choice: [...document.querySelectorAll('[aria-checked=true]')].map(({ name }) => name) }, '*')">Save</button></div></div>`,
};

for (const [path, page] of Object.entries(pages)) for (const id of [7, 8]) pages[`${path}?message_id=${id}`] = page;
