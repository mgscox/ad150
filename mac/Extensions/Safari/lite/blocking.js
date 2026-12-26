// Has Safari block, by rules that the app writes from the filter lists. They are the extension's
// and not a content blocker's, as Safari tells nobody how much one of those blocked.
const ask = (question) => browser.runtime.sendNativeMessage("ad150", question);
const { declarativeNetRequest: requests, storage: { local } } = browser;

/** Puts the app's newest rules to work. None while it is paused. */
async function load() {
  let { rulesVersion: have = null, hasRules } = await local.get(["rulesVersion", "hasRules"]);
  // Safari can have lost them, such as when the extension was switched off.
  if (hasRules && !(await requests.getDynamicRules({ ruleIds: [1] })).length) have = null;
  const rules = [];
  let version, from = 0;
  while (from !== null) {
    const part = await ask({ ask: "rules", have, from });
    if (!part || part.version === have) return; // The app is not running, or has nothing new.
    if (version && part.version !== version) return load(); // They changed meanwhile.
    version = part.version;
    rules.push(...part.rules);
    from = part.next;
  }
  const old = (await requests.getDynamicRules()).map(({ id }) => id);
  try {
    await requests.updateDynamicRules({ removeRuleIds: old, addRules: rules });
  } catch (error) {
    await ask({ ask: "loaded", problem: String(error).slice(0, 300) });
    throw error;
  }
  await local.set({ rulesVersion: version, hasRules: rules.length > 0 });
  await ask({ ask: "loaded" });
}

/** Tells the app how many requests were blocked since the last time. Never which. */
async function count() {
  const { countedUntil = 0 } = await local.get("countedUntil");
  const until = Date.now() - 100; // Whatever is not in yet counts next time.
  const { rulesMatchedInfo } = await requests.getMatchedRules({ minTimeStamp: countedUntil });
  const blocked = rulesMatchedInfo.filter(({ timeStamp }) => timeStamp > countedUntil && timeStamp <= until).length;
  if (blocked && !(await ask({ ask: "blocked", count: blocked }))) return; // The app is not running.
  await local.set({ countedUntil: until });
}

let work = Promise.resolve();
const next = (task) => (work = work.then(task).catch((error) => console.warn("blocking:", error)));
const look = () => (next(load), next(count));

let waiting = false;
// Every page asks what to hide in it. By a few seconds later, most of its ads have been blocked.
browser.runtime.onMessage.addListener(({ ask }) => {
  if (ask !== "page" || waiting) return;
  waiting = true;
  next(load);
  setTimeout(() => ((waiting = false), look()), 3000); // Looks again, for pages that came meanwhile.
});
browser.alarms.onAlarm.addListener(look);
browser.alarms.create("look", { periodInMinutes: 1 });
look();
