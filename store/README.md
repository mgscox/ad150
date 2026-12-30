# The Chrome Web Store version

Cookie banners only. The store wants one narrow purpose and the fewest permissions, so this leaves out
the proxy, the messaging host and uBlock's scripts that `extension/` has. The code for banners is
shared with it. It is optional: the Mac and Windows apps block without it.

It is [in the store](https://chromewebstore.google.com/detail/bfeppbdanakpgkkbpnhligglmhcjjnji), for
Chrome 120 or later and other Chromium-based browsers. The store has version 1.0.0, published on
30 December 2026, and `manifest.json` here is 1.0.1, which is [still to
upload](#publishing-a-new-version). It is unlisted: the link opens it, and a search in the store does
not find it. "Install Extension…" in the Mac app and
Add Extension in the Windows app open that page in the browser it is for, and <https://ad150.app> links
to it. Edge asks the user to allow other stores first. The Linux version does not use it: it has
`extension/`, added by hand.

## What is in it

| From | Files |
| --- | --- |
| `store/` | `manifest.json`, `background.js`, `page.js`, `popup.html`, `popup.js`, `icons/` |
| `extension/` | `answer-banners.js`, `consent.js`, `cookie-banners.js`, `mac-app.js`, `never-decrypt.js`, `page-api.js`, `popup.css`, `sites.js` |

`listing.md` is what to enter in the store, and `listing/` has its pictures. Neither goes in the package.

## Building it

    node tools/build-store.mjs mac/build/store --zip    # makes mac/build/store.zip
    node tools/store-icons.mjs                          # draws icons/ again
    node tools/store-pictures.mjs                       # takes listing/ again

An upload has no key, as the store gives it one. With `--keyed` the folder gets the key of `extension/`,
to [add it by hand](#manual-installation). The tests build it this way
too (`spike/consent.test.mjs`).

## Manual Installation
***Needed until the Chrome Web Store has approved the latest version***

Until the store has approved a version, its page shows an older one. Every release of
ad150 has the same extension as a file, for Chrome, Edge, Brave and Vivaldi on a Mac, Windows or Linux:

1. Download [`ad150-chrome-extension.zip`](https://github.com/mgscox/ad150/releases/latest/download/ad150-chrome-extension.zip)
   and unpack it. Put the folder where it will stay, such as your home folder, and not in Downloads:
   the browser reads it from there each time it starts.
2. In the browser, go to `chrome://extensions`. Edge, Brave and Vivaldi take the same address and show
   their own.
3. Turn on "Developer mode", and leave it on. Without it the browser switches the extension off.
4. Press "Load unpacked", and choose that folder: the one with `manifest.json` in it.
5. Pin ad150 from the puzzle piece in the toolbar, to reach its menu.

Do this in each browser, and in each profile. The browser may say now and then that it runs in
developer mode, which is true of any extension added this way. Its ID is
`pfedeoecjpfjgopomffknlahalchkbdl` wherever the folder is, which the Mac and Windows apps know, so they
show it as on and count its banners.

**For a newer version,** download the file again, unpack it over the same folder, and press the round
arrow on ad150 at `chrome://extensions`, or "Reload" in Edge. It does not update by itself.

**To make the file yourself,** with Node 20.11 or later and `zip`. [The release
workflow](../.github/workflows/release.yml) does the same, and a release is not drafted without it:

    node tools/build-store.mjs ad150-chrome-extension --keyed --zip

Without `--keyed` it still refuses banners, but the apps ignore it. The workflow also leaves that one
with the run, as `chrome-web-store`: it is the `store.zip` to upload to the store.

**Once the store has the version you need,** press "Remove" on this copy and add
[the store's](https://chromewebstore.google.com/detail/bfeppbdanakpgkkbpnhligglmhcjjnji), which updates
by itself. Do not keep both: each would answer the same banner. The choice of sites does not carry over.

## Cookie Cancelled Counter

Once a minute, and when it has dealt with a banner, it tells the app on the same computer that it is
there, at `https://192.0.2.150/`, a reserved address that the app answers itself. It never says where the
banner was. The apps listen only to the two IDs in `ORIGINS` in `app/src/extension.rs`: the store's,
`bfeppbdanakpgkkbpnhligglmhcjjnji`, and the one above.

## Publishing a new version

1. Give `manifest.json` a higher `version`. The store takes no upload without one.
2. Build `store.zip`, as above.
3. If the permissions or what it sends have changed, change [listing.md](listing.md) to match.
4. At <https://chrome.google.com/webstore/devconsole>, upload it as a new package of the item, fill in
   the tabs from `listing.md`, and submit.
5. If `site/` shows something that changed, upload the whole folder again as a new deployment of the
   `ad150` project in Cloudflare.

**Do not list the common Cookie banner providers by name in the description** as it will be rejected from the store as keyword spam.

