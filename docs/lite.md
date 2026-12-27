# ad150 and ad150 Lite

Two Mac apps from one set of code. The full version is a download, and Lite is for the App Store.

| | ad150 | ad150 Lite |
| --- | --- | --- |
| Browsers | Safari, Chrome, Edge | Safari |
| Who blocks | Our network extension, which decrypts | Safari, by rules we write for it |
| Hides what is left, refuses cookie banners | Yes | Yes |
| Page scripts | uBlock Origin's (GPLv3) | Our own |
| Counts what it blocks | Yes | Yes |
| The user approves | A filter and a certificate | One item in Safari's settings |
| Built with | `mac/build.sh` | `mac/build.sh --lite` |

## What is shared, and what is not

- **`mac/Sources/Ad150App`** is the whole app: windows, system bar, settings, state. It asks an
  `Engine` to turn on, turn off and report, and an `Edition` says what to show.
- **`mac/Sources/ad150`** is the full version's engine, which runs the network extension.
- **`mac/Sources/ad150Lite`** is Lite's, which has the Rust code in the app itself.
- **`app/src/embedded.rs`** is what both blockers do: keep the lists, answer the Safari extension,
  report. `network_extension.rs` adds the proxy, and `lite.rs` adds Safari's rules.
- **`mac/Sources/ad150Lite/Promo.swift`** tells Lite's users of the full version, with a link to the
  website: in the window until they hide it, and in Settings.
- **The Safari extension** is the same files. `web.sh --lite` leaves out uBlock's scripts and
  adds ours.

## How Lite works

- **Blocking:** `app/src/safari_rules.rs` turns the lists into rules, which the extension
  (`mac/Extensions/Safari/lite/blocking.js`) fetches from the app and gives to Safari. On 26 December
  2026 the nine lists made 133,811. Those that only name a host are put together, which leaves
  some 19,500. Safari takes 30,000 from an extension, and 150,000 once they are taken apart again.
  Blocks past that are dropped, never exceptions, and Settings says how many. The user's own lists
  go first, so theirs are the last to be dropped.
- **Counting:** Safari tells an extension what its rules blocked. The app hears how many, and the
  addresses stay in the extension. A content blocker would need less memory while loading, and could
  block popups, but Safari tells nobody what one blocked.
- **New rules once a day:** loading them takes Safari some 5 seconds and much memory, not all of
  which it gives back until it restarts. So list updates wait until the rules are a day old. What
  the user does (choosing lists, pressing Update) does not wait.
- **Page scripts:** lists call scripts by name. `mac/Extensions/Safari/lite/page-scripts.js` has our own
  versions of the most used, written from what the names are documented to do, not from uBlock's
  code. They cover 93 % of the calls in today's lists; other calls do nothing. After changing which there are, run
  `node tools/build-lite-scripts.mjs`.
- **Fetching the lists** is the app's job (`mac/Sources/ad150Lite/Fetch.swift`), through macOS's own HTTPS.
  Lite is built without the `decrypting` feature, and so carries no encryption of its own, which would
  bring export paperwork.
- **Opening at login** is off until the user switches it on, which the window offers once Lite is set
  up. The App Store wants consent for it.
- **Pausing** puts a file called `paused` in the app group's folder. The extension takes its rules
  back when it next looks, which is when a page loads or within a minute. New rules arrive the same way.
- **Without the app open**, Safari goes on blocking with the rules it has. Hiding, page scripts
  and cookie banners stop.

## Weaker than the full version

- A script asked for by a page starts a moment after the page does, as the extension has to ask
  the app first. A page's first inline scripts can run before it.
- Rules for popups are left out, as an extension's cannot tell popups apart.
- Safari's rules cannot do everything that filters can. Those it cannot are left out.
- YouTube's ads and the like change often, and may need scripts that Lite does not have.

## Tested, and not

`spike/safari-lite` runs the extension, the rules and the scripts in Safari's engine against a site
on this machine. The app itself has been started, in its sandbox: it fetched the lists and
wrote the rules. On 26 December 2026 the extension's rules blocked and counted in Safari itself.
Safari's own process took 529 MB after loading them (967 MB at the peak), and 211 MB once restarted.
**Not tried yet:** pausing it there, and adding a list from a file in the sandboxed app.

## Before the App Store

[How to send it there](../store/lite/README.md), with the text, pictures and answers.

- An App Store Connect record, two certificates and two profiles
- App Review's view of page scripts. Other blockers there have them, but that is no promise
- App Review's view of the promo. It may object to pointing at a version outside the store, in which
  case leaving out the `promo:` argument in `LiteEngine.swift` removes it.
