# Windows and Linux

Looked at on 24 December 2026, before writing an installer. **Nothing has been built or run
on Windows yet:** what is said of it comes from reading our code, the libraries and the browsers'
documentation. **The Linux version works** since 28 December 2026: it has an installer, but no
window. See [Linux, as built](#linux-as-built). It has not been released.

**Windows next, Linux later**, as the PRD says. Windows needs more code, but Chrome and the
certificate store behave much as on a Mac. Linux needs less code, but cannot be as
sure of the browser.

## What carries over

The proxy, filter engine, list updater, certificates for sites, page scripts, cookie banners
and the whole Chrome extension have nothing specific to macOS in them. The proxy setting is
Chrome's own, so it works the same way everywhere.

## What has to be written for each

| Part | Windows | Linux |
| --- | --- | --- |
| Which process owns a connection (`owns_connection`) | `GetExtendedTcpTable` gives the process id | Done: `/proc/net/tcp`, then the process's open files |
| Is it really an allowed browser (`is_browser`, and its entry in `data/browsers.json`) | Check the program's signature | Done, but **there are no signatures to check:** a program at a known path that only the administrator can replace |
| Which browser started the messaging host (`parent`) | Chrome may start it through `cmd.exe`, so look one parent further up | Done: direct parent, as on a Mac |
| Control link (`listen`, `connect`, `peer`) | A named pipe instead of a Unix socket | Done: the same socket, in `~/.local/share/ad150` |
| Checking sites' certificates (`upstream.rs`) | Our library uses Windows' own checks | Done: the library does not check for revoked certificates, so we do, with Mozilla's list |
| Chrome's pinned keys (`verified_chain`) | Needs the chain Windows settled on | Done: found again with the library's own parts |
| Other names for a server (`AI_CANONNAME`) | One flag differs | Same call |
| Keeping the root key private (`create_private_file`) | File permissions work differently | Same as now |

## How the code is split

**One engine, one adapter for each system.** `app/src/platform/mod.rs` lists every name an
adapter must supply; an adapter that lacks one does not compile. All other code uses only
those names, so it is the same on every system.

- `platform/macos.rs` and `platform/linux.rs` are the adapters so far.
- `platform/unix.rs` is what they share: the socket, file permissions and ending a process.
- A Windows adapter is one new file. It shares nothing with `unix.rs`.
- The tests in `platform/mod.rs` hold for any adapter. Some of the other tests use programs
  and paths that Windows lacks, and need the same care when that starts.

What each part decides stays in the engine. For example, an adapter says who owns a
connection, but whether to let that process in is shared code.

## Linux, as built

- **A browser is known by its path**, from `data/browsers.json`: Chrome, Edge and Chromium as their
  own packages and the large distributions install them. The file, and every folder above it, has to
  belong to root and be closed to writing by others. The running program has to be that same file, as
  anyone can give a program a private view of the disk.
- **That proves less than a signature.** Any program run by the same user can start the real browser
  with code of its own inside (`LD_PRELOAD`), or take one over with a debugger. macOS prevents both.
- **Snap and Flatpak browsers are left out.** Both shut the browser in, away from programs such as
  `ad150-host`, and neither has a fixed path that we could check.
- **After a browser is updated, it has to be restarted** before it can pair again, as the program
  running is no longer the one installed.
- **Revoked certificates** are looked up in the list that Firefox uses, by way of
  [upki](https://github.com/rustls/upki). `ad150-app` fetches it from `upki.rustls.dev` when it starts
  and every two hours: 17 MB at first. It is kept in `~/.cache/upki`, or wherever `upki` is set up to
  keep it for the whole system. No site is named to anyone.
- **Without that list, or if it is over 14 days old, no site is decrypted**, so nothing in one is
  blocked. The same goes for a certificate that is in no public log, such as a company's own. The
  browser then judges the site itself.
- **What the list misses:** certificates from the last day or so, and revoked certificates of the
  authorities in between. Those pass.
- The network process is a direct child of the browser in Chrome 159, Edge 159 and Chromium 156.
- With Chrome, 43 bad-certificate sites got no different verdict through ad150, and none was masked.
  Five answered only one side.

### Its installer

`linux/build.sh` makes one download with everything in it, and `install.sh` in there sets it up for
one user, without root. `linux/test/test.sh` tries all of this in containers.

- **Chrome, Edge and Chromium all accept a certificate from the user's own database**, with no flag, and
  stop once it is taken out. They were Chrome 159, Edge 159 and Chromium 156.
- **It is trusted for websites only** (`C,,`), not for email or programs. `certutil` does that, which
  may have to be installed first; `install.sh` says which package it is in.
- **The browser that finds no database makes one** in `~/.local/share/pki/nssdb`. If there is neither,
  `install.sh` makes `~/.pki/nssdb`, which older versions need and newer ones prefer.
- **ad150 is a systemd service of the user's**, so one that crashes, or that the extension ends, comes
  back. Without systemd it is a file in `~/.config/autostart`, and nothing brings it back before the
  next login.
- **The folders are fixed**, whatever `XDG_DATA_HOME` says: the service and the browser may not see the
  same settings. The browser starts `host.sh`, which says where they are.
- **The list of revoked certificates is in `~/.cache/ad150`**, not in `~/.cache/upki`, which other
  programs may use. So `uninstall.sh` can remove it.
- **The extension has to be added by hand**, with "Load unpacked" in developer mode. That works in all
  three, and lasts when the browser is closed and opened.
- **An installer could do that, if the extension were packed and signed** with the key that belongs to
  its ID. A file in the user's own folder is enough for Edge and Chromium. Chrome only looks in
  folders that need root, so a `.deb` could. Chromium then says that the extension may be unsafe. Tried with a key made for it; the real one is not in this repository.
- **The root key is a file that only the user can read**, so any program the user runs can read it too.
  On a Mac it is made in the Secure Enclave, which never gives it up.
- **`uninstall.sh` takes it all back:** the trust first, then the service, the files and the key. The
  extension stays in the browser until the user removes it, and does nothing.
- Built on Debian 12, it needs glibc 2.34 or later.
- **Tried by hand on one real desktop:** Ubuntu 26.04 with Chrome 159, on 28 December 2026. It
  installed, paired, and a news site loaded without ads. Other systems and desktops have only been
  tried in containers, or not at all.

## What it means for the installer

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Trusting the certificate | Keychain | Current User > Trusted Root, which Chrome reads | Chromium's own database, `~/.local/share/pki/nssdb`, or `~/.pki/nssdb` if there is one |
| Telling Chrome about the host | A file in Chrome's folder | A registry key naming the file | A file in `~/.config/google-chrome` |
| Adding the extension | Web Store only, and the user confirms | Web Store only, and the user confirms | By hand, or a signed copy without asking ([above](#its-installer)) |
| Starting at login | Login item | Startup entry | A systemd user service, or the desktop's autostart folder |

**The Web Store decides the order on Macs and Windows.** An installer cannot add an
extension that is not listed there, so listing it comes before a finished installer. Until
then, testers have to load it by hand in developer mode.

## Not known yet

- Whether Chrome on Linux keeps its network process a direct child of the browser. It is one now,
  but one that is shut in further, as Chrome has a setting for, may not be.
- Whether Chrome starts the host directly on Windows by default. There is a switch for it.
- Whether listing connection owners on Windows needs administrator rights. Microsoft's page
  does not say.
- How antivirus programs on Windows react. Several do their own decrypting (PRD, risks).

## Order of work

1. ~~Move the Mac-only code behind `platform`, with no change in behaviour.~~ Done.
2. Answer the Windows questions on the Windows VM on Tower (below).
3. Write the Windows parts, then run the Chrome tests and the bad-certificate comparison there.
4. Write the Mac and Windows installers together.
5. ~~The engine on Linux, with an answer for revoked certificates, and its installer.~~ Done. A release,
   a window and an icon are not.

## Where to test Windows

The VM on Tower that runs GitHub jobs for another project. Read from a job of 25 November 2026;
nothing on the VM was opened or changed.

- **It is called `WIN10VM1`**, so it may be Windows 10. The PRD asks for Windows 11. The log does
  not say which it is.
- **Jobs run as the Network Service account**, not as a signed-in person. That should do for
  building and for testing the adapter. Trusting a certificate for a user, starting at login and
  Chrome with a window need a signed-in user.
- **The runner belongs to one repository**, so ad150 needs its own, as the other projects have.
- Whether Rust and Chrome are installed there is not known.

## Sources

- [Chrome Root Store FAQ](https://chromium.googlesource.com/chromium/src/+/main/net/data/ssl/chrome_root_store/faq.md)
- [Linux certificate management](https://chromium.googlesource.com/chromium/src/+/main/docs/linux/cert_management.md)
- [Installing extensions from outside Chrome](https://developer.chrome.com/docs/extensions/how-to/distribute/install-extensions)
- [Native messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)
- [How Chrome starts the host on Windows](https://chromium.googlesource.com/chromium/src/+/main/chrome/browser/extensions/api/messaging/launch_context_win.cc)
- [GetExtendedTcpTable](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable)
- rustls-platform-verifier 0.7.1's README, for revocation
- [upki's questions and answers](https://github.com/rustls/upki/blob/main/FAQ.md), for what its list covers
