#!/bin/bash
set -euo pipefail

repository=KevinArce98/brisa
identifier=KevinArias.Brisa
version=${1:?usage: update-packages.sh <version>}
version=${version#v}
root=$(cd "$(dirname "$0")/../.." && pwd)
command -v gh >/dev/null || { echo "gh is not installed: https://cli.github.com" >&2; exit 69; }

release=$(gh api "repos/$repository/releases/tags/v$version")
digest() {
  local value
  value=$(jq -r --arg name "$1" '.assets[] | select(.name == $name) | .digest // empty' <<<"$release")
  [[ $value == sha256:* ]] || { echo "release v$version has no SHA-256 digest for $1" >&2; exit 65; }
  echo "${value#sha256:}"
}
if jq -e '.prerelease or .draft' <<<"$release" >/dev/null; then
  echo "v$version is a draft or a pre-release; package managers only get final releases" >&2
  exit 65
fi

dmg="Brisa-$version.dmg"
zip="Brisa-$version-windows-x86_64.zip"
dmg_hash=$(digest "$dmg")
zip_hash=$(digest "$zip")
released=$(jq -r '.published_at[0:10]' <<<"$release")
download="https://github.com/$repository/releases/download/v$version"

sed -i.bak -e "s/^  version \".*\"/  version \"$version\"/" -e "s/^  sha256 \".*\"/  sha256 \"$dmg_hash\"/" "$root/Casks/brisa.rb"
rm "$root/Casks/brisa.rb.bak"

scoop="$root/bucket/brisa.json"
jq --indent 4 --arg version "$version" --arg url "$download/$zip" --arg hash "$zip_hash" \
  '.version = $version | .architecture."64bit".url = $url | .architecture."64bit".hash = $hash' "$scoop" >"$scoop.new"
mv "$scoop.new" "$scoop"

winget="$root/packaging/winget"
rm -f "$winget"/*.yaml
schema=1.28.0
cat >"$winget/$identifier.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.version.$schema.schema.json
PackageIdentifier: $identifier
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $schema
YAML
cat >"$winget/$identifier.installer.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.installer.$schema.schema.json
PackageIdentifier: $identifier
PackageVersion: $version
MinimumOSVersion: 10.0.17763.0
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: Brisa\\brisa.exe
  PortableCommandAlias: brisa
ArchiveBinariesDependOnPath: true
UpgradeBehavior: install
ReleaseDate: $released
Installers:
- Architecture: x64
  InstallerUrl: $download/$zip
  InstallerSha256: $(tr '[:lower:]' '[:upper:]' <<<"$zip_hash")
ManifestType: installer
ManifestVersion: $schema
YAML
cat >"$winget/$identifier.locale.en-US.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.defaultLocale.$schema.schema.json
PackageIdentifier: $identifier
PackageVersion: $version
PackageLocale: en-US
Publisher: Kevin Arias
PublisherUrl: https://github.com/KevinArce98
PublisherSupportUrl: https://github.com/$repository/issues
Author: Kevin Arias
PackageName: Brisa
PackageUrl: https://brisa.kevinarias.dev/
License: GPL-3.0-only
LicenseUrl: https://github.com/$repository/blob/main/LICENSE
ShortDescription: Lightweight terminal with its own fast engine, line editing, autosuggestions and a git prompt.
Description: |-
  Brisa is a terminal for Windows, macOS and Linux written in Rust with its own terminal engine.
  It ships with Warp-style line editing, autosuggestions, syntax highlighting, a git-aware prompt and history search for PowerShell, bash and zsh, without touching your profile.
Moniker: brisa
Tags:
- console
- powershell
- rust
- shell
- terminal
- terminal-emulator
ReleaseNotesUrl: https://github.com/$repository/releases/tag/v$version
ManifestType: defaultLocale
ManifestVersion: $schema
YAML

echo "Casks/brisa.rb, bucket/brisa.json and packaging/winget now point to $version."
