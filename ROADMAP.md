# Roadmap

## Research-Driven Additions

### P3

- [ ] P3 — Check that the music makes way for a player started after the wallpaper
  Why: Microsoft warns the session enumerator can miss new sessions. The port asks for an enumerator on every look but keeps each session manager for 60 seconds, so if the enumerator does miss a new player, that player stays unheard until the managers are rebuilt. Whether it misses one at all is unknown.
  Evidence: the `IAudioSessionManager2::GetSessionEnumerator` remarks ("The session enumerator might not be aware of the new sessions that are reported through IAudioSessionNotification"). `src/othersound.rs:45` (`REFRESH`, 60 s), `:166` (managers dropped), `:245` (an enumerator on every look). The notification route needs an MTA ("If MTA is not initialized, the application does not receive session notifications from the session manager"), and the ducking code runs on the main thread, which is an STA (`src/main.rs:109`). Needs live validation.
  Touches: `src/othersound.rs`, only if the check fails.
  Acceptance: On x64 (the ARM64 release check has no audio device), with `ASCIIREEF_DEBUG=1` and the wallpaper playing music, start sound in a process that wasn't running before. The log shows "sound from pid ..." for it and the music rests within two looks (about a second), five times out of five. If it doesn't, the first fix is a shorter `REFRESH` or dropping the managers when a look finds no other sound, held to the same check with a unit test for the new rule. Moving the managers to an MTA thread for notifications becomes its own item only if that isn't enough.
  Complexity: S
