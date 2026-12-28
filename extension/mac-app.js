// Tells ad150 for Mac that this extension is here, and when it has dealt with a cookie banner.
// A sandboxed Mac app cannot set up a messaging host. But it is handed Chrome's connections, and
// answers this address itself. The address is reserved for examples, so without the Mac app
// nobody is there. The app checks that it is this extension asking.
const ADDRESS = "https://192.0.2.150/";

const browser = () => {
  const brands = (navigator.userAgentData?.brands ?? []).map(({ brand }) => brand);
  if (brands.length === 0 && navigator.userAgent.includes("Firefox/")) return "Firefox";
  return brands.includes("Microsoft Edge") ? "Microsoft Edge" : "Google Chrome";
};

/** Resolves to whether it was heard. */
export const tellMacApp = (message) =>
  fetch(ADDRESS, { method: "POST", body: JSON.stringify({ browser: browser(), ...message }), signal: AbortSignal.timeout(5000) })
    .then(({ ok }) => ok, () => false);
