#!/bin/zsh
# Puts together the Safari extension's pages and scripts, most of them Chrome's.
#   mac/Extensions/Safari/web.sh FOLDER
set -euo pipefail
here=${0:A:h}
mkdir -p "$1"
cp -R "$here/web/" "$1"
cd "$here/../../../extension"
cp -R scriptlets procedural.js hide.js consent.js cookie-banners.js sites.js never-decrypt.js settings.js popup.css LICENSE "$1"
