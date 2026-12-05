# Roadmap

## Research-Driven Additions

### P1

- [ ] P1 — Load the screen saver's DLLs from System32 only
  Why: Right-click Install on the loose `.scr` runs it from wherever it was saved, usually Downloads, and Windows checks that folder first for seven of its DLLs every time the screen saver starts.
  Evidence: dumpbin on the v1.1.0 build shows Dependent Load Flag 0 and static imports of wtsapi32, dwmapi, d2d1, dwrite, d3d11, d3dcompiler_47 and comctl32, none of them KnownDLLs. Microsoft's `/DEPENDENTLOADFLAG` reference. The runtime loads already search System32 only (uxtheme in `src/wallpaper.rs`, mfplat in `src/music.rs`).
  Touches: `.cargo/config.toml` (add `-C link-arg=/DEPENDENTLOADFLAG:0x800` and `-C control-flow-guard` for both MSVC targets), `build.ps1` if it passes its own flags.
  Acceptance: `dumpbin /loadconfig` on the x64 and ARM64 `.scr` and `.exe` shows Dependent Load Flag 0x800 and CFG. Process Monitor shows the loader never probing the `.scr`'s own folder for those seven DLLs. `/s`, `/p`, `/c` and `/wallpaper` all still start.
  Complexity: S

- [ ] P1 — Stop the screen saver's music when the displays turn off, and open no stream at Volume 0
  Why: Music is on by default and keeps playing after the displays turn off, and Windows won't idle sleep while an audio stream is open, so a PC using ASCII Reef as its screen saver may never go to sleep.
  Evidence: `src/saver.rs:1050` skips drawing while the displays are off but leaves `app.music` playing. `src/saver.rs:905` wants music at Volume 0 too. Lively's Common Problems wiki and Microsoft Q&A 3810638 (an open audio stream blocks sleep). Aerial #164 and Lively #2751 had the same kind of bug.
  Touches: `src/saver.rs` (run the screen saver's music through `music_rest` the way the wallpaper's is, plus a Volume 0 reason), `src/music.rs`. Microsoft's power setting GUID docs point apps at `GUID_SESSION_DISPLAY_STATUS` rather than `GUID_CONSOLE_DISPLAY_STATE` (`src/saver.rs:157`), so switch while in there.
  Acceptance: with `/s` running and the displays off, `powercfg /requests` lists no audio request and the log says the music is resting. At Volume 0 `Music::start` is never called. Unit tests cover the new `music_rest` cases.
  Complexity: S

- [ ] P1 — Expose the Settings window to screen readers
  Why: Settings is the only place to change anything, and its Direct2D widgets give Narrator and NVDA nothing to read or operate.
  Evidence: `src/config.rs` doesn't answer `WM_GETOBJECT`. Microsoft's guide to server-side UI Automation providers. `accesskit_windows` 0.35.2 targets `windows ^0.62`, the version this crate uses, and needs Rust 1.87.
  Touches: `src/config.rs` (an AccessKit tree for each checkbox, the volume and size sliders, the frame rate and color choices and Done, with focus and value change events), `Cargo.toml` (`accesskit`, `accesskit_windows`, `rust-version = "1.87"`), the README's build section.
  Acceptance: Narrator reads every control's name, state and value in `/c`. Tab and the arrow keys move focus as they do today, and a value changed from the keyboard is announced. Accessibility Insights FastPass on the window reports no failures.
  Complexity: L

### P2

- [ ] P2 — Fade the wallpaper's music without blocking its window thread
  Why: `Music::fade_out` sleeps for 0.4 s on the thread that owns a child window of Progman, so Explorer waits on the wallpaper whenever it sends that window a message during a fade.
  Evidence: `src/music.rs:238`, called from `wallpaper_music` (`src/saver.rs:757`) whenever something goes full screen, the session locks or the power source changes. Lively #3080 (Explorer hangs while Lively is running).
  Touches: `src/music.rs` (a fade state that `tick` steps down and that ends the engine at 0), `src/saver.rs` (`wallpaper_music` keeps the fading player until it's done). The screen saver's exit fade can stay blocking, since its windows are already hidden.
  Acceptance: a game going full screen while the wallpaper plays music still fades it over about 0.4 s, and the wallpaper thread never goes longer than one frame without pumping messages during the fade (a unit test on the fade state, plus the log).
  Complexity: S

- [ ] P2 — Count snapped windows that together cover a monitor
  Why: The wallpaper only rests under a single window that covers a monitor or is maximized on it, so two windows snapped side by side keep it drawing where nobody can see it.
  Evidence: `src/wallpaper.rs:400-416` checks one window at a time. Lively's Performance wiki pauses at 95% coverage using a grid of tiles. Flip-model swap chains never return `DXGI_STATUS_OCCLUDED` (DXGI_STATUS docs), so the app has to work this out itself.
  Touches: `src/wallpaper.rs` (union the rects of visible, uncloaked, opaque windows per monitor and rest at 95% or more), unit tests for the coverage math.
  Acceptance: two windows snapped left and right on one monitor make the log say that monitor rests. Restoring either brings drawing back. Unit tests cover two halves, four quarters, overlapping windows and a 90% case that keeps drawing.
  Complexity: M

- [ ] P2 — Build the installer with Inno Setup 7
  Why: `installer/AsciiReef.iss` calls `EnableFsRedirection`, which Inno Setup 7.0 removed, and `build.ps1` only looks for Inno Setup 6, so the release build breaks once only 7 is installed.
  Evidence: Inno Setup 7's What's New page. jrsoftware/issrc releases (6.7.4 and 7.1.1, both 2026-10-28). `installer/AsciiReef.iss` lines 139 and 150.
  Touches: `installer/AsciiReef.iss` (replace the redirection toggles with `{sys}` in 64-bit install mode, consider `SetupArchitecture=x64`), `build.ps1` (look for Inno Setup 7 first, then 6, under Program Files and `%LOCALAPPDATA%\Programs`).
  Acceptance: `build.ps1` makes a working setup with only Inno Setup 7 present. It installs the x64 `.scr` into the real System32 on x64 and the ARM64 `.scr` on ARM64 (the `arm64-release-check` workflow passes). Upgrading from v1.1.0 and uninstalling behave as they do now.
  Complexity: S

- [ ] P2 — Make the Settings window follow high contrast
  Why: Settings paints its own fixed dark colors, so someone using a Windows contrast theme gets a window that ignores the colors they picked.
  Evidence: `src/config.rs` has no `SPI_GETHIGHCONTRAST`, `GetSysColor` or `WM_SYSCOLORCHANGE` handling. Microsoft's `SystemParametersInfoW` reference.
  Touches: `src/config.rs` (check `SPI_GETHIGHCONTRAST` at start and on `WM_SETTINGCHANGE`/`WM_SYSCOLORCHANGE`, then draw with the system colors).
  Acceptance: with a contrast theme on, every label, control and focus ring in `/c` uses the theme's colors, and switching themes while Settings is open repaints it.
  Complexity: S

- [ ] P2 — Treat Windows Energy Saver like battery
  Why: ASCII Reef only watches the AC/battery switch, so a PC with Energy Saver turned on still runs the saver and the wallpaper at full rate with music.
  Evidence: Microsoft's Energy Saver guidance and the power setting GUID list (`GUID_ENERGY_SAVER_STATUS`). Lively #2484 (the wallpaper stopped pausing under battery saver on 24H2).
  Touches: `src/saver.rs` (register for `GUID_ENERGY_SAVER_STATUS`, defined locally since windows 0.62 doesn't export it, and fold it into `on_battery`), the README's battery paragraph.
  Acceptance: turning Energy Saver on drops the saver and the wallpaper to 15 fps and rests the music, and the log says why. Turning it off restores the user's settings. `ASCIIREEF_BATTERY=0` still overrides.
  Complexity: S

- [ ] P2 — Run the wallpaper in EcoQoS
  Why: The wallpaper runs in the background for hours, and Windows can schedule an EcoQoS process on efficient cores at lower clock speeds.
  Evidence: Microsoft's Quality of Service page and `SetProcessInformation` (`ProcessPowerThrottling` with `PROCESS_POWER_THROTTLING_EXECUTION_SPEED`). The same page says the system treats a process playing audio as high QoS, so wallpaper music still gets full speed.
  Touches: `/wallpaper` startup in `src/saver.rs` or `src/wallpaper.rs` (not `/s`).
  Acceptance: `GetProcessInformation` reads the flag back and the log records it. Over a 10 minute run the wallpaper's frame count stays within 1% of the target rate on AC and on battery.
  Complexity: S

- [ ] P2 — Add a "pause on battery" choice for the wallpaper
  Why: On battery the wallpaper still draws 15 frames a second all day, and Lively users asked for a full stop on battery.
  Evidence: `frame_rate` in `src/saver.rs:262` caps battery at 15 fps but never pauses. Lively's Performance wiki offers pause on battery. Lively #2998.
  Touches: `src/settings.rs` (a new key, off by default so nothing changes for current users), `src/config.rs`, the tray menu in `src/wallpaper.rs`, `wallpaper_idle` in `src/saver.rs`, README.
  Acceptance: with the option on, unplugging stops drawing and the log says why, and plugging in resumes it within a second. With it off, battery behavior matches today.
  Complexity: S

- [ ] P2 — Character size stops that always change the grid
  Why: Characters never get narrower than 4 pixels, so on a small screen several of the lowest stops draw the same grid (the README says so). Upstream 1.3.0 moved its slider stops to whole pixel widths for this reason.
  Evidence: the README's Character size paragraph. a0s/ascii-reef v1.3.0 release notes.
  Touches: `src/config.rs` (stops worked out from the cell width on the monitor Settings opens on), `src/settings.rs` (keep storing a percent), grid sizing in `src/saver.rs`.
  Acceptance: on 1366x768 and 3840x2160 monitors every stop gives a different column count, and a percent saved by v1.1.0 lands on the nearest new stop.
  Complexity: S

- [ ] P2 — Random start positions and fps in the status line
  Why: The fish starts at the same spot every time, and the status line has no frame rate to check performance with. Upstream 1.3.0 added both.
  Evidence: `src/fish.rs` starts at `pos: v3(0.9, 1.35, 0.35)`. a0s/ascii-reef v1.3.0 release notes.
  Touches: `src/fish.rs` and `src/scene.rs` (start from the scene's seed), the status text in `src/saver.rs`, `parity/swift` refreshed from upstream.
  Acceptance: two monitors, and two starts in a row, show the fish in different places. The status line shows the measured fps. `parity/run.ps1` still passes for a fixed seed.
  Complexity: S

- [ ] P2 — Shift the scene and the status line slowly to spare OLED panels
  Why: The anemone, the seabed and the status line sit on the same pixels for hours, and static high-contrast content is what burns in on OLED.
  Evidence: ASUS's OLED care FAQ. Aerial #124 (moving text for OLED). Burn-in comments on upstream's announcement thread. The status line is fixed in the top left corner (README).
  Touches: the grid offset in `src/saver.rs` and `src/gpu.rs` (or the camera in `src/scene.rs`), a `reef-render` flag to show the offset at a given time.
  Acceptance: the whole picture moves one cell at a time, at most every 2 minutes, around a box two cells wide, and nothing static stays on the same pixels longer than 10 minutes. A unit test checks the offset sequence.
  Complexity: M

- [ ] P2 — Port upstream's 1.0.4 motion
  Why: Upstream's fish now swims up and down with a "Fish's lowest level" option, the anemone's arms ease back, and the sea fans lean after the fish, so the Windows scene moves less than the macOS one.
  Evidence: a0s/ascii-reef v1.0.4 release notes (2026-12-04).
  Touches: `src/fish.rs`, `src/anemone.rs`, `src/scene.rs`, `src/settings.rs` and `src/config.rs` (the new option), `parity/swift` refreshed from upstream v1.0.4, `parity/run.ps1`.
  Acceptance: `parity/run.ps1` passes against upstream 1.0.4's Swift for the same seed and frames. The new option is saved and read back from the registry. The README lists it.
  Complexity: M

### P3

- [ ] P3 — Check that dismissing the saver never leaks a key or gets stuck over an elevated window
  Why: Lively's saver passes the dismiss keypress to the app underneath and can't be dismissed over an elevated app. Nobody has checked either case here.
  Evidence: Lively #2874 and #2875. `src/saver.rs` quits on `WM_KEYDOWN`.
  Touches: `src/saver.rs` (swallow the matching key up and character after a keydown dismiss, if the check finds a leak).
  Acceptance: with Notepad focused, a letter key dismisses the saver and types nothing. With an elevated Command Prompt focused, keys and the mouse both dismiss it.
  Complexity: S

- [ ] P3 — Build at the minimum Rust version in CI
  Why: `Cargo.toml` promises Rust 1.85 (1.87 after the screen reader item), but CI only builds on stable, so a newer API can slip in without anyone noticing.
  Evidence: `.github/workflows/ci.yml`, `rust-version` in `Cargo.toml`.
  Touches: `.github/workflows/ci.yml` (one `cargo check --all-targets` job on the `rust-version` toolchain).
  Acceptance: the job goes red when code uses an API newer than `rust-version` and is green on main.
  Complexity: S

- [ ] P3 — List ASCII Reef in awesome-windows and awesome-free-apps
  Why: Most visits so far came from one Reddit thread, and neither list mentions ASCII Reef.
  Evidence: 0PandaDEV/awesome-windows (3,256 stars) and Axorax/awesome-free-apps (8,153 stars) have no entry for it. Repo traffic for the 14 days to 2026-12-05: 29 of 103 views came from reddit.com.
  Touches: one short description line in the README that both lists can reuse, then a pull request to each list following its contributing guide.
  Acceptance: a pull request is open on each list, in its format, under Customization (awesome-windows) and Wallpaper Tools (awesome-free-apps).
  Complexity: S

- [ ] P3 — Upgrade windows-rs to 0.101 together with AccessKit
  Why: windows 0.101.0 (2026-11-30) is current, but `accesskit_windows` 0.35.2 still targets 0.62, and moving alone would build two copies of the bindings.
  Evidence: crates.io pages for `windows` and `accesskit_windows`. The windows-rs 0.101 notes (COM implementations must be `'static + Send + Sync`, `VARIANT` no longer clears on drop).
  Touches: `Cargo.toml`, the one `#[implement]` type (`Notify` in `src/music.rs`, already `Send + Sync`). Nothing in `src/` uses `VARIANT` today.
  Acceptance: `cargo tree -d` shows a single `windows` version. Clippy and the tests pass. `/s`, `/c` and `/wallpaper` run with music.
  Complexity: M

- [ ] P3 — Mute the wallpaper's music while another app plays sound
  Why: Wallpaper music keeps playing on top of videos and calls, and Wallpaper Engine mutes its own audio for exactly this case.
  Evidence: Wallpaper Engine's audio help page (mutes while other apps play audio, and recording tools can make that flap).
  Touches: `music_rest` in `src/saver.rs` (an "other audio" reason), a watcher over `IAudioSessionManager2` session states, an option in `src/settings.rs` and `src/config.rs`, README.
  Acceptance: a video playing in a browser fades the wallpaper music within 2 seconds, and the music comes back a few seconds after the video stops. ASCII Reef's own session and silent sessions don't count.
  Complexity: M

- [ ] P3 — Optional clock on the screen saver
  Why: Both other aquarium savers looked at here offer a clock, and a screen saver is often on a screen people glance at for the time.
  Evidence: xplus2/asciiquarium-underthec (`--time 24|12`). SereneScreen Marine Aquarium's clock.
  Touches: `src/settings.rs`, `src/config.rs`, `src/saver.rs` (draw the time into the grid like the status line, 12 or 24 hour from the user's locale), README.
  Acceptance: with the clock on, the time shows in the user's own 12 or 24 hour format, updates every minute and moves with the OLED shift. It's off by default.
  Complexity: M

- [ ] P3 — Live scene in the Settings window
  Why: Upstream 1.2.0's options window shows the scene live, so colors and character size can be judged before closing. Here they show only after Done.
  Evidence: a0s/ascii-reef v1.2.0 release notes.
  Touches: `src/config.rs` (draw a `ReefScene` frame into the Direct2D window, or host a small D3D11 child), `src/scene.rs`.
  Acceptance: changing colors, character size or the frame rate in `/c` updates the scene at once, and it stops drawing while the window is minimized.
  Complexity: M

- [ ] P3 — One to five fish
  Why: Upstream now lets people pick 1 to 5 fish with a school spread setting.
  Evidence: a0s/ascii-reef v1.2.0 release notes.
  Touches: `src/fish.rs`, `src/scene.rs` (a list of fish sharing the anemone), `src/settings.rs`, `src/config.rs`, `parity/swift`. Lands after the 1.0.4 motion port.
  Acceptance: 1 to 5 fish draw and swim. One fish matches today's frames exactly. `parity/run.ps1` passes against upstream 1.2.0 for each count.
  Complexity: M

- [ ] P3 — Crab and seabed
  Why: Upstream's biggest scene change is a Sally Lightfoot crab walking dunes with a rise and drifting silt.
  Evidence: a0s/ascii-reef v1.1.0 release notes. Its Crab source alone is about 55 KB of Swift.
  Touches: new `src/crab.rs` and `src/seabed.rs`, `src/scene.rs`, the Fish/Crab/Legs options in `src/settings.rs` and `src/config.rs`, `parity/swift`.
  Acceptance: `parity/run.ps1` matches upstream 1.1.0 frame for frame with the crab on. Frames stay inside the 33 ms budget at 50% and 200% character size on an integrated GPU.
  Complexity: L

- [ ] P3 — Aquarium scene, with a scene choice per display
  Why: Upstream added a second scene (an aquarium with a clam, sea grass and stones) and lets each display show Reef, Aquarium or Random.
  Evidence: a0s/ascii-reef v1.2.0 release notes.
  Touches: new scene modules (aquarium, clam, sea grass), the per-view scene in `src/saver.rs`, `src/settings.rs`, `src/config.rs`, `parity/swift`.
  Acceptance: each monitor can show its own scene, Random picks again at every start, the wallpaper follows the same choice, and `parity/run.ps1` passes against upstream 1.2.0.
  Complexity: L
