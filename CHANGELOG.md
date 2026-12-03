# Changelog

## Unreleased

- A Windows version in `windows/`: a native `.scr` screen saver for 64-bit
  Windows 10 and 11 with the same fish, anemone and music. The simulation is a
  Rust port, and a parity test checks it against the Swift code frame by frame.
- Windows: one fish per monitor, a live preview in Screen Saver Settings, and
  the same three options in a dark settings window. They're saved under
  `HKEY_CURRENT_USER\Software\AsciiReef`.
- Windows: an installer that puts `AsciiReef.scr` in System32 and opens Screen
  Saver Settings with it selected. Uninstalling also clears the screen saver
  setting when it pointed at ASCII Reef.
- Windows: problems are logged to `%LOCALAPPDATA%\AsciiReef\AsciiReef.log`.
  `ASCIIREEF_DEBUG=1` logs more, and `ASCIIREEF_WARP=1` draws without the
  graphics card.
- Windows: `reef-render` writes frames as PNG, raw video or plain text, like
  the macOS tool.

## 1.0.1

- The music no longer plays from the preview in System Settings. It starts
  only when the screen saver itself is running.
- README: how to turn the screen saver on in macOS 14 and later, with pictures.

## 1.0.0

First release.

- A clownfish and a sea anemone, simulated every frame and drawn in text
  characters with Metal.
- The fish cruises around the anemone, rests among the arms, and now and then
  swims up to the screen to look out.
- Layouts for landscape and portrait displays; each display has its own fish.
- A generated ambient loop, 192 seconds, seamless.
- Options: music on or off, volume, status line.
- Signed with a Developer ID and notarized. Ships as a Homebrew cask, a disk
  image and a zip.
