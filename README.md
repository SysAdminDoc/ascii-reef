<p align="center">
  <img src="docs/demo.gif" width="820"
       alt="A clownfish drawn in text characters swims up to the screen, looks out and turns back to its anemone">
</p>

# ASCII Reef

![Version 1.0.1](https://img.shields.io/badge/version-1.0.1-orange)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
![macOS 13+](https://img.shields.io/badge/macOS-13%2B-blue)
![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4)

A macOS screen saver. A clownfish lives in a sea anemone, and all of it is drawn
in text characters. A slow underwater ambient loop plays along.

```sh
brew install --cask a0s/ascii-reef/ascii-reef
```

Then turn it on. See [Turn it on](#turn-it-on) for the steps with pictures.

This fork adds a native Windows version of the same screen saver. It's all in [Windows](#windows) below.

There is no video inside. The fish and the anemone are simulated on every frame,
drawn into a grid of character cells and put on screen with Metal, so the fish
never swims the same way twice. Sometimes it comes right up to the glass, looks
at you for a few seconds and goes back. With several displays, each one gets its
own fish.

<p align="center">
  <img src="docs/screenshot.png" width="820" alt="The fish close to the screen, side on, in front of the anemone">
</p>

## Install

**Homebrew**

```sh
brew install --cask a0s/ascii-reef/ascii-reef
```

**Disk image.** Download `AsciiReef.dmg` from the
[latest release](https://github.com/a0s/ascii-reef/releases/latest) and open it.
Double-click **AsciiReef** in the window that appears: macOS installs it and
opens the Screen Saver settings with it selected. You can also drag it onto the
**Screen Savers** folder next to it, which installs it for every user on the Mac
and asks for your password.

The saver and the disk image are signed with a Developer ID and notarized by
Apple, so macOS opens them without warnings.

**From source.** You need the Xcode Command Line Tools
(`xcode-select --install`). Full Xcode is not required.

```sh
git clone https://github.com/a0s/ascii-reef.git
cd ascii-reef
make install
```

`make run` opens the saver in a window if you want a look before installing.

It needs macOS 13 or later and runs on Apple silicon and Intel.

To remove it: `brew uninstall --cask ascii-reef`, or delete
`~/Library/Screen Savers/AsciiReef.saver`.

## Turn it on

On macOS 14 and later the screen saver lives inside the wallpaper settings.

1. Open **System Settings → Wallpaper** and click **Screen Saver…** under the
   wallpaper preview.

   <img src="docs/settings-wallpaper.png" width="400"
        alt="Wallpaper settings with the Screen Saver button under the preview">

2. Next to **Use Screen Saver** choose **Custom**.
3. Scroll the list all the way down to **Other**. **ASCII Reef** is usually the
   last one there. Click it, then **Done**.

   <img src="docs/settings-screensaver.png" width="480"
        alt="Screen saver settings: Custom selected and ASCII Reef picked in the Other row">

On macOS 13 it is **System Settings → Screen Saver**, then **Other** at the
bottom of the list.

To see it right away without waiting: `open -a ScreenSaverEngine`.

## Options

The **Options…** button in System Settings has three controls:

- **Play ambient music.** On by default. The small preview in System Settings
  stays silent either way.
- **Volume.**
- **Show the status line.** That is the `tail 1.3 Hz  speed 0.46  chars 3995`
  readout in the top left corner.

## How it works

Everything is drawn into a small depth-buffered rasterizer whose pixels are text
cells. A 14-inch MacBook gets a grid of about 190 by 62 characters.

Characters are chosen the way you would choose them by hand. A filled surface
takes a glyph from a ramp that goes from light to heavy: `-=+#@&%8BQ$` on the
fish, `.:;io08` on the anemone. Anything thin, such as a fin ray or the outline
of an arm, takes the stroke that runs in its direction: `|`, `/`, `\` or `-`.

| File | What is in it |
| --- | --- |
| `Sources/AsciiReef/CellBuffer.swift` | The rasterizer: triangles, strokes, and the pass that finds the rim of each shape. |
| `Sources/AsciiReef/Fish.swift` | The clownfish: where it wants to go, how the tail beat pushes it, the bending body, the face, and fins made of single rays. |
| `Sources/AsciiReef/Anemone.swift` | The anemone. Each arm is a chain of points that sways in the surge, springs back and moves out of the fish's way. |
| `Sources/AsciiReef/Scene.swift` | Light shafts, sand, drifting specks, bubbles and sea fans, plus the step that turns shaded cells into characters. |
| `Sources/AsciiReef/Renderer.swift` | One full-screen Metal pass that looks each pixel up in a glyph atlas and adds a soft glow. |
| `Sources/AsciiReef/AsciiReefView.swift` | The `ScreenSaverView`. |

A frame costs about 2 ms of CPU on an M-series Mac. The saver runs at 30 frames
per second.

## The music

`Resources/ambient.m4a` is not a recording. `Tools/music/main.swift` generates
it: slow pads in D minor over a low drone, filtered noise for the water, a few
glassy notes, bubbles, and a distant call now and then, all in a large reverb.
The loop is 192 seconds long and periodic, so it repeats without a seam.

`make music` renders it again. Change the seed or the chords in the source to
get a different piece.

## Make targets

| Target | Result |
| --- | --- |
| `make` | `build/AsciiReef.saver`, universal (arm64 and x86_64) |
| `make install` | builds it and copies it to `~/Library/Screen Savers` |
| `make run` | opens the saver in a window, with sound |
| `make check` | loads the bundle and draws 30 frames without showing anything |
| `make frame` | renders one frame to `build/frame.png` |
| `make promo` | renders 16:9 and 9:16 preview clips with sound into `promo/` (needs ffmpeg) |
| `make music` | regenerates the ambient loop |
| `make thumbnail` | regenerates the thumbnail shown in System Settings |
| `make zip` | `build/AsciiReef.saver.zip` |
| `make notarize SIGN_ID=…` | signs with a Developer ID, notarizes and staples |
| `make dmg` | `build/AsciiReef.dmg`, signed and notarized as well when `SIGN_ID` is set |

`build/reef-render --text` prints a frame as plain text.

## Windows

The [windows](windows/) folder has a Windows version, an ordinary `.scr` screen saver for 64-bit Windows 10 and 11. It's a Rust port of the Swift simulation, with a parity test that checks both draw the same frames. Direct3D 11 draws it and Media Foundation plays the same music loop. Every monitor gets its own fish.

### Install on Windows

Build it first (see [Build on Windows](#build-on-windows)), then run `windows\dist\AsciiReef-Setup-1.0.1.exe`. The installer copies `AsciiReef.scr` into `C:\Windows\System32`, where Windows looks for screen savers, and opens Screen Saver Settings with ASCII Reef already picked. It isn't signed, so SmartScreen may stop it the first time. Click **More info**, then **Run anyway**.

You can skip the installer, too. Right-click `windows\dist\AsciiReef.scr` and choose **Install**.

To remove it, uninstall **ASCII Reef screen saver** in **Settings → Apps → Installed apps**. If it was your screen saver, Windows goes back to having none.

### Turn it on in Windows

Open **Settings → Personalization → Lock screen** and click **Screen saver**. In the window that opens, pick **ASCII Reef**, set the wait time and click **OK**. **Preview** shows it full screen right away. Moving the mouse or pressing a key ends it.

### Options in Windows

**Settings...** in that window has the same three options as the Mac version. They're saved for your user account under `HKEY_CURRENT_USER\Software\AsciiReef` and apply the next time the screen saver starts. The window works from the keyboard as well (Tab, the arrow keys, Space, Enter and Escape). As on the Mac, the small preview never plays music.

<p align="center">
  <img src="docs/windows-settings.png" width="380" alt="ASCII Reef settings on Windows: Play ambient music on, volume at 60 percent, Show the status line on, and a Done button">
</p>

### Build on Windows

You need Rust with the MSVC toolchain (the default from [rustup](https://rustup.rs), which also asks for the Visual Studio C++ Build Tools). The installer needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) as well.

```powershell
cd windows
.\build.ps1
```

That leaves `AsciiReef.scr` and `AsciiReef-Setup-1.0.1.exe` in `windows\dist`. Add `-NoInstaller` to stop after the `.scr`.

To try a build without installing it, run these from the `windows` folder:

| Command | Result |
| --- | --- |
| `target\release\AsciiReef.exe /s` | full screen, the way Windows starts it |
| `target\release\AsciiReef.exe /w` | in an ordinary window |
| `target\release\AsciiReef.exe /c` | the settings window |
| `cargo run --release --bin reef-render -- --out frame.png` | one frame as a PNG; `--text` prints it as text instead |
| `cargo test` | the unit tests |
| `parity\run.ps1` | compares the port with the Swift original frame by frame (needs [Swift for Windows](https://www.swift.org/install/windows/)) |

### If something goes wrong on Windows

ASCII Reef writes problems to `%LOCALAPPDATA%\AsciiReef\AsciiReef.log`. Set the environment variable `ASCIIREEF_DEBUG=1` and it logs a lot more. `ASCIIREEF_WARP=1` draws with Windows' software renderer instead of the graphics card, which helps tell a driver problem from a bug. The music needs Media Foundation, so Windows N editions without the Media Feature Pack run without sound.

## Credits

The look follows the ASCII aquarium clips posted by @ascii.lab. The code and the
music here are written from scratch. The Windows port is by SysAdminDoc.

## License

[MIT](LICENSE)
