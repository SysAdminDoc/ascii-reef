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
