# The Chrome Web Store version

Cookie banners only. The store wants one narrow purpose and the fewest permissions, so this leaves out
the proxy, the messaging host and uBlock's scripts that `extension/` has. The code for banners is
shared with it. The Mac app comes with this version too.

    node tools/build-store.mjs mac/build/store --zip    # makes mac/build/store.zip
    node tools/store-icons.mjs                          # draws icons/ again
    node tools/store-pictures.mjs                       # takes listing/ again

## Publishing it

1. Put a contact address in `privacy.html` in place of `CONTACT_EMAIL`, and host it somewhere public.
2. Register at <https://chrome.google.com/webstore/devconsole>. There is a one-time fee, and the
   account needs 2-Step Verification.
3. Upload `store.zip` as a new item, but do not submit it yet.
4. **Give the Mac app the store's ID.** Without this, the app ignores the store's copy: it stays red
   and its banners are not counted. Add `chrome-extension://ITEM_ID` to `ORIGINS` in
   `app/src/extension.rs`, and release the app.
5. Fill in the tabs from [listing.md](listing.md), and submit. Unlisted is a gentle start: only people
   with the link can install it.
6. Once it is approved, have "Install Extension…" in `mac/Sources/ad150/Installing.swift` open the
   store's page.

Every upload needs a higher `version` in `manifest.json`.
