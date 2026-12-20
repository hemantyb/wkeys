mod config;
mod input;

use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    App, AppContext, Bounds, Context, IntoElement, ParentElement, QuitMode, Render, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, px, rgba,
    size,
};
use gpui_platform::application;

use crate::config::{AnchorPreset, Config};
use crate::input::{InputEvent, spawn_input_listener};

const TICK_MS: u64 = 100;

#[derive(Clone)]
struct KeyEntry {
    label: String,
    at: Instant,
}

struct WKeys {
    entries: Vec<KeyEntry>,
    error: Option<String>,
    rx: mpsc::Receiver<InputEvent>,
    input_region_cleared: bool,
    /// True for a layer-shell overlay (click-through, invisible when idle);
    /// false for the fallback normal window (shown so it can be found/moved).
    is_overlay: bool,
    cfg: Config,
}

impl WKeys {
    fn new(is_overlay: bool, cfg: Config, _cx: &mut Context<Self>) -> Self {
        let capture_pointer = cfg.capture_pointer;
        Self {
            entries: Vec::new(),
            error: None,
            rx: spawn_input_listener(capture_pointer),
            input_region_cleared: false,
            is_overlay,
            cfg,
        }
    }

    fn ttl(&self) -> Duration {
        Duration::from_secs_f32(self.cfg.fade_secs.max(0.05))
    }

    fn poll_input(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                InputEvent::Key(label) => {
                    self.entries.push(KeyEntry {
                        label,
                        at: Instant::now(),
                    });
                    if self.entries.len() > self.cfg.max_items {
                        let drain = self.entries.len() - self.cfg.max_items;
                        self.entries.drain(0..drain);
                    }
                    changed = true;
                }
                InputEvent::Error(msg) => {
                    self.error = Some(msg);
                    changed = true;
                }
            }
        }

        // Expire old entries.
        let before = self.entries.len();
        let now = Instant::now();
        let ttl = self.ttl();
        self.entries.retain(|e| now.duration_since(e.at) <= ttl);
        if self.entries.len() != before {
            changed = true;
        }

        if changed {
            cx.notify();
        }

        // Schedule next tick to keep fading/expiry responsive.
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(TICK_MS))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.poll_input(cx);
                });
            },
        )
        .detach();
    }
}

impl Render for WKeys {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // True click-through: an empty input region means pointer events pass
        // to the window below. KeyboardInteractivity::None already prevents
        // keyboard focus, but without this the (mostly transparent) surface
        // would swallow pointer input over its whole rectangle.
        if !self.input_region_cleared {
            window.set_input_region(Some(&[]));
            self.input_region_cleared = true;
        }

        let now = Instant::now();

        let mut row = div().flex().flex_row().gap_2().items_center().justify_end();

        if let Some(err) = &self.error {
            row = row.child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(self.cfg.border_radius))
                    .bg(gpui::rgba(0x1e1e2ee6))
                    .border_1()
                    .border_color(gpui::rgba(0xf38ba8aa))
                    .text_color(gpui::rgba(0xf38ba8ff))
                    .text_sm()
                    .max_w(px(520.0))
                    .child(format!("wkeys: {err}")),
            );
        } else if self.entries.is_empty() && self.is_overlay {
            // Idle overlay: render nothing. The surface stays invisible until
            // a key is pressed (errors above remain visible until fixed).
        } else if self.entries.is_empty() {
            // Fallback normal window: keep a small status chip visible so the
            // window can be found, moved, and closed.
            row = row.child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(self.cfg.border_radius))
                    .bg(gpui::rgba(0x1e1e2ecc))
                    .border_1()
                    .border_color(gpui::rgba(0x45475aaa))
                    .text_color(gpui::rgba(0xa6adc8ff))
                    .text_sm()
                    .child("wkeys — listening for keys…"),
            );
        } else {
            for entry in &self.entries {
                let age = now.saturating_duration_since(entry.at).as_secs_f32();
                let t = (age / self.ttl().as_secs_f32()).clamp(0.0, 1.0);
                // Fade out toward the end.
                let alpha = (1.0 - t).powf(1.2);
                let bg_alpha = (0.85 * alpha).clamp(0.15, 0.9);
                let text_alpha = (0.95 * alpha).clamp(0.2, 1.0);
                let bg = gpui::Rgba {
                    r: 0x1e as f32 / 255.0,
                    g: 0x1e as f32 / 255.0,
                    b: 0x2e as f32 / 255.0,
                    a: bg_alpha,
                };
                let border = gpui::Rgba {
                    r: 0x89 as f32 / 255.0,
                    g: 0xb4 as f32 / 255.0,
                    b: 0xfa as f32 / 255.0,
                    a: (0.7 * alpha).clamp(0.1, 0.8),
                };
                let text = gpui::Rgba {
                    r: 0xcd as f32 / 255.0,
                    g: 0xd6 as f32 / 255.0,
                    b: 0xf4 as f32 / 255.0,
                    a: text_alpha,
                };

                row = row.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded(px(self.cfg.border_radius))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .text_color(text)
                        .text_size(px(self.cfg.font_size))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(entry.label.clone()),
                );
            }
        }

        // Outer container is transparent; overlay window itself is transparent.
        // Font family is set here so it inherits to every chip (key, error,
        // fallback) uniformly; unset = GPUI platform default.
        let mut container = div()
            .flex()
            .flex_col()
            .size_full()
            .justify_end()
            .items_end()
            .p_4()
            .bg(rgba(0x00000000));
        if let Some(family) = &self.cfg.font_family {
            container = container.font_family(family.clone());
        }
        container.child(row)
    }
}

fn layer_shell_options(cfg: &Config) -> WindowOptions {
    let (anchor, margin) = match cfg.anchor {
        AnchorPreset::BottomRight => (
            Anchor::BOTTOM | Anchor::RIGHT,
            (px(0.0), px(cfg.margin_x), px(cfg.margin_y), px(0.0)),
        ),
        AnchorPreset::BottomLeft => (
            Anchor::BOTTOM | Anchor::LEFT,
            (px(0.0), px(0.0), px(cfg.margin_y), px(cfg.margin_x)),
        ),
        AnchorPreset::TopRight => (
            Anchor::TOP | Anchor::RIGHT,
            (px(cfg.margin_y), px(cfg.margin_x), px(0.0), px(0.0)),
        ),
        AnchorPreset::TopLeft => (
            Anchor::TOP | Anchor::LEFT,
            (px(cfg.margin_y), px(0.0), px(0.0), px(cfg.margin_x)),
        ),
        AnchorPreset::BottomCenter => (
            Anchor::BOTTOM,
            (px(0.0), px(0.0), px(cfg.margin_y), px(0.0)),
        ),
        AnchorPreset::TopCenter => (Anchor::TOP, (px(cfg.margin_y), px(0.0), px(0.0), px(0.0))),
    };

    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(cfg.width), px(cfg.height)),
        })),
        titlebar: None,
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: true,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "wkeys".to_string(),
            layer: Layer::Overlay,
            anchor,
            exclusive_zone: Some(px(0.0)),
            exclusive_edge: None,
            // CSS order: top, right, bottom, left.
            margin: Some(margin),
            keyboard_interactivity: KeyboardInteractivity::None,
        }),
        ..Default::default()
    }
}

/// Anchored bounds on the primary display, clamped to the display size.
fn fallback_bounds(cx: &App, cfg: &Config) -> Bounds<gpui::Pixels> {
    let win_size = size(px(cfg.width), px(cfg.height));
    let Some(display) = cx.primary_display() else {
        return Bounds::centered(None, win_size, cx);
    };
    let area = display.bounds();
    let width = win_size.width.min(area.size.width);
    let height = win_size.height.min(area.size.height);
    let origin_x = match cfg.anchor {
        AnchorPreset::BottomRight | AnchorPreset::TopRight => {
            area.origin.x + area.size.width - width - px(cfg.margin_x)
        }
        AnchorPreset::BottomLeft | AnchorPreset::TopLeft => area.origin.x + px(cfg.margin_x),
        AnchorPreset::BottomCenter | AnchorPreset::TopCenter => {
            area.origin.x + (area.size.width - width) / 2.0
        }
    };
    let origin_y = match cfg.anchor {
        AnchorPreset::BottomRight | AnchorPreset::BottomLeft | AnchorPreset::BottomCenter => {
            area.origin.y + area.size.height - height - px(cfg.margin_y)
        }
        AnchorPreset::TopRight | AnchorPreset::TopLeft | AnchorPreset::TopCenter => {
            area.origin.y + px(cfg.margin_y)
        }
    };
    Bounds {
        origin: point(origin_x, origin_y),
        size: size(width, height),
    }
}

fn normal_window_options(cx: &App, cfg: &Config) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(fallback_bounds(cx, cfg))),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: true,
        kind: WindowKind::Normal,
        ..Default::default()
    }
}

fn build_view(is_overlay: bool, cfg: Config, cx: &mut App) -> gpui::Entity<WKeys> {
    let view = cx.new(|cx| WKeys::new(is_overlay, cfg, cx));
    view.update(cx, |this, cx| this.poll_input(cx));
    view
}

fn main() {
    // Basic Wayland guard (layer-shell is Wayland-specific).
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || matches!(
            std::env::var("XDG_SESSION_TYPE"),
            Ok(v) if v.eq_ignore_ascii_case("wayland")
        );
    if !is_wayland {
        eprintln!("wkeys: this visualizer only supports Wayland sessions.");
        eprintln!("Tip: run inside a Wayland session (WAYLAND_DISPLAY must be set).");
        std::process::exit(1);
    }

    // Config: file defaults, overridden by CLI flags. Changes apply on restart.
    let cli = crate::config::parse_cli(&std::env::args().skip(1).collect::<Vec<_>>());
    let cfg_path = crate::config::config_path(cli.config_path.as_deref());
    let mut cfg = crate::config::load(&cfg_path);
    cfg.apply_cli(&cli);
    let cfg = std::rc::Rc::new(cfg);

    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let cfg = cfg.clone();
            // Preferred path: click-through layer-shell overlay. Compositors
            // without zwlr_layer_shell_v1 (e.g. GNOME Shell/Mutter) reject
            // this window — detect that and fall back to a normal window
            // instead of running windowless forever.
            let overlay_cfg = (*cfg).clone();
            let overlay = cx.open_window(layer_shell_options(&overlay_cfg), |_, cx| {
                build_view(true, overlay_cfg, cx)
            });

            cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                let cfg = cfg;
                match overlay.await {
                    Ok(_) => {}
                    Err(err) => {
                        eprintln!(
                            "wkeys: layer-shell overlay unavailable ({err:#}). \
                             Your compositor likely doesn't support wlr-layer-shell \
                             (GNOME Shell/Mutter doesn't). Falling back to a normal \
                             window — it won't be click-through or always-on-top."
                        );
                        let fallback = cx.update(|cx| {
                            let cfg = cfg.clone();
                            cx.open_window(normal_window_options(cx, &cfg), move |_, cx| {
                                build_view(false, (*cfg).clone(), cx)
                            })
                        });
                        if let Err(err) = fallback.await {
                            eprintln!("wkeys: failed to open fallback window: {err:#}");
                            cx.update(|cx| cx.quit());
                        }
                    }
                }
            })
            .detach();

            cx.activate(false);
        });
}
