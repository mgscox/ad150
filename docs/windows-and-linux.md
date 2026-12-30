# Windows and Linux

## How the code is split

**One engine, one adapter for each system.** `app/src/platform/mod.rs` lists every name an
adapter must supply; an adapter that lacks one does not compile. All other code uses only
those names, so it is the same on every system.

- `local.rs` starts the proxy, for `ad150-app` and the Windows app alike.
- `desk.rs` is how the window for Linux asks `ad150-app` how it is doing. Only Linux has it.
- `platform/macos.rs`, `platform/windows.rs` and `platform/linux.rs` are the adapters.
- `platform/unix.rs` is what macOS and Linux share: the socket, file permissions and ending a process.
- `platform/signed.rs` is what macOS and Windows share: how `data/browsers.json` names a signed browser.
- The Windows adapter shares nothing with `unix.rs`.
- The tests in `platform/mod.rs` hold for any adapter.

What each part decides stays in the engine. For example, an adapter says who owns a
connection, but whether to let that process in is shared code.

## Linux, as built

- **snap and flatpack bundled browsers NOT supported**: Due to how these packaging systems work,
  `ad150` cannot support them. Instead, install the full browser package from the provider.
- **A browser is known by its path**, from `data/browsers.json`: Chrome, Edge and Chromium as their
  own packages and the large distributions install them. The file, and every folder above it, has to
  belong to root and be closed to writing by others. The running program has to be that same file, as
  anyone can give a program a private view of the disk.
- **Signature.** Any program run by the same user can start the real browser
  with code of its own inside (`LD_PRELOAD`), or take one over with a debugger. (macOS prevents both).
- **After a browser is updated, it has to be restarted** before it can pair again, as the program
  running is no longer the one installed.
- **Revoked certificates** are looked up in the list that Firefox uses, by way of
  [upki](https://github.com/rustls/upki). `ad150-app` fetches it from `upki.rustls.dev` when it starts
  and every two hours: 17 MB at first. It is kept in `~/.cache/upki`, or wherever `upki` is set up to
  keep it for the whole system. No site is named to anyone.
- **Without a recent certificate list (less than 14 days old), no site is decrypted**, so no adds will be
  blocked. The same goes for a certificate that is in no public list, such as a company's own. The
  browser then judges the site itself.
- **What the list misses:** certificates from the last day or so, and revoked certificates of the
  authorities in between. Those pass by design.
- The network process is a direct child of the browser in Chrome 159, Edge 159 and Chromium 156.

### Firefox

On Linux, **Mozilla signs the extension for each release, from 0.1.3**, so Firefox keeps it once it has
been added. A build that is not a release has it unsigned, which Firefox takes only until it is closed,
in `about:debugging`. [On Windows and on a
Mac](#firefox-on-windows-and-on-a-mac) it needs no extension, and the apps have not been tried with it.

- **It is the same extension with another manifest**, which `tools/build-firefox.mjs` makes. Firefox has no
  service worker for an extension, and knows one by a name in its manifest, `ad150@ad150.app`, not by a key.
  The installer has it as `extension-firefox`. The workflow `firefox.yml` also builds it whenever the
  extension changes, has Mozilla's `web-ext lint` read it, and leaves `ad150-firefox.xpi` with the run:
  unsigned, so not one to hand out.
- **A release has Mozilla sign it.** With the repository's two keys, `linux/build.sh` sends it to Mozilla
  (`web-ext sign`, unlisted, which needs no listing and no review beforehand) and puts what comes back in
  the archive and the package as `ad150-firefox.xpi`. Mozilla signs a version once, so the extension
  takes ad150's version there, and a second build of one version goes unsigned, with a warning. The user
  opens the file in Firefox and presses "Add".
- **Firefox does not bring it up to date.** The manifest names no address to look for a newer one, so the
  file is opened again after each newer version of ad150. The installer, the README and the window say so.
- **Firefox takes no proxy script from an extension** without leave for private windows. It asks the
  extension about each request instead, and the script's own function answers (`extension/pac.js`). If
  ad150 is not there, the request goes direct, as in Chrome. Private windows are left alone.
- **It needs Firefox 153 or later**, the first that can style one document of a tab.
- **A browser is known by its path**, as the others: `/usr/lib/firefox/firefox-bin` is what runs from
  Mozilla's own `.deb`. The other paths in `data/browsers.json`, for Fedora, Arch, Debian's ESR and Mozilla's
  archive in `/opt`, are from their packaging and **have not been tried**.
- **OS-bundled Firefox may be a Snap or Flatback - which will not work** as for every Snap. It starts the host through the
  desktop's portal and not itself, so ad150 could not tell which browser asked.
- **Firefox starts the host itself, as its direct child,** and makes its own connections. Its other
  processes come from one child that only starts them.
- **The host's file is another too**, `com.ad150.host.firefox.json`, as it names the extension Firefox's way.
  It goes in `~/.mozilla/native-messaging-hosts`, or for everyone in `/usr/lib/mozilla/native-messaging-hosts`.
  Making `~/.mozilla` does not move a profile that is in `~/.config/mozilla`: Firefox goes by
  `~/.mozilla/firefox`. From Firefox 164 it also looks in `~/.config/mozilla`, after the first.
- **Each profile has its own certificates**, in `cert9.db`. `certutil` adds ad150's there too, for websites
  only. Profiles are looked for in `~/.mozilla/firefox` and `~/.config/mozilla/firefox`, and their `-esr`
  twins. One kept elsewhere is missed.
- **A profile made after ad150 was set up has no certificate yet.** The package adds it when the service
  next starts, at login. With the archive, `install.sh` has to be run again.
- **Chrome's pinned keys are what ad150 checks**, also for Firefox, which has a list of its own.
- **Lists that ask whether the browser is Firefox** (`!#if env_firefox`) are still answered as for Chrome.

**Tried with 0.1.3:** Mozilla signed it in the release run, and Mozilla's Firefox 162 on Ubuntu 26.04 took
the file from the package for keeps, over Marionette and without a window, then paired, filtered and
blocked as before. Not tried: opening the file by hand in a Firefox window, and whether Firefox still
has it after closing, beyond its being in the profile's `extensions` folder.

**Not done:** adding it for the user. A policy can, but Firefox reads one `policies.json` for the whole
computer, which the package would have to own. Debian, Fedora and Arch build a Firefox that takes an
unsigned extension from a folder of the system; Mozilla's own does not.

### Firefox on Windows and on a Mac

Firefox is in `data/browsers.json` signed by Mozilla Corporation as
`firefox.exe`, and by team `43AQ936H96` as `org.mozilla.firefox`. Only the release was assessed, not the
Developer Edition or Nightly. 

- **On Windows it needs no extension.** Firefox goes by Windows' proxy setting unless told otherwise, so it
  gets ad150's script like any program. The app lists Firefox without a button to add an extension: the one
  in the Chrome Web Store is not for it, so cookie banners stay.
- **An administrator's proxy for Firefox** is read from its own policy, `Mozilla\Firefox\Proxy`, as the
  others' are from theirs. Firefox set to "No proxy" by its user is passed by, and the app only says that
  it has seen no traffic.
- **On a Mac the app is handed Firefox's connections** as it is every listed browser's. The requirement
  that its network extension checks holds for Firefox 162.0.2 (`codesign --verify -R`). Firefox takes
  certificates from the keychain as on Windows, but there was none of ad150's there to see.

### Its installer

`linux/build.sh` makes an archive with everything in it, and `install.sh` in there sets it up for
one user, without root. It also makes [a package](#its-package). `linux/test/test.sh` tries all of this in
containers.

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
- **Installing over an older one prints a warning from systemd**, that the service's file changed on
  disk. It is harmless: `install.sh` reloads it straight after.

### Its window

`linux/gui` is a second program, `ad150`, with GTK 4 and libadwaita. The blocker stays what it was: a
service that runs whether the window is open or not. Both installers put the window among the desktop's apps.

- **It asks the blocker over a second socket**, `app.sock` in ad150's folder, which only this user can
  open. The answers are totals. The control link stays for browsers' messaging hosts alone.
- **It shows** whether ad150 is on, which browsers are paired, what was blocked today and in the last seven
  days, cookie banners once there were any, and the age of the lists. It asks every two seconds.
- **The blocker keeps the counts by the day**, in `history.json`, also while no window is open. They
  are numbers only, and 30 days of them.
- **The switch stops the service** (`systemctl --user stop`), and starts it. It is not disabled, so it is
  on again at the next login, and the window says so. Without systemd the window asks the blocker to end,
  and starts `app.sh` itself.
- **Filter lists** have a window of their own, as on Windows: a switch for each, the user's own from an
  HTTPS address or a file, and Update Now in the main window. It writes the same `lists.json`
  (`windows/src/choices.rs`, which both use), and changes apply at once.
- **Add Extension…** only says how, and copies the folder: the extension still has to be added by hand.
  Where Firefox is installed it also says how there, and copies that file.
- **Built on Debian 12**, so it uses nothing newer than GTK 4.8 and libadwaita 1.2. The package depends on
  both. The archive's `install.sh` leaves the window out where they are missing, and says so.
- **It has no icon in the top bar.** GNOME shows none without an extension of its own.
- **A browser counts as here** if one of its programs in `data/browsers.json` exists. The user's own
  `browsers.json` is not read for that, but a browser from it shows once it is paired.

### Its package

`ad150_VERSION_amd64.deb` is for everyone on a computer with Debian, Ubuntu or Mint. `linux/deb/` has what
only the package needs; the rest it shares with the archive.

- **The window** is `/usr/share/applications/app.ad150.App.desktop`, with its icon in `/usr/share/icons`.
- **The files are root's**, in `/opt/ad150`. What ad150 makes is still each user's own: the certificate,
  its key and the lists, in `~/.local/share/ad150`. Every user has another certificate.
- **The browsers find the host** through `/etc/opt/chrome`, `/etc/opt/edge` and `/etc/chromium`, in
  `native-messaging-hosts`. These are links to one file, as `dpkg` leaves real files in `/etc` behind.
- **It starts for every user**, with a link in `/usr/lib/systemd/user/default.target.wants`. Whoever is
  logged in gets it at once. Without systemd, `/etc/xdg/autostart` starts it at the next login. It never
  runs as root, or for the login screen and other accounts of the system.
- **`user.sh` does what has to be done for a user, as that user.** The service has it put the certificate in
  the user's database, for websites only, each time it starts. If it is there already, nothing changes.
- **So every user's browsers accept a certificate, also those of someone who never adds the extension.** The
  README says how one user opts out.
- **Removing takes it all back, on `remove` and not only on `purge`:** for each user, as that user, the trust
  goes first, then the program, the key and the lists. Debian's custom is to leave what users have. A key
  that can pose as any site is worse to leave than a list that has to be fetched again.
- **If a certificate can neither be taken out nor lose its key, the package stays installed**, and says for whom.
  Deleting that key by hand is enough to go on.
- **What it cannot do:** reach a home folder that is not there or is locked at that moment. It names each one that it knows of.
  `apt purge` afterwards looks again, and deletes the key. A user from a company's directory who is
  neither listed by the system, nor logged in, nor has a folder in `/home`, is missed without a word.
- **An upgrade keeps the certificates**, has systemd read the service anew, and starts the new version for
  everyone who is logged in, except those who masked the service.
- **A copy from the archive wins.** systemd and the browsers look in the home folder first, so the package
  leaves such a user alone, says so, and does not remove that copy's certificate either. The
  archive's `install.sh` refuses where the package is.
- **After changing from the archive to the package,** a Chrome 159 that stayed open paired with the package by
  itself. It also accepts a new certificate without a restart. The extension still has to be added again,
  as the folder it was loaded from is gone.
- **It does not add the extension**, and leaves the browsers' policies alone.

`lintian` has two complaints that stay: `dir-or-file-in-opt` and `dir-or-file-in-etc-opt`. Debian's own
packages may not use `/opt`, but it is the place for other people's, and Chrome and Edge look nowhere else
than in `/etc/opt`.

## What it means for the installer

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Trusting the certificate | Keychain | Current User > Trusted Root, which Chrome reads | Chromium's own database, `~/.local/share/pki/nssdb`, or `~/.pki/nssdb` if there is one |
| Telling Chrome about the host | A file in Chrome's folder | A registry key naming the file | A file in `~/.config/google-chrome`, or for everyone in `/etc/opt/chrome` |
| Adding the extension | Web Store only, and the user confirms | Web Store only, and the user confirms | By hand, or a signed copy without asking ([above](#its-installer)) |
| Starting at login | Login item | Startup entry | A systemd user service, or the desktop's autostart folder |

**The Web Store decides the order on Macs and Windows.** An installer cannot add an
extension that is not listed there, so listing it comes before a finished installer. Until
then, testers have to load it by hand in developer mode.

### Is it really the browser?

Windows can check a program's file, but not code that is already running, as macOS can. So the file has
to be one that no ordinary program could have changed: only administrators may write to it, to its folder
and to every folder above, and it is on a disk of this PC. Then its signature and name are checked.

- **A browser installed for one user only is refused**, as that user's programs can change it. The app
  says so beside the browser, and what to do about it.
- **A child process counts only if the browser started it and it is the same program.**
- **Still possible:** a program of the same user can put its own code into a running browser, or drive it
  as a debugger does. It could then read the pages there without ad150 too. A program with administrator
  rights can do anything. Only a driver could do better.
- **Withdrawn signatures are not looked up**, as that would need the network for each check.

## The Windows app

`windows/` is one program, `ad150.exe`, with the proxy inside. It uses
Windows' own controls, through the `windows-sys` crate the adapter already had.

- **Turn On** makes this PC's certificate, has Windows ask whether to trust it, becomes Windows' proxy
  and starts ad150 at sign-in. That last one has a switch.
- **It routes traffic itself.** It sets a script in the user's Windows proxy settings, served by ad150 on
  127.0.0.1 (`app/data/proxy.pac`). Local addresses and never-decrypt sites go direct, and so does
  everything if ad150 does not answer. The port is 44309, or one close by if that is taken, and is kept.
- **Only allowed browsers are decrypted and filtered.** Any other program that uses the setting gets a
  plain tunnel, or its HTTP passed on unchanged. ad150 listens on 127.0.0.1 only.
- **It puts back the script that was there** on Pause, Quit and Remove. After a crash the second copy
  does that, unless it starts ad150 again.
- **Another proxy is left alone,** as is one set by an administrator. ad150 then stays off, says why, and
  goes on by itself once the other is gone. If the setting was just switched off, it waits for Try Again.
- **"Automatically detect settings" stays as it was.** If a network does offer a proxy that way, Windows
  uses that one first, and ad150 is passed by.
- **The extension is optional**, and is the Chrome Web Store one: cookie banners only. Add Extension opens
  its page in that browser. It reports to the app as on the Mac,
  [from version 1.0.1](#the-store-extension-on-windows).
- **There is no messaging host.** Turn On and Remove take away the registry keys an earlier version left.
- **The certificate's key is in Windows' own keystore**, made there for this user and marked not to be
  copied out. Another program of the same user can still ask Windows to sign with it. Making a site's
  certificate takes about 0.9 ms.
- **A copy of ad150 from before that** has its key in a file. The next Turn On deletes the file, takes
  back the trust in its certificate, and makes a new one, so Windows asks again. A key that has been in
  a file may have been copied, so it is not moved over.
- **Remove** takes all of that back, with the certificate's key and the filter lists it fetched. The
  user's choices and counts stay, in `%LOCALAPPDATA%\ad150`. Windows asks again before it deletes the
  certificate. If the user says no, nothing is removed.
- **The window** shows whether it is on, how many requests were blocked today and in the last seven days,
  whether each browser is filtered and has its extension, and the age of the lists. Closing it leaves
  the icon in the notification area, whose menu can pause and quit.
- **Pausing and quitting** first put the proxy setting back, and stop the proxy a moment later.
- **If the certificate is no longer trusted,** it stops within a second or so, as browsers would refuse
  every page.
- **Filter lists** have a window of their own: a switch for each list, the user's own from an HTTPS
  address or a file, and Update Now. It writes the same `lists.json` as the Mac app, and changes apply
  at once. A list from a file is copied when it is added; unlike on the Mac, later changes to the file
  are not picked up.
- **If the blocker hangs or crashes,** the app starts again by itself. A second, nearly idle `ad150.exe`
  asks the proxy for an answer every two seconds, and ends it after two failures. After three times in ten
  minutes it stays off and says so. Quit, or ending it in Task Manager, is left at that.
- **New versions:** once a day, and from the window or the icon's menu, it asks for
  `https://ad150.app/windows.json`. If the version there is newer, it offers its installer, which has to be
  on ad150.app too. It installs nothing itself. A switch turns the daily check off.
  `node tools/emulated-updates.mjs` rehearses it against a copy of the site.
- **For tests,** `AD150_DIR` gives it another folder, and a copy with one runs beside the usual one. It
  has its own key, but shares the registry entries and the proxy setting. Only debug builds also know `AD150_ROOTS`, another
  certificate store than `Root`, which Windows neither trusts nor asks about, `AD150_REGISTRY`, another
  place than `Software`, and `AD150_DPI`, another scale than the screen's (96 is 100%).

**Page scripts** (YouTube's video ads) are in the engine, so Chrome and Edge get them on Windows too, on by
default. The Windows app has no switch for them yet: only an `in-page.json` in ad150's folder turns them off.

### The installer

`windows/installer.iss`, made with Inno Setup 6. It needs no administrator to install for one user, has
the uninstaller signed too, and its scripts can run ad150 and act on the answer. 

- **It installs for this user only,** in `%LOCALAPPDATA%\Programs\ad150`, with a Start menu entry and one under
  Settings > Apps > Installed apps. It has everything in it and fetches nothing. It needs Windows 10 22H2 or later.
- **Installing over a running copy** closes that, wherever it runs from, and starts the new one in the
  background. Settings and trust stay. If the installation fails, the old one is started again.
- **Uninstalling** has ad150 take everything back first, then deletes the program. Unlike Remove in the
  app, it also deletes `%LOCALAPPDATA%\ad150`, with the counts and choices.
- **If it cannot take everything back,** it asks whether to go on. A silent uninstall stops there with
  code 1, and the program stays, so that it can be tried again.

`ad150.exe` does its part without a window, and ends with a code that says how it went:

| | 0 | 1 | 2 | 10 |
| --- | --- | --- | --- | --- |
| `--end [PROGRAM]` closes the running copy, and any other of that program | None was running | It could not be closed | | It is closed |
| `--remove` takes everything back | Nothing is left | Something failed | The certificate is still trusted, without its key | |
| `--remove --silent` does so without a question | The same | The same | The same, and always if there was a certificate | |

**The certificate and Windows' question.** Microsoft's pages for the calls that add and delete a certificate
do not mention a question. Windows does ask before one is added to Current User > Trusted Root: we have
seen that. Others report that it also asks before one is deleted, whichever program does it, and that no option
turns that off. A silent uninstall cannot count on an answer. So:

- **The key is deleted first.** Without it nobody can use the certificate, whatever the answer. It never left
  Windows' keystore, unless a version from before that had it in a file.
- **An ordinary uninstall lets Windows ask.** After a No, it says what is left and offers to ask again.
- **With `/SILENT` alone it lets Windows ask too.** That shows a progress window, so somebody is there. It is
  also the quiet command Windows keeps for ad150, which other programs may run.
- **With `/VERYSILENT` or `/SUPPRESSMSGBOXES` it leaves the certificate where it is.** Whoever wants nothing left clicks Remove in ad150 first,
  uninstalls from Windows' settings, or deletes "ad150 local root" with `certmgr.msc`. If ad150 was never
  turned on, there is no certificate and nothing is left.
- **It could be deleted from the registry without a question.** We do not, as the question is there to protect
  people from programs that change what they trust. A reviewer may see it the same way.

### The store extension on Windows

It refuses cookie banners in any version. Version 1.0.0 told only a Mac app that it is there:
`store/background.js` asked for `os === "mac"`, so on Windows the app could not show it or count banners.
From 1.0.1 it allows `"win"` too. Both worked in Chrome with a temporary copy that had the change. The
app shows nothing of a copy older than that, so 1.0.1 has to be in the store, and is:
[how to publish it](../store/README.md#publishing-a-new-version).

**Not there yet:**

- A signature. Windows warns about the installer until there is one.

## Sources

- [Chrome Root Store FAQ](https://chromium.googlesource.com/chromium/src/+/main/net/data/ssl/chrome_root_store/faq.md)
- [Linux certificate management](https://chromium.googlesource.com/chromium/src/+/main/docs/linux/cert_management.md)
- [Installing extensions from outside Chrome](https://developer.chrome.com/docs/extensions/how-to/distribute/install-extensions)
- [Native messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)
- [How Chrome starts the host on Windows](https://chromium.googlesource.com/chromium/src/+/main/chrome/browser/extensions/api/messaging/launch_context_win.cc)
- [GetExtendedTcpTable](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable)
- rustls-platform-verifier 0.7.1's README, for revocation
- [upki's questions and answers](https://github.com/rustls/upki/blob/main/FAQ.md), for what its list covers
