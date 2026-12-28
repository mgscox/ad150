ad150 @VERSION@ for Linux
=====================

Blocks ads and trackers in Chrome, Edge and Chromium. It decrypts the browser's traffic on this
computer, blocks by full address, and passes on the rest. Banks, health and government sites on its
list are never decrypted.

To install
----------
Run this as yourself, not with sudo, and do what it says at the end:

    ./install.sh

It needs a 64-bit Intel or AMD computer, glibc 2.34 or later (Debian 12, Ubuntu 22.04, Fedora 35), and
certutil, from the package libnss3-tools or nss-tools. The browser has to be a normal package, not
from Snap or Flatpak. Ubuntu's own Chromium is a Snap.

For a newer version, unpack it and run its install.sh. That keeps the certificate.

What it puts where
------------------
    ~/.local/lib/ad150      the program, the extension, and this file
    ~/.local/share/ad150    its certificate, the key to it, and the filter lists
    ~/.cache/ad150          the list of revoked certificates
    ~/.config/systemd/user/ad150.service, or ~/.config/autostart/ad150.desktop
    com.ad150.host.json, in the browser's NativeMessagingHosts folder in ~/.config

It also adds its certificate, "ad150 local root", to your browsers' database, ~/.pki/nssdb or
~/.local/share/pki/nssdb, for websites only. The certificate is made on this computer, and is
different on every one. Whoever has its key, ~/.local/share/ad150/root-key.pem, can pose as any site
to your browsers. Only your user can read it, but that includes every program that you run.

To remove
---------
    ~/.local/lib/ad150/uninstall.sh

Then remove ad150 in the browser, under Extensions.

What it does not have yet
-------------------------
- The window and the icon of the Mac version. The extension's button and its settings are all there is.
- Filter lists of your own choice.
- Updates of itself. The filter lists do update.
- A way to add the extension for you.
- A version for ARM computers.

Licence
-------
ad150's own code is under the MIT licence. With uBlock Origin's scripts, it is as a whole under the
GPLv3 (extension/LICENSE). The licences of everything else in it are in Licences.txt and
Licences-Rust.html. The source is at https://github.com/mgscox/ad150.
