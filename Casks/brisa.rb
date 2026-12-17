cask "brisa" do
  version "1.1.0"
  sha256 "cce0b836da3db433abb86e76d1a8432c5b57717c0eaa3d1f973cecb3ca203f20"

  url "https://github.com/KevinArce98/brisa/releases/download/v#{version}/Brisa-#{version}.dmg",
      verified: "github.com/KevinArce98/brisa/"
  name "Brisa"
  desc "Terminal with its own fast engine, line editing and autosuggestions"
  homepage "https://brisa.kevinarias.dev/"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  depends_on macos: ">= :ventura"

  app "Brisa.app"
  binary "#{appdir}/Brisa.app/Contents/Resources/bin/brisa"

  zap trash: [
    "~/.config/brisa",
    "~/Library/Application Support/Brisa",
    "~/Library/Caches/kevinarce98.brisa.terminal",
    "~/Library/HTTPStorages/kevinarce98.brisa.terminal",
    "~/Library/Preferences/kevinarce98.brisa.terminal.plist",
    "~/Library/Saved Application State/kevinarce98.brisa.terminal.savedState",
  ]
end
