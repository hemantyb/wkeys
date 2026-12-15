use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use evdev::{Device, EventSummary, KeyCode};

#[derive(Clone, Debug)]
pub enum InputEvent {
    Key(String),
    Error(String),
}

pub fn spawn_input_listener(capture_pointer: bool) -> mpsc::Receiver<InputEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        if let Err(err) = run_listener(tx.clone(), capture_pointer) {
            let _ = tx.send(InputEvent::Error(err));
        }
    });
    rx
}

fn run_listener(tx: mpsc::Sender<InputEvent>, capture_pointer: bool) -> Result<(), String> {
    let devices = discover_devices(capture_pointer)?;
    if devices.is_empty() {
        return Err(no_devices_message(capture_pointer));
    }

    let mut opened = Vec::new();
    let mut permission_denied = Vec::new();
    for path in devices {
        match Device::open(&path) {
            Ok(dev) => {
                // Re-check now that the device is open: when pointer capture
                // is disabled, don't keep pointer-only devices at all.
                if !include_device(classify_device(&dev), capture_pointer) {
                    continue;
                }
                if let Err(err) = dev.set_nonblocking(true) {
                    // If we can't set nonblocking, skip this device.
                    eprintln!(
                        "wkeys: failed to set nonblocking for {}: {err}",
                        path.display()
                    );
                    continue;
                }
                opened.push((path, dev));
            }
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
                permission_denied.push(path);
            }
            Err(_) => {
                // Ignore devices that disappear or can't be read.
            }
        }
    }

    if opened.is_empty() {
        if !permission_denied.is_empty() {
            return Err(permission_message(&permission_denied));
        }
        return Err(no_devices_message(capture_pointer));
    }

    let mut state = KeyState::new(capture_pointer)?;

    // Simple polling loop across devices. This keeps dependencies minimal and is
    // reliable enough for a small visualizer.
    loop {
        let mut saw_event = false;
        for (_path, dev) in opened.iter_mut() {
            match dev.fetch_events() {
                Ok(events) => {
                    for ev in events {
                        saw_event = true;
                        if let Some(label) = state.handle_event(&ev) {
                            let _ = tx.send(InputEvent::Key(label));
                        }
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(err) if err.raw_os_error() == Some(libc::ENODEV) => {
                    // Device disconnected; ignore for now.
                }
                Err(_) => {
                    // Transient read error; keep going.
                }
            }
        }

        if !saw_event {
            thread::sleep(Duration::from_millis(16));
        }
    }
}

fn discover_devices(capture_pointer: bool) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let entries = fs::read_dir("/dev/input").map_err(|err| {
        format!("Could not read /dev/input: {err}. This app needs access to Linux input devices.")
    })?;

    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.starts_with("event") {
            continue;
        }
        // Heuristic: keep keyboards, and pointer devices only when pointer
        // capture is enabled.
        if let Ok(dev) = Device::open(&path) {
            if include_device(classify_device(&dev), capture_pointer) {
                out.push(path);
            }
        } else {
            // If we can't open it yet, still consider it; open phase reports permission errors.
            out.push(path);
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceClass {
    KeyboardOnly,
    PointerOnly,
    Hybrid,
    /// Supports KEY events but its key set couldn't be read; kept either way
    /// (pointer *events* are still gated in `KeyState` when disabled).
    Unknown,
    Irrelevant,
}

fn classify_device(dev: &Device) -> DeviceClass {
    if !dev.supported_events().contains(evdev::EventType::KEY) {
        return DeviceClass::Irrelevant;
    }
    let Some(keys) = dev.supported_keys() else {
        return DeviceClass::Unknown;
    };
    let has_keyboard = keys.contains(KeyCode::KEY_A)
        || keys.contains(KeyCode::KEY_ENTER)
        || keys.contains(KeyCode::KEY_SPACE);
    let has_pointer_buttons = keys.contains(KeyCode::BTN_LEFT)
        || keys.contains(KeyCode::BTN_RIGHT)
        || keys.contains(KeyCode::BTN_MIDDLE);
    match (has_keyboard, has_pointer_buttons) {
        (true, true) => DeviceClass::Hybrid,
        (true, false) => DeviceClass::KeyboardOnly,
        (false, true) => DeviceClass::PointerOnly,
        (false, false) => DeviceClass::Irrelevant,
    }
}

fn include_device(class: DeviceClass, capture_pointer: bool) -> bool {
    match class {
        DeviceClass::Irrelevant => false,
        DeviceClass::KeyboardOnly | DeviceClass::Hybrid | DeviceClass::Unknown => true,
        DeviceClass::PointerOnly => capture_pointer,
    }
}

fn permission_message(paths: &[PathBuf]) -> String {
    let sample = paths
        .iter()
        .take(3)
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "No permission to read input devices ({}). \
        Fix: add your user to the 'input' group and log out/in, or run with appropriate permissions. \
        Then restart wkeys. This is required on Wayland for global key capture.",
        sample
    )
}

fn no_devices_message(capture_pointer: bool) -> String {
    if capture_pointer {
        "No keyboard/mouse input devices found under /dev/input. \
         Make sure you're on Linux with evdev devices available."
            .to_string()
    } else {
        "No keyboard input devices found under /dev/input. \
         Make sure you're on Linux with evdev devices available."
            .to_string()
    }
}

struct KeyState {
    xkb: XkbState,
    pressed: BTreeSet<u16>,
    capture_pointer: bool,
}

impl KeyState {
    fn new(capture_pointer: bool) -> Result<Self, String> {
        Ok(Self {
            xkb: XkbState::new()?,
            pressed: BTreeSet::new(),
            capture_pointer,
        })
    }

    fn handle_event(&mut self, ev: &evdev::InputEvent) -> Option<String> {
        match ev.destructure() {
            EventSummary::Key(_, key, value) => {
                let code = key.code();
                // Pointer capture disabled: ignore mouse/touchpad buttons even
                // on hybrid devices that stay open for keyboard events.
                if !self.capture_pointer && mouse_button_label(code).is_some() {
                    return None;
                }
                let is_press = value == 1;
                let is_release = value == 0;
                let is_repeat = value == 2;

                if is_repeat {
                    return None;
                }

                if is_release {
                    self.pressed.remove(&code);
                    self.xkb.update_key(code, false);
                    return None;
                }

                if !is_press {
                    return None;
                }

                // Ignore auto-repeat-like duplicate presses if device is odd.
                if !self.pressed.insert(code) {
                    return None;
                }

                let label = self.label_for_key(code);
                self.xkb.update_key(code, true);
                label
            }
            _ => None,
        }
    }

    fn label_for_key(&self, code: u16) -> Option<String> {
        // Mouse buttons
        if let Some(name) = mouse_button_label(code) {
            let mods = self.xkb.active_mods(KeyCode::new(code));
            return Some(compose_label(&mods, name));
        }

        let key = evdev::KeyCode::new(code);
        let mods = self.xkb.active_mods(key);

        // Prefer XKB keysym name for printable/non-modifier keys.
        let key_label = if is_modifier(key) {
            modifier_label(key)
                .or_else(|| self.xkb.key_name(code))
                .unwrap_or_else(|| fallback_key_name(key))
        } else {
            self.xkb
                .key_name(code)
                .unwrap_or_else(|| fallback_key_name(key))
        };

        let key_label = normalize_label(&key_label);
        if key_label.is_empty() {
            return None;
        }

        // XKB already applied Shift to printable characters ("A", "!"), so
        // showing "Shift+A" / "Shift+!" would be redundant.
        let mut mods = mods;
        let mut chars = key_label.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if !c.is_lowercase() {
                mods.retain(|m| m != "Shift");
            }
        }

        Some(compose_label(&mods, &key_label))
    }
}

fn compose_label(mods: &[String], key: &str) -> String {
    if mods.is_empty() {
        return key.to_string();
    }
    // Avoid "Ctrl+Ctrl"
    if mods.len() == 1 && mods[0].eq_ignore_ascii_case(key) {
        return key.to_string();
    }
    let mut parts = mods.to_vec();
    // If key is a modifier already represented, don't duplicate.
    if !parts.iter().any(|m| m.eq_ignore_ascii_case(key)) {
        parts.push(key.to_string());
    }
    parts.join("+")
}

fn mouse_button_label(code: u16) -> Option<&'static str> {
    match code {
        c if c == KeyCode::BTN_LEFT.code() => Some("Mouse Left"),
        c if c == KeyCode::BTN_RIGHT.code() => Some("Mouse Right"),
        c if c == KeyCode::BTN_MIDDLE.code() => Some("Mouse Middle"),
        c if c == KeyCode::BTN_SIDE.code() => Some("Mouse Side"),
        c if c == KeyCode::BTN_EXTRA.code() => Some("Mouse Extra"),
        _ => None,
    }
}

fn is_modifier(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::KEY_LEFTCTRL
            | KeyCode::KEY_RIGHTCTRL
            | KeyCode::KEY_LEFTSHIFT
            | KeyCode::KEY_RIGHTSHIFT
            | KeyCode::KEY_LEFTALT
            | KeyCode::KEY_RIGHTALT
            | KeyCode::KEY_LEFTMETA
            | KeyCode::KEY_RIGHTMETA
    )
}

fn modifier_label(key: KeyCode) -> Option<String> {
    let name = match key {
        KeyCode::KEY_LEFTCTRL | KeyCode::KEY_RIGHTCTRL => "Ctrl",
        KeyCode::KEY_LEFTSHIFT | KeyCode::KEY_RIGHTSHIFT => "Shift",
        KeyCode::KEY_LEFTALT | KeyCode::KEY_RIGHTALT => "Alt",
        KeyCode::KEY_LEFTMETA | KeyCode::KEY_RIGHTMETA => "Super",
        _ => return None,
    };
    Some(name.to_string())
}

fn normalize_label(label: &str) -> String {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Some keysym names are verbose; make them nicer.
    match trimmed {
        "Return" => "Enter".to_string(),
        "Escape" => "Esc".to_string(),
        "Prior" => "PageUp".to_string(),
        "Next" => "PageDown".to_string(),
        "BackSpace" => "Backspace".to_string(),
        "ISO_Left_Tab" => "Tab".to_string(),
        "Print" => "PrintScreen".to_string(),
        // Preserve case as resolved by XKB: lowercase when Caps Lock is off,
        // uppercase when it's on (or Shift is held).
        other => other.to_string(),
    }
}

fn fallback_key_name(key: KeyCode) -> String {
    // evdev Debug names look like KEY_ENTER; make them readable.
    let raw = format!("{:?}", key);
    let raw = raw.strip_prefix("KEY_").unwrap_or(&raw);
    let raw = raw
        .strip_prefix("BTN_")
        .map(|s| format!("Mouse {}", s))
        .unwrap_or_else(|| raw.to_string());
    raw.replace('_', " ")
}

struct XkbState {
    _context: xkbcommon::xkb::Context,
    _keymap: xkbcommon::xkb::Keymap,
    state: xkbcommon::xkb::State,
}

impl XkbState {
    fn new() -> Result<Self, String> {
        use xkbcommon::xkb;
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_names(
            &context,
            "",
            "",
            "",
            "",
            None,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .ok_or_else(|| "Failed to create XKB keymap (default layout)".to_string())?;
        let state = xkb::State::new(&keymap);
        Ok(Self {
            _context: context,
            _keymap: keymap,
            state,
        })
    }

    fn update_key(&mut self, code: u16, pressed: bool) {
        use xkbcommon::xkb;
        // evdev codes are +8 in XKB (xkb evdev offset).
        let keycode = xkb::Keycode::new((code as u32) + 8);
        let direction = if pressed {
            xkb::KeyDirection::Down
        } else {
            xkb::KeyDirection::Up
        };
        self.state.update_key(keycode, direction);
    }

    fn key_name(&self, code: u16) -> Option<String> {
        use xkbcommon::xkb;
        let keycode = xkb::Keycode::new((code as u32) + 8);
        let sym = self.state.key_get_one_sym(keycode);
        if sym == xkb::Keysym::NoSymbol {
            return None;
        }
        // For printable keys, prefer UTF-8 string.
        let utf8 = self.state.key_get_utf8(keycode);
        if !utf8.is_empty() {
            let ch = utf8.chars().next().unwrap();
            if !ch.is_control() {
                if ch == ' ' {
                    return Some("Space".to_string());
                }
                return Some(ch.to_string());
            }
        }
        let name = xkb::keysym_get_name(sym);
        if name.is_empty() { None } else { Some(name) }
    }

    fn active_mods(&self, key: KeyCode) -> Vec<String> {
        use xkbcommon::xkb;
        let mut mods = Vec::new();
        let ctrl = self
            .state
            .mod_name_is_active(xkb::MOD_NAME_CTRL, xkb::STATE_MODS_EFFECTIVE);
        let alt = self
            .state
            .mod_name_is_active(xkb::MOD_NAME_ALT, xkb::STATE_MODS_EFFECTIVE);
        let shift = self
            .state
            .mod_name_is_active(xkb::MOD_NAME_SHIFT, xkb::STATE_MODS_EFFECTIVE);
        let logo = self
            .state
            .mod_name_is_active(xkb::MOD_NAME_LOGO, xkb::STATE_MODS_EFFECTIVE);

        // Include modifiers that are already active, but skip the current key's own
        // modifier group to avoid duplicates like "Ctrl+Ctrl".
        let key_is_ctrl = matches!(key, KeyCode::KEY_LEFTCTRL | KeyCode::KEY_RIGHTCTRL);
        let key_is_alt = matches!(key, KeyCode::KEY_LEFTALT | KeyCode::KEY_RIGHTALT);
        let key_is_shift = matches!(key, KeyCode::KEY_LEFTSHIFT | KeyCode::KEY_RIGHTSHIFT);
        let key_is_logo = matches!(key, KeyCode::KEY_LEFTMETA | KeyCode::KEY_RIGHTMETA);

        if ctrl && !key_is_ctrl {
            mods.push("Ctrl".to_string());
        }
        if alt && !key_is_alt {
            mods.push("Alt".to_string());
        }
        if shift && !key_is_shift {
            mods.push("Shift".to_string());
        }
        if logo && !key_is_logo {
            mods.push("Super".to_string());
        }
        mods
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn include_device_respects_capture_pointer() {
        // Disabled (default): pointer-only devices excluded, keyboards and
        // hybrids (kept for their keys) included.
        assert!(!include_device(DeviceClass::PointerOnly, false));
        assert!(include_device(DeviceClass::KeyboardOnly, false));
        assert!(include_device(DeviceClass::Hybrid, false));
        assert!(include_device(DeviceClass::Unknown, false));
        assert!(!include_device(DeviceClass::Irrelevant, false));
        // Enabled: pointer devices included too.
        assert!(include_device(DeviceClass::PointerOnly, true));
        assert!(include_device(DeviceClass::Hybrid, true));
        assert!(!include_device(DeviceClass::Irrelevant, true));
    }

    #[test]
    fn compose_joins_modifiers_and_key() {
        assert_eq!(compose_label(&[], "A"), "A");
        assert_eq!(
            compose_label(&["Ctrl".into(), "Shift".into()], "P"),
            "Ctrl+Shift+P"
        );
    }

    #[test]
    fn compose_avoids_duplicating_lone_modifier() {
        assert_eq!(compose_label(&["Ctrl".into()], "Ctrl"), "Ctrl");
        assert_eq!(
            compose_label(&["Ctrl".into(), "Shift".into()], "Shift"),
            "Ctrl+Shift"
        );
    }

    #[test]
    fn normalize_renames_verbose_keysyms() {
        assert_eq!(normalize_label("Return"), "Enter");
        assert_eq!(normalize_label("Escape"), "Esc");
        assert_eq!(normalize_label("BackSpace"), "Backspace");
        assert_eq!(normalize_label("a"), "a");
        assert_eq!(normalize_label("A"), "A");
        assert_eq!(normalize_label("  "), "");
    }

    #[test]
    fn mouse_labels() {
        assert_eq!(
            mouse_button_label(KeyCode::BTN_LEFT.code()),
            Some("Mouse Left")
        );
        assert_eq!(mouse_button_label(KeyCode::KEY_A.code()), None);
    }

    #[test]
    fn modifier_detection() {
        assert!(is_modifier(KeyCode::KEY_LEFTCTRL));
        assert!(is_modifier(KeyCode::KEY_RIGHTSHIFT));
        assert!(!is_modifier(KeyCode::KEY_A));
        assert_eq!(modifier_label(KeyCode::KEY_LEFTMETA), Some("Super".into()));
    }
}
