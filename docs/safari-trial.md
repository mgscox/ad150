# Can ad150 work in Safari?

**Yes.** On 24 December 2026 it ran in Safari 27.2 on macOS 27.2.1. Ads were gone on the
Independent and Yahoo, a YouTube video played, signing in to a radio site got as far as
its login page, and Mail and Chrome were unaffected. One fault turned up, since fixed (see
"Slow pages"). To try it, follow [the steps](safari-trial-steps.md).

The automated tests use a throwaway app built on WebKit, the engine inside Safari. It loads the same
built extension, with its own proxy and certificate trust, and touches neither Safari nor the
Mac's settings.

## What works

- **Blocking, hiding and page scripts**, on test pages and eight real sites. The only
  text found missing was Wikipedia's donation banner. Not compared with uBlock.
- **Page scripts from the extension.** Apple's converter calls the `world` setting
  unsupported, but WebKit honours it.
- **Beacons.** WebKit gives them priority `u=7`, where Chrome uses `u=4`. ad150 knows both.
- **Telling Safari from other apps.** WebKit's network process belongs to macOS, which
  records the app it works for. This uses a private macOS call, which Apple could change.
- **Cookie banners**, the same as in Chrome ([how it works](milestone-3-in-page.md#cookie-banners)).
  Off until switched on from ad150's toolbar button. Tested with copies of the five kinds of
  banner in Safari's engine. In Safari itself, the banners on the Guardian and Stack Overflow
  went away; no other real site has been tried.
- **The sandboxed Mac app** that carries the extension can reach ad150 and nothing else.

## Slow pages, fixed

A radio site took a very long time to load in Safari. Some networks block trackers by
giving their address as 0.0.0.0, and this one does. ad150 refused those connections, so
Safari tried again without ad150 and waited for a server that does not exist, several
times over.

ad150 now accepts such connections and answers "blocked" itself. In Safari's engine with
the same kind of proxy setting, the site went from still loading after 50 seconds to
loading in about half a second, and the Independent from the same to 0.7 seconds.

Chrome does not try again without the proxy, so it never had the delay. The fix covers it
too.

A server that is simply down is still refused, so Safari still tries it directly.

## Other apps on the same proxy setting

The proxy setting is Mac-wide. ad150 turns away everything but Safari. Tried with Apple's
networking code and with Chrome:

| | What other apps see |
| --- | --- |
| ad150 running | Pages load directly, no visible delay |
| ad150 frozen | A wait of about 2 seconds, then direct. A second process stops it |
| ad150 not running | Pages load directly |

Found on the way:

- **Plain `http:` requests fail** in Apple's networking code when ad150 turns them away. The
  rules file now sends them direct, so Safari's `http:` pages are not filtered.
- **macOS remembers the rules file by its address**, so the address changes with the rules.

Other browsers and networking code have not been tried.

## Recognising Safari without the private call

The trial asks macOS, through an undocumented call, which app a WebKit process works for.

- **Pairing through the extension: works, but the network extension below does not need it.** ad150 gives the
  extension a secret, and the extension visits a made-up address containing it. The WebKit
  process whose connection carries that address also carries the browser's pages, so ad150
  serves that process and no other. It uses published calls only. A throwaway version was
  tested on 25 December 2026, four runs, in Safari's engine:
  - it paired as the first page loaded, and later pages were decrypted and blocked as before.
    That first page went direct
  - a second app with the same engine and no secret was served nothing
  - when WebKit's network process was killed, the next page went direct and paired again
  - separately, Apple's networking code, following a rules file, tried the proxy again about
    a second after being turned away. So Safari should be filtered as soon as it is paired

  Not yet confirmed in Safari itself. When it is built, ad150 should also check that whoever
  asks for the secret is signed as our own extension.
- **`launchctl print pid/N`: right, but no better.** It lists an app's WebKit processes, and
  agreed with the undocumented call for all five running. Its manual says not to rely on the
  output for any reason.
- **A network extension: looked unlikely to answer the question, but does** (see below). An Apple engineer says there
  is [no general call](https://developer.apple.com/forums/thread/706446) for which app a
  WebKit process works for, and that a network extension is not told either. Developers
  [disagree](https://developer.apple.com/forums/thread/693528) on
  [what it reports](https://developer.apple.com/forums/thread/763912) for Safari.
- **A certificate only Safari trusts: no.** Apps that reject the certificate do not go
  direct. Apple's networking code and Chrome both show a certificate error instead.
  Limiting trust to Safari may still be worth having for safety. Not yet tested.

## For a real product: a network extension

It could take Safari's connections alone, with no Mac-wide setting. Apple's documentation
says:

- a developer switches on the entitlement, `app-proxy-provider`, for their own app. No
  approval step is mentioned
- outside the App Store it must be a system extension, signed with a Developer ID, and
  use the `-systemextension` form of the entitlement
- a transparent proxy can decline a connection, which then goes direct
- for the App Store it can be an app extension instead
  ([TN3134](https://developer.apple.com/documentation/technotes/tn3134-network-extension-provider-deployment))

Not settled by what was read: whether Safari's connections are labelled as Safari's, what
the user has to approve, and whether a free developer account is enough for development.
The Mac would still have to trust ad150's certificate.

Sources: [entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.networking.networkextension),
[TN3134](https://developer.apple.com/documentation/technotes/tn3134-network-extension-provider-deployment),
[transparent proxy](https://developer.apple.com/documentation/networkextension/netransparentproxyprovider).

## Can it go in the App Store?

**Not as it is, and probably not at all while it decrypts.** Checked on 25 December 2026.

- **The sandbox stops the proxy.** App Store apps must be sandboxed. In a sandboxed test
  program macOS refused to list processes or to say which connections WebKit holds, so
  ad150 could not tell Safari from other apps, paired or not. It also refused to write
  where Chrome looks for its messaging host.
- **A network extension gets round that, on paper.** It is told the process behind each
  connection, which it can check by its signature. A trial in `spike/safari-network` does
  this under macOS: see below.
- **Review is the larger doubt.** Asked in June 2026 about
  [exactly this kind of app](https://developer.apple.com/forums/thread/835982), one Apple
  engineer did not expect it to be allowed. Another said network extensions can be, but
  could not say what App Review would make of the certificate. Only App Review can answer.
- **Licence.** The extension contains uBlock Origin's scripts under the GPLv3, whose terms are
  widely held to conflict with the App Store's, for open source too. The filter lists are
  already downloaded, but the scripts are code. Chrome's store
  [does not allow](https://developer.chrome.com/docs/webstore/program-policies/mv3-requirements)
  an extension to fetch code and run it, with narrow exceptions, and Apple restricts apps
  that download code. So these would have to be left out there, not fetched later.

A signed and notarised download has none of these limits.

## The network extension trial

`spike/safari-network` holds an app with two extensions, both sandboxed. macOS offers one
of them every new web connection. It takes those of the browsers it knows and declines the
rest, which go direct. The blocker runs inside it with no port open, and it uses no
undocumented call. There is no Mac-wide proxy setting.

- **No pairing is needed.** macOS names the browser itself as the source of its pages: seen
  for Safari and Chrome on this Mac, on 25 December 2026. So ad150 goes by the browser's
  signature, using `app/data/browsers.json` with Safari added. The pairing above was built
  here, worked, and was taken out again.
- **No browser extension is needed to block.** The extension still does what happens inside
  the page: hiding what is left of ads, uBlock's scripts and cookie banners.
- **It decrypts nothing until the certificate is trusted.** It checks again every second, so
  a half-finished setup leaves browsers alone, and so does taking the trust away.
- **Tested without macOS's part:** in Safari's engine, with a stand-in handing over the
  connections, it decrypts, blocks, hides, and carries large pages and uploads whole.
- **Tested with macOS running it**, in a test browser with Safari's engine:
  - pages were decrypted, blocked and hidden, also after WebKit's network process was killed
    and after the browser was opened again
  - refused HTTP/3, that browser used HTTP/2. One it does not serve kept HTTP/3
  - the same browser signed by someone else, and `curl`, were never decrypted
  - Safari itself, with the certificate not trusted, was left alone
- **Not tested:** Safari, Chrome and Edge once the certificate is trusted, the setup window's
  two questions answered by a person, starting at login, and other Macs.

### What a user does

Open the app, click Turn On, choose Allow, and give a password for the certificate. macOS
asks the last two itself, and neither can be skipped. A sandboxed app may ask for the trust.

### Starting again by itself

macOS is set to keep the extension running. When it was killed, and when the app was opened
(which has macOS end it), it was back in about a second. **Until then macOS refuses new
secure connections, for every app.** Without this setting they would go direct, but ad150
would stay off.

So it must never fail to start. In one test it did, and nothing on the Mac could make a
secure connection until it was turned off. Now, if the blocker cannot start, the extension
runs without it and lets everything through, and the setting is made only after a first good
start. An extension that crashes each time it starts would still cut the Mac off.

It needs a paid developer account, this Mac registered to it, and two development profiles,
for `com.ad150.network-trial` and the same with `.Network` added. They go in
`spike/safari-network/profiles`, which git ignores.

      node --test spike/safari-network/relay.test.mjs
      node spike/safari-network/build.mjs
      "spike/safari-network/build/ad150 network trial.app/Contents/MacOS/trial" verbose
      "spike/safari-network/build/ad150 network trial.app/Contents/MacOS/trial" on
      node spike/safari-network/live.mjs
      "spike/safari-network/build/ad150 network trial.app/Contents/MacOS/trial" off

`verbose` logs the sites every app on the Mac connects to, so it is only for tests.

## Keeping the certificate's key in the Secure Enclave

**The network extension trial does this.** The ad150 app and the first trial still keep it in
a file. The enclave is the T2 chip on later Intel Macs and part of the processor on Apple
silicon. Checked on an M4 Pro:

- the key is made in the chip and cannot be read out. A signature takes about 5 ms, once for
  each certificate
- **it must go through the keychain.** Kept as a file, the key was usable by any program that
  could read the file. In the extension's own keychain group, other programs could not find it

Nobody can copy the root and use it on another machine. It does not stop ad150 itself from
signing for any site, which is what a reviewer would be weighing. Whether it changes Apple's
answer is not known.

## What the trial leaves out

Pausing, per-site switches, settings and the count of blocked requests. To pause, stop ad150.

## Repeat the tests

    (cd app && cargo build --example safari_trial && cargo build --release --example safari_trial)
    node --test spike/safari/trial.test.mjs
    node spike/safari/run.mjs ad150 www.bbc.co.uk www.webmd.com

Use `plain` for the same pages without ad150. `spike/safari/build.mjs` builds the Mac app.
