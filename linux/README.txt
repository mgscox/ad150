ad150 @VERSION@ for Linux
=====================

Blocks ads and trackers in Chrome, Edge, Chromium and Firefox. It decrypts the browser's traffic on this
computer, blocks by full address, and passes on the rest. Banks, health and government sites on its
list are never decrypted.

It needs a 64-bit Intel or AMD computer and glibc 2.34 or later (Debian 12, Ubuntu 22.04, Fedora 35).
The browser has to be a normal package, not from Snap or Flatpak. Ubuntu's own Chromium and Firefox are
Snaps; Mozilla has a .deb of Firefox, which works: https://support.mozilla.org/kb/install-firefox-linux

There are two ways to install it. Use one of them, not both:
- The package, ad150_@VERSION@_amd64.deb, for Debian, Ubuntu and Mint. It is for every user of the computer.
- The archive, ad150-linux-x64.tar.gz, for any system. It is for one user, and needs no administrator.

The package
-----------
To install it, or a newer version over it, in the folder where it is:

    sudo apt install ./ad150_@VERSION@_amd64.deb

It starts at once for those who are logged in with systemd, and for others when they next log in. Then
each user adds the extension (below).

To keep it off for yourself, and take back your certificate and its key:

    systemctl --user mask --now ad150
    /opt/ad150/user.sh remove

To remove it for everyone:

    sudo apt remove ad150

That also takes every user's certificate out of their browsers and deletes its key, the filter lists and
the rest that ad150 has made. "purge" does the same. If a user's home folder is not there at that moment,
as with a disk that is not connected or an encrypted one, it says so and cannot do this. Once the folder
is back, delete .local/share/ad150 in it: without the key there, nobody can use the certificate.

If you installed the archive before, that copy goes on and the package leaves you alone. To change over:

    ~/.local/lib/ad150/uninstall.sh
    systemctl --user start ad150

Then remove the old extension in the browser, and add the package's (below).

The archive
-----------
It also needs certutil, from the package libnss3-tools or nss-tools. Unpack it, run this as yourself,
not with sudo, and do what it says at the end. For a newer version, do the same: it keeps the certificate.

    ./install.sh

To remove it:

    ~/.local/lib/ad150/uninstall.sh

The extension
-------------
Each user adds it by hand, in each browser, as it is not in the Web Store:

  1. Close the browser if it is open, and open it again.
  2. Go to chrome://extensions, or edge://extensions in Edge.
  3. Turn on "Developer mode", and leave it on.
  4. Press "Load unpacked". In the window that opens, press Ctrl+L and paste this:
         /opt/ad150/extension                            with the package
         /home/YOUR NAME/.local/lib/ad150/extension      with the archive
     Then press the button "Open" or "Select", not Enter, which may just close the window.

After a newer version, press the round arrow on ad150 there, or "Reload" in Edge.
After removing ad150, remove it there too. It does nothing any more.

In Firefox it is another folder, and Firefox forgets the extension each time it closes, as Mozilla has not
signed it yet. So this has to be done again whenever Firefox is opened:

  1. Go to about:debugging, and press "This Firefox".
  2. Press "Load Temporary Add-on". In the window that opens, press Ctrl+L and paste this:
         /opt/ad150/extension-firefox/manifest.json                            with the package
         /home/YOUR NAME/.local/lib/ad150/extension-firefox/manifest.json      with the archive
     Then press the button "Open" or "Select".

Firefox keeps its certificates in its own folder, which it makes when it is first opened. If Firefox
warns about every site with ad150 on, it was opened for the first time after ad150 was set up. Close
it, then log out and in again with the package, or run install.sh again with the archive.

The first time, ad150 fetches its lists, 17 MB or more. Until it has them, it blocks nothing.

What it puts where
------------------
For each user:
    ~/.local/share/ad150    its certificate, the key to it, and the filter lists
    ~/.cache/ad150          the list of revoked certificates

The package:
    /opt/ad150              the program, the extension, and this file
    /usr/lib/systemd/user/ad150.service, or /etc/xdg/autostart/ad150.desktop without systemd
    com.ad150.host.json, in native-messaging-hosts in /etc/opt/chrome, /etc/opt/edge, /etc/chromium
    and /usr/lib/mozilla

The archive:
    ~/.local/lib/ad150      the program, the extension, and this file
    ~/.config/systemd/user/ad150.service, or ~/.config/autostart/ad150.desktop
    com.ad150.host.json, in the browser's NativeMessagingHosts folder in ~/.config, and for Firefox
    in ~/.mozilla/native-messaging-hosts

It also adds its certificate, "ad150 local root", to your browsers' database, ~/.pki/nssdb or
~/.local/share/pki/nssdb, and to that of each Firefox profile in ~/.mozilla/firefox or
~/.config/mozilla/firefox, for websites only. The certificate is made on this computer, and is
different for every user. Whoever has its key, ~/.local/share/ad150/root-key.pem, can pose as any site
to your browsers. Only your user can read it, but that includes every program that you run.

What it does not have yet
-------------------------
- The window and the icon of the Mac version. The extension's button and its settings are all there is.
- Filter lists of your own choice.
- Updates of itself. The filter lists do update.
- A way to add the extension for you, or to have Firefox keep it.
- A version for ARM computers.

Licence
-------
ad150's own code is under the MIT licence. With uBlock Origin's scripts, it is as a whole under the
GPLv3 (extension/LICENSE). The licences of everything else in it are in Licences.txt and
Licences-Rust.html. The source is at https://github.com/mgscox/ad150.
