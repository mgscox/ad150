#!/bin/bash
# Builds linux/dist/ad150-linux-x64.tar.gz, for one user, and linux/dist/ad150_VERSION_amd64.deb, for a
# whole computer. Installs nothing.
# Needs a 64-bit Intel or AMD Debian or Ubuntu, Rust, a C compiler, cmake, dpkg-dev, libgtk-4-dev,
# libadwaita-1-dev, and Node 20.11 or later.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
name=ad150-linux-x64
# What README.txt and install.sh promise. A system newer than Debian 12 may build something that needs more.
glibc=2.34
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/app/Cargo.toml" | head -1)
target=${CARGO_TARGET_DIR:-$root/app/target}

[[ $(uname -sm) == "Linux x86_64" ]] || { echo "This builds on 64-bit Intel or AMD Linux only." >&2; exit 1; }
# The scripts repeat three things that are decided elsewhere. This also says in which folders of the whole
# system the allowed browsers look for the host, and for which file.
folders=$(node --input-type=module - "$root" <<'END'
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
const read = (path) => readFileSync(`${process.argv[2]}/${path}`, "utf8");
const digest = createHash("sha256").update(Buffer.from(JSON.parse(read("extension/manifest.json")).key, "base64")).digest("hex");
const id = digest.slice(0, 32).replace(/./g, (digit) => String.fromCharCode(97 + parseInt(digit, 16)));
if (JSON.parse(read("linux/com.ad150.host.json")).allowed_origins.join() !== `chrome-extension://${id}/`) throw new Error(`com.ad150.host.json allows another extension than ${id}`);
const { ID } = await import(`${process.argv[2]}/tools/build-firefox.mjs`);
if (JSON.parse(read("linux/com.ad150.host.firefox.json")).allowed_extensions.join() !== ID) throw new Error(`com.ad150.host.firefox.json allows another extension than ${ID}`);
const listed = (name) => read("linux/common.sh").match(new RegExp(`^${name}="([^"]*)"`, "m"))[1].split("\n");
const known = [...listed("browsers").map((line) => line.split(" ")[1]), ...listed("firefoxes")];
const browsers = JSON.parse(read("app/data/browsers.json")).linux;
const allowed = browsers.flatMap(({ paths }) => paths);
if (known.sort().join() !== allowed.sort().join()) throw new Error("common.sh and browsers.json name different browsers");
// Firefox wants another file than the rest, as it knows an extension by another kind of name.
const folders = { "Google Chrome": "etc/opt/chrome", "Microsoft Edge": "etc/opt/edge", "Chromium": "etc/chromium", "Firefox": "usr/lib/mozilla" };
for (const { name } of browsers) {
  if (!folders[name]) throw new Error(`Where does ${name} look for hosts? See build.sh`);
  console.log(`${folders[name]}/native-messaging-hosts com.ad150.host${name === "Firefox" ? ".firefox" : ""}.json`);
}
END
)

# The blocker and its messaging host, and the window (linux/gui).
(cd "$root/app" && cargo build --locked --release --bins -p ad150 -p ad150-linux)

dist="$here/dist"
folder="$dist/$name"
rm -rf "${folder:?}" "${folder:?}.tar.gz" "${dist:?}"/ad150_*.deb "${dist:?}/deb"
mkdir -p "$folder"
for program in ad150-app ad150-host ad150; do
  strip -o "$folder/$program" "$target/release/$program"
  needs=$(objdump -T "$folder/$program" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)
  if [[ $(printf '%s\n' "GLIBC_$glibc" "$needs" | sort -V | tail -1) != "GLIBC_$glibc" ]]; then
    echo "$program needs $needs, not $glibc. Build it on an older system, such as Debian 12." >&2
    exit 1
  fi
done
cp "$here"/{install,uninstall,common,app,host}.sh "$here"/{ad150.service,com.ad150.host.json,com.ad150.host.firefox.json} "$here"/app.ad150.App.{desktop,png} "$folder/"
sed "s/@VERSION@/$version/" "$here/README.txt" >"$folder/README.txt"
# Complete as it is: the scripts in it are made by tools/ and kept in the repository.
cp -R "$root/extension" "$folder/extension"
node "$root/tools/build-firefox.mjs" "$folder/extension-firefox" --version "$version"
# With Mozilla's keys, as a release has, Mozilla signs it, and Firefox then keeps it. They sign a version
# once only, so a second build of one version goes without, as does any build without the keys.
if [ -n "${AMO_JWT_ISSUER:-}" ] && [ -n "${AMO_JWT_SECRET:-}" ]; then
  signed=$(mktemp -d)
  if WEB_EXT_API_KEY=$AMO_JWT_ISSUER WEB_EXT_API_SECRET=$AMO_JWT_SECRET npx --yes web-ext@10.10.0 sign \
    --channel unlisted --no-input --source-dir "$folder/extension-firefox" --artifacts-dir "$signed" >&2 &&
    [ "$(find "$signed" -name '*.xpi' | wc -l)" -eq 1 ]; then
    cp "$signed"/*.xpi "$folder/ad150-firefox.xpi"
    echo "Mozilla signed the Firefox extension" >&2
  else
    echo "::warning::Mozilla did not sign the Firefox extension, so this build has it unsigned." >&2
  fi
  rm -rf "$signed"
fi
node "$root/tools/licences.mjs" "$folder" --linux
# Rust's own library is in both programs too.
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$folder/Licences-Rust.html"

chmod -R u=rwX,go=rX "$folder"
chmod 755 "$folder"/{ad150-app,ad150-host,ad150,install.sh,uninstall.sh,app.sh,host.sh}
tar -czf "$folder.tar.gz" --sort=name --owner=0 --group=0 --numeric-owner -C "$dist" "$name"
echo "$folder.tar.gz"

# The package has the same files, but for the scripts that install and remove, in a place that is root's.
tree="$dist/deb"
mkdir -p "$tree"/{DEBIAN,opt,etc/xdg/autostart,usr/lib/systemd/user/default.target.wants,usr/share/doc/ad150}
mkdir -p "$tree"/usr/share/{applications,icons/hicolor/256x256/apps}
rm "${folder:?}"/{install.sh,uninstall.sh,ad150.service}
mv "$folder" "$tree/opt/ad150"
# The window, where desktops look for apps and their icons.
sed "s|@FOLDER@|/opt/ad150|" "$here/app.ad150.App.desktop" >"$tree/usr/share/applications/app.ad150.App.desktop"
rm "$tree/opt/ad150/app.ad150.App.desktop"
mv "$tree/opt/ad150/app.ad150.App.png" "$tree/usr/share/icons/hicolor/256x256/apps/"
cp "$here"/deb/{user.sh,users.sh,ad150.desktop} "$tree/opt/ad150/"
for manifest in com.ad150.host.json com.ad150.host.firefox.json; do
  sed "s|@FOLDER@|/opt/ad150|" "$here/$manifest" >"$tree/opt/ad150/$manifest"
done
# Links, as dpkg would leave files in /etc behind when it removes the package.
ln -s /opt/ad150/ad150.desktop "$tree/etc/xdg/autostart/ad150.desktop"
while read -r hosts manifest; do
  mkdir -p "$tree/$hosts"
  ln -s "/opt/ad150/$manifest" "$tree/$hosts/com.ad150.host.json"
done <<<"$folders"
cp "$here/deb/ad150.service" "$tree/usr/lib/systemd/user/"
# This has it start for every user.
ln -s ../ad150.service "$tree/usr/lib/systemd/user/default.target.wants/ad150.service"
cp "$here/deb/copyright" "$tree/usr/share/doc/ad150/"
ln -s /opt/ad150/README.txt "$tree/usr/share/doc/ad150/README.txt"
printf 'ad150 (%s) stable; urgency=medium\n\n  * What is new: https://github.com/mgscox/ad150/releases\n\n -- %s  %s\n' \
  "$version" "$(sed -n 's/^Maintainer: //p' "$here/deb/control")" "$(date -R)" | gzip -9n >"$tree/usr/share/doc/ad150/changelog.gz"

# dpkg-shlibdeps wants to be in a source package.
mkdir -p "$dist/source/debian"
touch "$dist/source/debian/control"
libraries=$(cd "$dist/source" && dpkg-shlibdeps -O "$tree"/opt/ad150/ad150{-app,-host,} | sed -n 's/^shlibs:Depends=//p')
rm -rf "${dist:?}/source"
[[ $libraries == *"libc6 (>= $glibc)"* ]] || { echo "The package would need $libraries, not glibc $glibc" >&2; exit 1; }
size=$(du -k --apparent-size -s "$tree" | cut -f1)
# To Debian 1.0-rc1 is newer than 1.0, and 1.0~rc1 is older.
sed "s/@VERSION@/${version/-/\~}/; s/@SIZE@/$size/; s/@LIBRARIES@/$libraries/" "$here/deb/control" >"$tree/DEBIAN/control"
cp "$here"/deb/{postinst,prerm} "$tree/DEBIAN/"
sed -e "/^# @users.sh@\$/{r $here/deb/users.sh" -e 'd}' "$here/deb/postrm" >"$tree/DEBIAN/postrm"
(cd "$tree" && find opt usr -type f -print0 | sort -z | xargs -0 md5sum >DEBIAN/md5sums)
chmod -R u=rwX,go=rX "$tree"
chmod 755 "$tree"/DEBIAN/{postinst,prerm,postrm} "$tree/opt/ad150/user.sh"
chmod 644 "$tree"/opt/ad150/{common.sh,users.sh}
deb="$dist/ad150_${version}_amd64.deb"
dpkg-deb --root-owner-group -Zxz --build "$tree" "$deb" >/dev/null
rm -rf "${tree:?}"
echo "$deb"
