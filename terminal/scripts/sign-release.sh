#!/bin/bash
set -euo pipefail

key=${BRISA_SIGNING_KEY:-$HOME/.minisign/brisa-update.key}
if (( $# == 0 )); then
  echo "usage: sign-release.sh <file>..." >&2
  exit 64
fi
command -v minisign >/dev/null || { echo "minisign is not installed: brew install minisign" >&2; exit 69; }
[[ -f $key ]] || { echo "no signing key at $key (set BRISA_SIGNING_KEY)" >&2; exit 66; }
public=$(cd "$(dirname "$0")/.." && pwd)/resources/update-signing.pub
for file in "$@"; do
  [[ -f $file ]] || { echo "not a file: $file" >&2; exit 66; }
  name=$(basename "$file")
  minisign -S -s "$key" -m "$file" -x "$file.minisig" -t "file:$name"
  minisign -V -p "$public" -m "$file" -x "$file.minisig" -q
  echo "$file.minisig"
done
