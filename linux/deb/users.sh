# What the package's scripts share that go through the users of this computer. Each reads this; it does
# nothing by itself. build.sh copies it into postrm, which runs when /opt/ad150 is gone.
# shellcheck shell=sh disable=SC2034

# While this exists, no copy of ad150 starts: it would make a new certificate behind the back of prerm.
removing=/run/ad150-removing

# Whether this is the number of a person's account. The system's own accounts have lower ones, or one of
# those that systemd hands out for a while, as it does for the login screen.
is_person() { [ "$1" -ge 1000 ] && { [ "$1" -le 60513 ] || [ "$1" -ge 65536 ]; }; }

# Everyone who may have used ad150, as NAME:NUMBER:HOME:SHELL. A company's directory of users may not
# list them all, so this also goes by who is logged in and who has a folder in /home.
people() {
  {
    getent passwd || :
    for folder in /run/user/* /home/*; do
      if owner=$(stat -c %u "$folder" 2>/dev/null); then getent passwd "$owner" || :; fi
    done
  } | sort -u | while IFS=: read -r name _ uid _ _ home shell; do
    if is_person "$uid"; then printf '%s:%s:%s:%s\n' "$name" "$uid" "$home" "$shell"; fi
  done
}

# Whether a systemd of this user's own is running.
has_manager() { [ -S "/run/user/$1/systemd/private" ]; }

# as_user NAME NUMBER HOME COMMAND...    runs a command as that user, and gives what it said.
# The user could take over a process of their own, so it gets neither root's terminal nor forever.
as_user() (
  name=$1 uid=$2 home=$3
  shift 3
  cd /
  said=$(setsid --wait timeout --kill-after=5 120 runuser -u "$name" -- env -i HOME="$home" USER="$name" \
    LOGNAME="$name" PATH=/usr/bin:/bin XDG_RUNTIME_DIR="/run/user/$uid" "$@" </dev/null 2>&1) && status=0 || status=$?
  if [ -n "$said" ]; then printf '%s\n' "$said" | while read -r line; do printf '%s: %s\n' "$name" "$line"; done; fi
  exit "$status"
)
