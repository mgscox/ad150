# ad150 Lite on the App Store

    mac/store.sh --trial             # builds it as the store gets it and checks it, without certificates
    mac/store.sh --upload            # builds, signs, has Apple check it and sends it
    node tools/lite-pictures.mjs     # takes the pictures here again

## Once, on the Apple developer account

1. Make two certificates, **Apple Distribution** and **Mac Installer Distribution**, and put them in the
   keychain with their keys.
2. Check that the identifiers `com.ad150.lite` and `com.ad150.lite.Safari` are there, both with App Groups.
3. Make a **Mac App Store Connect** profile for each. Save them as `app.provisionprofile` and
   `Safari.provisionprofile` in `mac/profiles/app-store`, which Git ignores.
4. In App Store Connect, add a new macOS app with the identifier `com.ad150.lite`, and fill it in from
   [listing.md](listing.md).

## Each version

1. Raise `version` in `app/Cargo.toml` and merge it, as for the full app. The build number is the number of
   commits, so build from `main`.
2. Run the script with the team key that also notarises the full app:

       ASC_KEY=key.p8 ASC_KEY_ID=… ASC_ISSUER=… mac/store.sh --upload

3. Try it through TestFlight, then choose the build in App Store Connect and submit it.
4. After the first approval, put the store's link in the two places marked `APP STORE LINK` in
   `site/index.html`, and upload the site.
