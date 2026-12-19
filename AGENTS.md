# wkeys — agent notes

Wayland keystroke visualizer (single binary crate, Rust edition 2024). Reads
`/dev/input/event*` via `evdev`, resolves labels via `xkbcommon`, renders
recent presses as chips in a GPUI layer-shell overlay.

## Layout (3 files, all of `src/`)

- `src/main.rs` — entrypoint (`main`), Wayland guard, layer-shell/fallback
  window setup, `WKeys` view: 100 ms tick drains the input channel, expires
  entries after `fade_secs`, renders chips.
- `src/input.rs` — background listener thread → unbounded `mpsc` →
  `InputEvent::Key/Error`. Device discovery/classification, press-only
  handling, XKB label resolution (`KeyState`, `XkbState`).
- `src/config.rs` — TOML config + hand-rolled CLI parsing (no clap).

Default TOML values are duplicated in **4 places** — `Config::default`,
`DEFAULT_CONFIG_TOML`, `USAGE` help text, and `README.md`. Change all four
together; nothing enforces consistency.

## Commands

```sh
cargo run --release                         # foreground app; Ctrl+C to stop
cargo test                                  # 12 in-module unit tests
cargo test sanitize_resets_out_of_range     # single test by name substring
```

- First build/test is slow (compiles GPUI 0.3 from source; `target/` is GBs).
- No CI, lint, or formatter config in-repo. `cargo test` is the only gate.
  Tests live in `config.rs`/`input.rs`; `main.rs` is untested.
- `Cargo.lock` is committed; don't delete it. `gpui`/`gpui_platform` 0.3 are
  pre-1.0 — expect API churn on version bumps.

## Runtime requirements (agents often miss these)

- **Wayland-only, hard exit:** `main()` exits 1 unless `WAYLAND_DISPLAY` is
  set or `XDG_SESSION_TYPE=wayland` (`main.rs:306-315`). Quirk: the guard runs
  *before* CLI parsing, so `wkeys --help` on X11 exits 1, not 0.
- **Input permission:** needs read access to `/dev/input/event*` (user in
  `input` group). Without it the overlay shows a sticky error chip — that's
  the designed failure surface, not a crash.
- **Compositor:** needs `zwlr_layer-shell-v1` (wlroots/Hyprland/Sway) for the
  click-through overlay. GNOME/Mutter falls back to a normal window
  (`main.rs:337-361`). Headless/CI runs can't display the UI.
- Privacy by design: capture bypasses Wayland and sees *all* keystrokes
  including passwords; chips are screen-share visible.

## Config

- Path: `--config` > `$XDG_CONFIG_HOME/wkeys/config.toml` >
  `~/.config/wkeys/config.toml`. Missing file is auto-created with commented
  defaults on first run (side effect — also for custom `--config` paths).
- Precedence: CLI > file > defaults. **Restart-to-apply**; no hot-reload.
- `capture_pointer` (default off) is gated in 3 places: device discovery
  (`discover_devices`), classification (`include_device`), and per-event
  filtering in `KeyState::handle_event`. Touch all three when changing it.

## Known quirks — verify before "fixing"

- XKB keymap is built from **empty** model/layout/variant (`XkbState::new`,
  `input.rs:383-392`) = libxkbcommon defaults, *not* the compositor's active
  layout, despite the README claim. Evdev→XKB keycode offset is +8.
- Devices are discovered once at startup; no hotplug. `ENODEV` disconnects
  are swallowed and `pressed`/XKB modifier state is not reset on unplug.
- `render()` clears the input region (`set_input_region(Some(&[]))`) for
  both overlay and fallback windows — deliberately click-through for the
  overlay; check fallback-window movability before changing this.
- CLI parsing uses `process::exit` (0 for `--help`, 2 for errors) inside
  `config.rs` — there is no `--flag=value` support; repeats are last-wins.
- Errors are plain `String`s + `eprintln!`; no logging crate or error enum.
  Post-startup listener failures after device open are largely silent.

## Not app code

`.agents/skills/` and `skills-lock.json` are committed agent-skill docs, not
part of the application. `target/` is gitignored build output.
