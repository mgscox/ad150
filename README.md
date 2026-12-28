# ad150

Ad blocker for Safari, Chrome and Edge, as a Mac app. It decrypts the browser's traffic on the Mac, blocks by
full address, and passes on the rest. Sites on the never-decrypt list skip it entirely.

**ad150 Lite** is a second version, for the App Store: Safari only, with no decryption and nothing
of uBlock Origin's code. [How the two differ](docs/lite.md).

- Milestone 1, routing: [docs/spike-1-routing.md](docs/spike-1-routing.md)
- Milestone 2, decryption: [docs/milestone-2-decryption.md](docs/milestone-2-decryption.md)
- Milestone 3, in the page: [docs/milestone-3-in-page.md](docs/milestone-3-in-page.md) (matches uBlock Origin on a 40-site sample)
- Milestone 4, the product around it: [docs/milestone-4-product.md](docs/milestone-4-product.md) (list updates done)
- Next: [Windows and Linux](docs/windows-and-linux.md)

| Folder | What it is |
| --- | --- |
| `app/` | Rust. The blocker, as a library for the Mac app's network extension. Also `ad150-app`, the same as a local proxy, and `ad150-host`, the native messaging host Chrome starts for it |
| `mac/` | The Mac app: a window, a system bar icon, the network extension that blocks, and the Safari extension. Swift. Both versions share all but an engine each |
| `linux/` | The Linux version: what puts `ad150-app`, `ad150-host` and the extension into a download, installs them and removes them. [How it works](docs/windows-and-linux.md#linux-as-built) |
| `extension/` | Manifest V3 extension: PAC routing, hiding ads, page scripts, the popup. GPLv3 |
| `store/` | The Chrome Web Store version: cookie banners only, sharing its code with `extension/`. [How to publish it](store/README.md) |
| `store/lite/` | What the App Store gets of ad150 Lite: the text, pictures and answers. [How to send it](store/lite/README.md) |
| `site/` | <https://ad150.app>: the front page and the privacy policy |
| `vendor/ublock/` | uBlock Origin 1.78.2's script library, unmodified, GPLv3 |
| `vendor/consent-o-matic/` | The engine and rules that answer cookie banners, unmodified, MIT |
| `tools/` | Regenerate the page scripts, the cookie banner script and the pin list |
| `spike/` | Tests that drive real Chrome with throwaway profiles |

## Releasing

Change `version` in `app/Cargo.toml`, run `cargo check` in `app` so that `Cargo.lock` follows, and
merge it. [The release workflow](.github/workflows/release.yml) then builds both Mac versions, signs
and notarises the full one, and drafts a GitHub release with it. Try that download before publishing
it: <https://ad150.app> links to `ad150.zip` in the latest release. To try the signing without a
release, run the workflow by hand on `main`. ad150 Lite is only built, as it goes to the App Store.
Windows and Linux have their places in the workflow, switched off: there is no app for Windows yet, and
the one for Linux has not been released.

The signing needs a GitHub environment called `release`, open to `main` only, with these secrets.
`base64 -i FILE | gh secret set NAME --env release` puts a file in without showing it:

| Secret | What it is |
| --- | --- |
| `DEVELOPER_ID_P12` | The Developer ID Application certificate and its key, exported from Keychain Access, in base64 |
| `DEVELOPER_ID_PASSWORD` | The password chosen for that export |
| `APP_PROFILE`, `NETWORK_PROFILE` | The Developer ID profiles for `com.ad150.mac` and `com.ad150.mac.Network`, in base64 |
| `NOTARY_KEY` | The App Store Connect team key, as the text of its `.p8` file |
| `NOTARY_KEY_ID`, `NOTARY_ISSUER` | The IDs beside that key |

## The Mac app

Needs Xcode 26 or later, Rust and Node. This builds `mac/build/ad150.app` and opens it; it
installs nothing. With `--lite` it builds `mac/build/ad150 Lite.app` instead:

    mac/build.sh --open
    mac/build.sh --lite --open

**To block, the full version has to be signed with a paid Apple developer account.** macOS installs its
system extension only from an app in Applications, with a provisioning profile that allows it. Register
`com.ad150.mac` and `com.ad150.mac.Network` with the Network Extensions and App Groups capabilities,
and the first with System Extension too, or use
identifiers of your own with `AD150_ID`, and put their profiles in `mac/profiles`: the top of
`mac/build.sh` says how. Such a build runs only on Macs registered to that account. Without
profiles the app still builds, but cannot be turned on.

[How it works, and what has been tested](docs/milestone-4-product.md#the-mac-app-done).

## The Linux version

For Chrome, Edge and Chromium on 64-bit Intel or AMD computers, without a window or an icon yet. This
builds `linux/dist/ad150-linux-x64.tar.gz` on such a computer, with Rust, cmake, clang and Node 20.11 or
later. Build it on Debian 12, as a newer system makes programs that do not run on older ones:

    linux/build.sh

To install it, unpack that and run `install.sh` as yourself. [Its README](linux/README.txt) says what it
puts where. The extension has to be added by hand.

This installs, updates and removes it in containers, and tries it in all three browsers each time. It
needs Docker and the internet, and takes about 15 minutes:

    linux/test/test.sh

## Run the tests

Needs macOS, Rust, Node, openssl and Google Chrome. Set `CHROME` to use a beta, dev or
canary build; the app refuses Chromium and Chrome for Testing
(`app/data/browsers.json` says which browsers it allows).
Rust comes from Homebrew's `rustup`, which is not on the PATH by default:

    export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
    (cd app && cargo test && cargo build && cargo build --example safari_trial)
    (cd app && cargo rustc --locked --release --lib --crate-type staticlib --no-default-features --target-dir target/lite)
    node --test spike/*.test.mjs
    node --test spike/safari*/*.test.mjs
    swift test --package-path mac

Compare Chrome's verdict on public bad-certificate sites with and without the app (needs
the internet, takes about 30 seconds):

    node spike/bad-certificates.mjs

`spike/safari-lite` runs ad150 Lite's rules, extension and page scripts in Safari's engine.

The tests never change this Mac's trust settings. Your everyday Chrome does not get the extension from them: the Mac app shows how to add it.

## Licence

ad150's own code is under the [MIT licence](LICENSE). These parts are other people's, under their own:

- `vendor/ublock/`, and `extension/scriptlets/`, which is made from it: uBlock Origin, [GPLv3](extension/LICENSE)
- `vendor/consent-o-matic/`, and `extension/consent.js`, which is made from it: Consent-O-Matic,
  [MIT](vendor/consent-o-matic/LICENSE)
- `app/data/chrome-pins.json`: Chromium, [BSD](app/data/chrome-pins.LICENSE)

`extension/`, the full Mac app and the Linux version include uBlock Origin's scripts, so each as a whole
is under the GPLv3. ad150 Lite and the Chrome Web Store version leave them out.
