cask "brisa" do
  version "1.2.0"
  sha256 "fdd1a4241ff4257c51964f6ad0fbe7a06b6c1af423916536e8380b57c63b5ed7"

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
