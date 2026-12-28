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
signature, or on Linux by [where it is installed](windows-and-linux.md#linux-as-built):

| | Mac | Windows | Linux |
| --- | --- | --- | --- |
| Google Chrome, Microsoft Edge | All release channels | All release channels | All release channels |
| Brave | Release, Beta and Nightly | Release | No |
| Vivaldi | Release | Release | No |
| Arc | Release | No | No |
| Chromium | No | No | As a package, not a Snap |
| Firefox | Release | Release | As a package, not a Snap |

Firefox is the one not built on Chromium: see [on Linux](windows-and-linux.md#firefox) and
[on Windows and on a Mac](windows-and-linux.md#firefox-on-windows-and-on-a-mac). To allow another one built on Chromium, put a `browsers.json` of the same shape in
`~/Library/Application Support/ad150` and start ad150 again. A file with a mistake in it is
ignored, and `ad150-app` prints why.

- **The Mac app has the same list, and Safari.** It does not read `browsers.json` from that
  folder.
- **Blocking in Chrome, Edge, Brave, Vivaldi and Arc has not been tried in the Mac app** with its
  certificate trusted. In Chrome, only the extension's link to the app has. Edge's identifiers come from Homebrew's package and its team from other Microsoft apps.
- **An entry is only as good as where it came from**, since ad150 decrypts for whatever matches it. Those for
  Brave, Vivaldi and Arc were read on 28 December 2026 from what their makers offer for download: on a Mac with
  `codesign` and `spctl`, which also said that Apple had notarised them, and on Windows from the installed
  program's signature. The whole requirement was then checked against each app and its helper.
- **Arc has two identifiers** because its helper, which makes its connections, spells the name with a small b.
- **Left out: Opera.** On Windows its program does not say what it was called when it was built, which is half of
  what ad150 goes by. On a Mac it could be told apart, but its built-in VPN is a proxy on port 443. ad150 would
  decrypt the connection to it, and turn down what is asked for inside. Also left out, as no copy was looked at:
  Vivaldi's snapshots, and Arc on Windows.
- **Brave expects certain keys for its own services**, beyond Chrome's list. ad150 does not have those, so it
  checks these sites as it does any other.
- **The extension takes every browser but Edge for Chrome**, and says so to the app. The app goes by the browser
  that the message came from instead, so that needs no new version of the extension.

## Page scripts without an extension: done

The app puts uBlock's scripts into pages itself, so that they run in any browser it filters. It is
on by default. `app/data/in-page.json` has the settings and `app/data/in-page.txt` the rules of
ad150's own. `app/src/in_page.rs` explains both. An `in-page.json` in ad150's folder replaces the
built-in one at the next start.

- **How:** before the page's own scripts, in frames, under strict Content Security Policies, over
  HTTP/1.1 and HTTP/2.
- **Switching it off:** Settings, Page Scripts, has a switch for all sites, and a list of sites that go
  without. The app keeps the choice in `page-scripts.json` and sends it with each report, so it counts
  within a second or so. A page from before keeps its scripts, or goes without, until it is reloaded. On
  those sites neither the app nor the extension runs scripts. Blocking, hiding
  and cookie banners go on. A frame goes by its own site, not by that of the page around it.
- **It is a list of its own.** The one that `extension/` keeps stops all of ad150 on a site.
- **With ad150's extension as well**, each script runs once. The app names the scripts in a header for
  the extension, and the header says when they are in the page already. The extension then runs them only in
  frames without an address of their own. It still runs them all in pages that the app could not
  change.
- **Tried by hand on YouTube**, in Chrome and Safari on 28 December 2026, signed out and with a Premium
  account: no adverts before or during videos, also after a click on another video in the sidebar.
  Shorts, comments, embedded videos, history, likes and subscribing worked. The header and the
  settings above are newer, and have only been tested with test pages.
- **Not tried:** an account without Premium.
- **Pages with a script are asked for uncompressed.** One that comes compressed anyway is left to the
  extension.
- **Not reached without the extension:** frames without an address of their own. **Not reached at all:**
  pages a site serves from its own offline copy, and sites on the never-decrypt list.
- **Hiding what is left of ads** still takes the extension.
- **Pages can tell**, from a mark on `document` and from the header.

## Still to do

- [Windows and Linux](windows-and-linux.md), looked at before the installer
- The installer
- Hiding in Chrome and Edge through the Mac app
