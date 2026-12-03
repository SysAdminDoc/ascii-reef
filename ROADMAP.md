# Roadmap

## Frame rate option

The frame loop is fixed at 30 fps, but the simulation steps by elapsed time, so 60 fps (or the monitor's refresh rate) only needs a setting and a timer change. High refresh displays would get smoother motion. The parity test uses fixed steps and won't notice.

## Use less power on battery

On a laptop running on battery, drop to about 15 fps and leave the music off. The saver already registers for power notifications (display state), and `GUID_ACDC_POWER_SOURCE` gives the battery switch.

## Live wallpaper mode

Draw the reef behind the desktop icons (the WorkerW window) with a tray icon to pause or quit. It's the same renderer with a different host window. This is the biggest new feature on the list.

## Look options

Color themes (today's reef colors, green phosphor, amber, plain white) and a character size slider for large monitors, where the cells currently scale with DPI only.

## Lighter README demo

`docs/demo.gif` is 5.4 MB. Fewer colors or a shorter clip would make the README load faster on slow connections.

## Uninstall can leave the screen saver setting behind

Screen Saver Settings saves the chosen file as an 8.3 short path (`...\ASCIIR~1.SCR`), but the uninstaller only clears `SCRNSAVE.EXE` when the file name reads `AsciiReef.scr`. So uninstalling can leave Windows pointing at a file that's gone. The check should also compare against `GetShortName` of the installed file.
