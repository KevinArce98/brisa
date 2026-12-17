#!/bin/bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
target=${1:?usage: package.sh <rust target>}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
case $target in
  *windows*) platform=windows; executable=brisa.exe; extension=zip ;;
  *linux*) platform=linux; executable=brisa; extension=tar.gz ;;
  *) echo "package.sh is for Windows and Linux; use build-dmg.sh on macOS" >&2; exit 64 ;;
esac
architecture=${target%%-*}
name="Brisa-$version-$platform-$architecture"

cd "$root"
if [[ -z ${BRISA_SKIP_BUILD-} ]]; then
  cargo build --release --locked --target "$target"
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/Brisa/resources" dist
cp "target/$target/release/$executable" "$work/Brisa/"
cp -R resources/zsh resources/shell resources/bin resources/licenses "$work/Brisa/resources/"
rm -f "dist/$name.$extension"
if [[ $extension == zip ]]; then
  (cd "$work" && 7z a -tzip "$root/dist/$name.zip" Brisa >/dev/null)
else
  tar -C "$work" -czf "dist/$name.tar.gz" Brisa
fi
echo "dist/$name.$extension"
