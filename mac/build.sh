#!/bin/zsh
# Builds mac/build/ad150.app, with the blocker inside it. Installs nothing.
#   mac/build.sh            for use
#   mac/build.sh --debug    quicker, and can draw pictures of itself (Pictures.swift)
#   mac/build.sh --open     opens it afterwards
set -euo pipefail
here=${0:A:h}
config=release cargo=(--release)
[[ " $* " == *" --debug "* ]] && config=debug cargo=()

(cd "$here/../app" && cargo build --locked --bins $cargo)
swift build -c $config --package-path "$here"
swift_bin=$(swift build -c $config --package-path "$here" --show-bin-path)

app="$here/build/ad150.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$here/Info.plist" "$app/Contents/"
cp "$swift_bin/ad150" "$here/../app/target/$config/"{ad150-app,ad150-host} "$app/Contents/MacOS/"

# actool can write nothing and still say it went well, so the copy below is the check.
icon=$(mktemp -d)
trap 'rm -rf "$icon"' EXIT
xcrun actool "$here/Icon/AppIcon.icon" --compile "$icon" --platform macosx --minimum-deployment-target 26.0 \
  --app-icon AppIcon --output-partial-info-plist "$icon/partial.plist" --errors --warnings \
  --output-format human-readable-text >"$icon/log" 2>&1 || { cat "$icon/log"; exit 1; }
cp "$icon/Assets.car" "$icon/AppIcon.icns" "$app/Contents/Resources/"

# "-" signs with no identity, which is enough for the Mac it was built on.
for part in MacOS/ad150-app MacOS/ad150-host; do codesign --force --sign "${SIGN_IDENTITY:--}" "$app/Contents/$part"; done
codesign --force --sign "${SIGN_IDENTITY:--}" "$app"
echo "$app"
[[ " $* " == *" --open "* ]] && open "$app" || true
