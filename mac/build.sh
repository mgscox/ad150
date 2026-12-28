#!/bin/zsh
# Builds mac/build/ad150.app, with the blocker inside it. Installs nothing.
#   mac/build.sh            the full version, for use
#   mac/build.sh --lite     ad150 Lite, for the App Store, as mac/build/ad150 Lite.app
#   mac/build.sh --open     opens it afterwards
#   mac/build.sh --debug    without the extensions: only draws pictures of itself (Pictures.swift)
#
# The full version blocks from a system extension. macOS installs one only if provisioning profiles
# allow it, which takes a paid developer account, and only from an app in Applications. Put them in
# mac/profiles as app and Network.provisionprofile, for com.ad150.mac, with the System Extension
# capability, and com.ad150.mac.Network, both with Network Extensions and App Groups. Without them
# the app is built, but cannot block.
# ad150 Lite has no network extension, and needs none to run on this Mac.
#   AD150_ID, AD150_PROFILES    another identity, and where its profiles are
#   SIGN_IDENTITY               another certificate, such as "Developer ID Application" for a download
#   AD150_BUILD                 another build number than the version, for the App Store (store.sh)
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

# ad150 Lite goes without the encryption that the full version brings, so it has a folder of its own.
rust=()
[[ -n $lite ]] && rust=(--no-default-features --target-dir target/lite)
# For the macOS that the Swift code is for (Package.swift), not the one on this Mac. Homebrew's Rust
# brings a standard library built for this Mac's macOS, so rustup's is used where there is one.
[[ -x /opt/homebrew/opt/rustup/bin/cargo ]] && path=(/opt/homebrew/opt/rustup/bin $path)
(cd "$root/app" && MACOSX_DEPLOYMENT_TARGET=26.0 cargo rustc --locked --release --lib --crate-type staticlib $rust)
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
plutil -replace CFBundleVersion -string "${AD150_BUILD:-$version}" "$app/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string "$id" "$app/Contents/Info.plist"
# What Xcode would say of itself, which the App Store asks for.
sdk() { xcrun --sdk macosx --show-sdk-$1; }
xcode=($(xcodebuild -version | awk '{print $NF}'))
major=${xcode[1]%%.*} minor=${${xcode[1]#*.}%%.*}
for pair in DTPlatformName=macosx DTPlatformVersion=$(sdk version) DTPlatformBuild=$(sdk build-version) \
  DTSDKName=macosx$(sdk version) DTSDKBuild=$(sdk build-version) DTXcode=$major${minor}0 DTXcodeBuild=${xcode[2]} \
  DTCompiler=com.apple.compilers.llvm.clang.1_0 BuildMachineOSBuild=$(sw_vers -buildVersion); do
  plutil -insert ${pair%%=*} -string "${pair#*=}" "$app/Contents/Info.plist"
done
# It has no encryption but macOS's own (docs/lite.md).
[[ -n $lite ]] && plutil -insert ITSAppUsesNonExemptEncryption -bool NO "$app/Contents/Info.plist"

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
if [[ -z $lite && -f $profiles/app.provisionprofile && -f $profiles/Network.provisionprofile ]]; then
  identity=${SIGN_IDENTITY:-Apple Development}
  team=$(security cms -D -i "$profiles/app.provisionprofile" 2>/dev/null | plutil -extract TeamIdentifier.0 raw -)
fi
if [[ -n $lite && $identity == - ]] && security find-identity -v -p codesigning | grep -q "${SIGN_IDENTITY:-Apple Development}"; then
  identity=${SIGN_IDENTITY:-Apple Development}
  team=$(security find-certificate -c "$identity" -p | openssl x509 -noout -subject -nameopt multiline | sed -n 's/ *organizationalUnitName *= //p')
fi
group="$team.com.ad150${lite:+.lite}"
plutil -replace Ad150Group -string "$group" "$app/Contents/Info.plist"

# part NAME BUNDLE TYPE ARGUMENTS...    compiles a program inside the app and writes its Info.plist
part() {
  local contents="$app/Contents/$2/Contents" module="ad150_${1:l}"
  local program=$module
  # The App Store wants it named after its bundle.
  [[ $2 == *.appex ]] && program=${2:t:r}
  mkdir -p "$contents/MacOS" "$contents/Resources"
  swiftc -O -swift-version 5 -target "$(uname -m)-apple-macos26.0" -parse-as-library \
    -module-name "$module" -o "$contents/MacOS/$program" "${@:4}"
  local plist="$contents/Info.plist"
  cp "$app/Contents/Info.plist" "$plist"
  for key in CFBundleIconFile CFBundleIconName LSApplicationCategoryType NSPrincipalClass; do plutil -remove $key "$plist"; done
  for key in CFBundleName CFBundleDisplayName; do plutil -replace $key -string "$name" "$plist"; done
  plutil -replace CFBundleIdentifier -string "$id.$1" "$plist"
  plutil -replace CFBundleExecutable -string "$program" "$plist"
  plutil -replace CFBundlePackageType -string "$3" "$plist"
  plutil -replace Ad150Group -string "$group" "$plist"
}
kit="$here/Sources/Ad150Kit"
network="Library/SystemExtensions/$id.Network.systemextension"
if [[ -z $lite ]]; then
  part Network "$network" SYSX "$here"/Extensions/Network/*.swift "$here/Extensions/Safari/Link.swift" \
    "$kit"/{Browser,ListChoices,PageScripts,Shared,Wire}.swift -import-objc-header "$here/Sources/CAd150/include/ad150.h" \
    "$root/app/target/release/libad150.a" -lbsm -framework Security -framework CoreFoundation -framework SystemConfiguration
  # macOS refuses to install it without this, which it may show when it asks the user.
  plutil -insert NSSystemExtensionUsageDescription -string "Blocks ads and trackers in your browsers." \
    "$app/Contents/$network/Contents/Info.plist"
  # The service is how the app and the Safari extension reach it (Wire.swift).
  plutil -insert NetworkExtension -json "{\"NEMachServiceName\": \"$group.blocker.${AD150_BUILD:-$version}\", \"NEProviderClasses\":
    {\"com.apple.networkextension.app-proxy\": \"ad150_network.Provider\"}}" "$app/Contents/$network/Contents/Info.plist"
fi
part Safari PlugIns/Safari.appex 'XPC!' "$here"/Extensions/Safari/*.swift \
  "$here/Extensions/Safari/${${lite:+lite}:-full}/Asking.swift" "$kit"/{ListChoices,PageScripts,Shared,Wire}.swift \
  -application-extension -Xlinker -e -Xlinker _NSExtensionMain
plutil -insert NSExtension -json '{"NSExtensionPointIdentifier": "com.apple.Safari.web-extension",
  "NSExtensionPrincipalClass": "ad150_safari.SafariWebExtensionHandler"}' "$app/Contents/PlugIns/Safari.appex/Contents/Info.plist"
"$here/Extensions/Safari/web.sh" "$app/Contents/PlugIns/Safari.appex/Contents/Resources" ${lite:+--lite}
sed -i '' "s/\"version\": \"[^\"]*\"/\"version\": \"$version\"/" "$app/Contents/PlugIns/Safari.appex/Contents/Resources/manifest.json"
if [[ -n $lite ]]; then
  node "$here/data.mjs" "$app/Contents/Resources"
else
  node "$here/data.mjs" "$app/Contents/Resources" "$app/Contents/$network/Contents/Resources"
fi

node "$root/tools/licences.mjs" "$app/Contents/Resources" ${lite:+--lite}

# sign PATH IDENTIFIER PROFILE ENTITLEMENTS    the last two as JSON, or nothing for no profile
sign() {
  local rights="$work/rights.plist" entitlements=(--entitlements "$work/rights.plist")
  print -r -- "$4" | plutil -convert xml1 -o "$rights" -
  if [[ $identity != - && -n $3 ]]; then
    cp "$profiles/$3.provisionprofile" "$1/Contents/embedded.provisionprofile"
    # A browser marks what it downloads, and the App Store turns down an app with the mark in it.
    xattr -c "$1/Contents/embedded.provisionprofile"
    plutil -insert 'com\.apple\.application-identifier' -string "$team.$2" "$rights"
    plutil -insert 'com\.apple\.developer\.team-identifier' -string "$team" "$rights"
  fi
  # What Apple asks for before it notarises a download.
  [[ $identity == "Developer ID"* ]] && entitlements+=(--options runtime --timestamp)
  codesign --force --sign "$identity" $entitlements "$1"
}
# For filter lists that the user picks, which the app reads again later.
files='"com.apple.security.files.user-selected.read-only": true, "com.apple.security.files.bookmarks.app-scope": true'
if [[ -n $lite ]]; then
  box="\"com.apple.security.app-sandbox\": true, \"com.apple.security.application-groups\": [\"$group\"]"
  # Only the App Store wants profiles for it.
  store=
  [[ $identity == "Apple Distribution"* ]] && store=1
  sign "$app/Contents/PlugIns/Safari.appex" "$id.Safari" "${store:+Safari}" "{$box}"
  # The network is for fetching the lists.
  sign "$app" "$id" "${store:+app}" "{$box, $files, \"com.apple.security.network.client\": true}"
elif [[ $identity == - ]]; then
  for bundle in PlugIns/Safari.appex $network; do sign "$app/Contents/$bundle" "" "" '{"com.apple.security.app-sandbox": true}'; done
  sign "$app" "" "" '{"com.apple.security.app-sandbox": true}'
  echo "Built without profiles, so it cannot block (see the top of mac/build.sh)." >&2
else
  box="\"com.apple.security.app-sandbox\": true, \"com.apple.security.application-groups\": [\"$group\"]"
  # A Developer ID profile has its own word for the same right.
  kind=app-proxy-provider
  [[ $identity == "Developer ID"* ]] && kind+=-systemextension
  filter="\"com.apple.developer.networking.networkextension\": [\"$kind\"]"
  sign "$app/Contents/PlugIns/Safari.appex" "$id.Safari" "" "{$box}"
  sign "$app/Contents/$network" "$id.Network" Network "{$box, $filter, \"com.apple.security.network.client\": true}"
  sign "$app" "$id" app "{$box, $files, $filter, \"com.apple.developer.system-extension.install\": true}"
fi
echo "$app"
[[ " $* " == *" --open "* ]] && open "$app" || true
