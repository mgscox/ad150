# Consent-O-Matic's engine and some of its rules

From https://github.com/cavi-au/Consent-O-Matic at 8ca8500d26434c586039e126ad091e1bfccd205d
(7 November 2025), unmodified, MIT (`LICENSE`). `engine/` is the part of `Extension/` that
finds and answers banners. `rules/` is its rules for OneTrust, Cookiebot, Didomi, Sourcepoint
and Quantcast, except `sourcepoint.json`, which presses any button that says "Consent".

`tools/build-consent.mjs` turns them into `extension/consent.js`, and changes one rule on
the way. It says which and why.
