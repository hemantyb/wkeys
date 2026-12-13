# wkeys

A KeyCastr-style keystroke visualizer for **Wayland** on Linux, built with
[GPUI](https://github.com/zed-industries/zed) (`gpui` 0.3).

Press keys anywhere and a small overlay strip appears in the bottom-right
corner showing the most recent presses — modifier combos (`Ctrl+Shift+P`),
plain keys, and mouse buttons — fading out after ~3 seconds. The overlay is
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

It runs in the foreground; stop it with `Ctrl+C`. There is no config file
yet — placement, history length (8), and fade time (3s) are fixed defaults.
