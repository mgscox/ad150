#!/bin/bash
# The part of test.sh for the package. Runs in the container as root, which installs and removes, and does
# everything else as ordinary users. /src is the repository.
#   deb.sh systemd|plain
set -euo pipefail
kind=$1
deb=$(echo /src/linux/dist/ad150_*_amd64.deb)
export DEBIAN_FRONTEND=noninteractive
browsers="google-chrome:/opt/google/chrome/chrome microsoft-edge:/opt/microsoft/msedge/msedge chromium:/usr/lib/chromium/chromium"
heading() { printf '\n== %s\n' "$*"; }
fail() { echo "FAILED: $*"; exit 1; }

# as USER COMMAND...
as() {
  local user=$1 run=()
  shift
  if [[ $kind == systemd ]]; then run=("XDG_RUNTIME_DIR=/run/user/$(id -u "$user")"); fi
  (cd "/home/$user" && runuser -u "$user" -- env HOME="/home/$user" USER="$user" "${run[@]}" "$@")
}
# try PHASE    the tests, in every browser, as tester
try() {
  local browser
  for browser in $browsers; do
    heading "$1: ${browser%%:*}"
    as tester env AD150=/opt/ad150 PHASE="$1" PROFILE="${browser%%:*}" CHROME="${browser#*:}" \
      node --test --test-reporter=spec /src/linux/test/browser.test.mjs
  done
}
# What a login is to systemd: the user's own copy of it starts.
login() {
  loginctl enable-linger "$1"
  until [[ -S /run/user/$(id -u "$1")/systemd/private ]]; do sleep 0.2; done
}
session() { as "$1" setsid "$(sed -n 's/^Exec=\([^ ]*\) .*/\1/p' /etc/xdg/autostart/ad150.desktop)" session; }
certificates() { as "$1" certutil -L -d "sql:/home/$1/${2:-.pki/nssdb}"; }
pid() { pgrep -u "$1" -x ad150-app || true; }
root() { cat "/home/$1/.local/share/ad150/root.pem" "/home/$1/.local/share/ad150/root-key.pem" | sha256sum; }
# works USER PROGRAM    one copy runs, and this one, and the user's browsers accept its certificate for websites only
works() {
  local tries
  for ((tries = 0; tries < 150; tries++)); do
    if certificates "$1" 2>/dev/null | grep -q '^ad150 local root  *C,, *$'; then break; fi
    sleep 0.2
  done
  [[ $(certificates "$1" | grep -c '^ad150 local root  *C,, *$') == 1 ]] || fail "$1: not one certificate, for websites only"
  as "$1" certutil -L -d "sql:/home/$1/.pki/nssdb" -n "ad150 local root" -a | tr -d '\r' | openssl x509 -outform der |
    cmp - <(openssl x509 -in "/home/$1/.local/share/ad150/root.pem" -outform der) || fail "$1: another certificate"
  [[ $(pid "$1" | wc -l) == 1 ]] || fail "$1: not one copy runs: $(pid "$1")"
  # Root in a container may not see this of others.
  [[ $(as "$1" readlink "/proc/$(pid "$1")/exe") == "$2" ]] || fail "$1: another copy runs"
  [[ $(stat -c '%a %U' "/home/$1/.local/share/ad150/root-key.pem") == "600 $1" ]] || fail "$1: others can read the key"
  echo "$1: $2 runs, with $(openssl x509 -in "/home/$1/.local/share/ad150/root.pem" -noout -fingerprint -sha256)"
}
# clean USER    nothing is left
clean() {
  [[ -z $(pid "$1") ]] || fail "$1: still running"
  if certificates "$1" 2>/dev/null | grep ad150; then fail "$1: the certificate is still there"; fi
  local left
  left=$(find "/home/$1" -iname '*ad150*')
  [[ -z $left ]] || fail "$1: still there: $left"
  echo "$1: no certificate, key, file or process of ad150"
}
nothing_installed() {
  local left
  left=$(find /opt /etc /usr/lib/systemd /usr/share/doc /run -path /run/user -prune -o -iname '*ad150*' -print 2>/dev/null)
  [[ -z $left ]] || fail "still there: $left"
  echo "Nothing called ad150 is left in /opt, /etc, /usr or /run"
}
never_root() { [[ -z $(pid root) && ! -e /root/.local/share/ad150 && ! -e /root/.pki ]] || fail "it ran as root"; }
wait_for_lists() {
  for _ in $(seq 120); do
    [[ -n $(find ~tester/.local/share/ad150/lists -type f 2>/dev/null) && -f ~tester/.cache/ad150/upki/revocation/manifest.json ]] && break
    sleep 1
  done
  sleep 5
}

heading "Before"
# So that apt has to bring certutil.
apt-get remove -y libnss3-tools >/dev/null
for browser in $browsers; do
  # See browser.test.mjs for why.
  as tester mkdir -p "/home/tester/.config" "/home/tester/profiles/${browser%%:*}"
  as tester ln -s "/home/tester/profiles/${browser%%:*}" /home/tester/.config/
done
apt-get install -y lintian >/dev/null 2>&1
lintian --version
# Why each of these stays is in docs/windows-and-linux.md.
lintian --fail-on error,warning --suppress-tags dir-or-file-in-opt,dir-or-file-in-etc-opt "$deb"

if [[ $kind == plain ]]; then
  heading "Install, without systemd"
  apt-get install -y "$deb"
  [[ -z $(pgrep ad150 || true) ]] || fail "it runs before anyone has logged in"
  heading "Log in"
  session tester &
  works tester /opt/ad150/ad150-app
  heading "Log in a second time, while it runs"
  session tester || true
  works tester /opt/ad150/ad150-app
  wait_for_lists
  try installed
  heading "What ad150 said"
  cat ~tester/.cache/ad150/log ~tester/.cache/ad150/trust.log
  heading "Remove"
  as tester sh -c 'mkdir -m700 ~/kept; cp ~/.local/share/ad150/root*.pem ~/kept/'
  apt-get remove -y ad150
  clean tester
  nothing_installed
  never_root
  try removed
  heading "All passed"
  exit
fi

for user in second archive changes later away stuck; do useradd -m -s /bin/bash "$user"; done
login second
login archive
login changes
login away
login stuck
heading "Two users have the archive's copy already"
apt-get install -y libnss3-tools >/dev/null
for user in archive changes; do
  as "$user" tar -xzf /src/linux/dist/ad150-linux-x64.tar.gz -C "/home/$user"
  as "$user" "/home/$user/ad150-linux-x64/install.sh" >/dev/null
  works "$user" "/home/$user/.local/lib/ad150/ad150-app"
done
archive=$(root archive) archive_pid=$(pid archive)
apt-get remove -y libnss3-tools >/dev/null

heading "Install"
apt-get install -y "$deb"
heading "What that left"
systemctl list-units --all 'user@*' --no-pager
as tester systemctl --user status ad150 --no-pager || true
as tester find .local .pki .config/systemd .config/*/NativeMessagingHosts 2>/dev/null || true
for user in tester second away stuck; do works "$user" /opt/ad150/ad150-app; done
[[ $(root tester) != "$(root second)" ]] || fail "two users have the same certificate"
if find ~tester/.config ~tester/profiles -name com.ad150.host.json | grep .; then fail "a manifest in the home folder"; fi
grep -H path /etc/opt/{chrome,edge}/native-messaging-hosts/com.ad150.host.json /etc/chromium/native-messaging-hosts/com.ad150.host.json
[[ -z $(find /opt/ad150 ! -user root -o ! -group root -o ! -type l -perm /022) ]] || fail "others can change /opt/ad150"
never_root

heading "A user who logs in later"
login later
works later /opt/ad150/ad150-app
heading "Root logs in"
systemctl start user@0.service
XDG_RUNTIME_DIR=/run/user/0 systemctl --user status ad150 --no-pager || true
never_root
systemctl stop user@0.service
heading "A desktop that also goes by /etc/xdg/autostart"
session tester
works tester /opt/ad150/ad150-app

heading "The copies from the archive"
[[ $(root archive) == "$archive" && $(pid archive) == "$archive_pid" ]] || fail "the package touched the other copy"
works archive /home/archive/.local/lib/ad150/ad150-app
if as tester bash -c 'cd /tmp && tar -xzf /src/linux/dist/ad150-linux-x64.tar.gz && ad150-linux-x64/install.sh'; then fail "install.sh installed a second copy"; fi
if as tester /tmp/ad150-linux-x64/uninstall.sh; then fail "uninstall.sh took the package's data"; fi
works tester /opt/ad150/ad150-app
heading "Change from the archive to the package"
as changes /home/changes/.local/lib/ad150/uninstall.sh
as changes systemctl --user start ad150
works changes /opt/ad150/ad150-app
as changes rm -r /home/changes/ad150-linux-x64

wait_for_lists
try installed

heading "A newer version"
dpkg-deb -R "$deb" /tmp/newer
sed -i 's/^Version: .*/&+newer/' /tmp/newer/DEBIAN/control
sed -i 's/^Description=.*/&, newer/' /tmp/newer/usr/lib/systemd/user/ad150.service
dpkg-deb --root-owner-group --build /tmp/newer /tmp/ad150_newer_amd64.deb >/dev/null
as second systemctl --user mask --now ad150
before=$(root tester) old=$(pid tester)
apt-get install -y /tmp/ad150_newer_amd64.deb 2>&1 | tee /tmp/upgrade.log
works tester /opt/ad150/ad150-app
[[ $(root tester) == "$before" ]] || fail "the certificate changed"
[[ $(pid tester) != "$old" ]] || fail "the old version still runs"
[[ $(as tester systemctl --user show -P Description ad150) == *", newer" ]] || fail "systemd has the old service"
[[ -z $(pid second) ]] || fail "it started for a user who had masked it"
if { cat /tmp/upgrade.log; journalctl --no-pager -b; } | grep -i 'changed on disk'; then fail "a warning about the service"; fi
[[ $(pid archive) == "$archive_pid" ]] || fail "the upgrade touched the other copy"
try installed
heading "What ad150 said"
as tester journalctl --user -u ad150 --no-pager -o cat
heading "A user takes it back for themselves"
as second /opt/ad150/user.sh remove
as second systemctl --user unmask ad150 >/dev/null
clean second

heading "Remove, when a user's certificate and key cannot be"
chown root: /home/stuck/.pki/nssdb /home/stuck/.pki/nssdb/* /home/stuck/.local/share/ad150
chmod 755 /home/stuck/.pki/nssdb /home/stuck/.local/share/ad150
chmod 644 /home/stuck/.pki/nssdb/*
if apt-get remove -y ad150; then fail "removed, with a certificate that is still trusted"; fi
[[ -x /opt/ad150/ad150-app && -e /home/stuck/.local/share/ad150/root-key.pem ]] || fail "it is gone after all"
[[ $(dpkg-query -W -f '${db:Status-Status}' ad150) == installed ]] || fail "not installed any more"
works tester /opt/ad150/ad150-app
chown -R stuck: /home/stuck

heading "Remove, with a browser open and a home folder that is not there"
as tester sh -c 'mkdir -m700 ~/kept; cp ~/.local/share/ad150/root*.pem ~/kept/; mkdir ~/signs'
as away systemctl --user stop ad150
# It has a new certificate since the last removal, and nothing is decrypted before it has its lists again.
wait_for_lists
mv /home/away /home/elsewhere
as tester env AD150=/opt/ad150 PROFILE=google-chrome CHROME=/opt/google/chrome/chrome node /src/linux/test/open.mjs /home/tester/signs &
open=$!
until [[ -e /home/tester/signs/ready ]]; do kill -0 "$open" || fail "the browser did not get going"; sleep 0.2; done
apt-get remove -y ad150 2>&1 | tee /tmp/remove.log
touch /home/tester/signs/gone
wait "$open" || fail "the open browser does not work any more"
grep -q "away: /home/away is not there" /tmp/remove.log || fail "it did not say that a home folder is missing"
for user in tester second later stuck changes; do clean "$user"; done
nothing_installed
never_root
as tester systemctl --user status ad150 --no-pager || true
[[ $(pid archive) == "$archive_pid" && $(root archive) == "$archive" ]] || fail "removing touched the other copy"
works archive /home/archive/.local/lib/ad150/ad150-app
heading "Purge, once that home folder is back"
mv /home/elsewhere /home/away
[[ -e /home/away/.local/share/ad150/root-key.pem ]] || fail "there was nothing to purge"
apt-get purge -y ad150
[[ ! -e /home/away/.local/share/ad150 ]] || fail "the key is still there"
[[ $(root archive) == "$archive" ]] || fail "purging touched the other copy"
try removed

heading "Install again, and purge at once"
apt-get install -y "$deb" >/dev/null
works tester /opt/ad150/ad150-app
apt-get purge -y ad150
for user in tester second later stuck changes away; do clean "$user"; done
nothing_installed
heading "All passed"
