# ad150

**ad150** is an Ad blocker for Safari and Chromium-based browsers including Chrome, Edge and Brave, and for Firefox, as a Mac app, a Windows app and a Linux app, and for Safari on a Mac.
[Which browsers it knows](docs/milestone-4-product.md#which-browsers). It decrypts the browser's traffic on the computer itself, blocks by
full address, and passes on the rest. Sites on the never-decrypt list skip it entirely.

**ad150 Lite** is a second version, for the App Store: Safari only, with no decryption and nothing
of uBlock Origin's code. [How the two differ](docs/lite.md).

> Following Google's removal of the last vestigates that allowed for full ad-blocking in extensions, this app was born to overcome that limitation by intercepting HTTP and HTTPS requests via a proxy - which is where the ad-blocking magic now happens, entirely outside the browser. This has the benefit that a single application can provide ad-blocking for every installed (supported) browser.
>
> For the automatic rejection of pop-up Cookie banners, a companion extension is still needed.


## Build status
- Mac is the leading development environment - all features are present in `ad150` which is available from [Ad150 Releases](https://github.com/mgscox/ad150/releases). The `ad150 Lite` version for Safari available in the Apple App Store is constrained by Apple's limitations on store-based apps.
- [Windows 10/11 and Linux](docs/windows-and-linux.md): both built. Windows installer is not currently signed (work-in-progress), and Linux has a window of its own, as a `.deb` and an archive from [Ad150 Releases](https://github.com/mgscox/ad150/releases). The window is in releases after 0.1.2.

## Structure

| Folder | What it is |
| --- | --- |
| `app/` | Rust. The blocker, as a library for the Mac app's network extension. Also `ad150-app`, the same as a local proxy, and `ad150-host`, the native messaging host Chrome starts for it |
| `windows/` | The Windows app: a window and an icon in the notification area, with the blocker inside. Rust |
| `mac/` | The Mac app: a window, a system bar icon, the network extension that blocks, and the Safari extension. Swift. Both versions share all but an engine each |
| `linux/` | The Linux version: its window (`linux/gui`), and what puts that, `ad150-app`, `ad150-host` and the extension into an archive and a `.deb`, installs them and removes them. [How it works](docs/windows-and-linux.md#linux-as-built) |
| `extension/` | Manifest V3 extension: PAC routing, hiding ads, page scripts, the popup. GPLv3 |
| `store/` | The Chrome Web Store version: cookie banners only, sharing its code with `extension/`. [How to publish it](store/README.md) |
| `store/lite/` | What the App Store gets of ad150 Lite: the text, pictures and answers. [How to send it](store/lite/README.md) |
| `site/` | <https://ad150.app>: the front page and the privacy policy |
| `vendor/ublock/` | uBlock Origin 1.78.2's script library, unmodified, GPLv3 |
| `vendor/consent-o-matic/` | The engine and rules that answer cookie banners, unmodified, MIT |
| `tools/` | Regenerate the page scripts, the cookie banner script and the pin list. Also what builds the store extension and the one for Firefox, draws the icons and store pictures, and writes the licence notices |
| `spike/` | Tests that drive real Chrome with throwaway profiles |

## Releasing

Change `version` in `app/Cargo.toml`, run `cargo check` in `app` so that `Cargo.lock` follows, and
merge it. [The release workflow](.github/workflows/release.yml) then builds both Mac versions, signs
and notarises the full one, and drafts a GitHub release with it. Try that download before publishing
it: <https://ad150.app> links to `ad150.zip` in the latest release. To try the signing without a
release, run the workflow by hand on `main`. ad150 Lite is only built, as it goes to the App Store.

The release also gets the Linux version, as `ad150-linux-x64.tar.gz` and `ad150_VERSION_amd64.deb`,
`ad150-chrome-extension.zip`, which is the cookie banner extension to
[add by hand](store/README.md#adding-it-by-hand-while-the-store-has-not-approved-it) while the Chrome Web
Store has not approved it, and `SHA256SUMS`. If Linux does not build, there is no release. Its programs are not signed and a pull request has no secrets, so a pull
request that touches it builds the same files, and leaves them with the run. **Try the `.deb` on a real
desktop before publishing:** the workflow only builds it. Windows has its place in the workflow, switched
off until SignPath Foundation has agreed to sign it: [see below](#releasing-the-windows-app).

The signing needs a GitHub environment called `release`, open to `main` only, with these secrets.
`base64 -i FILE | gh secret set NAME --env release` puts a file in without showing it:

| Secret | What it is |
| --- | --- |
| `DEVELOPER_ID_P12` | The Developer ID Application certificate and its key, exported from Keychain Access, in base64 |
| `DEVELOPER_ID_PASSWORD` | The password chosen for that export |
| `APP_PROFILE`, `NETWORK_PROFILE` | The Developer ID profiles for `com.ad150.mac` and `com.ad150.mac.Network`, in base64 |
| `NOTARY_KEY` | The App Store Connect team key, as the text of its `.p8` file |
| `NOTARY_KEY_ID`, `NOTARY_ISSUER` | The IDs beside that key |

The Linux build of a release also has Mozilla sign the Firefox extension, with two secrets of the repository
itself, not of the environment. They are the API credentials of an account at addons.mozilla.org. Without
them, or if Mozilla does not sign, the release has the extension unsigned and the run has a warning:

| Secret | What it is |
| --- | --- |
| `AMO_JWT_ISSUER` | The "JWT issuer" of those credentials |
| `AMO_JWT_SECRET` | The "JWT secret" beside it |

### Releasing the Windows app

The installer and `windows.json`, which tells the app about a new version, are files of the GitHub release.
The app and the Microsoft Store only know addresses on <https://ad150.app>, **which must never change or go
away**. [`site/_redirects`](site/_redirects) sends them on:

| Address on ad150.app | Where it leads |
| --- | --- |
| `/windows.json` | `windows.json` in the latest release |
| `/download/windows`, behind the site's buttons | `ad150-setup-x64.exe` in the latest release |
| `/download/vVERSION/ad150-setup-VERSION-x64.exe` | That file in the release `vVERSION` |

So nothing is uploaded to the site for a release, and publishing the draft is what lets people have it,
on Windows as on a Mac. **Never delete a release or rename its files.** Version 0.1.2 came out before
this, at an address with a line of its own in `_redirects`.

Every published release has to have `windows.json` and an installer, or the app cannot find out and the
site's button leads nowhere. The workflow sees to it: a release with no new Windows build is given the
last release's files, and the installer is added again as `ad150-setup-x64.exe`.

Until the workflow builds for Windows, a new version is added by hand:

1. On Windows, `windows\build.ps1` makes `windows\build\upload`, with `windows.json` and
   `download\ad150-setup-VERSION-x64.exe`. Try that installer.
2. In the draft release, replace `windows.json`, and add the installer twice: under its own name, and as
   `ad150-setup-x64.exe`. Take the old installer out, and write `SHA256SUMS` again.
3. Publish the release. Open the address in `windows.json`, and compare the download with the `sha256` there.
4. For the Store, submit the new address: [the form](docs/windows-store.md#the-stores-form).

The site itself is uploaded to the `ad150` project in Cloudflare by hand, when `site/` changes.

`node tools/emulated-updates.mjs` rehearses the app's check for a new version, away from the real site.

**Signing** is to be by [SignPath Foundation](https://signpath.org), which signs open source for nothing and
is then named as the publisher. It is not switched on: they have to accept ad150 first
([their conditions](https://signpath.org/terms)). The workflow's Windows job does it, in three stages of
`build.ps1`, as an installer cannot be opened to sign what is inside it: SignPath signs `ad150.exe` and the
uninstaller, then the installer made of them. Each of the two has to be approved in SignPath, and the job
waits up to two hours for that. It then puts `windows.json` and the signed installer in the draft release.

Once they have accepted:

1. In SignPath, make two artifact configurations, called `programs` and `installer`, with the text of
   the files in [`windows/signpath`](windows/signpath).
2. Give the repository these. The job runs once the first is there:

| Name | What it is |
| --- | --- |
| `SIGNPATH_ORGANIZATION_ID` | A variable of the repository: the organisation's ID in SignPath |
| `SIGNPATH_PROJECT`, `SIGNPATH_POLICY` | Variables of the repository: the slugs of the project and of its signing policy |
| `SIGNPATH_API_TOKEN` | A secret of the `release` environment: the token of a SignPath user who may submit |

3. Run the workflow by hand on `main` and try what it leaves with the run, before a release depends on it.

SignPath asks for [a code signing policy](https://ad150.app/code-signing) on the site, which is
`site/code-signing.html`, and that the installer shows what ad150 sends and changes, which is
`windows/PRIVACY.txt`. Keep both true.

**To sign with a certificate of your own instead,** have it in Windows' store, where a USB token or a signing
service's program puts it, and give `build.ps1` its thumbprint with `-Thumbprint` or `AD150_SIGN_THUMBPRINT`.
The name of the publisher is in `windows/Cargo.toml`, once for the program and the installer.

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

For Chrome, Edge, Chromium and [Firefox](docs/windows-and-linux.md#firefox) on 64-bit Intel or AMD computers, with
[a window](docs/windows-and-linux.md#its-window) (`linux/gui`) but no icon in the top bar. This
builds `ad150-linux-x64.tar.gz`, for one user, and `ad150_VERSION_amd64.deb`, for everyone on a computer
with Debian or Ubuntu, both in `linux/dist`. It needs such a computer, with Rust, cmake, clang, dpkg-dev,
libgtk-4-dev, libadwaita-1-dev and Node 20.11 or later. Build it on Debian 12, as a newer system makes programs that do not run on older ones:

    linux/build.sh

To install it, unpack the first and run `install.sh` as yourself, or run `sudo apt install` with the path to
the second. [Its README](linux/README.txt) says what each puts where. The extension has to be added by hand. In Firefox it is a file that
Mozilla has signed, from release 0.1.3, so Firefox keeps it.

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
