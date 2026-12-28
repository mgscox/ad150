#!/bin/bash
# The part of test.sh that runs in the container, as the user "tester". /src is the repository.
set -euo pipefail
export XDG_RUNTIME_DIR=/run/user/1000
[[ ${1:-systemd} == systemd ]] || unset XDG_RUNTIME_DIR
browsers="google-chrome:/opt/google/chrome/chrome microsoft-edge:/opt/microsoft/msedge/msedge chromium:/usr/lib/chromium/chromium"
heading() { printf '\n== %s\n' "$*"; }
fail() { echo "FAILED: $*"; exit 1; }
# try PHASE    the tests, in every browser
try() {
  local browser
  for browser in $browsers; do
    heading "$1: ${browser%%:*}"
    PHASE=$1 PROFILE=${browser%%:*} CHROME=${browser#*:} node --test --test-reporter=spec /src/linux/test/browser.test.mjs
  done
}
# Where the browsers have made their database by now.
certificates() { certutil -L -d "sql:$HOME/.local/share/pki/nssdb"; }
service() { if [[ -n ${XDG_RUNTIME_DIR:-} ]]; then systemctl --user "$@" ad150.service; fi; }

cd
tar -xzf /src/linux/dist/ad150-linux-x64.tar.gz
heading "Before"
ls -A
umask 077
for browser in $browsers; do
  # See browser.test.mjs for why.
  mkdir -p ~/.config "$HOME/profiles/${browser%%:*}"
  ln -s "$HOME/profiles/${browser%%:*}" ~/.config/
done
try before

heading "Install"
ad150-linux-x64/install.sh
heading "What that left"
certificates
service status --no-pager || true
find ~/.local ~/.config/*/NativeMessagingHosts ~/.config/systemd ~/.config/autostart -maxdepth 3 2>/dev/null | grep -i ad150 || true
stat -c '%a %n' ~/.local/share/ad150 ~/.local/share/ad150/*
openssl x509 -in ~/.local/share/ad150/root.pem -noout -subject -fingerprint -sha256
# A new installation has nothing to block with until it has fetched its lists.
for _ in $(seq 120); do [[ -n $(find ~/.local/share/ad150/lists -type f 2>/dev/null) && -f ~/.cache/ad150/upki/revocation/manifest.json ]] && break; sleep 1; done
ls -la ~/.local/share/ad150/lists
sleep 5
try installed
heading "What ad150 said"
if [[ -n ${XDG_RUNTIME_DIR:-} ]]; then journalctl --user -u ad150 --no-pager -o cat; else cat ~/.cache/ad150/log; fi

heading "Install again, over it"
before=$(cat ~/.local/share/ad150/root.pem ~/.local/share/ad150/root-key.pem | sha256sum)
ad150-linux-x64/install.sh
[[ $before == "$(cat ~/.local/share/ad150/root.pem ~/.local/share/ad150/root-key.pem | sha256sum)" ]] || fail "the certificate changed"
[[ $(certificates | grep -c "ad150 local root") == 1 ]] || fail "not one certificate"
certificates
try installed

heading "Remove"
mkdir -m700 ~/kept; cp ~/.local/share/ad150/root*.pem ~/kept/
~/.local/lib/ad150/uninstall.sh
heading "What that left"
certificates
if certificates | grep ad150; then fail "the certificate is still there"; fi
service status --no-pager || true
left=$(find -L ~ -iname '*ad150*' -not -path "$HOME/ad150-linux-x64*")
[[ -z $left ]] || fail "still there: $left"
for process in /proc/[0-9]*; do
  if [[ $(readlink "$process/exe" 2>/dev/null) == *ad150* ]]; then fail "still running"; fi
done
echo "Nothing called ad150 is left in the home folder, and none of it runs"
try removed
heading "All passed"
