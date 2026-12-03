# Changelog

## Unreleased

- The README opens by crediting a0s, who created the original ASCII Reef for macOS, with links to their profile and repo.
- A frame rate option in Settings: 30 frames per second as before, or 60 for smoother motion. The preview box stays at 30.
- Motion is steadier at either rate. Frames keep to a fixed schedule and each one moves the scene by a whole frame, so small timer delays no longer make it skip or hold a step now and then. A PC that can't keep up still moves the fish at its real speed.
- Two look options in Settings. **Colors** keeps the reef's own colors or shows the whole picture in green, amber or white phosphor. **Character size** goes from 50% (finer detail on a large monitor) to 200% (fewer, bigger characters). `reef-render` takes `--theme` and `--char-size` to match.
- On battery the screen saver draws 15 frames per second and leaves the music off, then goes back to your settings once the PC is plugged in. `ASCIIREEF_BATTERY=1` saves power the same way on mains power, and `0` turns it off.
- Uninstalling clears the screen saver setting even when Screen Saver Settings saved it as a short path (`ASCIIR~1.SCR`), which it usually does. Before, Windows could be left pointing at the removed file. It does this for every signed-in user, not only the account that approved the uninstall, and it leaves alone an `AsciiReef.scr` you keep in another folder.
- A native ARM64 build, `AsciiReef-arm64.scr`, for Snapdragon and other ARM PCs, which ran the x64 file under emulation before. The installer picks the right one on its own.
- The demo GIF at the top of the README is 3.4 MB instead of 5.4 MB, and its finer dithering looks closer to the real thing.
- Every push to GitHub now checks formatting with `cargo fmt`, runs `cargo clippy` with warnings treated as errors and runs the unit tests on Windows.

## v1.0.0 - 2026-12-03

First release of ASCII Reef for Windows, based on ASCII Reef 1.0.1 for macOS by a0s.

- A native `.scr` screen saver for 64-bit Windows 10 and 11 with the clownfish, the anemone and the ambient music. The simulation is a Rust port, and a parity test checks it against the original Swift code frame by frame.
- One fish per monitor, a live picture in the Screen Saver Settings preview box, and the music, volume and status line options in a dark settings window. They're saved under `HKEY_CURRENT_USER\Software\AsciiReef`.
- An installer that puts `AsciiReef.scr` in System32 and opens Screen Saver Settings with it selected. Uninstalling also clears the screen saver setting when it pointed at ASCII Reef.
- Problems are logged to `%LOCALAPPDATA%\AsciiReef\AsciiReef.log`. `ASCIIREEF_DEBUG=1` logs more, and `ASCIIREEF_WARP=1` draws without the graphics card.
- `reef-render` writes frames as PNG, raw video or plain text.
- `tools\music\make-music.ps1` renders the music loop again on Windows.
