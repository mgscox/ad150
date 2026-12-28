#!/bin/sh
# What the package does for one user. It runs as that user, never as root:
#   user.sh may-start    whether ad150 should run for this user. The service asks before each start
#   user.sh trust        has the user's browsers accept the certificate, once ad150 has made it
#   user.sh session      starts ad150 at login where the user has no systemd
#   user.sh restart      starts ad150, or its new version, for a user who is logged in
#   user.sh remove       takes back all that ad150 has made for this user, its certificate's key included
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=linux/common.sh
. "$here/common.sh"
# shellcheck source=linux/deb/users.sh
. "$here/users.sh"
own=$lib
lib=$here
unit=/usr/lib/systemd/user/ad150.service

# The user's own copy, from install.sh, wins: systemd and the browsers look in the home folder first.
# So the package leaves everything of that user's alone.
has_own() { [ -e "$own/ad150-app" ]; }

may_start() {
  if [ -e "$removing" ]; then
    say "ad150 is being removed"
  elif ! is_person "$(id -u)"; then
    say "ad150 is for people's accounts, not the system's"
  elif has_own; then
    say "There is a copy of ad150 in $own already, and that goes on. To use the package instead, run
$own/uninstall.sh and then:  systemctl --user start ad150"
  else
    return 0
  fi
  return 1
}

case ${1:-} in
  may-start) may_start ;;
  trust)
    tries=0
    # The key is written last.
    until [ -f "$data/root.pem" ] && [ -f "$data/root-key.pem" ]; do
      tries=$((tries + 1))
      if [ "$tries" -gt 150 ]; then stop "ad150 has made no certificate"; fi
      sleep 0.2
    done
    may_start
    accept
    ;;
  session)
    if has_systemd || [ -n "$(running)" ] || ! may_start; then exit 0; fi
    mkdir -p "$cache"
    "$here/user.sh" trust >"$cache/trust.log" 2>&1 </dev/null &
    exec "$here/app.sh" >"$cache/log" 2>&1 </dev/null
    ;;
  restart)
    may_start || exit 0
    # First, or systemd warns that its file has changed.
    systemctl --user daemon-reload
    if [ "$(systemctl --user is-enabled ad150.service 2>/dev/null)" = masked ]; then
      say "Left ad150 off, as you have masked its service"
      exit 0
    fi
    stop_programs
    systemctl --user start ad150.service
    say "Started ad150"
    ;;
  remove)
    if has_own; then
      say "Left the copy of ad150 in $own alone, with its certificate"
      exit 0
    fi
    traces=
    if [ -e "$data" ] || [ -e "$cache" ]; then traces=1; fi
    while read -r database; do
      case $(certutil -L -d "sql:$database" 2>/dev/null) in *"$nickname"*) traces=1 ;; esac
    done <<END
$(databases)
END
    if [ -z "$traces" ]; then exit 0; fi
    # The trust goes first. Whatever fails after this, no browser accepts the certificate.
    withdraw
    stop_programs
    # A copy that was just starting may have had it accepted again.
    withdraw >/dev/null
    rm -rf "${HOME:?}/.local/share/ad150" "${HOME:?}/.cache/ad150" || :
    if [ -e "$data/root-key.pem" ]; then
      stop "The certificate's key could not be deleted: $data/root-key.pem"
    fi
    say "Removed $data, with the certificate's key in it, and $cache"
    if [ -n "$trusted" ]; then
      say "The certificate itself could not be taken out of the databases below. Without its key nobody can use it.$trusted"
    fi
    ;;
  *) stop "usage: user.sh may-start | trust | session | restart | remove" ;;
esac
