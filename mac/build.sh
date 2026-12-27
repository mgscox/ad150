#!/bin/zsh
# Builds mac/build/ad150.app, with the blocker inside it. Installs nothing.
#   mac/build.sh            the full version, for use
#   mac/build.sh --lite     ad150 Lite, for the App Store, as mac/build/ad150 Lite.app
#   mac/build.sh --open     opens it afterwards
#   mac/build.sh --debug    without the extensions: only draws pictures of itself (Pictures.swift)
#
# macOS starts a network extension only if a provisioning profile allows it, which takes a
# paid developer account. Put them in mac/profiles as app and Network.provisionprofile, for
# com.ad150.mac and com.ad150.mac.Network. Without them the app is built, but cannot block.
# ad150 Lite has no network extension, and needs none to run on this Mac.
#   AD150_ID, AD150_PROFILES    another identity, and where its profiles are
set -euo pipefail
here=${0:A:h}
root=${here:h}
lite=
[[ " $* " == *" --lite "* ]] && lite=1
id=${AD150_ID:-${lite:+com.ad150.lite}}
id=${id:-com.ad150.mac}
name=ad150${lite:+ Lite}
program=ad150${lite:+Lite}
profiles=${AD150_PROFILES:-$here/profiles}
# The one place that has the version. The rest get it here.
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/app/Cargo.toml" | head -1)
config=release
[[ " $* " == *" --debug "* ]] && config=debug

(cd "$root/app" && cargo rustc --locked --release --lib --crate-type staticlib)
swift build -c $config --package-path "$here" --product "$program"
swift_bin=$(swift build -c $config --package-path "$here" --show-bin-path)

app="$here/build/$name.app"
rm -rf "${app:?}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$here/Info.plist" "$app/Contents/"
cp "$swift_bin/$program" "$app/Contents/MacOS/"
for key in CFBundleName CFBundleDisplayName; do plutil -replace $key -string "$name" "$app/Contents/Info.plist"; done
plutil -replace CFBundleExecutable -string "$program" "$app/Contents/Info.plist"
for key in CFBundleShortVersionString CFBundleVersion; do plutil -replace $key -string "$version" "$app/Contents/Info.plist"; done
plutil -replace CFBundleIdentifier -string "$id" "$app/Contents/Info.plist"

# actool can write nothing and still say it went well, so the copy below is the check.
xcrun actool "$here/Icon/AppIcon.icon" --compile "$work" --platform macosx --minimum-deployment-target 26.0 \
  --app-icon AppIcon --output-partial-info-plist "$work/partial.plist" --errors --warnings \
  --output-format human-readable-text >"$work/log" 2>&1 || { cat "$work/log"; exit 1; }
cp "$work/Assets.car" "$work/AppIcon.icns" "$app/Contents/Resources/"

if [[ $config == debug ]]; then
  codesign --force --sign - "$app"
  echo "$app"
  exit
fi

identity=-
team=unsigned
if [[ -f $profiles/app.provisionprofile && -f $profiles/Network.provisionprofile ]]; then
  identity=${SIGN_IDENTITY:-Apple Development}
  team=$(security cms -D -i "$profiles/app.provisionprofile" 2>/dev/null | plutil -extract TeamIdentifier.0 raw -)
fi
if [[ -n $lite && $identity == - ]] && security find-identity -v -p codesigning | grep -q "${SIGN_IDENTITY:-Apple Development}"; then
  identity=${SIGN_IDENTITY:-Apple Development}
  team=$(security find-certificate -c "$identity" -p | openssl x509 -noout -subject -nameopt multiline | sed -n 's/ *organizationalUnitName *= //p')
fi
group="$team.com.ad150${lite:+.lite}"
plutil -replace Ad150Group -string "$group" "$app/Contents/Info.plist"

# extension NAME POINT CLASS ARGUMENTS...    compiles one and writes its Info.plist
extension() {
  local contents="$app/Contents/PlugIns/$1.appex/Contents" module="ad150_${1:l}"
  mkdir -p "$contents/MacOS" "$contents/Resources"
  swiftc -O -swift-version 5 -target "$(uname -m)-apple-macos26.0" -parse-as-library -application-extension \
    -module-name "$module" -Xlinker -e -Xlinker _NSExtensionMain -o "$contents/MacOS/$module" "${@:4}"
  local plist="$contents/Info.plist"
  cp "$app/Contents/Info.plist" "$plist"
  for key in CFBundleIconFile CFBundleIconName LSApplicationCategoryType NSPrincipalClass; do plutil -remove $key "$plist"; done
  for key in CFBundleName CFBundleDisplayName; do plutil -replace $key -string "$name" "$plist"; done
  plutil -replace CFBundleIdentifier -string "$id.$1" "$plist"
  plutil -replace CFBundleExecutable -string "$module" "$plist"
  plutil -replace CFBundlePackageType -string 'XPC!' "$plist"
  plutil -replace Ad150Group -string "$group" "$plist"
  plutil -insert NSExtension -json "{\"NSExtensionPointIdentifier\": \"$2\", \"NSExtensionPrincipalClass\": \"$module.$3\"}" "$plist"
}
kit="$here/Sources/Ad150Kit"
if [[ -z $lite ]]; then
  extension Network com.apple.networkextension.app-proxy Provider "$here"/Extensions/Network/*.swift \
    "$kit"/{Browser,Shared,Trust}.swift -import-objc-header "$here/Sources/CAd150/include/ad150.h" \
    "$root/app/target/release/libad150.a" -lbsm -framework Security -framework CoreFoundation -framework SystemConfiguration
fi
extension Safari com.apple.Safari.web-extension SafariWebExtensionHandler "$here"/Extensions/Safari/*.swift "$kit/Shared.swift"
"$here/Extensions/Safari/web.sh" "$app/Contents/PlugIns/Safari.appex/Contents/Resources" ${lite:+--lite}
sed -i '' "s/\"version\": \"[^\"]*\"/\"version\": \"$version\"/" "$app/Contents/PlugIns/Safari.appex/Contents/Resources/manifest.json"
if [[ -n $lite ]]; then
  node "$here/data.mjs" "$app/Contents/Resources"
else
  node "$here/data.mjs" "$app/Contents/Resources" "$app/Contents/PlugIns/Network.appex/Contents/Resources"
fi

# sign PATH IDENTIFIER PROFILE ENTITLEMENTS    the last two as JSON, or nothing for no profile
sign() {
  local rights="$work/rights.plist" entitlements=(--entitlements "$work/rights.plist")
  print -r -- "$4" | plutil -convert xml1 -o "$rights" -
  if [[ $identity != - && -n $3 ]]; then
    cp "$profiles/$3.provisionprofile" "$1/Contents/embedded.provisionprofile"
    plutil -insert 'com\.apple\.application-identifier' -string "$team.$2" "$rights"
    plutil -insert 'com\.apple\.developer\.team-identifier' -string "$team" "$rights"
  fi
  codesign --force --sign "$identity" $entitlements "$1"
}
# For filter lists that the user picks, which the app reads again later.
files='"com.apple.security.files.user-selected.read-only": true, "com.apple.security.files.bookmarks.app-scope": true'
if [[ -n $lite ]]; then
  box="\"com.apple.security.app-sandbox\": true, \"com.apple.security.application-groups\": [\"$group\"]"
  sign "$app/Contents/PlugIns/Safari.appex" "$id.Safari" "" "{$box}"
  # The network is for fetching the lists.
  sign "$app" "$id" "" "{$box, $files, \"com.apple.security.network.client\": true}"
elif [[ $identity == - ]]; then
  for part in PlugIns/Safari.appex PlugIns/Network.appex; do sign "$app/Contents/$part" "" "" '{"com.apple.security.app-sandbox": true}'; done
  sign "$app" "" "" '{"com.apple.security.app-sandbox": true}'
  echo "Built without profiles, so it cannot block (see the top of mac/build.sh)." >&2
else
  box="\"com.apple.security.app-sandbox\": true, \"com.apple.security.application-groups\": [\"$group\"]"
  filter='"com.apple.developer.networking.networkextension": ["app-proxy-provider"]'
  sign "$app/Contents/PlugIns/Safari.appex" "$id.Safari" "" "{$box}"
  sign "$app/Contents/PlugIns/Network.appex" "$id.Network" Network \
    "{$box, $filter, \"com.apple.security.network.client\": true, \"keychain-access-groups\": [\"$team.$id.Network\"]}"
  sign "$app" "$id" app "{$box, $files, $filter}"
fi
echo "$app"
[[ " $* " == *" --open "* ]] && open "$app" || true
