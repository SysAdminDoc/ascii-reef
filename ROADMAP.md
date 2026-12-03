# Roadmap

## Sign the installer and the .scr

SmartScreen stops unsigned downloads, and that warning is where a lot of people give up. SignPath's free plan for open source projects or Azure Artifact Signing would both remove it. This needs a signing account first. After that, `build.ps1` signs both files before Inno packs the installer.

## Native ARM64 build

Snapdragon laptops run the x64 `.scr` under emulation today. `.cargo/config.toml` already has the static CRT setting for `aarch64-pc-windows-msvc`, so `build.ps1` can build both targets, and the installer can pick the right file with `Check: IsArm64`. It needs a run on real ARM64 hardware before it ships.

## Frame rate option

The frame loop is fixed at 30 fps, but the simulation steps by elapsed time, so 60 fps (or the monitor's refresh rate) only needs a setting and a timer change. High refresh displays would get smoother motion. The parity test uses fixed steps and won't notice.

## Use less power on battery

On a laptop running on battery, drop to about 15 fps and leave the music off. The saver already registers for power notifications (display state), and `GUID_ACDC_POWER_SOURCE` gives the battery switch.

## Live wallpaper mode

Draw the reef behind the desktop icons (the WorkerW window) with a tray icon to pause or quit. It's the same renderer with a different host window. This is the biggest new feature on the list.

## Look options

Color themes (today's reef colors, green phosphor, amber, plain white) and a character size slider for large monitors, where the cells currently scale with DPI only.

## Test workflow

A GitHub Actions workflow that runs `cargo fmt --check`, `cargo clippy` and `cargo test` on Windows for every push. It doesn't build or publish anything. The parity test needs the Swift toolchain, so it stays local.

## Lighter README demo

`docs/demo.gif` is 5.4 MB. Fewer colors or a shorter clip would make the README load faster on slow connections.
