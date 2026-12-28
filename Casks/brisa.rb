cask "brisa" do
  version "1.2.1"
  sha256 "5dd57a19e6f34cfdbec54690f33c564c765a9ccc572f8351786e798da0a776b5"

  url "https://github.com/KevinArce98/brisa/releases/download/v#{version}/Brisa-#{version}.dmg"
  name "Brisa"
  desc "Terminal with its own fast engine, line editing and autosuggestions"
  homepage "https://brisa.kevinarias.dev/"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  depends_on macos: :ventura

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
