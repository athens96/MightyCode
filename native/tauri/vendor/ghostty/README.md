# Ghostty (vendored resources)

The Mac app's terminal is libghostty, driven from Rust (`crates/mighty-platform-macos`). This folder holds what the app needs
from it besides the prebuilt library:

- `Ghostty/` and `terminfo/`: Ghostty's shell integration and terminfo, copied into the bundle in Ghostty.app's layout by
  `scripts/build-tauri-macos.sh` (`Contents/Resources/ghostty`, `Contents/Resources/terminfo`).
- `GhosttyKit.pin`: the URL and SHA-256 of the prebuilt `GhosttyKit.xcframework.zip` that `scripts/fetch-ghosttykit.sh`
  downloads (it sets `MIGHTY_GHOSTTY_XCFRAMEWORK`).
- `Ghostty.ref`: the upstream Ghostty commit, `LICENSE`: Ghostty's MIT license.

They came from the Swift app's `native/macos/Vendor/libghostty-spm` package when the Swift app was removed (MC-125).
