#!/bin/bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
conpty_version=1.25.261109001
conpty_sha512=wA6Fbai2mUlsF2J+pmtWEoRTHiAisIGobFxJ9u4r9XFEug9JnOn0zucPLIb/ez93Jm4JUXr8pj+XAswWZpzLXg==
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
if [[ $platform == windows ]]; then
  case $architecture in
    x86_64) conpty_architecture=x64 ;;
    aarch64) conpty_architecture=arm64 ;;
    *) echo "no ConPTY build for $architecture" >&2; exit 64 ;;
  esac
  package="$work/conpty.nupkg"
  curl -fsSL --proto '=https' -o "$package" \
    "https://api.nuget.org/v3-flatcontainer/microsoft.windows.console.conpty/$conpty_version/microsoft.windows.console.conpty.$conpty_version.nupkg"
  if [[ $(openssl dgst -sha512 -binary "$package" | base64 | tr -d '\r\n') != "$conpty_sha512" ]]; then
    echo "the ConPTY package does not match its published SHA-512" >&2
    exit 65
  fi
  7z x -y -o"$work/conpty" "$package" >/dev/null
  cp "$work/conpty/runtimes/win-$conpty_architecture/native/conpty.dll" "$work/conpty/build/native/runtimes/$conpty_architecture/OpenConsole.exe" "$work/Brisa/"
  cp resources/windows/conpty-LICENSE.txt "$work/Brisa/resources/licenses/"
fi
rm -f "dist/$name.$extension"
if [[ $extension == zip ]]; then
  (cd "$work" && 7z a -tzip "$root/dist/$name.zip" Brisa >/dev/null)
else
  tar -C "$work" -czf "dist/$name.tar.gz" Brisa
fi
echo "dist/$name.$extension"
