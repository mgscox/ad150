#!/bin/zsh
# Packs ad150 Lite for the App Store, as mac/build/ad150-lite.pkg, and has Apple check it.
#   mac/store.sh             builds, signs and checks
#   mac/store.sh --upload    and sends it to App Store Connect, where someone submits it for review
#   mac/store.sh --trial     signs as for this Mac and stops after its own checks. Needs no store certificates
#
# Needs in the keychain an Apple Distribution and a Mac Installer Distribution certificate, and in
# mac/profiles/app-store the Mac App Store profiles of com.ad150.lite and com.ad150.lite.Safari, as
# app and Safari.provisionprofile. For Apple's part, a team key from App Store Connect:
#   ASC_KEY          the key's .p8 file
#   ASC_KEY_ID, ASC_ISSUER
set -euo pipefail
here=${0:A:h}
app="$here/build/ad150 Lite.app"
package="$here/build/ad150-lite.pkg"
extension="$app/Contents/PlugIns/Safari.appex"
fail() { echo "$1" >&2; exit 1; }
trial=
[[ " $* " == *" --trial "* ]] && trial=1

if [[ -z $trial ]]; then
  [[ -z $(git -C "$here" status --porcelain) ]] || fail "Commit everything first: the build number is the number of commits."
  : ${ASC_KEY:?the .p8 file} ${ASC_KEY_ID:?} ${ASC_ISSUER:?}
  export SIGN_IDENTITY="Apple Distribution" AD150_PROFILES=${AD150_PROFILES:-$here/profiles/app-store}
  # Named differently over the years.
  installer=$(security find-identity -v | sed -nE 's/.*"((3rd Party Mac Developer Installer|Mac Installer Distribution): .*)"/\1/p' | head -1)
  [[ -n $installer ]] || fail "There is no Mac Installer Distribution certificate in the keychain."
  for name in app Safari; do [[ -f $AD150_PROFILES/$name.provisionprofile ]] || fail "$AD150_PROFILES/$name.provisionprofile is missing."; done
fi
# The store wants a higher one with every upload, also of the same version.
export AD150_BUILD=$(git -C "$here" rev-list --count HEAD)
# Rust keeps the names of source files, which would tell the name of this Mac's user.
export RUSTFLAGS="--remap-path-prefix=$HOME=/home"
rm -f "$package"
"$here/build.sh" --lite

# What would have the store turn it down, or be untrue in its answers.
codesign --verify --deep --strict "$app"
for bundle in "$app" "$extension"; do
  codesign -d --entitlements - --xml "$bundle" 2>/dev/null | plutil -extract 'com\.apple\.security\.app-sandbox' raw - | grep -qx true || fail "$bundle has no sandbox."
  [[ $(plutil -extract CFBundleVersion raw "$bundle/Contents/Info.plist") == $AD150_BUILD ]] || fail "$bundle has another build number."
done
[[ $(plutil -extract ITSAppUsesNonExemptEncryption raw "$app/Contents/Info.plist") == false ]]
symbols=$(nm "$app/Contents/MacOS/ad150Lite" "$extension/Contents/MacOS/Safari")
[[ $symbols != *(aws_lc|rustls)* ]] || fail "It has encryption of its own."
[[ $(plutil -extract CFBundleExecutable raw "$extension/Contents/Info.plist") == ${extension:t:r} ]] || fail "The extension's program is not named after its bundle."
for size in 16 32 48 128; do
  [[ -f $extension/Contents/Resources/$(plutil -extract icons.$size raw "$extension/Contents/Resources/manifest.json") ]] || fail "The extension has no icon of $size."
done
[[ ! -e $extension/Contents/Resources/scriptlets ]] || fail "It has uBlock Origin's scripts, which are under the GPL."
! grep -qa "scriptletGlobals" "$app/Contents/MacOS/ad150Lite" || fail "Its program has uBlock Origin's scripts, which are under the GPL."
[[ $(xattr -lr "$app") != *com.apple.quarantine* ]] || fail "It has files marked as downloaded."
! grep -rlaE "/Users/$USER" "$app" || fail "It names a folder of this Mac."
echo "Version $(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist"), build $AD150_BUILD."
[[ -z $trial ]] || exit 0

productbuild --component "$app" /Applications --sign "$installer" "$package"
pkgutil --check-signature "$package" >/dev/null
apple() { xcrun altool "$1" "$package" --api-key "$ASC_KEY_ID" --api-issuer "$ASC_ISSUER" --p8-file-path "$ASC_KEY" "${@:2}"; }
apple --validate-app
# Apple finds some faults only after the upload, so this waits for that too.
[[ " $* " == *" --upload "* ]] && apple --upload-package --wait
echo "$package"
