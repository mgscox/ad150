#!/bin/zsh
# Puts together the Safari extension's pages and scripts, most of them Chrome's.
#   mac/Extensions/Safari/web.sh FOLDER [--lite]
# ad150 Lite has its own scripts for pages, and nothing of uBlock Origin's.
set -euo pipefail
here=${0:A:h}
mkdir -p "$1"
cp -R "$here/web/" "$1"
cp -R "$here/../../../store/icons" "$1"
if [[ ${2:-} == --lite ]]; then
  cp "$here"/lite/{page-scripts,blocking}.js "$1"
  node "$here/lite/manifest.mjs" "$1/manifest.json"
fi
cd "$here/../../../extension"
cp procedural.js hide.js consent.js cookie-banners.js sites.js never-decrypt.js settings.js popup.css "$1"
[[ ${2:-} == --lite ]] || cp -R scriptlets LICENSE "$1"
