//! The flyout, as data. [`build`] turns a snapshot into drawing commands and hit regions;
//! [`handle`] turns mouse and keyboard events into [`Action`]s. Nothing here knows about
//! Windows, so layout and input behaviour are tested on every platform.

use crate::model::{clamp01, percent, Device, Flow, Snapshot};
use crate::names;
use crate::theme::{rgb, Color, Theme};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Volume0,
    Volume1,
    Volume2,
    Volume3,
    VolumeMuted,
    Microphone,
    MicrophoneMuted,
    Route,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DrawCmd {
    /// A filled rectangle; a radius of half the size makes a circle.
    Fill {
        rect: Rect,
        radius: f32,
        color: Color,
    },
    /// One line of text, vertically centred in `rect`, cut with an ellipsis if too long.
    Text {
        rect: Rect,
        text: String,
        size: f32,
        bold: bool,
        color: Color,
        align: Align,
    },
    Icon {
        rect: Rect,
        glyph: Glyph,
        size: f32,
        color: Color,
    },
    /// The icon of the app with this key, supplied by the platform layer.
    AppIcon {
        rect: Rect,
        key: String,
        opacity: f32,
    },
    PushClip(Rect),
    PopClip,
}

impl DrawCmd {
    pub fn offset(&mut self, dx: f32, dy: f32) {
        match self {
            DrawCmd::Fill { rect, .. }
            | DrawCmd::Text { rect, .. }
            | DrawCmd::Icon { rect, .. }
            | DrawCmd::AppIcon { rect, .. } => {
                *rect = rect.offset(dx, dy);
            }
            DrawCmd::PushClip(rect) => *rect = rect.offset(dx, dy),
            DrawCmd::PopClip => {}
        }
    }
}

/// Something the pointer or keyboard can act on. Indices refer to the snapshot the frame
/// was built from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    DeviceSlider { flow: Flow, device: usize },
    DeviceMute { flow: Flow, device: usize },
    MakeDefault { flow: Flow, device: usize },
    AppSlider { device: usize, app: usize },
    AppMute { device: usize, app: usize },
    AppRoute { device: usize, app: usize },
    Menu,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub rect: Rect,
    pub target: Target,
    /// For sliders: the track, so a pointer x can be turned into a value.
    pub track: Option<Rect>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    /// Height of everything, which can exceed `height` when the list scrolls.
    pub content_height: f32,
    pub cmds: Vec<DrawCmd>,
    pub hits: Vec<Hit>,
}

impl Frame {
    pub fn hit_at(&self, x: f32, y: f32) -> Option<&Hit> {
        if y < 0.0 || y >= self.height {
            return None;
        }
        self.hits.iter().find(|h| h.rect.contains(x, y))
    }

    pub fn hit_for(&self, target: &Target) -> Option<&Hit> {
        self.hits.iter().find(|h| h.target == *target)
    }

    fn max_scroll(&self) -> f32 {
        (self.content_height - self.height).max(0.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiState {
    pub hover: Option<Target>,
    /// The slider being dragged and its track at the moment the drag began.
    pub drag: Option<(Target, Rect)>,
    /// The slider the keyboard controls.
    pub focus: Option<Target>,
    /// Draw the focus ring. Set by keyboard use, cleared by the mouse, so clicking a
    /// slider does not leave a ring behind.
    pub focus_visible: bool,
    pub scroll: f32,
}

pub struct View<'a> {
    pub theme: &'a Theme,
    /// Physical pixels per logical pixel (1.0 at 96 dpi).
    pub scale: f32,
    /// Tallest the flyout may be, in physical pixels.
    pub max_height: f32,
    pub show_inputs: bool,
    /// Corner radius of the background, in logical pixels. The real window is rounded by
    /// Windows; the demo draws its own card.
    pub corner_radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SetDeviceVolume {
        flow: Flow,
        device_id: String,
        value: f32,
    },
    SetDeviceMute {
        flow: Flow,
        device_id: String,
        muted: bool,
    },
    SetDefault {
        flow: Flow,
        device_id: String,
    },
    SetAppVolume {
        device_id: String,
        app_key: String,
        value: f32,
    },
    SetAppMute {
        device_id: String,
        app_key: String,
        muted: bool,
    },
    OpenRouteMenu {
        device_id: String,
        app_key: String,
        pid: u32,
        anchor: Rect,
    },
    OpenMenu {
        anchor: Rect,
    },
    Close,
    Redraw,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    MouseMove {
        x: f32,
        y: f32,
    },
    MouseDown {
        x: f32,
        y: f32,
    },
    MouseUp,
    MouseLeave,
    /// Positive `notches` is the wheel turning away from the user.
    Wheel {
        x: f32,
        y: f32,
        notches: f32,
    },
    Key(Key),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Up,
    Down,
    Left,
    Right,
    Mute,
}

pub const WIDTH: f32 = 372.0;
const PAD: f32 = 14.0;
const HEADER: f32 = 38.0;
const TITLE_ROW: f32 = 28.0;
const SLIDER_ROW: f32 = 34.0;
const APP_ROW: f32 = 32.0;
/// Side of the app tile, in logical pixels. The platform layer extracts icons at this
/// size times the scale so they are drawn without resampling.
pub const TILE: f32 = 22.0;

struct Builder<'a> {
    view: &'a View<'a>,
    state: &'a UiState,
    cmds: Vec<DrawCmd>,
    hits: Vec<Hit>,
    /// Logical y of the next row, before scrolling.
    y: f32,
}

impl Builder<'_> {
    fn px(&self, v: f32) -> f32 {
        (v * self.view.scale).round()
    }

    /// Logical rectangle -> physical, scrolled.
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        // Sizes come from rounded edges, so neighbouring rows meet exactly at any scale.
        let (left, top) = (self.px(x), self.px(y));
        Rect::new(
            left,
            top - self.state.scroll.round(),
            self.px(x + w) - left,
            self.px(y + h) - top,
        )
    }

    fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        let radius = radius * self.view.scale;
        self.cmds.push(DrawCmd::Fill {
            rect,
            radius,
            color,
        });
    }

    fn text(&mut self, rect: Rect, text: &str, size: f32, bold: bool, color: Color, align: Align) {
        let size = size * self.view.scale;
        self.cmds.push(DrawCmd::Text {
            rect,
            text: text.to_string(),
            size,
            bold,
            color,
            align,
        });
    }

    fn icon(&mut self, rect: Rect, glyph: Glyph, size: f32, color: Color) {
        let size = size * self.view.scale;
        self.cmds.push(DrawCmd::Icon {
            rect,
            glyph,
            size,
            color,
        });
    }

    fn is_hot(&self, target: &Target) -> bool {
        self.state.hover.as_ref() == Some(target)
            || self.state.drag.as_ref().map(|d| &d.0) == Some(target)
    }

    fn divider(&mut self) {
        let t = self.view.theme;
        let line = self.rect(PAD, self.y + 4.0, WIDTH - 2.0 * PAD, 1.0);
        self.fill(
            Rect {
                h: line.h.max(1.0),
                ..line
            },
            0.0,
            t.divider,
        );
        self.y += 9.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn slider(
        &mut self,
        x0: f32,
        x1: f32,
        row_y: f32,
        row_h: f32,
        value: f32,
        peak: f32,
        muted: bool,
        target: Target,
    ) {
        let t = self.view.theme;
        let value = clamp01(value);
        let hot = self.is_hot(&target);
        let focused = self.state.focus_visible && self.state.focus.as_ref() == Some(&target);
        let cy = row_y + row_h / 2.0;
        let track = self.rect(x0, cy - 2.0, x1 - x0, 4.0);
        self.fill(track, 2.0, t.track);
        let filled = Rect {
            w: (track.w * value).round(),
            ..track
        };
        if filled.w > 0.0 {
            self.fill(filled, 2.0, if muted { t.muted } else { t.accent });
            let level = Rect {
                w: (filled.w * clamp01(peak)).round(),
                ..filled
            };
            if !muted && level.w >= 1.0 {
                self.fill(level, 2.0, t.peak);
            }
        }
        let (cx, cyp) = (track.x + filled.w, track.y + track.h / 2.0);
        let disc = |r: f32| Rect::new(cx - r, cyp - r, r * 2.0, r * 2.0);
        let r = self.px(if hot || focused { 8.0 } else { 6.5 });
        if focused {
            let ring = r + self.px(4.0);
            self.cmds.push(DrawCmd::Fill {
                rect: disc(ring),
                radius: ring,
                color: t.accent.alpha(110),
            });
        }
        let gap = r + self.px(2.5);
        self.cmds.push(DrawCmd::Fill {
            rect: disc(gap),
            radius: gap,
            color: t.background,
        });
        let knob = if muted { t.text_dim } else { t.text };
        self.cmds.push(DrawCmd::Fill {
            rect: disc(r),
            radius: r,
            color: knob,
        });
        let rect = self.rect(x0 - 9.0, row_y, x1 - x0 + 18.0, row_h);
        self.hits.push(Hit {
            rect,
            target,
            track: Some(track),
        });
    }

    fn value_label(&mut self, x: f32, row_y: f32, row_h: f32, value: f32, muted: bool, hot: bool) {
        let t = self.view.theme;
        let color = if hot && !muted { t.text } else { t.text_dim };
        let rect = self.rect(x, row_y, 34.0, row_h);
        self.text(
            rect,
            &percent(value).to_string(),
            12.5,
            false,
            color,
            Align::Right,
        );
    }

    fn device(&mut self, flow: Flow, index: usize, device: &Device, snapshot: &Snapshot) {
        let t = self.view.theme;
        let many = snapshot.devices(flow).len() > 1;
        let y = self.y;
        let badge_w = 100.0;
        let name = self.rect(PAD, y, WIDTH - 2.0 * PAD - badge_w - 6.0, TITLE_ROW);
        self.text(name, &device.name, 13.5, true, t.text, Align::Left);
        let badge = self.rect(WIDTH - PAD - badge_w, y, badge_w, TITLE_ROW);
        if device.is_default {
            if many {
                self.text(badge, "Default", 11.5, true, t.accent, Align::Right);
            }
        } else {
            let target = Target::MakeDefault {
                flow,
                device: index,
            };
            let color = if self.is_hot(&target) {
                t.text
            } else {
                t.text_dim
            };
            self.text(badge, "Make default", 11.5, false, color, Align::Right);
            self.hits.push(Hit {
                rect: badge,
                target,
                track: None,
            });
        }
        self.y += TITLE_ROW;

        let y = self.y;
        let mute = Target::DeviceMute {
            flow,
            device: index,
        };
        let button = self.rect(PAD - 5.0, y + 2.0, 30.0, 30.0);
        if self.is_hot(&mute) {
            self.fill(button, 6.0, t.hover);
        }
        let glyph = match (flow, device.muted) {
            (Flow::Input, false) => Glyph::Microphone,
            (Flow::Input, true) => Glyph::MicrophoneMuted,
            (Flow::Output, true) => Glyph::VolumeMuted,
            (Flow::Output, false) => match percent(device.volume) {
                0 => Glyph::Volume0,
                1..=33 => Glyph::Volume1,
                34..=66 => Glyph::Volume2,
                _ => Glyph::Volume3,
            },
        };
        let tint = if device.muted { t.text_dim } else { t.text };
        self.icon(button, glyph, 16.0, tint);
        self.hits.push(Hit {
            rect: button,
            target: mute,
            track: None,
        });

        let slider = Target::DeviceSlider {
            flow,
            device: index,
        };
        let hot = self.is_hot(&slider);
        let x1 = WIDTH - PAD - 42.0;
        self.slider(
            PAD + 34.0,
            x1,
            y,
            SLIDER_ROW,
            device.volume,
            device.peak,
            device.muted,
            slider,
        );
        self.value_label(
            WIDTH - PAD - 34.0,
            y,
            SLIDER_ROW,
            device.volume,
            device.muted,
            hot,
        );
        self.y += SLIDER_ROW;

        let can_route =
            flow == Flow::Output && snapshot.routing_available && snapshot.outputs.len() > 1;
        for (ai, app) in device.apps.iter().enumerate() {
            // System sounds always follow the default device; Windows cannot move them.
            // The row keeps the button's space so the numbers stay in one column.
            let routable = can_route && app.key != "system";
            let y = self.y;
            let slider = Target::AppSlider {
                device: index,
                app: ai,
            };
            let mute = Target::AppMute {
                device: index,
                app: ai,
            };
            let route = Target::AppRoute {
                device: index,
                app: ai,
            };
            let hot = self.is_hot(&slider);
            if hot || self.is_hot(&mute) || self.is_hot(&route) {
                let row = self.rect(PAD - 7.0, y, WIDTH - 2.0 * PAD + 14.0, APP_ROW);
                self.fill(row, 6.0, t.hover);
            }
            let tile = self.rect(PAD, y + 5.0, TILE, TILE);
            if app.has_icon {
                let opacity = if app.muted { 0.35 } else { 1.0 };
                self.cmds.push(DrawCmd::AppIcon {
                    rect: tile,
                    key: app.key.clone(),
                    opacity,
                });
            } else {
                let tile_color = if app.muted {
                    t.track
                } else {
                    t.tiles[names::hue_index(&app.name, t.tiles.len())]
                };
                self.fill(tile, 5.0, tile_color);
                let ink = if app.muted { t.text_dim } else { rgb(0xFFFFFF) };
                if app.key == "system" {
                    // Windows' own sounds have no program behind them; show a speaker.
                    self.icon(tile, Glyph::Volume2, 12.0, ink);
                } else {
                    self.text(
                        tile,
                        &names::monogram(&app.name),
                        10.0,
                        true,
                        ink,
                        Align::Center,
                    );
                }
            }
            self.hits.push(Hit {
                rect: self.rect(PAD - 4.0, y, 30.0, APP_ROW),
                target: mute,
                track: None,
            });

            let label = self.rect(PAD + 31.0, y, 104.0, APP_ROW);
            let label_color = if app.muted { t.text_dim } else { t.text };
            self.text(label, &app.name, 12.5, false, label_color, Align::Left);

            let right = if can_route { 68.0 } else { 42.0 };
            let x1 = WIDTH - PAD - right;
            self.slider(
                PAD + 142.0,
                x1,
                y,
                APP_ROW,
                app.volume,
                app.peak,
                app.muted,
                slider,
            );
            self.value_label(x1 + 8.0, y, APP_ROW, app.volume, app.muted, hot);
            if routable {
                let button = self.rect(WIDTH - PAD - 24.0, y + 4.0, 24.0, 24.0);
                let route_hot = self.is_hot(&route);
                if route_hot {
                    self.fill(button, 5.0, t.divider);
                }
                self.icon(
                    button,
                    Glyph::Route,
                    13.0,
                    if route_hot { t.text } else { t.text_dim },
                );
                self.hits.push(Hit {
                    rect: button,
                    target: route,
                    track: None,
                });
            }
            self.y += APP_ROW;
        }
        self.y += 6.0;
    }
}

/// Lay out the whole flyout for one snapshot.
pub fn build(snapshot: &Snapshot, state: &UiState, view: &View) -> Frame {
    let t = view.theme;
    let mut b = Builder {
        view,
        state,
        cmds: Vec::new(),
        hits: Vec::new(),
        y: 0.0,
    };
    let width = b.px(WIDTH);

    // Header.
    let title = b.rect(PAD, 0.0, 200.0, HEADER);
    b.text(title, "Lineout", 12.0, true, t.text_dim, Align::Left);
    let menu = b.rect(WIDTH - PAD - 26.0, 6.0, 28.0, 26.0);
    let menu_hot = b.is_hot(&Target::Menu);
    if menu_hot {
        b.fill(menu, 6.0, t.hover);
    }
    b.icon(
        menu,
        Glyph::Menu,
        14.0,
        if menu_hot { t.text } else { t.text_dim },
    );
    b.hits.push(Hit {
        rect: menu,
        target: Target::Menu,
        track: None,
    });
    b.y = HEADER;

    if snapshot.outputs.is_empty() {
        let note = b.rect(PAD, b.y, WIDTH - 2.0 * PAD, 44.0);
        b.text(
            note,
            "No output devices are active.",
            12.5,
            false,
            t.text_dim,
            Align::Left,
        );
        b.y += 44.0;
    }
    for (i, device) in snapshot.outputs.iter().enumerate() {
        if i > 0 {
            b.divider();
        }
        b.device(Flow::Output, i, device, snapshot);
    }
    if view.show_inputs && !snapshot.inputs.is_empty() {
        b.divider();
        let label = b.rect(PAD, b.y, 200.0, 22.0);
        b.text(label, "INPUT", 10.5, true, t.text_dim, Align::Left);
        b.y += 22.0;
        for (i, device) in snapshot.inputs.iter().enumerate() {
            b.device(Flow::Input, i, device, snapshot);
        }
    }
    b.y += PAD - 6.0;

    let content_height = b.px(b.y);
    let height = content_height.min(view.max_height.max(b.px(HEADER)));
    let window = Rect::new(0.0, 0.0, width, height);
    let mut cmds = Vec::with_capacity(b.cmds.len() + 3);
    cmds.push(DrawCmd::Fill {
        rect: window,
        radius: view.corner_radius * view.scale,
        color: t.background,
    });
    cmds.push(DrawCmd::PushClip(window));
    cmds.append(&mut b.cmds);
    cmds.push(DrawCmd::PopClip);
    Frame {
        width,
        height,
        content_height,
        cmds,
        hits: b.hits,
    }
}

fn slider_value(snapshot: &Snapshot, target: &Target) -> Option<f32> {
    match target {
        Target::DeviceSlider { flow, device } => Some(snapshot.devices(*flow).get(*device)?.volume),
        Target::AppSlider { device, app } => {
            Some(snapshot.outputs.get(*device)?.apps.get(*app)?.volume)
        }
        _ => None,
    }
}

fn volume_action(snapshot: &Snapshot, target: &Target, value: f32) -> Option<Action> {
    let value = (clamp01(value) * 100.0).round() / 100.0;
    match target {
        Target::DeviceSlider { flow, device } => {
            let d = snapshot.devices(*flow).get(*device)?;
            Some(Action::SetDeviceVolume {
                flow: *flow,
                device_id: d.id.clone(),
                value,
            })
        }
        Target::AppSlider { device, app } => {
            let d = snapshot.outputs.get(*device)?;
            let a = d.apps.get(*app)?;
            Some(Action::SetAppVolume {
                device_id: d.id.clone(),
                app_key: a.key.clone(),
                value,
            })
        }
        _ => None,
    }
}

fn mute_action(snapshot: &Snapshot, target: &Target) -> Option<Action> {
    match target {
        Target::DeviceMute { flow, device } | Target::DeviceSlider { flow, device } => {
            let d = snapshot.devices(*flow).get(*device)?;
            Some(Action::SetDeviceMute {
                flow: *flow,
                device_id: d.id.clone(),
                muted: !d.muted,
            })
        }
        Target::AppMute { device, app } | Target::AppSlider { device, app } => {
            let d = snapshot.outputs.get(*device)?;
            let a = d.apps.get(*app)?;
            Some(Action::SetAppMute {
                device_id: d.id.clone(),
                app_key: a.key.clone(),
                muted: !a.muted,
            })
        }
        _ => None,
    }
}

/// Emit a volume change only when it moves the value by at least a whole percent.
fn changed_volume(snapshot: &Snapshot, target: &Target, value: f32) -> Option<Action> {
    let current = slider_value(snapshot, target)?;
    if percent(current) == percent(value) {
        return None;
    }
    volume_action(snapshot, target, value)
}

fn value_at(track: &Rect, x: f32) -> f32 {
    if track.w <= 0.0 {
        return 0.0;
    }
    clamp01((x - track.x) / track.w)
}

/// React to one input event. `step` is the volume change for a wheel notch or arrow key.
pub fn handle(
    event: Event,
    frame: &Frame,
    snapshot: &Snapshot,
    state: &mut UiState,
    step: f32,
) -> Vec<Action> {
    let mut out = Vec::new();
    match event {
        Event::MouseMove { x, y } => {
            if let Some((target, track)) = &state.drag {
                out.extend(changed_volume(snapshot, target, value_at(track, x)));
            } else {
                let hover = frame.hit_at(x, y).map(|h| h.target.clone());
                if hover != state.hover {
                    state.hover = hover;
                    out.push(Action::Redraw);
                }
            }
        }
        Event::MouseDown { x, y } => {
            let Some(hit) = frame.hit_at(x, y) else {
                return out;
            };
            let target = hit.target.clone();
            match (&target, hit.track) {
                (Target::DeviceSlider { .. } | Target::AppSlider { .. }, Some(track)) => {
                    out.extend(changed_volume(snapshot, &target, value_at(&track, x)));
                    state.focus = Some(target.clone());
                    state.focus_visible = false;
                    state.drag = Some((target, track));
                    out.push(Action::Redraw);
                }
                (Target::DeviceMute { .. } | Target::AppMute { .. }, _) => {
                    out.extend(mute_action(snapshot, &target));
                }
                (Target::MakeDefault { flow, device }, _) => {
                    if let Some(d) = snapshot.devices(*flow).get(*device) {
                        out.push(Action::SetDefault {
                            flow: *flow,
                            device_id: d.id.clone(),
                        });
                    }
                }
                (Target::AppRoute { device, app }, _) => {
                    let found = snapshot
                        .outputs
                        .get(*device)
                        .and_then(|d| Some((d, d.apps.get(*app)?)));
                    if let Some((d, a)) = found {
                        out.push(Action::OpenRouteMenu {
                            device_id: d.id.clone(),
                            app_key: a.key.clone(),
                            pid: a.pid,
                            anchor: hit.rect,
                        });
                    }
                }
                (Target::Menu, _) => out.push(Action::OpenMenu { anchor: hit.rect }),
                _ => {}
            }
        }
        Event::MouseUp => {
            if state.drag.take().is_some() {
                out.push(Action::Redraw);
            }
        }
        Event::MouseLeave => {
            if state.hover.take().is_some() {
                out.push(Action::Redraw);
            }
        }
        Event::Wheel { x, y, notches } => {
            let over_slider = frame.hit_at(x, y).filter(|h| h.track.is_some());
            if let Some(hit) = over_slider {
                if let Some(current) = slider_value(snapshot, &hit.target) {
                    out.extend(changed_volume(
                        snapshot,
                        &hit.target,
                        current + notches * step,
                    ));
                }
            } else {
                let line = 48.0 * frame.width / WIDTH;
                let scroll = (state.scroll - notches * line).clamp(0.0, frame.max_scroll());
                if scroll != state.scroll {
                    state.scroll = scroll;
                    out.push(Action::Redraw);
                }
            }
        }
        Event::Key(key) => match key {
            Key::Escape => out.push(Action::Close),
            Key::Up | Key::Down => {
                let sliders: Vec<&Target> = frame
                    .hits
                    .iter()
                    .filter(|h| h.track.is_some())
                    .map(|h| &h.target)
                    .collect();
                if !sliders.is_empty() {
                    let at = state
                        .focus
                        .as_ref()
                        .and_then(|f| sliders.iter().position(|t| *t == f));
                    let next = match (at, key) {
                        (None, Key::Down) => 0,
                        (None, _) => sliders.len() - 1,
                        (Some(i), Key::Down) => (i + 1).min(sliders.len() - 1),
                        (Some(i), _) => i.saturating_sub(1),
                    };
                    state.focus = Some(sliders[next].clone());
                    state.focus_visible = true;
                    out.push(Action::Redraw);
                }
            }
            Key::Left | Key::Right => {
                state.focus_visible = state.focus.is_some();
                if let Some(target) = &state.focus {
                    if let Some(current) = slider_value(snapshot, target) {
                        let delta = if key == Key::Right { step } else { -step };
                        out.extend(changed_volume(snapshot, target, current + delta));
                    }
                }
            }
            Key::Mute => {
                if let Some(target) = &state.focus {
                    out.extend(mute_action(snapshot, target));
                }
            }
        },
    }
    out
}

/// Keep stale references from pointing at the wrong row after the snapshot changed shape.
pub fn reconcile(state: &mut UiState, frame: &Frame) {
    let alive = |t: &Target| frame.hit_for(t).is_some();
    if state.hover.as_ref().is_some_and(|t| !alive(t)) {
        state.hover = None;
    }
    if state.focus.as_ref().is_some_and(|t| !alive(t)) {
        state.focus = None;
    }
    if state.drag.as_ref().is_some_and(|d| !alive(&d.0)) {
        state.drag = None;
    }
    state.scroll = state.scroll.clamp(0.0, frame.max_scroll());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{apply_to_snapshot, perform, AudioBackend, FakeBackend};

    struct Rig {
        backend: FakeBackend,
        snap: Snapshot,
        state: UiState,
        theme: Theme,
        scale: f32,
        max_height: f32,
    }

    impl Rig {
        fn new() -> Self {
            let mut backend = FakeBackend::sample();
            let snap = backend.snapshot().unwrap();
            Self {
                backend,
                snap,
                state: UiState::default(),
                theme: Theme::dark(),
                scale: 1.0,
                max_height: 2000.0,
            }
        }

        fn frame(&self) -> Frame {
            let view = View {
                theme: &self.theme,
                scale: self.scale,
                max_height: self.max_height,
                show_inputs: true,
                corner_radius: 0.0,
            };
            build(&self.snap, &self.state, &view)
        }

        fn send(&mut self, event: Event) -> Vec<Action> {
            let frame = self.frame();
            let actions = handle(event, &frame, &self.snap, &mut self.state, 0.02);
            for a in &actions {
                perform(&mut self.backend, a).unwrap();
                apply_to_snapshot(&mut self.snap, a);
            }
            actions
        }

        fn hit(&self, target: Target) -> Hit {
            self.frame().hit_for(&target).cloned().unwrap()
        }
    }

    const SPOTIFY: Target = Target::AppSlider { device: 0, app: 0 };

    #[test]
    fn frame_has_expected_shape() {
        let rig = Rig::new();
        let f = rig.frame();
        assert_eq!(f.width, WIDTH);
        assert_eq!(f.height, f.content_height);
        let sliders = f.hits.iter().filter(|h| h.track.is_some()).count();
        assert_eq!(sliders, 2 + 5 + 1, "two outputs, five apps, one input");
        let routes = f
            .hits
            .iter()
            .filter(|h| matches!(h.target, Target::AppRoute { .. }))
            .count();
        assert_eq!(routes, 4, "every app except system sounds");
        assert!(matches!(f.cmds.first(), Some(DrawCmd::Fill { .. })));
        assert!(matches!(f.cmds.last(), Some(DrawCmd::PopClip)));
    }

    #[test]
    fn hit_regions_stay_inside_and_never_overlap() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            let mut rig = Rig::new();
            rig.scale = scale;
            let f = rig.frame();
            for (i, a) in f.hits.iter().enumerate() {
                assert!(
                    a.rect.x >= 0.0 && a.rect.x + a.rect.w <= f.width,
                    "{:?} at {scale}",
                    a.target
                );
                assert!(a.rect.w > 0.0 && a.rect.h > 0.0);
                for b in &f.hits[i + 1..] {
                    let apart = a.rect.x + a.rect.w <= b.rect.x
                        || b.rect.x + b.rect.w <= a.rect.x
                        || a.rect.y + a.rect.h <= b.rect.y
                        || b.rect.y + b.rect.h <= a.rect.y;
                    assert!(
                        apart,
                        "{:?} overlaps {:?} at scale {scale}",
                        a.target, b.target
                    );
                }
            }
        }
    }

    #[test]
    fn everything_drawn_is_finite_and_inside_the_width() {
        let rig = Rig::new();
        let f = rig.frame();
        for cmd in &f.cmds {
            if let DrawCmd::Fill { rect, .. }
            | DrawCmd::Text { rect, .. }
            | DrawCmd::Icon { rect, .. }
            | DrawCmd::AppIcon { rect, .. } = cmd
            {
                assert!(
                    rect.x.is_finite()
                        && rect.y.is_finite()
                        && rect.w.is_finite()
                        && rect.h.is_finite()
                );
                assert!(
                    rect.x >= -1.0 && rect.x + rect.w <= f.width + 1.0,
                    "{cmd:?}"
                );
            }
        }
    }

    #[test]
    fn clicking_a_track_sets_that_volume() {
        let mut rig = Rig::new();
        let track = rig.hit(SPOTIFY).track.unwrap();
        let (x, y) = (track.x + track.w * 0.25, track.y + 2.0);
        let actions = rig.send(Event::MouseDown { x, y });
        assert!(actions.iter().any(
            |a| matches!(a, Action::SetAppVolume { value, .. } if (*value - 0.25).abs() < 0.011)
        ));
        assert_eq!(percent(rig.backend.state.outputs[0].apps[0].volume), 25);
    }

    #[test]
    fn dragging_follows_the_pointer_and_clamps_at_the_ends() {
        let mut rig = Rig::new();
        let track = rig.hit(SPOTIFY).track.unwrap();
        let y = track.y + 2.0;
        rig.send(Event::MouseDown {
            x: track.x + track.w * 0.8,
            y,
        });
        rig.send(Event::MouseMove {
            x: track.x + track.w * 0.5,
            y: y + 300.0,
        });
        assert_eq!(percent(rig.backend.state.outputs[0].apps[0].volume), 50);
        rig.send(Event::MouseMove { x: -5000.0, y });
        assert_eq!(rig.backend.state.outputs[0].apps[0].volume, 0.0);
        rig.send(Event::MouseMove { x: 5000.0, y });
        assert_eq!(rig.backend.state.outputs[0].apps[0].volume, 1.0);
        rig.send(Event::MouseUp);
        assert!(rig.state.drag.is_none());
        rig.send(Event::MouseMove { x: track.x, y });
        assert_eq!(
            rig.backend.state.outputs[0].apps[0].volume, 1.0,
            "no change after release"
        );
    }

    #[test]
    fn sub_percent_moves_send_nothing() {
        let mut rig = Rig::new();
        let track = rig.hit(SPOTIFY).track.unwrap();
        let x = track.x + track.w * 0.8;
        rig.send(Event::MouseDown { x, y: track.y });
        let actions = rig.send(Event::MouseMove {
            x: x + 0.2,
            y: track.y,
        });
        assert!(actions.is_empty());
    }

    #[test]
    fn mute_buttons_toggle() {
        let mut rig = Rig::new();
        for target in [
            Target::DeviceMute {
                flow: Flow::Output,
                device: 0,
            },
            Target::AppMute { device: 0, app: 1 },
        ] {
            let (x, y) = rig.hit(target).rect.center();
            rig.send(Event::MouseDown { x, y });
        }
        assert!(rig.backend.state.outputs[0].muted);
        assert!(rig.backend.state.outputs[0].apps[1].muted);
        let (x, y) = rig
            .hit(Target::DeviceMute {
                flow: Flow::Output,
                device: 0,
            })
            .rect
            .center();
        rig.send(Event::MouseDown { x, y });
        assert!(!rig.backend.state.outputs[0].muted);
    }

    #[test]
    fn make_default_switches_and_the_button_moves() {
        let mut rig = Rig::new();
        let target = Target::MakeDefault {
            flow: Flow::Output,
            device: 1,
        };
        let (x, y) = rig.hit(target.clone()).rect.center();
        rig.send(Event::MouseDown { x, y });
        assert!(rig.backend.state.outputs[1].is_default);
        assert!(!rig.backend.state.outputs[0].is_default);
        let f = rig.frame();
        assert!(f.hit_for(&target).is_none());
        assert!(f
            .hit_for(&Target::MakeDefault {
                flow: Flow::Output,
                device: 0
            })
            .is_some());
    }

    #[test]
    fn route_button_reports_app_and_pid() {
        let mut rig = Rig::new();
        let (x, y) = rig
            .hit(Target::AppRoute { device: 0, app: 2 })
            .rect
            .center();
        let actions = rig.send(Event::MouseDown { x, y });
        assert!(
            matches!(&actions[..], [Action::OpenRouteMenu { pid: 4300, device_id, .. }] if device_id == "speakers")
        );
    }

    #[test]
    fn no_route_buttons_without_routing_or_with_one_device() {
        let mut rig = Rig::new();
        rig.snap.routing_available = false;
        assert!(!rig
            .frame()
            .hits
            .iter()
            .any(|h| matches!(h.target, Target::AppRoute { .. })));
        let mut rig = Rig::new();
        rig.snap.outputs.truncate(1);
        assert!(!rig
            .frame()
            .hits
            .iter()
            .any(|h| matches!(h.target, Target::AppRoute { .. })));
    }

    #[test]
    fn wheel_over_a_slider_steps_it() {
        let mut rig = Rig::new();
        let (x, y) = rig.hit(SPOTIFY).rect.center();
        rig.send(Event::Wheel { x, y, notches: 1.0 });
        assert_eq!(percent(rig.backend.state.outputs[0].apps[0].volume), 82);
        rig.send(Event::Wheel {
            x,
            y,
            notches: -3.0,
        });
        assert_eq!(percent(rig.backend.state.outputs[0].apps[0].volume), 76);
        for _ in 0..40 {
            rig.send(Event::Wheel { x, y, notches: 1.0 });
        }
        assert_eq!(rig.backend.state.outputs[0].apps[0].volume, 1.0);
    }

    #[test]
    fn wheel_elsewhere_scrolls_only_when_there_is_overflow() {
        let mut rig = Rig::new();
        assert!(rig
            .send(Event::Wheel {
                x: 20.0,
                y: 10.0,
                notches: -1.0
            })
            .is_empty());
        rig.max_height = 200.0;
        let f = rig.frame();
        assert_eq!(f.height, 200.0);
        assert!(f.content_height > 200.0);
        rig.send(Event::Wheel {
            x: 20.0,
            y: 10.0,
            notches: -1.0,
        });
        assert_eq!(rig.state.scroll, 48.0);
        for _ in 0..50 {
            rig.send(Event::Wheel {
                x: 20.0,
                y: 10.0,
                notches: -1.0,
            });
        }
        assert_eq!(rig.state.scroll, f.content_height - 200.0);
        for _ in 0..50 {
            rig.send(Event::Wheel {
                x: 20.0,
                y: 10.0,
                notches: 1.0,
            });
        }
        assert_eq!(rig.state.scroll, 0.0);
    }

    #[test]
    fn clicks_below_a_clipped_flyout_hit_nothing() {
        let mut rig = Rig::new();
        rig.max_height = 120.0;
        let f = rig.frame();
        assert!(f.hit_at(100.0, 300.0).is_none());
    }

    #[test]
    fn keyboard_walks_sliders_and_adjusts() {
        let mut rig = Rig::new();
        rig.send(Event::Key(Key::Down));
        assert_eq!(
            rig.state.focus,
            Some(Target::DeviceSlider {
                flow: Flow::Output,
                device: 0
            })
        );
        rig.send(Event::Key(Key::Down));
        assert_eq!(rig.state.focus, Some(SPOTIFY));
        rig.send(Event::Key(Key::Right));
        assert_eq!(percent(rig.backend.state.outputs[0].apps[0].volume), 82);
        rig.send(Event::Key(Key::Left));
        rig.send(Event::Key(Key::Left));
        assert_eq!(percent(rig.backend.state.outputs[0].apps[0].volume), 78);
        rig.send(Event::Key(Key::Mute));
        assert!(rig.backend.state.outputs[0].apps[0].muted);
        rig.send(Event::Key(Key::Up));
        rig.send(Event::Key(Key::Up));
        rig.send(Event::Key(Key::Up));
        assert_eq!(
            rig.state.focus,
            Some(Target::DeviceSlider {
                flow: Flow::Output,
                device: 0
            })
        );
        for _ in 0..30 {
            rig.send(Event::Key(Key::Down));
        }
        assert_eq!(
            rig.state.focus,
            Some(Target::DeviceSlider {
                flow: Flow::Input,
                device: 0
            })
        );
    }

    #[test]
    fn apps_with_an_icon_draw_it_instead_of_a_letter_tile() {
        let mut rig = Rig::new();
        rig.snap.outputs[0].apps[0].has_icon = true;
        rig.snap.outputs[0].apps[1].has_icon = true;
        rig.snap.outputs[0].apps[1].muted = true;
        let f = rig.frame();
        let icons: Vec<(&str, f32, &Rect)> = f
            .cmds
            .iter()
            .filter_map(|c| match c {
                DrawCmd::AppIcon { key, opacity, rect } => Some((key.as_str(), *opacity, rect)),
                _ => None,
            })
            .collect();
        assert_eq!(icons.len(), 2);
        assert_eq!((icons[0].0, icons[0].1), ("c:\\apps\\spotify.exe", 1.0));
        assert!(icons[1].1 < 0.5, "a muted app's icon is dimmed");
        assert_eq!(
            (icons[0].2.w, icons[0].2.h),
            (TILE, TILE),
            "drawn at exactly the extracted size"
        );
        let letters = |f: &Frame, l: &str| {
            f.cmds
                .iter()
                .filter(
                    |c| matches!(c, DrawCmd::Text { text, align: Align::Center, .. } if text == l),
                )
                .count()
        };
        assert_eq!(letters(&f, "S"), 0, "no letter tile for Spotify");
        assert_eq!(letters(&f, "AC"), 1, "apps without an icon keep their tile");
        // The tile is still the mute button.
        let (x, y) = rig.hit(Target::AppMute { device: 0, app: 0 }).rect.center();
        rig.send(Event::MouseDown { x, y });
        assert!(rig.backend.state.outputs[0].apps[0].muted);
    }

    #[test]
    fn focus_ring_shows_for_the_keyboard_only() {
        let mut rig = Rig::new();
        let track = rig.hit(SPOTIFY).track.unwrap();
        rig.send(Event::MouseDown {
            x: track.x + 10.0,
            y: track.y,
        });
        rig.send(Event::MouseUp);
        assert_eq!(rig.state.focus, Some(SPOTIFY));
        assert!(!rig.state.focus_visible, "a click must not leave a ring");
        rig.send(Event::Key(Key::Right));
        assert!(
            rig.state.focus_visible,
            "arrow keys show which slider they move"
        );
    }

    #[test]
    fn value_labels_share_one_column_per_device() {
        let rig = Rig::new();
        let f = rig.frame();
        let right_edge = |label: &str| {
            f.cmds.iter().find_map(|c| match c {
                DrawCmd::Text {
                    rect,
                    text,
                    align: Align::Right,
                    ..
                } if text == label => Some(rect.x + rect.w),
                _ => None,
            })
        };
        assert_eq!(
            right_edge("80"),
            right_edge("30"),
            "Spotify and System sounds line up"
        );
    }

    #[test]
    fn arrows_without_focus_change_nothing() {
        let mut rig = Rig::new();
        assert!(rig.send(Event::Key(Key::Right)).is_empty());
        assert!(rig.send(Event::Key(Key::Mute)).is_empty());
    }

    #[test]
    fn escape_closes() {
        let mut rig = Rig::new();
        assert_eq!(rig.send(Event::Key(Key::Escape)), vec![Action::Close]);
    }

    #[test]
    fn hover_redraws_once_per_change() {
        let mut rig = Rig::new();
        let (x, y) = rig.hit(SPOTIFY).rect.center();
        assert_eq!(rig.send(Event::MouseMove { x, y }), vec![Action::Redraw]);
        assert!(rig.send(Event::MouseMove { x: x + 1.0, y }).is_empty());
        assert_eq!(rig.send(Event::MouseLeave), vec![Action::Redraw]);
        assert!(rig.send(Event::MouseLeave).is_empty());
    }

    #[test]
    fn stale_targets_are_dropped_when_rows_disappear() {
        let mut rig = Rig::new();
        rig.state.focus = Some(Target::AppSlider { device: 1, app: 0 });
        rig.state.hover = Some(Target::AppMute { device: 1, app: 0 });
        rig.state.drag = Some((Target::AppSlider { device: 1, app: 0 }, Rect::default()));
        rig.state.scroll = 900.0;
        rig.snap.outputs[1].apps.clear();
        let f = rig.frame();
        reconcile(&mut rig.state, &f);
        // The frame above was laid out with the oversized scroll; lay out again for the check.
        let f = rig.frame();
        reconcile(&mut rig.state, &f);
        assert_eq!(rig.state, UiState::default());
    }

    #[test]
    fn events_on_a_stale_frame_never_panic() {
        let mut rig = Rig::new();
        let frame = rig.frame();
        rig.snap.outputs.clear();
        rig.snap.inputs.clear();
        let mut state = UiState::default();
        for hit in &frame.hits {
            let (x, y) = hit.rect.center();
            for event in [
                Event::MouseDown { x, y },
                Event::Wheel { x, y, notches: 1.0 },
                Event::MouseMove { x, y },
            ] {
                let actions = handle(event, &frame, &rig.snap, &mut state, 0.02);
                assert!(actions
                    .iter()
                    .all(|a| matches!(a, Action::Redraw | Action::OpenMenu { .. })));
            }
        }
    }

    #[test]
    fn empty_machine_still_lays_out() {
        let mut rig = Rig::new();
        rig.snap = Snapshot::default();
        let f = rig.frame();
        assert!(f.height > 0.0);
        assert!(f
            .cmds
            .iter()
            .any(|c| matches!(c, DrawCmd::Text { text, .. } if text.contains("No output"))));
    }

    #[test]
    fn random_input_never_panics_or_leaves_range() {
        let mut rig = Rig::new();
        let mut seed = 99u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for i in 0..6000 {
            let f = rig.frame();
            let x = (next() % 500) as f32 - 60.0;
            let y = (next() % 700) as f32 - 60.0;
            let event = match next() % 9 {
                0 => Event::MouseDown { x, y },
                1 => Event::MouseUp,
                2 => Event::Wheel {
                    x,
                    y,
                    notches: (next() % 7) as f32 - 3.0,
                },
                3 => Event::Key(
                    [Key::Up, Key::Down, Key::Left, Key::Right, Key::Mute][(next() % 5) as usize],
                ),
                4 => Event::MouseLeave,
                _ => Event::MouseMove { x, y },
            };
            rig.send(event);
            if i % 500 == 0 {
                rig.max_height = 150.0 + (next() % 600) as f32;
                rig.scale = [1.0, 1.5, 2.0][(next() % 3) as usize];
            }
            let _ = f;
            for d in rig
                .backend
                .state
                .outputs
                .iter()
                .chain(rig.backend.state.inputs.iter())
            {
                assert!((0.0..=1.0).contains(&d.volume));
                assert!(d.apps.iter().all(|a| (0.0..=1.0).contains(&a.volume)));
            }
            let f = rig.frame();
            reconcile(&mut rig.state, &f);
        }
    }
}
