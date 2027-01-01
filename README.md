<p align="center">
  <img src="docs/demo.gif" width="720"
       alt="A clownfish drawn in text characters swims over its anemone and turns to face the screen, under a drifting jellyfish, while a crab sits on the sand at the lower left">
</p>

# ASCII Reef

![Version 1.3.0](https://img.shields.io/badge/version-1.3.0-orange)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
![Windows 10/11, x64 and ARM64](https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64%2C%20ARM64)-0078D4)
[![CI](https://github.com/SysAdminDoc/ascii-reef/actions/workflows/ci.yml/badge.svg)](https://github.com/SysAdminDoc/ascii-reef/actions/workflows/ci.yml)

A Windows port of [ASCII Reef](https://github.com/a0s/ascii-reef), the macOS screen saver created by [a0s](https://github.com/a0s). A clownfish lives in a sea anemone, a crab picks its way over the sand and a moon jellyfish pulses past, all of it drawn in text characters, while a slow underwater ambient loop plays. In the aquarium the crab has a small sea-water tank to itself, with sea grass, a giant clam, a few stones and air bubbling up. The kelp forest has tall giant kelp, slanted sunbeams and drifting jellyfish, and the Surface looks up from the sea floor at the waves and the sun while manta rays glide overhead. The animals, the places, the way characters are picked and the music are all a0s's design.

Nothing in it is a video. The fish, the crab and the anemone are simulated every frame, drawn into a grid of character cells and put on screen with Direct3D 11, so the fish never swims the same way twice. Now and then it comes right up to the glass, looks at you for a few seconds and swims back. With several monitors, each one gets its own fish, or they can share one reef across all of them.

<p align="center">
  <img src="docs/screenshot.png" width="820" alt="The clownfish facing out from among the anemone's arms, a jellyfish just above it, light slanting down at the upper right and red sea fans at both edges">
</p>

## Install

Download `AsciiReef-Setup-1.3.0.exe` from the [latest release](https://github.com/SysAdminDoc/ascii-reef/releases/latest) and run it. It copies `AsciiReef.scr` into `C:\Windows\System32`, where Windows looks for screen savers, and opens Screen Saver Settings with ASCII Reef already picked. It also puts `AsciiReef.exe` in `C:\Program Files\ASCII Reef` for the [live wallpaper](#live-wallpaper), with an **ASCII Reef wallpaper** shortcut in the Start menu. The installer isn't signed, so SmartScreen may stop it the first time. Click **More info**, then **Run anyway**.

Smart App Control is stricter. When it's on, Windows may block the unsigned installer outright, with no **Run anyway** to click. To see whether it's on, open **Windows Security → App & browser control → Smart App Control settings**. Then you can wait for a signed release, or turn Smart App Control off. Turning it off lowers the protection for the whole PC, so if you count on it, wait.

You can skip the installer, too. Download `AsciiReef.scr` from the same release (`AsciiReef-arm64.scr` on a Snapdragon or other ARM PC), right-click it and choose **Install**.

It needs 64-bit Windows 10 or 11 on an Intel, AMD or ARM processor. The installer picks the native build for your PC. To remove it, uninstall **ASCII Reef** in **Settings → Apps → Installed apps**. If it was your screen saver, Windows goes back to having none. A running wallpaper closes, and it won't start with Windows anymore.

## Turn it on

Open **Settings → Personalization → Lock screen** and click **Screen saver**. Pick **ASCII Reef**, set the wait time and click **OK**. **Preview** shows it full screen right away. Moving the mouse or pressing a key ends it.

## Options

**Settings...** in that window has these options. Rest the mouse on one, or Tab to it, and a short tip says what it does. On a grayed-out row the tip also says what turns it on. The ones down the left go for the whole saver:

- **Play music in the screen saver.** On by default. It stops once the displays go to sleep, so it won't keep the PC awake. The small preview box never plays it.
- **Play music on the wallpaper.** Off by default. See [Live wallpaper](#live-wallpaper).
- **Quiet while other apps play sound.** On by default, and grayed out while **Play music on the wallpaper** is off. See [Live wallpaper](#live-wallpaper).
- **Volume.** One level for both. At 0 the music doesn't start at all.
- **Show the status line.** Off by default. The top left corner shows how many characters are on screen and the frame rate you're getting, for example `chars 3995   30 fps`.
- **Show the time.** Off by default. A clock in the top right corner of the screen saver and the wallpaper, in the time format set in Windows (12 or 24 hour, with or without a leading zero). AM and PM marks in another script, such as Korean or Chinese, show as AM and PM. It keeps time on a paused wallpaper too. Like the status line, it's left out of the preview box and of windows too small for it. On the wallpaper, both move clear of a taskbar you've put at the top or on a side.
- **Pause the wallpaper on battery.** Off by default. See [Live wallpaper](#live-wallpaper).
- **OLED drift.** Off by default. Set it anywhere from 0.5 to 10 characters and the view glides slowly back and forth over the scene by up to that much either way, so the bright parts of the picture keep moving on an OLED screen. It comes on top of the one-character shift every two minutes described below. On an OLED screen, also let Windows turn the screen off after a while in its power settings. ASCII Reef never keeps the screen on, and many OLED panels run their pixel refresh while they're off.
- **Frame rate.** 30 frames per second by default, or 60 for smoother motion at the cost of more power. The fish moves at the same speed either way. The preview box stays at 30.
- **Colors.** The reef's own colors, or the whole picture in one phosphor color (green, amber or white) like an old terminal.
- **Character size.** At 100% a landscape screen gets about 60 rows of text, whatever its resolution. Go up to 200% for fewer, bigger characters, or down to 50% for finer detail on a large monitor. The slider only stops at sizes that change the picture on the monitor Settings opens on, so every step gives you a different number of characters. That means fewer stops on a small screen, where characters never get narrower than 4 pixels.
- **Scene.** What the screen saver and the wallpaper show: **Reef**, **Aquarium**, **Forest**, **Surface** or **Random**, the default. Random picks one of the four for each monitor every time the screen saver or the wallpaper starts, so one screen can have the reef while the next has the kelp forest. Each monitor keeps its scene until the next start. A wallpaper left running for days can switch scenes by itself: set `SceneEvery` (a DWORD, in minutes, up to 360) under `HKEY_CURRENT_USER\Software\AsciiReef`, and after that long on screen each monitor moves on to one of the other three. Time the wallpaper spends paused doesn't count.
- **One reef across all monitors.** Off by default. With two or more monitors, the screen saver and the wallpaper draw one scene as wide as all of them together instead of one on each, so a fish that swims off one screen comes in on the next at the same height. Characters are the same size on every monitor, the size the main monitor gets, even when the others use another display scale. Random picks one scene for the lot. Gaps in the layout, like a smaller monitor beside a bigger one, are part of the water too, so a fish can swim out of sight there for a moment. To make the picture line up across the monitors' frames, set `SpanGap` (a DWORD, in pixels, up to 400) under `HKEY_CURRENT_USER\Software\AsciiReef` to about how wide two bezels are. The reef then grows by that much at every seam, and a fish takes a moment to cross from one screen to the next.

Each scene keeps its own settings. **Options for** picks the scene you're editing and shows it in the live preview. Picking a specific scene under **Scene** also opens its options. Scroll the list below the tabs with the wheel or drag the thin bar on its right.

**Surface view** comes first when you pick the Surface.

- **Tilt** sets the camera angle. At 0° you look straight up. **Sun side** moves the sun left or right, and **Sun height** moves it ahead of or behind the camera. Both sun angles move in tenths of a degree.
- **Waves** sets how rough the water is. **Style** draws the waves as **Outlines**, **Crests**, **Halftones** or **Whitecaps**.
- **Hue** shifts the water from turquoise toward violet. **Vividness** changes how strong the colors are. **Brightness** adjusts the light on the water and the sun.

The animal controls follow. Hide an animal and its settings gray out. With two or more of the same kind, you can use the spread below each slider to vary that setting by up to 50% either way. At 0% they all share the same setting.

- **Show the fish** starts on for the reef. **How many** lets you keep one to nine clownfish.
- **Fish's lowest** sets how far down the fish swim. At 0% they swim among the anemone's arms and over the sand. At 100% they stay near the top of their range. This slider and **Lowest spread** are active only on the reef.
- **Fish size** goes from -95% to +200% in steps of 5% with the mouse. The mark under the slider shows the usual size, and the slider reads **Usual** there. **Size spread** makes some fish bigger and others smaller.
- **Show the crab** starts on for the reef and the aquarium. Crabs need a floor to walk on, so their controls appear only in those two scenes. **Crabs** sets the count from one to nine.
- **Crab's legs** defaults to **Strokes**. Pick **Outlined** for legs drawn like the claws. **Crab size** and **Crab spread** work like the fish size controls.
- **Show jellyfish** starts on for the reef and the kelp forest. **Jellyfish** sets the count from one to nine. The reef starts with one and the forest with three. Use **Jellyfish size** and **Jellyfish spread** to change their sizes.
- **Tentacles** sets the length of the tentacles around the bell. **Mouth arms** sets the size of the four frilled arms underneath. Turn up **Weight** and the jellyfish sinks sooner between beats. Use **Tentacle spread**, **Arm spread** or **Weight spread** to vary each setting across the group.
- **Show manta rays** starts on at the Surface, where three glide overhead. **Manta rays** sets the count from one to five. Pick **Black** or **Chevron** under **Manta colors**. **Manta size** and **Manta spread** set their sizes.
- **Pace** changes how fast the rays swim. **Somersaults** sets how often they loop while feeding. At -100% they never loop. **Pace spread** and **Somersault spread** let each ray swim and loop a little differently.

**Usual sizes** sets every size and amount for that scene's animals back to the usual and every spread to 0. Their counts, the fish's lowest level and the scenery stay as you set them.

**Scenery** comes last. Uncheck a piece to leave it out. The reef has the anemone and its mound, plus red sea fans. The aquarium has stones, sea grass and a clam. In the forest you can hide the kelp.

<p align="center">
  <img src="docs/settings.png" width="820" alt="ASCII Reef settings in three columns. On the left, music in the screen saver on and on the wallpaper off, Quiet while other apps play sound grayed out and indented under it, volume at 60 percent, the status line, the time and pausing on battery off, OLED drift off, 30 fps, Reef colors, character size 100 percent, the Random scene and one reef across all monitors off. In the middle, a scrolling list of the reef's options: one fish at 0 percent lowest and Usual size with both spreads grayed out, one crab with Strokes legs at Usual size, and one jellyfish. On the right, the live reef scene, 214 by 60 characters on this monitor, with Restart scene and Done below it">
</p>

The scene runs live beside the options, shaped like the monitor the window is on and with the same number of characters it gets there. Every option shows in it as you change it, apart from the music. It keeps moving while you drag the window around. **Restart scene** under it draws a new reef to try your settings on, and changes none of them. It stops drawing while the window is minimized or sits on another virtual desktop, and while other windows cover nearly all of it. On a small screen the whole window is drawn smaller. A screen too narrow for both (under 80% of the size) gets just the options, as long as that draws them at least a tenth bigger. A short one keeps the scene, since leaving it out wouldn't make the options any bigger.

The window follows **Text size** in Windows (Settings, Accessibility), up to 225%, even while it's open. When the larger controls no longer fit, the preview goes first. On a narrower screen all the scene options move below the shared settings, and only the window scrolls. If the window is taller than the screen, use the wheel or the bar at the far right to scroll it. When the scene options sit beside the shared settings, the wheel over them scrolls their list first, and at either end it scrolls the window. Tab and the arrow keys keep the focused option in view.

They're saved for your user account under `HKEY_CURRENT_USER\Software\AsciiReef` and apply the next time the screen saver starts. The live wallpaper picks them up right away. The window works from the keyboard as well (Tab, the arrow keys, Space, Enter and Escape). Screen readers such as Narrator get every option too, with its name and setting, and can change it. With a Windows contrast theme on, the window uses that theme's colors.

On a laptop running on battery, ASCII Reef draws 15 frames per second and leaves the music off, whatever the settings say. Both come back when you plug it in. Windows 11's Energy Saver does the same while it's on, plugged in or not. The live wallpaper can also stop drawing altogether at those times (see below). The environment variable `ASCIIREEF_BATTERY=1` saves power the same way on mains power. With `0`, ASCII Reef runs as if it were always plugged in: your frame rate and music stay as set on battery and under Energy Saver, and the wallpaper never pauses for them.

Every two minutes the whole picture, status line and clock included, moves one character up, down or sideways, slowly going round a small square. Each run starts at a random place on it, and time with the displays off or the wallpaper paused doesn't count. Nothing then sits on the same pixels for hours, which is what leaves a lasting mark on an OLED screen. The preview box stays still.

## Live wallpaper

The reef can also sit on your desktop, behind the icons, with a fish on every monitor. Open **ASCII Reef wallpaper** from the Start menu or run `AsciiReef.exe /wallpaper`. A monitor stops drawing while a maximized or full-screen window is on it, or while windows hide at least 95% of it between them (two snapped side by side, say). It starts again once you can see it. The whole wallpaper rests while the PC is locked, and also while your session is in the background (you switched to another account, or a Remote Desktop connection dropped). While you're connected to the PC over Remote Desktop, it holds a still picture, clock included, so the connection doesn't have to carry a moving desktop. It starts again when you're back at the PC itself.

The wallpaper is quiet until you turn on **Play music on the wallpaper** in Settings or **Music** in its tray menu. Then the screen saver's music plays at the same volume and keeps going behind your windows, maximized ones included. It fades out when a game or a video goes full screen, and stays off while the wallpaper is paused or the displays are asleep.

It also makes way for other sound. When another app starts playing something on your default speakers or on the device Windows uses for calls (often a headset), like a video in your browser or a call, the music fades out within a second or two and comes back about three seconds after that app goes quiet. Once the music is playing, a sound shorter than half a second (most chat pings) doesn't stop it. If the sound keeps starting again as soon as the music is back, the music waits longer each time, up to half a minute. Apps that keep a stream open on silence don't count, and neither do Windows' notification sounds or ASCII Reef itself. Mixer apps that play everything back out of your headset or speakers, the music included, are left out too: Voicemeeter, SteelSeries Sonar and Elgato Wave Link. Untick **Quiet while other apps play sound** in Settings to keep the music going over them.

On battery the wallpaper draws 15 frames per second, like the screen saver. Turn on **Pause the wallpaper on battery** in Settings, or **Pause on battery** in its tray menu, and it holds a still picture instead until you plug the PC back in. It does the same while Energy Saver is on.

On a desktop with an Intel Core Ultra 9 285 and a GeForce RTX 4070 SUPER, the 1.3.0 wallpaper took about 24% of one processor core at 30 fps and about 48% at 60 fps, drawing Random scenes on three monitors (one 3440x1440 and two 1920x1080). Paused, it took 0.05%. Memory held at 55 MB of working set and 63 MB of private bytes. That was measured on January 1, 2027. To check your own PC, add the **CPU time** column on Task Manager's **Details** tab and see how much `AsciiReef.exe` adds in a minute.

Right-click its tray icon for these:

- **Pause** freezes the picture where it is. Changes you make in Settings still show on it.
- **Music** turns the wallpaper's music on or off.
- **Pause on battery** holds the picture still while the PC runs on battery or Energy Saver is on.
- **Start with Windows** brings it back each time you sign in. You can also turn that off on Task Manager's **Startup apps** page. It's grayed out when the wallpaper runs from `AsciiReef.scr`, because Windows always starts a `.scr` file as a screen saver and drops anything after its name.
- **Settings...** opens the same settings as the screen saver.
- **Quit**.

If Explorer restarts, the wallpaper waits for the new desktop and carries on.

## How it works

Everything is drawn into a small depth-buffered rasterizer whose pixels are text cells. A 1080p monitor gets a grid of 214 by 60 characters at the usual size.

Characters are picked the way you'd pick them by hand. A filled surface takes a glyph from a light-to-heavy ramp, `-=+#@&%8BQ$` on the fish, `:=+x#%@` on the crab and `.:;io08` on the anemone. Anything thin, such as a fin ray or the outline of an arm, takes the stroke that runs in its direction (`|`, `/`, `\` or `-`).

| File | What's in it |
| --- | --- |
| `src/cellbuffer.rs` | The rasterizer. It fills triangles, draws strokes and finds the rim of each shape. |
| `src/creature.rs`, `src/troupe.rs` | Each animal gets its own random numbers. Each species shares settings for how many to show and how much their sizes vary. |
| `src/room.rs`, `src/scene.rs` | Where the animals can go, how they push past each other and how stirred sand settles again. |
| `src/pen.rs`, `src/light.rs` | How the animals draw each body part and cast shadows on the floor. |
| `src/fish.rs` | The clownfish. Where it wants to go, how each tail beat pushes it, the bending body, the face and the fins, which are drawn as single rays. |
| `src/crab.rs` | The crab. Its errands, the legs that step a few at a time and the claws that dig, pick and snap. |
| `src/jellyfish.rs`, `src/manta.rs` | How the jellyfish pushes water with its bell and how each wingbeat moves the manta. |
| `src/seabed.rs` | The sea floor: low dunes, the rise the anemone sits on and the dents the crab leaves, which fill in again. |
| `src/anemone.rs` | The anemone. Each arm is a chain of points that sways in the surge, moves out of the way of the fish and the crab and slowly eases back. |
| `src/forest.rs`, `src/kelp.rs`, `src/surface.rs` | The kelp forest and the view up through the waves. |
| `src/reef.rs` | The reef. The anemone on its rise in the sand, the sea fans beside it, light shafts, drifting specks and bubbles. |
| `src/aquarium.rs` | The aquarium, a small sea-water tank seen through its front glass. Sand banked up to the back, a few stones, a lamp over the water and air bubbling up from between the stones. |
| `src/weed.rs`, `src/clam.rs` | The tank's sea grass, whose blades sway and give way to whoever pushes through, and its giant clam, which shuts when something comes close and lets out a few bubbles as it does. |
| `src/gpu.rs`, `src/shader.hlsl` | One full-screen Direct3D 11 pass that looks each pixel up in a DirectWrite glyph atlas (`src/atlas.rs`) and adds a soft glow. A phosphor color is applied there too. |
| `src/saver.rs` | The screen saver itself: every monitor, the preview box, and the frame loop. |
| `src/wallpaper.rs` | The live wallpaper. It finds the window behind the desktop icons, runs the tray icon and Start with Windows, and notices covered monitors. |
| `src/config.rs` | The settings window. |
| `src/preview.rs` | The live reef in the settings window, in a child window with its own swap chain. |

A frame of the simulation takes about 1.5 ms of CPU. At the 50% character size there are up to four times as many cells, and it takes about 3 ms.

## The music

`assets/ambient.m4a` isn't a recording. `tools/music/main.swift` generates it from slow pads in D minor over a low drone, filtered noise for the water, a few glassy notes, bubbles, and a distant call now and then, all in a large reverb. The loop is 192 seconds long and periodic, so it repeats without a seam.

`tools\music\make-music.ps1` renders it again (it needs [Swift for Windows](https://www.swift.org/install/windows/) and ffmpeg). Change the seed or the chords in the source for a different piece, then rebuild the screen saver, which carries the loop inside it.

## Privacy

ASCII Reef doesn't connect to the internet and sends no telemetry. There's no networking code in it, and `build.ps1` refuses a build where either `.scr` links to one of Windows' networking libraries. Crash reports are left to Windows Error Reporting and whatever it's set to on your PC. Your settings live in `HKEY_CURRENT_USER\Software\AsciiReef` and the log in `%LOCALAPPDATA%\AsciiReef`. Uninstalling removes both.

Found a security problem? Use **Report a vulnerability** on the repo's Security tab, which keeps the report private until it's fixed.

## Build

You need Rust with the MSVC toolchain (the default from [rustup](https://rustup.rs), which also asks for the Visual Studio C++ Build Tools). The ARM64 build needs `rustup target add aarch64-pc-windows-msvc` and the MSVC ARM64 build tools, which the Visual Studio Installer lists under Individual components. The installer needs [Inno Setup 7](https://jrsoftware.org/isinfo.php) as well (6 still works).

```powershell
.\build.ps1
```

That leaves `AsciiReef.scr` (x64), `AsciiReef-arm64.scr` and `AsciiReef-Setup-1.3.0.exe` in `dist`. Add `-NoInstaller` to stop after the `.scr` files.

| Command | Result |
| --- | --- |
| `target\release\AsciiReef.exe /s` | full screen, the way Windows starts it |
| `target\release\AsciiReef.exe /w` | in an ordinary window |
| `target\release\AsciiReef.exe /c` | the settings window |
| `target\release\AsciiReef.exe /wallpaper` | the live wallpaper |
| `cargo run --release --bin reef-render -- --out frame.png` | one frame as a PNG. `--text` prints it as text, and `--video start,seconds,fps` streams raw frames for ffmpeg. `--theme green`, `--char-size 150`, `--lowest 0.5`, `--no-fish`, `--fish 3`, `--fish-size 0.5`, `--spread 0.3`, `--no-crab`, `--crab-size -0.4`, `--outlined` and `--scene aquarium` match the options, and `--shift` moves the picture as a screen saver run that started in the middle would have by then |
| `cargo test` | the unit tests |
| `cargo run --release --no-default-features --example dump -- keys forest` | lists the forest's option names and defaults. Replace `keys forest` with `120x40 2 7 1,6 forest jellyCount=5` to print two frames |
| `parity\run.ps1` | compares animal motion, frame text and buffer hashes with the Swift 1.9.0 simulation across all four scenes (needs Swift for Windows) |

Every push runs `cargo fmt --check`, `cargo clippy` and `cargo test` on GitHub, and builds once more with the oldest Rust it supports (`rust-version` in `Cargo.toml`, 1.87 now). The parity check needs Swift, so it only runs locally.

The scenes and the animals follow [upstream](https://github.com/a0s/ascii-reef) frame for frame. A new scene or a change to how things move lands there first and comes here as a port, with a case in `parity\run.ps1` showing it matches. Changes to the Windows side (Settings, the wallpaper, the installer) can come straight here. For a bug, the issue form asks for what helps most: the Windows build, x64 or ARM64, and the log.

## If something goes wrong

If the installer won't start and Windows offers no **Run anyway**, Smart App Control is probably on. [Install](#install) says how to check and what you can do.

If Microsoft Defender removes or blocks the download, compare it with `SHA256SUMS` on the release page first (`Get-FileHash .\AsciiReef-Setup-*.exe` in PowerShell prints the hash). When they match, you have the file from the release, and you can report it as a false positive on [Microsoft's file submission page](https://www.microsoft.com/en-us/wdsi/filesubmission).

If the saver never starts on its own on a work PC, a policy may turn screen savers on without setting how long to wait. Windows then has no timeout and [never starts any screen saver](https://learn.microsoft.com/en-us/troubleshoot/windows-client/group-policy/group-policy-screensaver-setting-not-work). Whoever manages the PC can set the **Screen saver timeout** policy (User Configuration, Administrative Templates, Control Panel, Personalization) or a `ScreenSaveTimeOut` text value in seconds, such as `600`, under `HKEY_CURRENT_USER\Control Panel\Desktop`.

ASCII Reef writes problems to `%LOCALAPPDATA%\AsciiReef\AsciiReef.log`. Set the environment variable `ASCIIREEF_DEBUG=1` and it logs a lot more. `ASCIIREEF_WARP=1` draws with Windows' software renderer instead of the graphics card, which helps tell a driver problem from a bug. The music needs Media Foundation, so Windows N editions without the Media Feature Pack run without sound.

## Credits

ASCII Reef was created by [a0s](https://github.com/a0s) as a macOS screen saver ([a0s/ascii-reef](https://github.com/a0s/ascii-reef), MIT licensed). This project ports it to Windows, all four scenes. [Ahmet Görkem Yavuz](https://github.com/ahmtgrkem) ported a0s's 1.5.0 to 1.9.0 (the jellyfish, the kelp forest, the manta rays, the Surface and the options that came with them). The look follows the ASCII aquarium clips posted by @ascii.lab.

The live wallpaper gets behind the desktop icons the way Gerald Degeneve described in [Draw Behind Desktop Icons in Windows 8+](https://www.codeproject.com/Articles/856020/Draw-Behind-Desktop-Icons-in-Windows-plus) and the way [Lively Wallpaper](https://github.com/rocksdanister/lively) does it on Windows 11 24H2. Its dark tray menu uses the uxtheme calls written up in [ysc3839/win32-darkmode](https://github.com/ysc3839/win32-darkmode). Screen readers reach the Settings window through [AccessKit](https://github.com/AccessKit/accesskit).

## License

[MIT](LICENSE)
