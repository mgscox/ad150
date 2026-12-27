# The Chrome Web Store version

Cookie banners only. The store wants one narrow purpose and the fewest permissions, so this leaves out
the proxy, the messaging host and uBlock's scripts that `extension/` has. The code for banners is
shared with it. "Install Extension…" in the Mac app opens its page there.

    node tools/build-store.mjs mac/build/store --zip    # makes mac/build/store.zip
    node tools/store-icons.mjs                          # draws icons/ again
    node tools/store-pictures.mjs                       # takes listing/ again

## Publishing it

1. Done: `site/` is online at <https://ad150.app>, with the policy at `/privacy`. It presents this
   extension and both Mac apps. To change it, upload the whole folder again as a new deployment of the
   `ad150` project in Cloudflare.
2. Register at <https://chrome.google.com/webstore/devconsole>. There is a one-time fee, and the
   account needs 2-Step Verification.
3. Upload `store.zip` as a new item, but do not submit it yet.
4. Done: the Mac app knows the store's ID, `bfeppbdanakpgkkbpnhligglmhcjjnji` (`ORIGINS` in
   `app/src/extension.rs`). An app from before that ignores the store's copy: it stays red and its
   banners are not counted.
5. Fill in the tabs from [listing.md](listing.md), and submit. Unlisted is a gentle start: only people
   with the link can install it.
6. Once it is approved, release the Mac app and upload `site/`. Both link to the store's page, which
   shows nothing before that. The site also links to
   `ad150.zip` in this repository's latest release. ad150 Lite says "Coming soon" until its store link
   goes in, at the two places marked `APP STORE LINK` in `site/index.html`.

Every upload needs a higher `version` in `manifest.json`.
