#!/bin/sh
# Installs ad150 for the user who runs it, or puts a newer version in place of an older one.
# Changes nothing outside your home folder. uninstall.sh undoes it.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=linux/common.sh
. "$here/common.sh"

# First everything that could be in the way, so that a failure changes nothing.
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
if [ -z "$found" ]; then
  stop "There is no Chrome, Edge or Chromium here that ad150 works with. It needs one installed as a normal package
(.deb or .rpm), not from Snap or Flatpak: those shut the browser in, where ad150 cannot reach it."
fi

upgrade=
if [ -f "$data/root-key.pem" ]; then upgrade=1; fi
stop_programs

mkdir -p "$lib"
for file in ad150-app ad150-host app.sh host.sh common.sh uninstall.sh README.txt Licences.txt Licences-Rust.html extension; do
  rm -rf "${lib:?}/${file:?}"
  cp -R "$here/$file" "$lib/$file"
done
say "Put ad150 in $lib"

for folder in $found; do
  mkdir -p "$config/$folder/NativeMessagingHosts"
  cat >"$config/$folder/NativeMessagingHosts/com.ad150.host.json" <<END
{
  "name": "com.ad150.host",
  "description": "ad150",
  "type": "stdio",
  "path": "$lib/host.sh",
  "allowed_origins": ["chrome-extension://pfedeoecjpfjgopomffknlahalchkbdl/"]
}
END
  say "Told $folder where to find it"
done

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
Comment=Blocks ads in Chrome, Edge and Chromium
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

if [ -z "$(databases)" ]; then
  # Chrome's older versions look only here, and newer ones look here first.
  mkdir -p "$HOME/.pki/nssdb"
  certutil -N -d "sql:$HOME/.pki/nssdb" --empty-password
fi
databases | while read -r database; do
  distrust "$database"
  # C: for websites. The two empty places are email and programs, which it may not vouch for.
  certutil -A -d "sql:$database" -n "$nickname" -t "C,," -i "$data/root.pem"
  say "Had your browsers accept its certificate, for websites only ($database)"
done

say ""
if [ -n "$upgrade" ]; then
  say "ad150 was here already, so it kept its certificate. In each browser that has the extension, open
chrome://extensions and press the round arrow on ad150, or in Edge edge://extensions and \"Reload\".
Then you are done.
"
fi
say "To add the extension, in each browser. This has to be done by hand, as it is not in the Web Store:
  1. Close the browser if it is open, and open it again.
  2. Go to chrome://extensions, or edge://extensions in Edge.
  3. Turn on \"Developer mode\", and leave it on.
  4. Press \"Load unpacked\". In the window that opens, press Ctrl+L and paste this:
     $lib/extension
     Then press the button \"Open\" or \"Select\", not Enter, which may just close the window.

The first time, ad150 fetches its lists, 17 MB or more. Until it has them, it blocks nothing.
To remove it all again:  $lib/uninstall.sh"
