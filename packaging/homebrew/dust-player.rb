# The cask in github.com/domknez/homebrew-tap (Casks/dust-player.rb), kept here for
# reference. It always installs the latest release (the versionless DMG the Release
# workflow attaches), so the tap never needs a change: dust updates itself, and checks
# every update against the release's SHA256SUMS.txt.
cask "dust-player" do
  version :latest
  sha256 :no_check

  url "https://github.com/domknez/dust/releases/latest/download/dust-macos.dmg",
      verified: "github.com/domknez/dust/"
  name "dust"
  desc "Lightweight music player for Deezer and Navidrome, with AirPlay"
  homepage "https://github.com/domknez/dust"

  auto_updates true
  depends_on macos: ">= :big_sur"

  app "dust.app"

  zap trash: [
    "~/Library/Application Support/dust",
    "~/Library/Saved Application State/io.github.domknez.dust.savedState",
  ]
end
