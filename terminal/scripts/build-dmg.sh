#!/bin/zsh
set -euo pipefail

project_root=${0:A:h:h}
app=$project_root/dist/Brisa.app
notary_profile=${BRISA_NOTARY_PROFILE:-brisa}

cd $project_root
./scripts/build-app.sh

version=$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" $app/Contents/Info.plist)
dmg=$project_root/dist/Brisa-$version.dmg
staging=$(mktemp -d)
trap 'rm -rf $staging' EXIT

/usr/bin/ditto $app $staging/Brisa.app
ln -s /Applications $staging/Aplicaciones

rm -f $dmg
hdiutil create -volname "Brisa $version" -srcfolder $staging -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov $dmg >/dev/null

identity=$(security find-identity -v -p codesigning 2>/dev/null \
  | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -1)
if [[ -z $identity ]]; then
  echo "falta certificado Developer ID Application" >&2
  exit 1
fi
codesign --force --timestamp --sign $identity $dmg

echo "enviando DMG a notarizar…"
xcrun notarytool submit $dmg --keychain-profile $notary_profile --wait
xcrun stapler staple $dmg
spctl -a -t open --context context:primary-signature -vv $dmg

shasum -a 256 $dmg
echo $dmg
