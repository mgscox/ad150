#!/bin/sh
# Starts ad150. Its files are in the same place whatever the desktop's settings say, as host.sh, which
# the browser starts, has to find them. The list of revoked certificates has a folder of its own, so
# that uninstall.sh can remove it: other programs may use the usual one.
export AD150_DIR="$HOME/.local/share/ad150" XDG_CACHE_HOME="$HOME/.cache/ad150"
exec "$HOME/.local/lib/ad150/ad150-app"
