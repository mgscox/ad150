# Milestone 4: the product around it

## List updates: done

The app keeps uBlock's nine default lists up to date by itself (`app/src/lists.rs`). They
are in `lists/` in its folder. Given lists on the command line, as in the tests, it uses
those and fetches nothing.

- **When:** each list says how long it is good for, from 12 hours (URLhaus, uBlock's quick
  fixes) to 13 days. ad150 looks for lists that are due when it starts and every hour.
- **From where:** the places uBlock Origin uses, over HTTPS, with a second address for all
  but Peter Lowe's.
- **New rules apply at once.** No restart, and requests are held to the old rules meanwhile.
- **If a list cannot be had,** or what arrives is cut short, an error or a web page, the old
  copy stays and ad150 tries again an hour later.
- **On the very first start** there are no lists, so nothing is blocked until they arrive.

uBlock's own lists may use scripts that others may not, so whoever controls those addresses
has that power over pages, as with uBlock itself.

All 17 addresses answered on 24 December 2026, asked for headers only. The first
real update ran in the Safari trial that day: it fetched uBlock's quick fixes, the only list
that was due, and put them to work. The tests use a server on this machine.

## Choosing lists: done

Both Mac apps have a switch for each list, and take lists of the user's own from a URL or a file
(Settings, Filter Lists). The app writes the choice to `lists.json`, and the blocker reads it
again when told to.

- **From a URL:** HTTPS only, following up to five redirects, and kept up to date like the rest.
- **From a file:** the app copies it in, and reads it again when it starts and at each Update. If the
  file has gone, the old copy stays in use.
- **Filters or hosts:** ad150 tells from the contents which it is.
- **The user's own lists are not trusted** as uBlock's are, so they cannot use its trusted scripts.
- **A list switched off** is neither used nor fetched, but its copy stays. A removed one is deleted.

Not done: writing rules in the app itself (the rest of A6 in the PRD). A file does the same.

## The Mac app: done

`mac/` is a native app that carries the blocker in a network extension, which macOS installs from
it as a *system extension*. macOS offers the
extension every new secure connection. It takes those of the browsers it knows and lets the
rest go direct. No browser extension, open port or Mac-wide proxy setting is needed. How that was
arrived at is in [the Safari notes](safari-trial.md#the-network-extension).

- **Turning it on** takes one button. macOS then asks three things itself: to allow ad150 in System
  Settings, to allow the filter, and for a password to trust this Mac's certificate. The app has to
  be in Applications. The certificate's key is made in the Secure Enclave and cannot be copied.
- **Remove**, in Settings, takes it all back: the filter, the trust, the certificate and its key, and
  the filter lists it fetched. The user's settings and counts stay, and the lists they added. macOS
  deletes the extension itself when the Mac restarts.
- **The extension runs as root, for every user**, and sees nothing of theirs. The app tells it the
  user's choices, and whether they trust the certificate, over a line that only ad150's own programs
  may use (`mac/Sources/Ad150Kit/Wire.swift`). The Safari extension asks it over the same line.
- **It serves one user at a time**, whoever is at the screen, as it has one set of filter lists and
  of counts. That user's app has to be running, and they have to trust the certificate. Anyone else
  who is logged in goes unfiltered until they switch back.
- **The window** shows the state, how many requests were blocked and cookie banners handled
  today and in the last seven days, the browsers, and the age of the filter lists. It lives in the system bar, and in the
  Dock only while it has a window open.
- **It is told totals, never sites.** The extension answers with them when asked, once a second.
- **Pausing or quitting stops the extension**, and browsers go direct. At a restart or logout it
  is left on, to carry on afterwards.
- **It opens at login** once turned on, unless that is switched off in its settings. macOS does
  not start the extension by itself, so without the app nothing is blocked.
- **Settings** also choose the browsers, and take back both approvals.
- **A small card offers to buy the developer a coffee**, in the window until it is closed, and in
  Settings. It opens `https://ad150.app/coffee`, which has to redirect to the donation page before
  release. Lite does not have it.
- **Cookie banners need an extension in each browser**, which is optional. The window lists every
  browser on the Mac, supported or not, and whether its extension is on. The app cannot add one
  itself, so a button opens Safari's setting, or the Chrome Web Store in the browser it is for.
- **Safari's extension** also hides what is left of ads. The one for Chrome
  in the Chrome Web Store does cookie banners only. The one in `extension/` hides too, with `ad150-app`.
- **Chrome's extension reaches the app by a made-up address**, `https://192.0.2.150/`, which is
  reserved for examples. A sandboxed app cannot set up a messaging host, but macOS hands it Chrome's
  connections, and it answers this one itself. It says every minute that it is there, and when
  it has dealt with a banner, but never where. Only requests that Chrome marks as the extension's
  count, so a web page cannot pass for it. It works while Chrome's ads are not being blocked, but not
  while ad150 is off. After two minutes' silence from an open Chrome, the window shows it as off.
- `AD150_PICTURES=folder` makes a debug build draw every view in every state, and quit.

**Tried as a system extension** on one Mac, with a development profile: installing it over the older
kind, blocking in Safari and Chrome, pausing, and updating, which needs no new approval. macOS only
swaps the extension if the version has changed. Its line to the app is also tested without macOS's part
(`spike/safari-network/wire.test.mjs`). It also comes back by itself when
the Mac restarts. Not tried yet: two users logged in at once. A copy signed with a Developer ID and
notarised also works, installed from a zip as a download.
[ad150 Lite](lite.md) is the version for the App Store.

## Which browsers

`ad150-app` serves the browsers in `app/data/browsers.json`, each known by its developer's
signature: Google Chrome and Microsoft Edge, in all their release channels. To allow another
one built on Chromium, put a `browsers.json` of the same shape in
`~/Library/Application Support/ad150` and start ad150 again. A file with a mistake in it is
ignored, and `ad150-app` prints why.

- **The Mac app has the same list, and Safari.** It does not read `browsers.json` from that
  folder.
- **Blocking in Chrome and Edge has not been tried in the Mac app** with its certificate trusted. In
  Chrome, only the extension's link to the app has. Edge's
  identifiers come from Homebrew's package and its team from other Microsoft apps.

## Still to do

- [Windows and Linux](windows-and-linux.md), looked at before the installer
- The installer
- Hiding and page scripts in Chrome and Edge through the Mac app
