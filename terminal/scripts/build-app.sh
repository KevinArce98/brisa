#!/bin/zsh
set -euo pipefail

project_root=${0:A:h:h}
app=$project_root/dist/Brisa.app
version=0.6.0
build_number=${BRISA_BUILD_NUMBER:-$(date +%Y%m%d%H%M)}
minimum_macos=13.0
sdk_version=$(xcrun --sdk macosx --show-sdk-version)

cd $project_root
if [[ ${BRISA_UNIVERSAL:-1} == 1 ]]; then
  architectures=(--arch arm64 --arch x86_64)
else
  architectures=()
fi
linker_platform=(-Xlinker -platform_version -Xlinker macos -Xlinker $minimum_macos -Xlinker $sdk_version)
swift build -c release $architectures $linker_platform
products=$(swift build -c release $architectures $linker_platform --show-bin-path)
recorded_sdk=$(vtool -show-build $products/Brisa | awk '$1 == "sdk" { print $2; exit }')
if [[ $recorded_sdk != $sdk_version ]]; then
  print -u2 "el binario registra el SDK $recorded_sdk en vez de $sdk_version"
  exit 1
fi

rm -rf $app
mkdir -p $app/Contents/MacOS $app/Contents/Resources
cp $products/Brisa $app/Contents/MacOS/Brisa
cp -R Resources/zsh $app/Contents/Resources/zsh
cp -R Resources/shell $app/Contents/Resources/shell
cp -R Resources/bin $app/Contents/Resources/bin
cp -R Resources/fonts $app/Contents/Resources/fonts
cp Resources/Brisa.icns $app/Contents/Resources/Brisa.icns
cp -R Resources/licenses $app/Contents/Resources/licenses
for resource_bundle in $products/*.bundle(N); do
  cp -R $resource_bundle $app/Contents/Resources/
done

cat > $app/Contents/Info.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Brisa</string>
  <key>CFBundleDisplayName</key><string>Brisa</string>
  <key>CFBundleIdentifier</key><string>kevinarce98.brisa.terminal</string>
  <key>CFBundleExecutable</key><string>Brisa</string>
  <key>CFBundleIconFile</key><string>Brisa</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>${build_number}</string>
  <key>NSHumanReadableCopyright</key><string>© 2026 Kevin Arias</string>
  <key>LSMinimumSystemVersion</key><string>$minimum_macos</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>kevinarce98.brisa.terminal</string>
      <key>CFBundleURLSchemes</key><array><string>brisa</string></array>
    </dict>
    <dict>
      <key>CFBundleURLName</key><string>SSH</string>
      <key>CFBundleURLSchemes</key><array><string>ssh</string></array>
      <key>LSHandlerRank</key><string>Alternate</string>
    </dict>
  </array>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Folder</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key><array><string>public.folder</string></array>
    </dict>
  </array>
  <key>NSServices</key>
  <array>
    <dict>
      <key>NSMenuItem</key><dict><key>default</key><string>Open in Brisa</string></dict>
      <key>NSMessage</key><string>openInBrisa</string>
      <key>NSPortName</key><string>Brisa</string>
      <key>NSSendFileTypes</key><array><string>public.folder</string></array>
      <key>NSRequiredContext</key><dict/>
    </dict>
  </array>
  <key>NSAppleEventsUsageDescription</key><string>Un programa que corre en Brisa quiere controlar otra app.</string>
  <key>NSMicrophoneUsageDescription</key><string>Un programa que corre en Brisa quiere usar el micrófono.</string>
  <key>NSCameraUsageDescription</key><string>Un programa que corre en Brisa quiere usar la cámara.</string>
  <key>NSContactsUsageDescription</key><string>Un programa que corre en Brisa quiere leer tus contactos.</string>
  <key>NSCalendarsUsageDescription</key><string>Un programa que corre en Brisa quiere leer tus calendarios.</string>
  <key>NSLocationUsageDescription</key><string>Un programa que corre en Brisa quiere tu ubicación.</string>
  <key>NSPhotoLibraryUsageDescription</key><string>Un programa que corre en Brisa quiere leer tus fotos.</string>
</dict>
</plist>
PLIST

identities=$(security find-identity -v -p codesigning 2>/dev/null || true)
identity=${BRISA_SIGN_IDENTITY:-}
if [[ -z $identity ]]; then
  for kind in "Developer ID Application" "Apple Development"; do
    identity=$(print -r -- $identities | sed -n "s/.*\"\($kind: [^\"]*\)\".*/\1/p" | head -1)
    [[ -n $identity ]] && break
  done
fi

if [[ -n $identity ]]; then
  codesign --force --options runtime --timestamp \
    --entitlements Resources/Brisa.entitlements --sign $identity $app
  echo "firmada con: $identity"

  notary_profile=${BRISA_NOTARY_PROFILE:-brisa}
  if [[ $identity == "Developer ID Application:"* && ${BRISA_SKIP_NOTARIZE:-0} != 1 ]]; then
    if xcrun notarytool history --keychain-profile $notary_profile >/dev/null 2>&1; then
      archive=$project_root/dist/Brisa-notarize.zip
      rm -f $archive
      /usr/bin/ditto -c -k --keepParent $app $archive
      echo "enviando a notarizar…"
      xcrun notarytool submit $archive --keychain-profile $notary_profile --wait
      rm -f $archive
      xcrun stapler staple $app
      spctl -a -vv $app
    else
      echo "sin notarizar: falta el perfil '$notary_profile' (xcrun notarytool store-credentials $notary_profile …)"
    fi
  fi
else
  codesign --force --deep --sign - $app
  echo "firmada ad-hoc: no hay certificado"
fi
echo $app
