# Changelog

## Unreleased

- The live wallpaper can play the music too. Turn on **Play music on the wallpaper** in Settings, or **Music** in the wallpaper's tray menu. It's off by default and uses the screen saver's volume. The music keeps going behind maximized windows and fades out when a game or a video goes full screen. It also stays quiet on battery or while the wallpaper is paused. The screen saver's checkbox is now called **Play music in the screen saver**.
- The screen saver takes the Windows DLLs it needs from System32 only. Installed with a right-click and **Install**, it runs from wherever you saved it, usually Downloads, and it used to look in that folder first. A file there with the same name as one of those DLLs could have been loaded in its place. Control Flow Guard is on as well.
- The screen saver's music stops when the displays go to sleep. It used to keep playing to a dark screen, and an open audio stream stops Windows from putting the PC to sleep. At volume 0 the music doesn't start at all, in the screen saver or on the wallpaper.
- The live wallpaper stops drawing on a monitor that several windows hide between them, such as two snapped side by side. Before, it kept drawing there unless one window covered the whole monitor. It now rests once windows hide 95% or more of the desktop on that monitor (the taskbar doesn't count), the same point [Lively Wallpaper](https://github.com/rocksdanister/lively) uses.
- The Settings window follows Windows contrast themes. With one turned on, its text, background, controls and focus ring use that theme's colors instead of the window's own dark ones, and the title bar goes back to the standard one. A ring in those colors shows which control is under the mouse, and Done's ring gets thicker while you press it. If you change themes while it's open, it repaints in the new colors.
- Windows 11's Energy Saver now saves power the way battery does. While it's on, the screen saver and the wallpaper draw 15 frames per second and the music rests, and they go back to your settings when it's turned off. `ASCIIREEF_BATTERY=0` keeps your settings under Energy Saver too.
- The live wallpaper asks Windows to run it in EcoQoS, the low-power mode meant for background work. Windows can then keep it on the processor's efficient cores at an efficient clock speed for as long as it runs. The frame rate doesn't change, and the screen saver keeps full speed.
- **Pause the wallpaper on battery**, a new option in Settings and in the wallpaper's tray menu (**Pause on battery**). With it on, the wallpaper stops drawing while the PC runs on battery or Energy Saver is on, and picks up again within a second of plugging in. It's off by default, so the wallpaper keeps drawing at 15 frames per second on battery as before. `ASCIIREEF_BATTERY=0` turns it off along with the rest of battery saving.
- Every step of the **Character size** slider now changes the picture. It stops only at sizes that give a different number of characters on the monitor Settings opens on, so the arrow keys never land on a size that looks the same as the last one. Before, the lowest steps on a small screen all drew the same grid. A size saved by an earlier version still draws exactly as it did.
- The fish starts somewhere new each time, and in a different place on each monitor. It used to begin at the same spot beside the anemone. This follows ASCII Reef 1.3.0 for macOS by a0s.
- The status line ends with the frame rate you're really getting, measured every half second, such as `30 fps`. It shows when a PC can't keep up with the rate you picked.
- The whole picture moves one character every two minutes, going slowly round a small square from a different starting place each run, so the status line and the sea floor don't sit on the same pixels for hours. That spares OLED screens, which can keep a faint copy of anything left on them too long. The preview box stays still, and `reef-render --shift` draws frames the same way.
- The fish swims at every height now. It drops down among the anemone's arms and over the sand, and the anemone's arms bend out of its way and ease back over a couple of seconds instead of snapping straight. The sea fans lean after it as it passes. **Fish's lowest**, a new option in Settings, sets how far down it goes. At 100% it keeps to the upper water, as before. This follows ASCII Reef 1.0.4 for macOS by a0s.

## v1.1.0 - 2026-12-03

The reef can now run as a live wallpaper behind your desktop icons, and ARM PCs get a native build.

- A live wallpaper. `AsciiReef.exe /wallpaper`, or **ASCII Reef wallpaper** in the Start menu, draws the reef behind the desktop icons with a fish on every monitor. Its tray menu can pause it, open Settings, start it with Windows or quit. It never plays music. A monitor under a maximized or full-screen window stops drawing (a see-through overlay doesn't count). It also rests while the PC is locked, and while your session is in the background because you switched accounts or a Remote Desktop connection dropped. Settings changes show up right away, and it comes back on its own when Explorer restarts. Getting behind the icons follows Gerald Degeneve's [Draw Behind Desktop Icons in Windows 8+](https://www.codeproject.com/Articles/856020/Draw-Behind-Desktop-Icons-in-Windows-plus) and [Lively Wallpaper](https://github.com/rocksdanister/lively), and the dark tray menu uses the calls written up in [ysc3839/win32-darkmode](https://github.com/ysc3839/win32-darkmode).
- The installer also puts `AsciiReef.exe` in an `ASCII Reef` folder under Program Files for the wallpaper. Updating ASCII Reef closes a running wallpaper, waits until its file is free and starts the same program again afterwards, so Windows doesn't need a restart. If setup stops partway, the wallpaper still comes back. Uninstalling closes it too and removes its Start with Windows entry for every signed-in user. It's listed as **ASCII Reef** in Installed apps now, not **ASCII Reef screen saver**.
- The README opens by crediting a0s, who created the original ASCII Reef for macOS, with links to their profile and repo.
- A frame rate option in Settings. It's 30 frames per second as before, or 60 for smoother motion. The preview box stays at 30.
- Motion is steadier at either rate. Frames keep to a fixed schedule and each one moves the scene by a whole frame, so small timer delays no longer make it skip or hold a step now and then. A PC that can't keep up still moves the fish at its real speed.
- Two look options in Settings. **Colors** keeps the reef's own colors or shows the whole picture in green, amber or white phosphor. **Character size** goes from 50% (finer detail on a large monitor) to 200% (fewer, bigger characters). `reef-render` takes `--theme` and `--char-size` to match.
- On battery the screen saver draws 15 frames per second and leaves the music off, then goes back to your settings once the PC is plugged in. `ASCIIREEF_BATTERY=1` saves power the same way while plugged in, and `0` turns battery saving off.
- Uninstalling clears the screen saver setting even when Screen Saver Settings saved it as a short path (`ASCIIR~1.SCR`), which it usually does. Before, Windows could be left pointing at the removed file. It does this for every signed-in user, whoever approved the uninstall, and it leaves alone an `AsciiReef.scr` you keep in another folder.
- A native ARM64 build, `AsciiReef-arm64.scr`, for Snapdragon and other ARM PCs, which ran the x64 file under emulation before. The installer picks the right one on its own.
- The demo GIF at the top of the README is 3.4 MB instead of 5.4 MB, and its finer dithering looks closer to the real thing.
- The README screenshots are smaller. The reef shot went from 1.7 MB to 1.5 MB without a single pixel changing, and the Settings shot from 20 KB to 6 KB.
- Every push to GitHub now checks formatting with `cargo fmt`, runs `cargo clippy` with warnings treated as errors and runs the unit tests on Windows.
- Before a release is published, its installer now goes onto a real ARM64 Windows PC, which installs it, runs the screen saver and the wallpaper natively and uninstalls it again.

## v1.0.0 - 2026-12-03

First release of ASCII Reef for Windows, based on ASCII Reef 1.0.1 for macOS by a0s.

- A native `.scr` screen saver for 64-bit Windows 10 and 11 with the clownfish, the anemone and the ambient music. The simulation is a Rust port, and a parity test checks it against the original Swift code frame by frame.
- One fish per monitor, a live picture in the Screen Saver Settings preview box, and the music, volume and status line options in a dark settings window. They're saved under `HKEY_CURRENT_USER\Software\AsciiReef`.
- An installer that puts `AsciiReef.scr` in System32 and opens Screen Saver Settings with it selected. Uninstalling also clears the screen saver setting when it pointed at ASCII Reef.
- Problems are logged to `%LOCALAPPDATA%\AsciiReef\AsciiReef.log`. `ASCIIREEF_DEBUG=1` logs more, and `ASCIIREEF_WARP=1` draws without the graphics card.
- `reef-render` writes frames as PNG, raw video or plain text.
- `tools\music\make-music.ps1` renders the music loop again on Windows.
