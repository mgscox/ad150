# ad150

**ad150** is an Ad blocker for Safari and Chromium-based browsers including Chrome, Edge and Brave, as a Mac app, a Windows app and a Linux version without a window, and for Safari on a Mac.
[Which browsers it knows](docs/milestone-4-product.md#which-browsers). It decrypts the browser's traffic on the computer itself, blocks by
full address, and passes on the rest. Sites on the never-decrypt list skip it entirely.

**ad150 Lite** is a second version, for the App Store: Safari only, with no decryption and nothing
of uBlock Origin's code. [How the two differ](docs/lite.md).

> Following Google's removal of the last vestigates that allowed for full ad-blocking in extensions, this app was born to overcome that limitation by intercepting HTTP and HTTPS requests via a proxy - which is where the ad-blocking magic now happens, entirely outside the browser. This has the benefit that a single application can provide ad-blocking for every installed (supported) browser.
>
> For the automatic rejection of pop-up Cookie banners, a companion extension is still needed.


## Build status
- Mac is the leading development environment - all features are present in `ad150` which is available from [Ad150 Releases](https://github.com/mgscox/ad150/releases). The `ad150 Lite` version for Safari available in the Apple App Store is constrained by Apple's limitations on store-based apps.
- [Windows 10/11 and Linux](docs/windows-and-linux.md): both built. Windows installer is not currently signed (work-in-progress), and Linux has no GUI but a `.deb` version is available from [Ad150 Releases](https://github.com/mgscox/ad150/releases).

## Structure

| Folder | What it is |
| --- | --- |
| `app/` | Rust. The blocker, as a library for the Mac app's network extension. Also `ad150-app`, the same as a local proxy, and `ad150-host`, the native messaging host Chrome starts for it |
| `windows/` | The Windows app: a window and an icon in the notification area, with the blocker inside. Rust |
| `mac/` | The Mac app: a window, a system bar icon, the network extension that blocks, and the Safari extension. Swift. Both versions share all but an engine each |
| `linux/` | The Linux version: what puts `ad150-app`, `ad150-host` and the extension into an archive and a `.deb`, installs them and removes them. [How it works](docs/windows-and-linux.md#linux-as-built) |
| `extension/` | Manifest V3 extension: PAC routing, hiding ads, page scripts, the popup. GPLv3 |
| `store/` | The Chrome Web Store version: cookie banners only, sharing its code with `extension/`. [How to publish it](store/README.md) |
| `store/lite/` | What the App Store gets of ad150 Lite: the text, pictures and answers. [How to send it](store/lite/README.md) |
| `site/` | <https://ad150.app>: the front page and the privacy policy |
| `vendor/ublock/` | uBlock Origin 1.78.2's script library, unmodified, GPLv3 |
| `vendor/consent-o-matic/` | The engine and rules that answer cookie banners, unmodified, MIT |
| `tools/` | Regenerate the page scripts, the cookie banner script and the pin list. Also what builds the store extension, draws the icons and store pictures, and writes the licence notices |
| `spike/` | Tests that drive real Chrome with throwaway profiles |

## Releasing

Change `version` in `app/Cargo.toml`, run `cargo check` in `app` so that `Cargo.lock` follows, and
merge it. [The release workflow](.github/workflows/release.yml) then builds both Mac versions, signs
and notarises the full one, and drafts a GitHub release with it. Try that download before publishing
it: <https://ad150.app> links to `ad150.zip` in the latest release. To try the signing without a
release, run the workflow by hand on `main`. ad150 Lite is only built, as it goes to the App Store.

The release also gets the Linux version, as `ad150-linux-x64.tar.gz` and `ad150_VERSION_amd64.deb`, and
`SHA256SUMS`. If Linux does not build, there is no release. It is not signed and needs no secrets, so a pull
request that touches it builds the same files, and leaves them with the run. **Try the `.deb` on a real
desktop before publishing:** the workflow only builds it. Windows has its place in the workflow, switched
off until there is a certificate to sign it with: [see below](#releasing-the-windows-app).

The signing needs a GitHub environment called `release`, open to `main` only, with these secrets.
`base64 -i FILE | gh secret set NAME --env release` puts a file in without showing it:

| Secret | What it is |
| --- | --- |
| `DEVELOPER_ID_P12` | The Developer ID Application certificate and its key, exported from Keychain Access, in base64 |
| `DEVELOPER_ID_PASSWORD` | The password chosen for that export |
| `APP_PROFILE`, `NETWORK_PROFILE` | The Developer ID profiles for `com.ad150.mac` and `com.ad150.mac.Network`, in base64 |
| `NOTARY_KEY` | The App Store Connect team key, as the text of its `.p8` file |
| `NOTARY_KEY_ID`, `NOTARY_ISSUER` | The IDs beside that key |

### Releasing the Windows app

The installer is on <https://ad150.app>, at an address for each version **that must never change or go
away**, as the Microsoft Store and the app itself point to it. It is not in git.

1. On Windows, `windows\build.ps1` makes `windows\build\upload`, laid out as the site is: `windows.json`,
   which tells the app about the new version, and `download\ad150-setup-VERSION-x64.exe`.
2. Try that installer. Then copy both into `site/`. `site/download/` is ignored by git; commit
   `site/windows.json`, which says what belongs there. Put the new file's name in `site/_redirects` too:
   the site's Download for Windows buttons go to `/download/windows`, which leads on to it.
3. **An upload replaces the whole site, so `site/download/` has to have every installer ever released.**
   On a new computer, fetch the missing ones from their addresses or the GitHub releases first.
4. Upload `site/` to the `ad150` project in Cloudflare by hand. It takes files up to 25 MB.
5. Open the address in `windows.json`, and compare the download with the `sha256` there.
6. For the Store, submit the new address: [the form](docs/windows-store.md#the-stores-form).

`node tools/emulated-updates.mjs` rehearses the app's check for a new version, away from the real site.

**To sign,** have the certificate in Windows' store, where a USB token or a signing service's program puts
it, and give `build.ps1` its thumbprint with `-Thumbprint` or `AD150_SIGN_THUMBPRINT`. The name of the
publisher is in `windows/Cargo.toml`, once for the program and the installer. For the workflow, take out
`if: false` in its Windows job and add these to the `release` environment:

| Secret | What it is |
| --- | --- |
| `WINDOWS_SIGN_THUMBPRINT` | The certificate's thumbprint, from its details in Windows |
| `WINDOWS_SIGN_TIMESTAMP` | The address of the vendor's timestamp server. Without it, DigiCert's |
| What the vendor asks for | Keys may no longer be plain files, so signing in to the vendor's service needs a step of its own. Its place is marked in the workflow |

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

## The Windows app

Needs Windows 11, Rust, Node, Visual Studio's C++ build tools, CMake, NASM and Inno Setup 6
(`winget install JRSoftware.InnoSetup`). This makes an installer in `windows\build\upload\download` and
installs nothing:

    powershell -ExecutionPolicy Bypass -File windows\build.ps1

Run it, open ad150 and click Turn On. It becomes
the proxy in Windows' settings and filters Chrome, Edge, Brave and Vivaldi only. The Chrome Web Store extension is
optional, for cookie banners. The tests, which leave this PC's trusted certificates and proxy alone:

    cd app
    cargo test --workspace

[How it works, and what has been tested](docs/windows-and-linux.md#the-windows-app).

## The Linux version

For Chrome, Edge and Chromium on 64-bit Intel or AMD computers, without a window or an icon yet. This
builds `ad150-linux-x64.tar.gz`, for one user, and `ad150_VERSION_amd64.deb`, for everyone on a computer
with Debian or Ubuntu, both in `linux/dist`. It needs such a computer, with Rust, cmake, clang, dpkg-dev and
Node 20.11 or later. Build it on Debian 12, as a newer system makes programs that do not run on older ones:

    linux/build.sh

To install it, unpack the first and run `install.sh` as yourself, or run `sudo apt install` with the path to
the second. [Its README](linux/README.txt) says what each puts where. The extension has to be added by hand.

This installs, updates and removes both in containers, and tries them in all three browsers each time. It
needs Docker and the internet, and takes about half an hour:

    linux/test/test.sh

## Run the tests

On a Mac. Needs Rust, Node, openssl and Google Chrome. Set `CHROME` to use a beta, dev or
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

Every pull request is also [checked](.github/workflows/lint.yml) for formatting and Clippy's warnings:

    (cd app && cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings)
    (cd mac && swift format lint --strict --recursive Extensions Sources Tests Package.swift)

The tests never change this Mac's trust settings. Your everyday Chrome does not get the extension from them: the Mac app shows how to add it.

## Licence

ad150's own code is under the [MIT licence](LICENSE). These parts are other people's, under their own:

- `vendor/ublock/`, and `extension/scriptlets/` and `app/data/scriptlet-sources.json`, which are made from it:
  uBlock Origin, [GPLv3](extension/LICENSE)
- `vendor/consent-o-matic/`, and `extension/consent.js`, which is made from it: Consent-O-Matic,
  [MIT](vendor/consent-o-matic/LICENSE)
- `app/data/chrome-pins.json`: Chromium, [BSD](app/data/chrome-pins.LICENSE)

`extension/`, the full Mac app, the Windows app and the Linux version include uBlock Origin's scripts, so each as a whole
is under the GPLv3. ad150 Lite and the Chrome Web Store version leave them out.
