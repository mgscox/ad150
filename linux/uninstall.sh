#!/bin/sh
# Removes ad150 from the account of the user who runs it: what install.sh put there, and what ad150
# has made since, its certificate's key included.
#   uninstall.sh --keep-data    keeps the certificate, its key and the lists, for another
#                               installation. Browsers stop accepting the certificate all the same.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=linux/common.sh
. "$here/common.sh"

keep=
case ${1:-} in
  "") ;;
  --keep-data) keep=1 ;;
  *) stop "usage: uninstall.sh [--keep-data]" ;;
esac

# The trust goes first. Whatever fails after this, no browser accepts the certificate.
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

stop_programs
if [ -f "$unit" ]; then
  if has_systemd; then systemctl --user --quiet disable ad150.service; fi
  rm -f "${unit:?}" "${config:?}/systemd/user/default.target.wants/ad150.service"
  if has_systemd; then systemctl --user daemon-reload; fi
fi
rm -f "${autostart:?}"
say "Stopped ad150. It no longer starts when you log in"

printf '%s\n' "$browsers" | while read -r folder _; do
  rm -f "${config:?}/${folder:?}/NativeMessagingHosts/com.ad150.host.json"
done
rm -rf "${HOME:?}/.local/lib/ad150" "${HOME:?}/.cache/ad150"
say "Removed $lib and $cache"
if [ -n "$keep" ]; then
  say "Kept $data, with the certificate's key in it"
else
  rm -rf "${HOME:?}/.local/share/ad150"
  say "Removed $data, with the certificate's key in it"
fi

say "
One thing is left to do: in each browser, open chrome://extensions (edge://extensions in Edge) and
remove ad150. It does nothing any more."

if [ -n "$trusted" ]; then
  stop "
The certificate itself could not be taken out of:$trusted
Install certutil (from libnss3-tools or nss-tools), and for each of them run:
  certutil -D -d sql:FOLDER -n \"$nickname\""
fi
