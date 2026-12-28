# Windows and Linux

Looked at on 24 December 2026, before writing an installer. **The engine and the messaging host
now build, pass their tests and work with Chrome and Edge on Windows 11** (28 December 2026).
[The Windows app](#the-windows-app) and [its installer](#the-installer) followed the same day. Nothing is
signed yet. **The Linux version works** since that day too: it has an installer and
[a window](#its-window). See [Linux, as built](#linux-as-built). It is in the release workflow, and has not been released.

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
| Which process owns a connection (`family_owns_connection`) | `GetExtendedTcpTable` gives the process id | Done: `/proc/net/tcp`, then the process's open files |
| Is it really an allowed browser (`is_browser`, and its entry in `data/browsers.json`) | Check the program's signature | Done, but **there are no signatures to check:** a program at a known path that only the administrator can replace |
| Which browser started the messaging host (`parent`) | Chrome and Edge start it through `cmd.exe`, so look one parent further up | Done: direct parent, as on a Mac |
| Control link (`listen`, `connect`, `peer`) | A named pipe instead of a Unix socket | Done: the same socket, in `~/.local/share/ad150` |
| Checking sites' certificates (`upstream.rs`) | Our library uses Windows' own checks | Done: the library does not check for revoked certificates, so we do, with Mozilla's list |
| Chrome's pinned keys (`verified_chain`) | Needs the chain Windows settled on | Done: found again with the library's own parts |
| Other names for a server (`AI_CANONNAME`) | Same call | Same call |
| Keeping the root key private (`create_private_file`) | File permissions work differently | Same as now |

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

### Firefox

Works since 28 December 2026. On Linux **only until Firefox is closed:** Mozilla has not signed the
extension, so it can only be added for the time being, in `about:debugging`. [On Windows and on a
Mac](#firefox-on-windows-and-on-a-mac) it needs no extension, and the apps have not been tried with it.

- **It is the same extension with another manifest**, which `tools/build-firefox.mjs` makes. Firefox has no
  service worker for an extension, and knows one by a name in its manifest, `ad150@ad150.app`, not by a key.
  The installer has it as `extension-firefox`.
- **Firefox takes no proxy script from an extension** without leave for private windows. It asks the
  extension about each request instead, and the script's own function answers (`extension/pac.js`). If
  ad150 is not there, the request goes direct, as in Chrome. Private windows are left alone.
- **It needs Firefox 153 or later**, the first that can style one document of a tab.
- **A browser is known by its path**, as the others: `/usr/lib/firefox/firefox-bin` is what runs from
  Mozilla's own `.deb`. The other paths in `data/browsers.json`, for Fedora, Arch, Debian's ESR and Mozilla's
  archive in `/opt`, are from their packaging and **have not been tried**.
- **Ubuntu's own Firefox is a Snap, and is left out** as every Snap is. It starts the host through the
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

**Tried on 28 December 2026** on Ubuntu 26.04 with Firefox 162.0.2 from Mozilla's `.deb`, without a window,
driven over Marionette by `linux/test/firefox.py`. From the package: it paired, and the service put the
certificate in the profile. Then with a copy of the same build beside the package: a page was decrypted, an
ad's script was blocked and another script was not, an ad's element was hidden, the button counted, a
government site was not decrypted, four sites with bad certificates were turned away, and it still filtered
after 75 seconds of nothing. **Not tried:** by hand in a window, a second profile, removing, any other
system or version, and the containers of `linux/test/test.sh`, which have no Firefox.

**To have Firefox keep it**, Mozilla has to sign it, which needs an account there. It need not be listed.
Debian, Fedora and Arch build a Firefox that takes an unsigned extension from a folder of the system;
Mozilla's own does not.

### Firefox on Windows and on a Mac

Firefox is in `data/browsers.json` for both since 28 December 2026: signed by Mozilla Corporation as
`firefox.exe`, and by team `43AQ936H96` as `org.mozilla.firefox`. Only the release was looked at, not the
Developer Edition or Nightly. **Neither app has been run with it**, only the blocker inside them.

- **On Windows it needs no extension.** Firefox goes by Windows' proxy setting unless told otherwise, so it
  gets ad150's script like any program. The app lists Firefox without a button to add an extension: the one
  in the Chrome Web Store is not for it, so cookie banners stay.
- **Firefox takes ad150's certificate from Windows' store by itself.** On Zenith, where the app was running,
  a new profile listed "ad150 local root" among those it had from the system. Whether it then trusts a
  page signed with it was not tried: the build that was tried had a certificate of its own.
- **An administrator's proxy for Firefox** is read from its own policy, `Mozilla\Firefox\Proxy`, as the
  others' are from theirs. Firefox set to "No proxy" by its user is passed by, and the app only says that
  it has seen no traffic.
- **On a Mac the app is handed Firefox's connections** as it is every listed browser's. The requirement
  that its network extension checks holds for Firefox 162.0.2 (`codesign --verify -R`). Firefox takes
  certificates from the keychain as on Windows, but there was none of ad150's there to see.

**Tried on 28 December 2026, with Firefox 162.0.2 and no window, by `linux/test/firefox.py`:**

- **Windows 11 (Zenith):** `ad150-app --every-program`, which is the proxy as the app has it, beside the
  app that was running. Firefox was given the address of its script, and its certificate in the profile.
  A page was decrypted, an ad's script blocked and another not, a government site not decrypted, and
  three sites with bad certificates turned away; the fourth did not connect. The app's own tests passed.
- **macOS 27.2 (Mac mini M2):** `ad150-app` with the Firefox extension and the messaging host, as on Linux.
  All that passed on Linux passed, also after 75 seconds of nothing. That is not how the Mac app works.
- **Not tried:** the Windows app and the Mac app themselves, with their windows, their own certificates
  and a Firefox that someone uses. Nor what the Mac app puts into pages without an extension.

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
- **Tried by hand on one real desktop:** Ubuntu 26.04 with Chrome 159, on 28 December 2026. It
  installed, paired, and a news site loaded without ads. A later build was then installed over it:
  it kept its certificate, Chrome paired again by itself within a minute, and after the extension was
  reloaded YouTube played without its video ads. Edge, `uninstall.sh` and a restart of the computer
  have not been tried there. Other systems and desktops have only been tried in containers, or not
  at all.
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

**Tried on 28 December 2026** on Ubuntu 26.04 with GNOME 50, GTK 4.22 and libadwaita 1.9, from the package,
with Chrome 159 paired: opening it from its desktop entry, twice, which gave one window; pausing and
resuming, with Chrome paired again within seconds; a list switched off and on; a list of one's own from
an address, which the blocker fetched, and from a file; removing both; Update Now; Add Extension… and
About. It was driven by keyboard and as a screen reader would, with every control found by its name.
**Not tried:** a real screen reader, other desktops, a desktop without systemd beyond the blocker ending
when asked, the archive's copy of the window, and a screen narrower than the window.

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

**Tried on 28 December 2026** in Debian 12 containers, with and without systemd, in Chrome 159, Edge 159 and
Chromium 156: installing, upgrading, removing and purging, with seven users. An open Chrome went on without ad150
once the package was removed. On Ubuntu 26.04 it was installed after the archive's copy was removed: the
service ran, the certificate was accepted for websites only, and the Chrome that was open paired. **Not
tried:** other desktops, a desktop without systemd, encrypted home folders, and a company's directory of users.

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

## Found out on Windows

On Windows 11, 28 December 2026, with Chrome and Edge as installed and a throwaway profile.

- **Both start the host through `cmd.exe`** by default, even when it is an `.exe`. The adapter
  says whether a process is the system's `cmd.exe`, and `callers.rs` then looks one further up.
- **Listing connection owners needs no administrator rights.** The tests also pass for a user
  without them.
- **A browser is known by who signed its program and the name it was built with**, such as
  "Google LLC" and `chrome.exe`. Both are in `data/browsers.json`. See
  [what that proves](#is-it-really-the-browser). Chrome, Edge, Brave and Vivaldi are there.
  [Opera is not](milestone-4-product.md#which-browsers).
- **Admitting a connection takes 0.15 to 0.4 ms** with some 370 processes running, as measured on
  different runs. It took about 15 ms, nearly all of it spent listing the processes. The adapter now
  asks Windows who owns the one connection and who started that process.

### Is it really the browser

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
  its page in that browser. It reports to the app as on the Mac, but see
  [what is missing](#the-store-extension-on-windows).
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

**Tried on one PC** with Windows 11: turning it on, blocking in Chrome and Edge with throwaway profiles,
a cookie banner, pausing, resuming, updating the lists, a second copy, starting in the background, and
removing it. That was with a test store. With the real one, only as far as Windows' question, answered No.

On 28 December 2026 it was turned on for real on a Windows 11 PC: the certificate trusted, the extension
added by hand, and both Chrome and Edge connected and blocking.

**Later that day, with a debug build and a test store,** beside that copy: the filter lists window,
removing, an app frozen four times in a row, and blocking in Chrome and Edge with throwaway profiles. The
windows were laid out for 150% and 200% on a screen set to 100%. The keyboard was tried with messages sent
to the windows, and the names for screen readers were read back, but no screen reader was used.

**Page scripts** (YouTube's video ads) are in the engine, so Chrome and Edge get them on Windows too, on by
default. The Windows app has no switch for them yet: only an `in-page.json` in ad150's folder turns them off.
Tried on Windows 10 with 0.1.2 on 28 December 2026: YouTube's video ads were gone in Chrome and in Edge.
That build was installed over 0.1.1 without a window, the first upgrade between two versions.

**Not tried:** going over from a key in a file on a PC where it is trusted, signing
out and in again, a screen that is really set to more than 100%, the message by the clock about a new
version, a browser installed for one user, ARM, and antivirus programs other than Defender.

**On Windows 10** (22H2, the VM on Tower), also on 28 December 2026, over SSH with nobody at its screen:
Defender found nothing in the release installer or in what it installs. A silent install and a silent
uninstall both ended with 0 and left nothing in the program folder, the user's registry or `ad150`'s data
folder.

Then Matt signed in there as `User`, a member of Administrators, ran the installer and pressed Turn On. It
worked: the certificate is trusted, Windows' proxy setting names ad150's script, and browsing is filtered.
**This was the first time the real proxy setting was changed by it.** A VPN program was running beside it.
An account that is not an administrator has not been tried.

He then pressed Remove. **Windows asked before deleting the certificate**, he said Yes, and he uninstalled
from Settings. Nothing of ad150 was left: no proxy script, certificate, key, Run entry, registry key,
shortcut, program or data folder. Only the installer's own emptied folder in `%TEMP%` stayed. So the
question is real, and a silent uninstall, which cannot ask it, leaves the certificate without its key.

Later that day, with the VPN connected, browsing through ad150 worked. Uninstalling from Settings with ad150
still on, without pressing Remove first, also had Windows ask about the certificate.

Over SSH there, with ad150 never turned on: uninstalling with `/SILENT` ran `--remove`, and with
`/VERYSILENT /SUPPRESSMSGBOXES` ran `--remove --silent`. Both left nothing. `/SILENT` with a certificate
that is really trusted has not been tried.

**With the app as Windows' proxy,** also on 28 December 2026: a debug build with a test store and a test
registry key, and throwaway profiles that were given the script by hand. The real proxy setting was first
changed by it later that day, on Windows 10 (above).

| | What happened |
| --- | --- |
| Chrome and Edge | Decrypted and filtered. PayPal, a never-decrypt site, went direct |
| `curl` through the proxy | The site's own certificate, and a request that ad150 blocks in Chrome was let through |
| Pause | The next page went direct |
| ad150 ended in Task Manager | Browsing went on in the open Chrome, 21 to 349 ms a page |
| Chrome started with the script unreachable | First page 986 ms, against 782 ms without a proxy |
| ad150 frozen | One page in Edge waited 9 s, then went direct. ad150 was ended and started again |
| Another script in the test key | Not blocking, with its address. On again when it was gone |
| Remove | Certificate, key, setting and sign-in entry gone |

**Brave and Vivaldi,** on Windows 10 on 28 December 2026, installed for all users with `winget` and run without
a window and with throwaway profiles, with ad150 turned on for real:

| | example.com's certificate | Its `/js/flyad.js`, which a list blocks |
| --- | --- | --- |
| Brave, Vivaldi, Chrome and Edge | ad150's | 403, from ad150 |
| Opera, which ad150 does not know | The site's own | 404, from the site |
| `curl` through the proxy | The site's own | 404, from the site |

PayPal went direct in all of them. In each, the network process was a direct child of the browser and ran the same
program. The window's list named the four that were filtered. Not tried: ad150's extension in Brave or Vivaldi, and
how Brave's own blocker and ad150's get on. What Brave stops itself should never reach ad150, or its count.

**Defender took an earlier build of 0.1.2 for a trojan** on that PC, that same morning: `Bearfoos.A!ml`, which is a
guess by its model and not a known program. It stopped ad150, and deleted the program and its shortcut. The proxy
setting stayed, and browsers went direct. The builds are not signed, which makes that more likely.

**Not tried with it:** a company proxy, a proxy found by the network, signing out
with it on, Add Extension, and apps from the Microsoft Store, which Windows may keep from reaching a proxy
on the same PC. They should go direct.

### The installer

`windows/installer.iss`, made with Inno Setup 6. It needs no administrator to install for one user, has
the uninstaller signed too, and its scripts can run ad150 and act on the answer. It is free, but its makers
[ask those who earn over $5,000 a year with their work](https://jrsoftware.org/isorder.php), donations included,
to buy a licence.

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

**Tried on 28 December 2026** with a debug build under another name (`build.ps1 -Test`), a test store and a
test registry key, on one Windows 11 PC. All the user's registry, their app folders, certificates and keys
were compared before and after:

| | What happened |
| --- | --- |
| Silent install | Code 0 in 4 s, no window, ad150 not started |
| Silent install over a running copy | Both processes closed and started again. On as before, and a choice was kept |
| Silent uninstall while on | Code 0. Only the certificate was left, without its key |
| Silent uninstall with a file in use | Code 1, with the program still installed and the proxy setting put back |
| The wizard, then an ordinary uninstall with the certificate locked at first, in place of a No to Windows | Offered to try again, then nothing was left |

What is left each time is not ad150's: Inno Setup's copy of the uninstaller in the temporary folder, which
the next one deletes, and Windows' own notes about programs that have been installed or run.

**Not tried:** a silent uninstall with the real certificate store and proxy setting, a signed installer, an upgrade between two different versions, or a standard user.

### The store extension on Windows

It refuses cookie banners, but tells only a Mac app that it is there: `store/background.js` asks for
`os === "mac"`. So on Windows the app cannot show it or count banners. With `"win"` allowed too, in a
temporary copy, both worked in Chrome. The published extension needs that change and a new submission.

**Not there yet:**

- A signature. Windows warns about the installer until there is one.

## Not known yet

- Whether Chrome on Linux keeps its network process a direct child of the browser. It is one now,
  but one that is shut in further, as Chrome has a setting for, may not be.
- How antivirus programs on Windows react. Several do their own decrypting (PRD, risks).

## Order of work

1. ~~Move the Mac-only code behind `platform`, with no change in behaviour.~~ Done.
2. ~~Answer the Windows questions.~~ Done, on another machine than the VM below.
3. ~~Write the Windows parts~~, then run the Chrome tests and the bad-certificate comparison there.
4. ~~Write the Windows app and its installer.~~ Done, apart from a signature.
5. ~~The engine on Linux, with an answer for revoked certificates, and its installer and package.~~ Done. A release,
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
