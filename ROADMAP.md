# Roadmap

## Live wallpaper mode

Draw the reef behind the desktop icons (the WorkerW window) with a tray icon to pause or quit. It's the same renderer with a different host window. This is the biggest new feature on the list.

## Look options

Color themes (today's reef colors, green phosphor, amber, plain white) and a character size slider for large monitors, where the cells currently scale with DPI only.

## Uninstall cleanup edges

The uninstaller clears `SCRNSAVE.EXE` in the HKCU of whoever runs it. A standard user who uninstalls by elevating with another admin account keeps a setting that points at the removed file. It also matches any `AsciiReef.scr` by name, so a user who picked a copy in another folder (which still exists after uninstalling) loses that setting too. Only clear it when the path resolves to the System32 copy, and cover the other user's hive.
