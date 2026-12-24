# Safari trial: switching it on and undoing it

Everything runs from this project. Undo it all when you finish.

## Before you start

- **Step 3 is the sensitive one.** It makes this Mac trust a certificate whose key is a
  file in your Library folder. Anyone who copied that file could pose as any secure
  website to apps on this Mac that use its trust settings. The certificate runs out after 14 days.
- Step 4 affects every app that follows the Mac's proxy setting. ad150 turns away
  everything but Safari, and in tests those apps then connected directly.
- Banks, health and government sites on ad150's list are never decrypted. Everything else
  in Safari is.

## Switch it on

1. **Start ad150** and leave the window open. It prints the rules file's address.

       node spike/safari/start.mjs

2. **Add the extension.** Open the app once, so that Safari learns of the extension:

       open "spike/safari/build/ad150 Safari trial.app"

   In Safari's settings, under Developer, turn on "Allow unsigned extensions". Safari
   turns this off again when it quits. Then, under Extensions, turn on "ad150 Safari
   trial" and allow it on every website.

3. **Trust the certificate.** macOS asks for your password.

       security add-trusted-cert -r trustRoot -p ssl -k ~/Library/Keychains/login.keychain-db ~/"Library/Application Support/ad150-safari-trial/root.pem"

4. **Set the proxy.** In System Settings, choose Network > Wi-Fi > Details > Proxies, turn
   on "Automatic proxy configuration", enter the address from step 1 and click OK.

## Try it

Open a few sites you know. Check that pages load, ads are gone, and you can still sign in
and play video. If something breaks, turn off the proxy (step 1 below) and try again: if
it then works, ad150 was the cause.

To have cookie banners refused, click ad150's button in Safari's toolbar and turn on "Reject
cookie banners". It is off to begin with.

## After ad150 changes

1. Press Control-C in ad150's window. Safari connects directly meanwhile.
2. Build both parts again.

       (cd app && PATH="/opt/homebrew/opt/rustup/bin:$PATH" cargo build --release --example safari_trial) && node spike/safari/build.mjs

3. Quit Safari and the trial app, then do steps 1 and 2 of "Switch it on" again. The
   certificate stays trusted. The proxy setting stays too, unless ad150 prints a different
   address.

ad150 updates its filter lists by itself, in `app/lists/`.

## Undo it

1. **Proxy:** turn off "Automatic proxy configuration" in the same place, and click OK.
2. **Certificate:** remove it and its trust.

       security delete-certificate -t -c "ad150 Safari trial" ~/Library/Keychains/login.keychain-db

3. **Extension:** turn it off in Safari's settings, turn off "Allow unsigned extensions",
   and quit the trial app.
4. **ad150:** press Control-C in its window.
5. **Key:** delete the folder that holds it.

       rm -r ~/"Library/Application Support/ad150-safari-trial"

To check: the first command should show no `ProxyAutoConfigEnable : 1`, and the second
should say the item could not be found.

    scutil --proxy
    security find-certificate -c "ad150 Safari trial"

macOS also keeps an empty folder for the trial app, `~/Library/Containers/com.ad150.safari-trial`.
