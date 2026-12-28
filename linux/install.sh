#!/bin/sh
# Installs ad150 for the user who runs it, or puts a newer version in place of an older one.
# Changes nothing outside your home folder. uninstall.sh undoes it.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=linux/common.sh
. "$here/common.sh"

# First everything that could be in the way, so that a failure changes nothing.
if [ -e "$packaged/ad150-app" ]; then
  stop "ad150 is installed here for every user, as a package. Two copies would get in each other's way.
To use this one instead, first run:  sudo apt remove ad150"
fi
case $HOME in
  *[\"\\]*) stop "ad150 cannot be installed in a home folder with a quote or a backslash in its name." ;;
esac
case $("$here/ad150-app" --help 2>&1 || :) in
  *usage:*) ;;
  *) stop "ad150 does not run on this computer. It needs a 64-bit Intel or AMD processor and glibc 2.34 or later,
as in Debian 12, Ubuntu 22.04 and Fedora 35." ;;
esac
if ! command -v certutil >/dev/null; then
  stop "ad150 needs a program called certutil, to have your browsers accept its certificate. Install it, then run this again:
  Debian, Ubuntu, Mint:  sudo apt install libnss3-tools
  Fedora:                sudo dnf install nss-tools
  openSUSE:              sudo zypper install mozilla-nss-tools
  Arch, Manjaro:         sudo pacman -S nss"
fi
found=$(printf '%s\n' "$browsers" | while read -r folder program; do
  if [ -x "$program" ]; then printf '%s\n' "$folder"; fi
done | sort -u)
if [ -z "$found" ] && ! has_firefox; then
  stop "There is no Chrome, Edge, Chromium or Firefox here that ad150 works with. It needs one installed as a normal
package (.deb or .rpm), not from Snap or Flatpak: those shut the browser in, where ad150 cannot reach it.
Ubuntu's own Firefox is a Snap; Mozilla has a .deb of it."
fi

upgrade=
if [ -f "$data/root-key.pem" ]; then upgrade=1; fi
stop_programs

mkdir -p "$lib"
for file in ad150-app ad150-host ad150 app.sh host.sh common.sh uninstall.sh README.txt Licences.txt Licences-Rust.html extension extension-firefox; do
  rm -rf "${lib:?}/${file:?}"
  cp -R "$here/$file" "$lib/$file"
done
# The Firefox extension as Mozilla signed it, which only a release has.
rm -f "$lib/ad150-firefox.xpi"
if [ -f "$here/ad150-firefox.xpi" ]; then cp "$here/ad150-firefox.xpi" "$lib/"; fi
say "Put ad150 in $lib"

# The window, among the desktop's apps. It is not needed for blocking.
if ldd "$lib/ad150" 2>/dev/null | grep -q "not found"; then
  rm -f "${launcher:?}" "${icon:?}"
  window="ad150's window needs GTK 4 and libadwaita, which are not here. It blocks ads without them. To have the
window too, install them and run this again:
  Debian, Ubuntu, Mint:  sudo apt install libadwaita-1-0
  Fedora:                sudo dnf install libadwaita
  openSUSE:              sudo zypper install libadwaita-1-0
  Arch, Manjaro:         sudo pacman -S libadwaita"
else
  mkdir -p "${launcher%/*}" "${icon%/*}"
  cp "$here/app.ad150.App.png" "$icon"
  entry=$(cat "$here/app.ad150.App.desktop")
  printf '%s\n' "${entry%%@FOLDER@*}\"$lib/ad150\"${entry#*@FOLDER@/ad150}" >"$launcher"
  window="ad150 is among your apps now: its window shows what it blocks, pauses it, and has the filter lists."
  say "Put its window among your apps"
fi

manifest=$(cat "$here/com.ad150.host.json")
for folder in $found; do
  mkdir -p "$config/$folder/NativeMessagingHosts"
  printf '%s\n' "${manifest%%@FOLDER@*}$lib${manifest#*@FOLDER@}" >"$config/$folder/NativeMessagingHosts/com.ad150.host.json"
  say "Told $folder where to find it"
done
if has_firefox; then
  manifest=$(cat "$here/com.ad150.host.firefox.json")
  mkdir -p "$firefox_hosts"
  printf '%s\n' "${manifest%%@FOLDER@*}$lib${manifest#*@FOLDER@}" >"$firefox_hosts/com.ad150.host.json"
  say "Told Firefox where to find it"
fi

if has_systemd; then
  rm -f "${autostart:?}"
  mkdir -p "${unit%/*}"
  cp "$here/ad150.service" "$unit"
  systemctl --user daemon-reload
  systemctl --user --quiet enable ad150.service
  systemctl --user restart ad150.service
  log="journalctl --user -u ad150"
  say "Started ad150, now and whenever you log in, as the systemd user service \"ad150\""
else
  mkdir -p "${autostart%/*}"
  cat >"$autostart" <<END
[Desktop Entry]
Type=Application
Name=ad150
Comment=Blocks ads in Chrome, Edge, Chromium and Firefox
Exec="$lib/app.sh"
NoDisplay=true
END
  mkdir -p "$cache"
  log="cat $cache/log"
  setsid nohup "$lib/app.sh" >"$cache/log" 2>&1 </dev/null &
  say "Started ad150. There is no systemd for your user here, so your desktop will start it when you log in"
  say "($autostart). If it ever stops, nothing starts it again before that, and ads come back."
fi

# It makes its certificate the first time. The key is written last.
tries=0
until [ -S "$data/control.sock" ] && [ -f "$data/root-key.pem" ] && [ -n "$(running)" ]; do
  tries=$((tries + 1))
  if [ "$tries" -gt 150 ]; then stop "ad150 did not start. What it said:  $log
Run uninstall.sh to remove what was installed."; fi
  sleep 0.2
done

accept

say ""
say "$window
"
if [ -n "$upgrade" ]; then
  say "ad150 was here already, so it kept its certificate. In each browser that has the extension, open
chrome://extensions and press the round arrow on ad150, or in Edge edge://extensions and \"Reload\".
Then you are done. Firefox has to be given the extension again, as below: it keeps the one it has, which
is the older.
"
fi
if [ -n "$found" ]; then
  say "To add the extension, in each browser. This has to be done by hand, as it is not in the Web Store:
  1. Close the browser if it is open, and open it again.
  2. Go to chrome://extensions, or edge://extensions in Edge.
  3. Turn on \"Developer mode\", and leave it on.
  4. Press \"Load unpacked\". In the window that opens, press Ctrl+L and paste this:
     $lib/extension
     Then press the button \"Open\" or \"Select\", not Enter, which may just close the window.
"
fi
if has_firefox; then
  if [ -z "$(firefox_profiles | while read -r profile; do if [ -f "$profile/cert9.db" ]; then say "$profile"; fi; done)" ]; then
    say "Firefox has not been opened here yet, so it has nowhere to keep a certificate. Open it once, close it,
and run this again.
"
  fi
  if [ -f "$lib/ad150-firefox.xpi" ]; then
    say "To add the extension to Firefox. Firefox keeps it, but not up to date, so do this again after each
newer version of ad150:
  1. In Firefox, press Ctrl+O. In the window that opens, press Ctrl+L and paste this:
     $lib/ad150-firefox.xpi
     Then press the button \"Open\".
  2. Press \"Add\" when Firefox asks.
"
  else
  say "To add the extension to Firefox. Mozilla has not signed it yet, so Firefox forgets it each time it closes,
and this has to be done again:
  1. Close Firefox if it is open, and open it again.
  2. Go to about:debugging, and press \"This Firefox\".
  3. Press \"Load Temporary Add-on\". In the window that opens, press Ctrl+L and paste this:
     $lib/extension-firefox/manifest.json
     Then press the button \"Open\" or \"Select\".
"
  fi
fi
say "
The first time, ad150 fetches its lists, 17 MB or more. Until it has them, it blocks nothing.
To remove it all again:  $lib/uninstall.sh"
