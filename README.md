# wkeys

A Keystroke Visualizer for **Wayland** on Linux, built with
[GPUI](https://gpui.rs) (`gpui` 0.3).

Press keys anywhere and a small overlay strip appears in the bottom-right
corner showing the most recent presses — modifier combos (`Ctrl+Shift+P`)
and plain keys — fading out after ~3 seconds. Mouse/touchpad button
presses can be enabled with `capture_pointer` (off by default). The overlay is
a `wlr-layer-shell` surface on the overlay layer with
`KeyboardInteractivity::None` and an empty input region, so it never takes
keyboard focus and clicks pass straight through it.

## How it works

- **Capture:** reads Linux input devices directly via `evdev`
  (`/dev/input/event*`). Wayland compositors deliberately don't let normal
  clients see global keystrokes, so going through the kernel input layer is
  the compositor-agnostic way to do this. This only sees key *presses*;
  auto-repeat and releases are ignored.
- **Labels:** physical keycodes are resolved through an XKB keymap
  (`xkbcommon`), so labels follow your keyboard layout (`Shift+a` shows as
  `A`, combos coalesce into one chip, lone modifier presses show as e.g.
  `Ctrl`).
- **Display:** a transparent layer-shell window (bottom-right, 24px margin)
  rendering up to 8 recent entries with a fade-out.

## Requirements

- A **Wayland** session (`WAYLAND_DISPLAY` set). If your compositor
  supports `zwlr_layer-shell-v1` (most wlroots-based compositors —
  Hyprland, Sway, etc. — do), you get the click-through overlay. If it
  doesn't (e.g. GNOME Shell/Mutter), `wkeys` logs a message and falls back
  to a normal window in the bottom-right corner — visible and movable, but
  not click-through or always-on-top.
- Read permission on input devices. If you see a "No permission to read
  input devices" error in the overlay, add your user to the `input` group
  and log out/in:

  ```sh
  sudo usermod -aG input "$USER"
  ```

## Run

```sh
cargo run --release
```

It runs in the foreground; stop it with `Ctrl+C`.

## Configuration

Settings live in `~/.config/wkeys/config.toml` (created with commented
defaults on first run) and can be overridden per-invocation with CLI flags.
Precedence: CLI > config file > built-in defaults. Invalid values warn on
stderr and fall back to defaults; changes apply on restart.

```toml
anchor = "bottom-right"  # bottom-right, bottom-left, top-right, top-left, bottom-center, top-center
margin_x = 24.0          # px from the anchored horizontal edge
margin_y = 24.0          # px from the anchored vertical edge
width = 900.0            # window width in px
height = 120.0           # window height in px
max_items = 8            # recent presses shown at once (1-50)
fade_secs = 3.0          # seconds before a press fades away (0.5-60)
font_size = 14.0         # chip text size in px (8-72)
# font_family = "JetBrains Mono"  # chip font family (default: platform default)
border_radius = 8.0      # chip corner radius in px (0-50, 0 = square)
capture_pointer = false  # also show mouse/touchpad button presses
```

When `capture_pointer` is false (the default), pointer-only devices are
not opened at all; hybrid keyboard+pointer devices still provide keyboard
events, with pointer buttons ignored.

Equivalent flags: `--anchor`, `--margin-x`, `--margin-y`, `--width`,
`--height`, `--max-items`, `--fade-secs`, `--font-size`, `--font-family`, `--border-radius`,
`--capture-pointer` / `--no-capture-pointer`, plus `--config <PATH>` and
`--help` (see `wkeys --help`).
