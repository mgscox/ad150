#!/bin/sh
# The browser starts this to reach ad150. `exec` matters: ad150 only answers a direct child of a browser.
export AD150_DIR="$HOME/.local/share/ad150"
exec "${0%/*}/ad150-host"
