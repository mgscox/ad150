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

- **Pairing through the extension: works in Safari's engine, not yet built.** ad150 gives
  the extension a secret, and the extension visits a made-up address containing it. The
  process whose connection carries that address also carries the browser's pages, so ad150
  can serve that process and no other. Finding who owns a connection already uses
  published calls. Until pairing is done, Safari goes direct and is not filtered.
  **Parked for a later milestone** (decided 24 December 2026); the trial keeps the
  undocumented call until then. Still to do: build it into the app and the extension,
  confirm it in real Safari, and pair again when WebKit's process restarts.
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

Not settled by what was read: whether Safari's connections are labelled as Safari's, what
the user has to approve, and whether a free developer account is enough for development.
The Mac would still have to trust ad150's certificate.

Sources: [entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.networking.networkextension),
[TN3134](https://developer.apple.com/documentation/technotes/tn3134-network-extension-provider-deployment),
[transparent proxy](https://developer.apple.com/documentation/networkextension/netransparentproxyprovider).

## What the trial leaves out

Pausing, per-site switches, settings and the count of blocked requests. To pause, stop ad150.

## Repeat the tests

    (cd app && cargo build --example safari_trial && cargo build --release --example safari_trial)
    node --test spike/safari/trial.test.mjs
    node spike/safari/run.mjs ad150 www.bbc.co.uk www.webmd.com

Use `plain` for the same pages without ad150. `spike/safari/build.mjs` builds the Mac app.
