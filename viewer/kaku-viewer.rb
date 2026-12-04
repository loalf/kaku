# The Homebrew cask for kaku-viewer. Each release fills in its version and
# the app's checksum, and writes it to loalf/homebrew-tap as
# Casks/kaku-viewer.rb (see .github/workflows/release.yml in loalf/kaku):
# edit it there, in loalf/kaku.
cask "kaku-viewer" do
  version "@VERSION@"
  sha256 "@SHA256@"

  url "https://github.com/loalf/kaku/releases/download/v#{version}/kaku-viewer-macos.zip"
  name "kaku-viewer"
  desc "Live viewer for .kaku drawings and Penpot files"
  homepage "https://github.com/loalf/kaku/tree/master/viewer"

  depends_on :macos

  app "kaku-viewer.app"

  zap trash: [
    "~/Library/Caches/io.github.loalf.kaku-viewer",
    "~/Library/Preferences/io.github.loalf.kaku-viewer.plist",
    "~/Library/Saved Application State/io.github.loalf.kaku-viewer.savedState",
    "~/Library/WebKit/io.github.loalf.kaku-viewer",
  ]

  caveats <<~EOS
    kaku-viewer is not signed by Apple yet, so macOS stops it the first time
    it opens. Open it once and close the message, then click Open Anyway in
    System Settings > Privacy & Security.
  EOS
end
