# Windows and Linux

Looked at on 24 December 2026, before writing an installer. **Nothing has been built or run
on either system yet.** This comes from reading our code, the libraries and the browsers'
documentation.

**Windows next, Linux later**, as the PRD says. Windows needs more code, but Chrome and the
certificate store behave much as on a Mac. Linux needs less code, but has two gaps in safety.

## What carries over

The proxy, filter engine, list updater, certificates for sites, page scripts, cookie banners
and the whole Chrome extension have nothing specific to macOS in them. The proxy setting is
Chrome's own, so it works the same way everywhere.

## What has to be written for each

| Part | Windows | Linux |
| --- | --- | --- |
| Which process owns a connection (`owns_connection`) | `GetExtendedTcpTable` gives the process id | `/proc/net/tcp`, then the process's open files |
| Is it really an allowed browser (`is_browser`, and its entry in `data/browsers.json`) | Check the program's signature | **No signatures to check.** Best available: a program only the administrator can replace |
| Which browser started the messaging host (`parent`) | Chrome may start it through `cmd.exe`, so look one parent further up | Direct parent, as on a Mac |
| Control link (`listen`, `connect`, `peer`) | A named pipe instead of a Unix socket | The same socket, in another folder |
| Checking sites' certificates (`upstream.rs`) | Our library uses Windows' own checks | **The library does not check for revoked certificates** |
| Chrome's pinned keys (`verified_chain`) | Needs the chain Windows settled on | Needs the chain the library settled on |
| Other names for a server (`AI_CANONNAME`) | One flag differs | Same call |
| Keeping the root key private (`create_private_file`) | File permissions work differently | Same as now |

## How the code is split

**One engine, one adapter for each system.** `app/src/platform/mod.rs` lists every name an
adapter must supply; an adapter that lacks one does not compile. All other code uses only
those names, so it is the same on every system.

- `platform/macos.rs` is the only adapter so far.
- `platform/unix.rs` is what a Linux adapter can share with it: the socket, file permissions
  and ending a process.
- A Windows adapter is one new file. It shares nothing with `unix.rs`.
- The tests in `platform/mod.rs` hold for any adapter. Some of the other tests still use
  Mac programs and paths, and need the same care when Windows starts.

What each part decides stays in the engine. For example, an adapter says who owns a
connection, but whether to let that process in is shared code.

## What it means for the installer

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Trusting the certificate | Keychain | Current User > Trusted Root, which Chrome reads | Chromium's own database, `~/.local/share/pki/nssdb`, or `~/.pki/nssdb` if there is one |
| Telling Chrome about the host | A file in Chrome's folder | A registry key naming the file | A file in `~/.config/google-chrome` |
| Adding the extension | Web Store only, and the user confirms | Web Store only, and the user confirms | A local copy is allowed, without asking |
| Starting at login | Login item | Startup entry | Depends on the desktop |

**The Web Store decides the order on Macs and Windows.** An installer cannot add an
extension that is not listed there, so listing it comes before a finished installer. Until
then, testers have to load it by hand in developer mode.

## Not known yet

- Whether Chrome on Linux uses a network process that is a direct child of the browser. Our
  check relies on that.
- Whether Chrome starts the host directly on Windows by default. There is a switch for it.
- Whether listing connection owners on Windows needs administrator rights. Microsoft's page
  does not say.
- Whether branded Chrome uses the same certificate database as Chromium on Linux.
- How antivirus programs on Windows react. Several do their own decrypting (PRD, risks).

## Order of work

1. ~~Move the Mac-only code behind `platform`, with no change in behaviour.~~ Done.
2. Answer the Windows questions on the Windows VM on Tower (below).
3. Write the Windows parts, then run the Chrome tests and the bad-certificate comparison there.
4. Write the Mac and Windows installers together.
5. Linux, once there is an answer for revoked certificates.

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
