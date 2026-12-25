# ad150

Companion-app ad blocker for Chrome and Edge, with [a trial for Safari](docs/safari-trial.md). A local proxy decrypts the browser's traffic, blocks by
full address, and passes on the rest. Sites on the never-decrypt list skip it entirely.

- Milestone 1, routing: [docs/spike-1-routing.md](docs/spike-1-routing.md)
- Milestone 2, decryption: [docs/milestone-2-decryption.md](docs/milestone-2-decryption.md)
- Milestone 3, in the page: [docs/milestone-3-in-page.md](docs/milestone-3-in-page.md) (matches uBlock Origin on a 40-site sample)
- Milestone 4, the product around it: [docs/milestone-4-product.md](docs/milestone-4-product.md) (list updates done)
- Next: [Windows and Linux](docs/windows-and-linux.md)

| Folder | What it is |
| --- | --- |
| `app/` | Rust. `ad150-app` is the proxy; `ad150-host` is the native messaging host Chrome starts |
| `mac/` | The Mac app: a window and a status bar item around `ad150-app`. Swift |
| `extension/` | Manifest V3 extension: PAC routing, hiding ads, page scripts, the popup. GPLv3 |
| `vendor/ublock/` | uBlock Origin 1.78.2's script library, unmodified, GPLv3 |
| `vendor/consent-o-matic/` | The engine and rules that answer cookie banners, unmodified, MIT |
| `tools/` | Regenerate the page scripts, the cookie banner script and the pin list |
| `spike/` | Tests that drive real Chrome with throwaway profiles |

## The Mac app

Needs Xcode 26 or later. This builds `mac/build/ad150.app` and opens it; it installs nothing:

    mac/build.sh --open

Closing the window leaves ad150 in the status bar. Quitting or pausing it stops blocking, and
Chrome goes straight to the internet.

## Run the tests

Needs macOS, Rust, Node, openssl and Google Chrome. Set `CHROME` to use a beta, dev or
canary build; the app refuses Chromium and Chrome for Testing
(`app/data/browsers.json` says which browsers it allows).
Rust comes from Homebrew's `rustup`, which is not on the PATH by default:

    export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
    (cd app && cargo test && cargo build)
    node --test spike/*.test.mjs
    swift test --package-path mac

Compare Chrome's verdict on public bad-certificate sites with and without the app (needs
the internet, takes about 30 seconds):

    node spike/bad-certificates.mjs

The tests never change this Mac's trust settings. There is no installer yet, so the extension is not set up for your everyday Chrome.
