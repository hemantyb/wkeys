use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Named anchor presets for placement on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnchorPreset {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
    BottomCenter,
    TopCenter,
}

impl AnchorPreset {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "bottom-right" => Self::BottomRight,
            "bottom-left" => Self::BottomLeft,
            "top-right" => Self::TopRight,
            "top-left" => Self::TopLeft,
            "bottom-center" => Self::BottomCenter,
            "top-center" => Self::TopCenter,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub anchor: AnchorPreset,
    pub margin_x: f32,
    pub margin_y: f32,
    pub width: f32,
    pub height: f32,
    pub max_items: usize,
    pub fade_secs: f32,
    pub font_size: f32,
    /// Chip font family name (e.g. "JetBrains Mono"). `None` = GPUI platform
    /// default font, which is the previous hard-coded behavior.
    pub font_family: Option<String>,
    /// Chip corner radius in px (0 = square). Default matches the previous
    /// hard-coded `rounded_lg` (0.5rem ≈ 8px).
    pub border_radius: f32,
    /// Capture mouse/touchpad button presses in addition to keyboard keys.
    /// Default off: pointer-only devices are not opened at all.
    pub capture_pointer: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            anchor: AnchorPreset::BottomRight,
            margin_x: 24.0,
            margin_y: 24.0,
            width: 900.0,
            height: 120.0,
            max_items: 8,
            fade_secs: 3.0,
            font_size: 14.0,
            font_family: None,
            border_radius: 8.0,
            capture_pointer: false,
        }
    }
}

const DEFAULT_CONFIG_TOML: &str = r#"# wkeys configuration
# Changes take effect on restart. CLI flags override these values.

# Screen anchor: bottom-right, bottom-left, top-right, top-left,
# bottom-center, or top-center.
anchor = "bottom-right"

# Distance from the anchored horizontal/vertical edges, in pixels.
margin_x = 24.0
margin_y = 24.0

# Overlay window size in pixels.
width = 900.0
height = 120.0

# Maximum number of recent key presses shown at once.
max_items = 8

# Seconds before a key press fades away.
fade_secs = 3.0

# Chip text size in pixels.
font_size = 14.0

# Chip font family name (uncomment to override the platform default font).
#font_family = "JetBrains Mono"

# Chip corner radius in pixels (0 = square corners).
border_radius = 8.0

# Capture mouse/touchpad button presses (Mouse Left, Mouse Right, ...) in
# addition to keyboard keys. When false (default), pointer-only devices are
# not opened at all; hybrid keyboard+pointer devices still provide keys.
capture_pointer = false
"#;

/// Resolve the config file path: `--config` override, else
/// `$XDG_CONFIG_HOME/wkeys/config.toml` or `~/.config/wkeys/config.toml`.
pub fn config_path(cli_override: Option<&str>) -> PathBuf {
    if let Some(path) = cli_override {
        return PathBuf::from(path);
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("wkeys").join("config.toml");
        }
    }
    let home = std::env::var_os("HOME").unwrap_or_default();
    PathBuf::from(home)
        .join(".config")
        .join("wkeys")
        .join("config.toml")
}

/// Load config from `path`. Missing file: write commented defaults and use
/// them. Unparseable/out-of-range values: warn on stderr, fall back to
/// defaults for the affected values. Never fails.
pub fn load(path: &std::path::Path) -> Config {
    let mut cfg = Config::default();

    if !path.exists() {
        if let Some(parent) = path.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                eprintln!(
                    "wkeys: warning: could not create config dir {}: {err}; using defaults",
                    parent.display()
                );
                return cfg;
            }
        }
        if let Err(err) = std::fs::write(path, DEFAULT_CONFIG_TOML) {
            eprintln!(
                "wkeys: warning: could not write default config {}: {err}; using defaults",
                path.display()
            );
        }
        return cfg;
    }

    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!(
                "wkeys: warning: could not read config {}: {err}; using defaults",
                path.display()
            );
            return cfg;
        }
    };

    match toml::from_str::<Config>(&text) {
        Ok(parsed) => cfg = parsed,
        Err(err) => {
            eprintln!(
                "wkeys: warning: invalid config {} ({err}); using defaults",
                path.display()
            );
            return cfg;
        }
    }

    sanitize(&mut cfg);
    cfg
}

/// Clamp/replace out-of-range values with defaults, warning per field.
fn sanitize(cfg: &mut Config) {
    fn check(name: &str, value: &mut f32, min: f32, max: f32, default: f32) {
        if !value.is_finite() || *value < min || *value > max {
            eprintln!(
                "wkeys: warning: config {name} = {value} out of range [{min}, {max}]; using {default}"
            );
            *value = default;
        }
    }
    let d = Config::default();
    check("margin_x", &mut cfg.margin_x, 0.0, 500.0, d.margin_x);
    check("margin_y", &mut cfg.margin_y, 0.0, 500.0, d.margin_y);
    check("width", &mut cfg.width, 100.0, 4000.0, d.width);
    check("height", &mut cfg.height, 40.0, 1000.0, d.height);
    check("fade_secs", &mut cfg.fade_secs, 0.5, 60.0, d.fade_secs);
    check("font_size", &mut cfg.font_size, 8.0, 72.0, d.font_size);
    check("border_radius", &mut cfg.border_radius, 0.0, 50.0, d.border_radius);
    // Empty/whitespace-only family = unset (platform default), not a font
    // literally named "". Unknown names fall back inside GPUI/font-kit.
    if let Some(family) = &cfg.font_family {
        let trimmed = family.trim();
        if trimmed.is_empty() {
            eprintln!("wkeys: warning: config font_family is empty; using platform default");
            cfg.font_family = None;
        } else if trimmed.len() != family.len() {
            cfg.font_family = Some(trimmed.to_string());
        }
    }
    if !(1..=50).contains(&cfg.max_items) {
        eprintln!(
            "wkeys: warning: config max_items = {} out of range [1, 50]; using {}",
            cfg.max_items, d.max_items
        );
        cfg.max_items = d.max_items;
    }
}

#[derive(Clone, Debug, Default)]
pub struct CliOverrides {
    pub config_path: Option<String>,
    pub anchor: Option<AnchorPreset>,
    pub margin_x: Option<f32>,
    pub margin_y: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub max_items: Option<usize>,
    pub fade_secs: Option<f32>,
    pub font_size: Option<f32>,
    pub font_family: Option<String>,
    pub border_radius: Option<f32>,
    pub capture_pointer: Option<bool>,
}

const USAGE: &str = "\
wkeys - keystroke visualizer for Wayland

Usage: wkeys [OPTIONS]

Options:
      --config <PATH>     Config file path (default: ~/.config/wkeys/config.toml)
      --anchor <ANCHOR>   bottom-right (default), bottom-left, top-right,
                          top-left, bottom-center, top-center
      --margin-x <PX>     Horizontal margin from the anchored edge (default 24)
      --margin-y <PX>     Vertical margin from the anchored edge (default 24)
      --width <PX>        Window width (default 900)
      --height <PX>       Window height (default 120)
      --max-items <N>     Recent presses shown at once (default 8)
      --fade-secs <S>     Seconds before a press fades away (default 3)
      --font-size <PX>    Chip text size (default 14)
      --font-family <NAME>
                          Chip font family (default: platform default)
      --border-radius <PX>
                          Chip corner radius in px, 0 = square (default 8)
      --capture-pointer   Enable mouse/touchpad button capture (default off)
      --no-capture-pointer
                          Disable mouse/touchpad button capture
  -h, --help              Show this help and exit

Config file values are overridden by these flags.
";

fn parse_f32(flag: &str, value: &str) -> f32 {
    value.parse().unwrap_or_else(|_| {
        eprintln!("wkeys: invalid value for {flag}: {value:?} (expected a number)");
        std::process::exit(2);
    })
}

fn parse_usize(flag: &str, value: &str) -> usize {
    value.parse().unwrap_or_else(|_| {
        eprintln!("wkeys: invalid value for {flag}: {value:?} (expected an integer)");
        std::process::exit(2);
    })
}

/// Parse CLI args (excluding program name). `--help` prints usage and exits 0;
/// unknown/invalid arguments exit 2 so typos don't silently do nothing.
pub fn parse_cli(args: &[String]) -> CliOverrides {
    let mut out = CliOverrides::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut take_value = |flag: &str| -> String {
            iter.next().cloned().unwrap_or_else(|| {
                eprintln!("wkeys: {flag} requires a value\n\n{USAGE}");
                std::process::exit(2);
            })
        };
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            "--config" => out.config_path = Some(take_value("--config")),
            "--anchor" => {
                let v = take_value("--anchor");
                out.anchor = Some(AnchorPreset::parse(&v).unwrap_or_else(|| {
                    eprintln!("wkeys: invalid --anchor value: {v:?} (expected bottom-right, bottom-left, top-right, top-left, bottom-center, or top-center)");
                    std::process::exit(2);
                }));
            }
            "--margin-x" => out.margin_x = Some(parse_f32("--margin-x", &take_value("--margin-x"))),
            "--margin-y" => out.margin_y = Some(parse_f32("--margin-y", &take_value("--margin-y"))),
            "--width" => out.width = Some(parse_f32("--width", &take_value("--width"))),
            "--height" => out.height = Some(parse_f32("--height", &take_value("--height"))),
            "--max-items" => {
                out.max_items = Some(parse_usize("--max-items", &take_value("--max-items")))
            }
            "--fade-secs" => {
                out.fade_secs = Some(parse_f32("--fade-secs", &take_value("--fade-secs")))
            }
            "--font-size" => {
                out.font_size = Some(parse_f32("--font-size", &take_value("--font-size")))
            }
            "--font-family" => out.font_family = Some(take_value("--font-family")),
            "--border-radius" => {
                out.border_radius =
                    Some(parse_f32("--border-radius", &take_value("--border-radius")))
            }
            "--capture-pointer" => out.capture_pointer = Some(true),
            "--no-capture-pointer" => out.capture_pointer = Some(false),
            other => {
                eprintln!("wkeys: unknown argument: {other}\n\n{USAGE}");
                std::process::exit(2);
            }
        }
    }
    out
}

impl Config {
    /// Apply CLI overrides on top of file/default values, then re-sanitize.
    pub fn apply_cli(&mut self, cli: &CliOverrides) {
        if let Some(v) = cli.anchor {
            self.anchor = v;
        }
        if let Some(v) = cli.margin_x {
            self.margin_x = v;
        }
        if let Some(v) = cli.margin_y {
            self.margin_y = v;
        }
        if let Some(v) = cli.width {
            self.width = v;
        }
        if let Some(v) = cli.height {
            self.height = v;
        }
        if let Some(v) = cli.max_items {
            self.max_items = v;
        }
        if let Some(v) = cli.fade_secs {
            self.fade_secs = v;
        }
        if let Some(v) = cli.font_size {
            self.font_size = v;
        }
        if let Some(v) = &cli.font_family {
            self.font_family = Some(v.clone());
        }
        if let Some(v) = cli.border_radius {
            self.border_radius = v;
        }
        if let Some(v) = cli.capture_pointer {
            self.capture_pointer = v;
        }
        sanitize(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_previous_hardcoded_values() {
        let d = Config::default();
        assert_eq!(d.anchor, AnchorPreset::BottomRight);
        assert_eq!(d.margin_x, 24.0);
        assert_eq!(d.margin_y, 24.0);
        assert_eq!(d.width, 900.0);
        assert_eq!(d.height, 120.0);
        assert_eq!(d.max_items, 8);
        assert_eq!(d.fade_secs, 3.0);
        assert_eq!(d.border_radius, 8.0);
        assert_eq!(d.font_family, None);
        assert!(!d.capture_pointer);
    }

    #[test]
    fn anchor_parse_names() {
        assert_eq!(AnchorPreset::parse("top-left"), Some(AnchorPreset::TopLeft));
        assert_eq!(AnchorPreset::parse("bogus"), None);
    }

    #[test]
    fn parses_partial_toml_with_defaults() {
        let cfg: Config = toml::from_str("max_items = 4\nanchor = \"top-left\"\n").unwrap();
        assert_eq!(cfg.max_items, 4);
        assert_eq!(cfg.anchor, AnchorPreset::TopLeft);
        assert_eq!(cfg.width, 900.0);
        // Missing key (e.g. config written before this setting existed)
        // means keyboard-only.
        assert!(!cfg.capture_pointer);
    }

    #[test]
    fn capture_pointer_toml_and_cli_override() {
        let cfg: Config = toml::from_str("capture_pointer = true\n").unwrap();
        assert!(cfg.capture_pointer);

        let mut cfg = Config::default();
        cfg.apply_cli(&CliOverrides {
            capture_pointer: Some(true),
            ..Default::default()
        });
        assert!(cfg.capture_pointer);

        cfg.apply_cli(&CliOverrides {
            capture_pointer: Some(false),
            ..Default::default()
        });
        assert!(!cfg.capture_pointer);
    }

    #[test]
    fn capture_pointer_cli_flags() {
        let on = parse_cli(&["--capture-pointer".to_string()]);
        assert_eq!(on.capture_pointer, Some(true));
        let off = parse_cli(&["--no-capture-pointer".to_string()]);
        assert_eq!(off.capture_pointer, Some(false));
        let none = parse_cli(&[]);
        assert_eq!(none.capture_pointer, None);
    }

    #[test]
    fn border_radius_toml_and_cli_override() {
        // Missing key (config written before this setting existed) = 8.0.
        let cfg: Config = toml::from_str("max_items = 4\n").unwrap();
        assert_eq!(cfg.border_radius, 8.0);

        let cfg: Config = toml::from_str("border_radius = 0.0\n").unwrap();
        assert_eq!(cfg.border_radius, 0.0);

        let mut cfg = Config::default();
        cfg.apply_cli(&CliOverrides {
            border_radius: Some(20.0),
            ..Default::default()
        });
        assert_eq!(cfg.border_radius, 20.0);

        let on = parse_cli(&["--border-radius".to_string(), "12".to_string()]);
        assert_eq!(on.border_radius, Some(12.0));
    }

    #[test]
    fn font_family_toml_and_cli_override() {
        // Missing key (config written before this setting existed) = unset.
        let cfg: Config = toml::from_str("max_items = 4\n").unwrap();
        assert_eq!(cfg.font_family, None);

        let cfg: Config = toml::from_str("font_family = \"JetBrains Mono\"\n").unwrap();
        assert_eq!(cfg.font_family.as_deref(), Some("JetBrains Mono"));

        let mut cfg = Config::default();
        cfg.apply_cli(&CliOverrides {
            font_family: Some("DejaVu Sans".to_string()),
            ..Default::default()
        });
        assert_eq!(cfg.font_family.as_deref(), Some("DejaVu Sans"));

        let on = parse_cli(&["--font-family".to_string(), "Fira Code".to_string()]);
        assert_eq!(on.font_family.as_deref(), Some("Fira Code"));

        // Empty/whitespace-only family sanitizes back to unset.
        let mut cfg = Config {
            font_family: Some("  ".to_string()),
            ..Config::default()
        };
        sanitize(&mut cfg);
        assert_eq!(cfg.font_family, None);
    }

    #[test]
    fn sanitize_resets_out_of_range() {
        let mut cfg = Config {
            max_items: 0,
            fade_secs: 999.0,
            border_radius: 999.0,
            ..Config::default()
        };
        sanitize(&mut cfg);
        assert_eq!(cfg.max_items, 8);
        assert_eq!(cfg.fade_secs, 3.0);
        assert_eq!(cfg.border_radius, 8.0);

        // In-range values (including the 0 minimum) survive sanitize.
        let mut cfg = Config {
            border_radius: 0.0,
            ..Config::default()
        };
        sanitize(&mut cfg);
        assert_eq!(cfg.border_radius, 0.0);
    }
}
