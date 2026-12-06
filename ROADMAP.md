# Roadmap

## Research-Driven Additions

### P1

- [ ] P1 — Expose the Settings window to screen readers
  Why: Settings is the only place to change anything, and its Direct2D widgets give Narrator and NVDA nothing to read or operate.
  Evidence: `src/config.rs` doesn't answer `WM_GETOBJECT`. Microsoft's guide to server-side UI Automation providers. `accesskit_windows` 0.35.2 targets `windows ^0.62`, the version this crate uses, and needs Rust 1.87.
  Touches: `src/config.rs` (an AccessKit tree for each checkbox, the volume and size sliders, the frame rate and color choices and Done, with focus and value change events), `Cargo.toml` (`accesskit`, `accesskit_windows`, `rust-version = "1.87"`), the README's build section.
  Acceptance: Narrator reads every control's name, state and value in `/c`. Tab and the arrow keys move focus as they do today, and a value changed from the keyboard is announced. Accessibility Insights FastPass on the window reports no failures.
  Complexity: L

### P2

### P3

- [ ] P3 — Keep the Settings reef moving during a drag, and rest it while covered
  Why: Dragging Settings by its title bar freezes the reef until you let go, and a Settings window buried under other windows keeps drawing at the full frame rate.
  Evidence: The loop in `src/config.rs` peeks messages itself, so it doesn't run inside Windows' modal move loop (WM_ENTERSIZEMOVE to WM_EXITSIZEMOVE). `WindowTarget::present` in `src/gpu.rs` ignores DXGI_STATUS_OCCLUDED.
  Touches: `src/config.rs` (a timer that draws during the move loop), `src/preview.rs`, `src/gpu.rs` (present reports occlusion).
  Acceptance: The harness drags the window by its caption and sees the scene change between two captures taken mid-drag. A fully covered Settings window logs that it's resting and draws no frames until uncovered.
  Complexity: S

- [ ] P3 — One to five fish
  Why: Upstream now lets people pick 1 to 5 fish with a school spread setting.
  Evidence: a0s/ascii-reef v1.2.0 release notes.
  Touches: `src/fish.rs`, `src/scene.rs` (a list of fish sharing the anemone), `src/settings.rs`, `src/config.rs`, `parity/swift`.
  Acceptance: 1 to 5 fish draw and swim. One fish matches today's frames exactly. `parity/run.ps1` passes against upstream 1.2.0 for each count.
  Complexity: M

- [ ] P3 — Aquarium scene, with a scene choice per display
  Why: Upstream added a second scene (an aquarium with a clam, sea grass and stones) and lets each display show Reef, Aquarium or Random.
  Evidence: a0s/ascii-reef v1.2.0 release notes.
  Touches: new scene modules (aquarium, clam, sea grass), the per-view scene in `src/saver.rs`, `src/settings.rs`, `src/config.rs`, `parity/swift`.
  Acceptance: each monitor can show its own scene, Random picks again at every start, the wallpaper follows the same choice, and `parity/run.ps1` passes against upstream 1.2.0.
  Complexity: L
