# Milestone 2: decryption and URL blocking

Run on 23 December 2026 with Chrome 159.0.8154.113 (headless) on macOS, Apple silicon.

## Decision: decrypt everything except a blacklist

Matt chose this over opt-in. Every site is decrypted unless it is on the never-decrypt list
in `extension/never-decrypt.js`, or the app has a reason not to (below). This settles the
PRD's conflict between goal 3 (opted-in traffic only) and S5 (a never-intercept list) in
favour of S5. The PRD itself has not been edited.

The list covers government, health, banking and payment sites. It is a starting point put
together from general knowledge, not a complete or checked list. A bank that is missing
from it *will* be decrypted.

## Gate: zero certificate discrepancies

**Met: 43 sites, no differences.** `spike/bad-certificates.mjs` opens each site in plain
Chrome and again through the app, and compares the verdicts.

Run again on 24 December 2026, after the lookup changed: no differences. badssl.com was
dropping connections for everyone that day, so the script now goes back to a site that
does not answer, and lists any that never do instead of counting them.

The first run had one difference, `pinning-test.badssl.com`. Chrome has a built-in list of
the keys it expects from certain sites, and the app did not know it. Now it does (below).

Two test sites with revoked certificates (`revoked.badssl.com` and DigiCert's) open in plain
Chrome too. The app refused to decrypt both, so Chrome's own verdict stood.

## How it avoids hiding a bad certificate

The app checks the real site before showing Chrome anything. It passes the raw connection
through, undecrypted, when:

- macOS does not accept the certificate
- Chrome expects a particular key from the site and the verified chain does not have it
- the secure connection cannot be set up, for example because the site is too old
- the site asks for a client certificate
- the name inside the connection differs from the one Chrome asked the proxy for
- the connection is not encrypted, or uses a protocol other than HTTP/1.1 or HTTP/2

Chrome then sees the site's own certificate and shows its own warning. Traffic passed
through like this is not filtered.

## Apple's own sites

macOS accepts only Apple's certificates for many Apple hosts, such as `www.apple.com` and
`idmsa.apple.com`, even when the user trusts ad150's root. Safari then fails to load them,
which broke signing in to App Store Connect. The Mac app's network extension therefore never
decrypts Apple's domains, in any browser. The list is in `mac/data.mjs`, and a test compares
it with the one macOS carries.

## Chrome's key pins

`app/data/chrome-pins.json` holds Chrome's list, dated 17 December 2026: 301 hosts, nearly
all of them Google's. `node tools/update-chrome-pins.mjs` refreshes it.

- The check uses the chain macOS verified, root included. A site cannot pass by attaching
  an expected certificate it does not use.
- An old list cannot break a site. If Google changes keys, its sites are passed through
  undecrypted, so the cost is *lost filtering* until the list is refreshed. Refreshing is
  manual for now and belongs with list updates (A6).
- Google sites, Gmail, Docs and YouTube are still decrypted. The Chrome Web Store is not,
  because its real key does not match the list. Chrome opens it normally.

**Open question before release.** Chromium's file says it "should only be used by
Chromium/Chrome" and asks others to contact hstspreload@chromium.org first. Its BSD licence
permits reuse, and the licence is kept beside the data, but the maintainers should be asked
before this ships to anyone.

## What works

- Blocking by full address, using Brave's `adblock-rust` (MPL-2.0) with EasyList.
- HTTP/1.1, HTTP/2 and WebSocket.
- Ten well-known sites, EasyList on: all loaded with the same status and title as without
  the app. None served an extra bot check. This is a small sample, not the top-500 pass.

## Known gaps

- **The root key is a file** (`root-key.pem`, readable only by this user). S1 wants it in the
  system keystore and non-exportable. This must change before the root is ever trusted.
- **Trust was simulated.** Tests give Chrome a flag that recognises the root. Installing it
  on a real machine is untested.
- **Third parties on never-decrypt pages are decrypted.** Routing sees hosts, not pages.
- **Whole-page blocking is off.** The engine can refuse a page the user navigates to, but
  there is no page yet to explain why.
- **Not done from A4:** redirects to neutral resources, stripping tracking parameters, and
  changing headers. Not done from A6: list updates.
- **No interface** for editing the never-decrypt list. The extension stores the user's
  additions and removals, but nothing sets them yet.
- **This network already blocks some ad hosts by DNS**, so block counts taken here are too low.
  Measure milestone 3's block rate on a network that does not.
- **Not measured:** speed, memory, and block rate against uBlock Origin.

EasyList is GPLv3 / CC BY-SA. It is kept in `app/lists/`, which git ignores, and is not
bundled.
