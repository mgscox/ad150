# What install.sh, uninstall.sh and the package's user.sh share. Each reads this; it does nothing by itself.
# shellcheck shell=sh disable=SC2034

# Chrome keeps its profile, with bookmarks and passwords, in a folder that may be ours to make.
umask 077

say() { printf '%s\n' "$*"; }
stop() {
  printf '%s\n' "$*" >&2
  exit 1
}

if [ "$(id -u)" = 0 ]; then
  stop "Run this as yourself, not as root or with sudo. ad150 runs for one user, and needs no administrator."
fi
case ${HOME:-} in
  /?*) ;;
  *) stop "HOME does not say where your home folder is." ;;
esac

# Where install.sh puts it. The package has it in /opt/ad150, and user.sh says so.
lib="$HOME/.local/lib/ad150"
packaged=/opt/ad150
# Fixed here, not taken from XDG_DATA_HOME: the app and the browser may not see the same settings.
# app.sh and host.sh say the same.
data="$HOME/.local/share/ad150"
cache="$HOME/.cache/ad150"
config=${XDG_CONFIG_HOME:-$HOME/.config}
# Where desktops look for apps and their icons, for the window. Fixed too, so that uninstall.sh finds them.
launcher="$HOME/.local/share/applications/app.ad150.App.desktop"
icon="$HOME/.local/share/icons/hicolor/256x256/apps/app.ad150.App.png"
unit="$config/systemd/user/ad150.service"
autostart="$config/autostart/ad150.desktop"
nickname="ad150 local root"
# The databases that we put the certificate in, one on each line. Whoever removes it may not see the
# same settings.
record="$data/trusted-in"

# Each browser's folder for settings, and its program. The programs are those that ad150 accepts
# (app/data/browsers.json); build.sh checks that none is missing.
browsers="google-chrome /opt/google/chrome/chrome
google-chrome-beta /opt/google/chrome-beta/chrome
google-chrome-unstable /opt/google/chrome-unstable/chrome
google-chrome-canary /opt/google/chrome-canary/chrome
microsoft-edge /opt/microsoft/msedge/msedge
microsoft-edge-beta /opt/microsoft/msedge-beta/msedge
microsoft-edge-dev /opt/microsoft/msedge-dev/msedge
microsoft-edge-canary /opt/microsoft/msedge-canary/msedge
chromium /usr/lib/chromium/chromium
chromium /usr/lib/chromium-browser/chromium-browser
chromium /usr/lib64/chromium/chromium
chromium /usr/lib64/chromium-browser/chromium-browser"

# Firefox's programs that ad150 accepts, as the others' above.
firefoxes="/usr/lib/firefox/firefox-bin
/usr/lib/firefox/firefox
/usr/lib64/firefox/firefox
/usr/lib/firefox-esr/firefox-esr
/opt/firefox/firefox-bin"
# Where Firefox looks for the host, for one user. It does so whichever folder it keeps its own things in.
firefox_hosts="$HOME/.mozilla/native-messaging-hosts"

has_firefox() {
  for program in $firefoxes; do
    if [ -x "$program" ]; then return 0; fi
  done
  return 1
}

# The folders that Firefox keeps, one for each profile. Newer versions have them in ~/.config.
firefox_profiles() {
  for profiles in "$HOME/.mozilla/firefox" "$HOME/.mozilla/firefox-esr" "$config/mozilla/firefox" "$config/mozilla/firefox-esr"; do
    for profile in "$profiles"/*/; do printf '%s\n' "${profile%/}"; done
  done
}

# The certificate databases that exist. Chrome, Edge and Chromium share one: ~/.pki/nssdb if there is
# one, and otherwise the other; older versions know only the first. Firefox has one in each profile.
databases() {
  {
    printf '%s\n' "$HOME/.pki/nssdb" "${XDG_DATA_HOME:-$HOME/.local/share}/pki/nssdb"
    firefox_profiles
    cat "$record" 2>/dev/null || :
  } | sort -u | while read -r database; do
    if [ -f "$database/cert9.db" ]; then printf '%s\n' "$database"; fi
  done
}

# Takes every certificate of ours out of a database, also one from an earlier installation.
distrust() {
  while certutil -D -d "sql:$1" -n "$nickname" 2>/dev/null; do :; done
}

# Whether a database has our certificate as accept leaves it, and no other of ours.
accepts() {
  [ "$(certutil -L -d "sql:$1" -n "$nickname" -a 2>/dev/null | tr -d '\r\n')" = "$(tr -d '\r\n' <"$data/root.pem")" ] &&
    certutil -L -d "sql:$1" | grep -q "^$nickname  *C,, *\$"
}

# Has the user's browsers accept our certificate. Changes nothing where they do.
accept() {
  if [ ! -f "$HOME/.pki/nssdb/cert9.db" ] && [ ! -f "${XDG_DATA_HOME:-$HOME/.local/share}/pki/nssdb/cert9.db" ]; then
    # Chrome's older versions look only here, and newer ones look here first.
    mkdir -p "$HOME/.pki/nssdb"
    certutil -N -d "sql:$HOME/.pki/nssdb" --empty-password
  fi
  databases | while read -r database; do
    if accepts "$database"; then continue; fi
    if ! grep -qxF "$database" "$record" 2>/dev/null; then printf '%s\n' "$database" >>"$record"; fi
    distrust "$database"
    # C: for websites. The two empty places are email and programs, which it may not vouch for.
    certutil -A -d "sql:$database" -n "$nickname" -t "C,," -i "$data/root.pem"
    say "Had your browsers accept its certificate, for websites only ($database)"
  done
}

# Has them stop accepting it. Leaves the databases where that failed in $trusted, each after a line break.
withdraw() {
  trusted=
  while read -r database; do
    [ -n "$database" ] || continue
    if command -v certutil >/dev/null; then distrust "$database"; fi
    if left=$(certutil -L -d "sql:$database" 2>/dev/null) && [ "${left#*"$nickname"}" = "$left" ]; then
      say "Your browsers no longer accept its certificate ($database)"
    else
      trusted="$trusted
  $database"
    fi
  done <<END
$(databases)
END
}

has_systemd() { systemctl --user show-environment >/dev/null 2>&1; }

# Our programs that are running, by number. The browser starts ad150-host, and does so again later.
# ad150 is the window.
running() {
  real=$(cd "$lib" 2>/dev/null && pwd -P) || return 0
  for process in /proc/[0-9]*; do
    case $(readlink "$process/exe" 2>/dev/null) in
      "$real/ad150-app" | "$real/ad150-app (deleted)" | "$real/ad150-host" | "$real/ad150-host (deleted)" | \
        "$real/ad150" | "$real/ad150 (deleted)")
        printf '%s\n' "${process#/proc/}"
        ;;
    esac
  done
}

stop_programs() {
  if has_systemd && [ -f "$unit" ]; then systemctl --user stop ad150.service; fi
  tries=0
  while [ -n "$(running)" ]; do
    for process in $(running); do kill "$process" 2>/dev/null || :; done
    tries=$((tries + 1))
    if [ "$tries" -gt 50 ]; then stop "ad150 is running, and does not stop. Restart the computer, then run this again."; fi
    sleep 0.1
  done
}
