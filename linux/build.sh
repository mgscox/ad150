#!/bin/bash
# Builds linux/dist/ad150-linux-x64.tar.gz. Installs nothing.
# Needs a 64-bit Intel or AMD Linux, Rust, a C compiler, cmake, binutils, and Node 20.11 or later.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
name=ad150-linux-x64
# What README.txt and install.sh promise. A system newer than Debian 12 may build something that needs more.
glibc=2.34
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/app/Cargo.toml" | head -1)
target=${CARGO_TARGET_DIR:-$root/app/target}

[[ $(uname -sm) == "Linux x86_64" ]] || { echo "This builds on 64-bit Intel or AMD Linux only." >&2; exit 1; }
# The scripts repeat two things that are decided elsewhere.
node --input-type=module - "$root" <<'END'
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
const read = (path) => readFileSync(`${process.argv[2]}/${path}`, "utf8");
const digest = createHash("sha256").update(Buffer.from(JSON.parse(read("extension/manifest.json")).key, "base64")).digest("hex");
const id = digest.slice(0, 32).replace(/./g, (digit) => String.fromCharCode(97 + parseInt(digit, 16)));
if (!read("linux/install.sh").includes(`"chrome-extension://${id}/"`)) throw new Error(`install.sh allows another extension than ${id}`);
const known = read("linux/common.sh").match(/^browsers="([^"]*)"/m)[1].split("\n").map((line) => line.split(" ")[1]);
const allowed = JSON.parse(read("app/data/browsers.json")).linux.flatMap(({ paths }) => paths);
if (known.sort().join() !== allowed.sort().join()) throw new Error("common.sh and browsers.json name different browsers");
END

(cd "$root/app" && cargo build --locked --release --bins)

dist="$here/dist"
folder="$dist/$name"
rm -rf "${folder:?}" "${folder:?}.tar.gz"
mkdir -p "$folder"
for program in ad150-app ad150-host; do
  strip -o "$folder/$program" "$target/release/$program"
  needs=$(objdump -T "$folder/$program" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)
  if [[ $(printf '%s\n' "GLIBC_$glibc" "$needs" | sort -V | tail -1) != "GLIBC_$glibc" ]]; then
    echo "$program needs $needs, not $glibc. Build it on an older system, such as Debian 12." >&2
    exit 1
  fi
done
cp "$here"/{install,uninstall,common,app,host}.sh "$here/ad150.service" "$folder/"
sed "s/@VERSION@/$version/" "$here/README.txt" >"$folder/README.txt"
# Complete as it is: the scripts in it are made by tools/ and kept in the repository.
cp -R "$root/extension" "$folder/extension"
node "$root/tools/licences.mjs" "$folder" --linux
# Rust's own library is in both programs too.
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$folder/Licences-Rust.html"

chmod -R u=rwX,go=rX "$folder"
chmod 755 "$folder"/{ad150-app,ad150-host,install.sh,uninstall.sh,app.sh,host.sh}
tar -czf "$folder.tar.gz" --sort=name --owner=0 --group=0 --numeric-owner -C "$dist" "$name"
rm -rf "${folder:?}"
echo "$folder.tar.gz"
