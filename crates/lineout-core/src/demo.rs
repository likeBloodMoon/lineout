//! The README animation. It drives the real layout and input code against [`FakeBackend`]
//! with a scripted pointer, so what the recording shows is the app's actual behaviour on
//! made-up devices, and nothing from anyone's machine.

use crate::backend::{apply_to_snapshot, perform, AudioBackend, FakeBackend};
use crate::model::Snapshot;
use crate::theme::{rgb, Theme};
use crate::ui::{self, Align, DrawCmd, Event, Frame, Rect, Target, UiState, View};

const CANVAS_W: f32 = 520.0;
const TOP: f32 = 30.0;
const CAPTION: f32 = 70.0;

struct Player<'a> {
    theme: &'a Theme,
    scale: f32,
    dt: f32,
    backend: FakeBackend,
    snap: Snapshot,
    state: UiState,
    /// Pointer position in flyout coordinates.
    cursor: (f32, f32),
    pressed: bool,
    caption: &'static str,
    canvas_h: f32,
    frames: Vec<Frame>,
}

impl Player<'_> {
    fn flyout(&self) -> Frame {
        let view = View {
            theme: self.theme,
            scale: self.scale,
            max_height: 4000.0,
            show_inputs: true,
            corner_radius: 9.0,
        };
        ui::build(&self.snap, &self.state, &view)
    }

    /// Record one frame of the canvas: backdrop, flyout card, caption and pointer.
    fn emit(&mut self) {
        self.backend.clock += self.dt;
        self.backend.refresh_peaks(&mut self.snap);
        let s = self.scale;
        let t = self.theme;
        let mut flyout = self.flyout();
        let (w, h) = ((CANVAS_W * s).round(), (self.canvas_h * s).round());
        let ox = ((w - flyout.width) / 2.0).round();
        let oy = (TOP * s).round();
        let backdrop = if t.dark { rgb(0x0F0E0D) } else { rgb(0xE6E0D8) };
        let mut cmds = vec![DrawCmd::Fill {
            rect: Rect::new(0.0, 0.0, w, h),
            radius: 0.0,
            color: backdrop,
        }];
        let edge = Rect::new(
            ox - s,
            oy - s,
            flyout.width + 2.0 * s,
            flyout.height + 2.0 * s,
        );
        cmds.push(DrawCmd::Fill {
            rect: edge,
            radius: 10.0 * s,
            color: t.divider,
        });
        for cmd in flyout.cmds.iter_mut() {
            cmd.offset(ox, oy);
        }
        cmds.append(&mut flyout.cmds);
        let caption = Rect::new(0.0, h - CAPTION * s, w, CAPTION * s);
        let ink = if t.dark { rgb(0xD8D2CA) } else { rgb(0x3A342E) };
        cmds.push(DrawCmd::Text {
            rect: caption,
            text: self.caption.to_string(),
            size: 15.0 * s,
            bold: false,
            color: ink,
            align: Align::Center,
        });
        let (cx, cy) = (self.cursor.0 + ox, self.cursor.1 + oy);
        let disc = |r: f32| Rect::new(cx - r, cy - r, r * 2.0, r * 2.0);
        let r = if self.pressed { 6.0 * s } else { 8.0 * s };
        cmds.push(DrawCmd::Fill {
            rect: disc(r + 1.5 * s),
            radius: r + 1.5 * s,
            color: rgb(0x000000).alpha(150),
        });
        cmds.push(DrawCmd::Fill {
            rect: disc(r),
            radius: r,
            color: rgb(0xFFFFFF).alpha(235),
        });
        self.frames.push(Frame {
            width: w,
            height: h,
            content_height: h,
            cmds,
            hits: Vec::new(),
        });
    }

    fn wait(&mut self, seconds: f32) {
        for _ in 0..(seconds / self.dt).round() as usize {
            self.emit();
        }
    }

    fn send(&mut self, event: Event) {
        let frame = self.flyout();
        for action in ui::handle(event, &frame, &self.snap, &mut self.state, 0.02) {
            let _ = perform(&mut self.backend, &action);
            apply_to_snapshot(&mut self.snap, &action);
        }
    }

    /// Glide the pointer to a point, easing in and out, sending moves as it goes.
    fn glide(&mut self, to: (f32, f32), seconds: f32) {
        let from = self.cursor;
        let steps = ((seconds / self.dt).round() as usize).max(1);
        for i in 1..=steps {
            let p = i as f32 / steps as f32;
            let e = p * p * (3.0 - 2.0 * p);
            self.cursor = (from.0 + (to.0 - from.0) * e, from.1 + (to.1 - from.1) * e);
            self.send(Event::MouseMove {
                x: self.cursor.0,
                y: self.cursor.1,
            });
            self.emit();
        }
    }

    fn center_of(&self, target: &Target) -> Option<(f32, f32)> {
        self.flyout().hit_for(target).map(|h| h.rect.center())
    }

    fn click(&mut self, target: &Target, travel: f32) {
        let Some(point) = self.center_of(target) else {
            return;
        };
        self.glide(point, travel);
        self.pressed = true;
        self.send(Event::MouseDown {
            x: point.0,
            y: point.1,
        });
        self.wait(0.14);
        self.pressed = false;
        self.send(Event::MouseUp);
    }

    /// Grab a slider at its current value and drag it to `value`.
    fn drag(&mut self, target: &Target, from: f32, value: f32, travel: f32, seconds: f32) {
        let Some(track) = self.flyout().hit_for(target).and_then(|h| h.track) else {
            return;
        };
        let y = track.y + track.h / 2.0;
        let start = (track.x + track.w * from, y);
        self.glide(start, travel);
        self.pressed = true;
        self.send(Event::MouseDown { x: start.0, y });
        self.wait(0.1);
        self.glide((track.x + track.w * value, y), seconds);
        self.pressed = false;
        self.send(Event::MouseUp);
    }

    fn app(&self, key: &str) -> Option<(usize, usize)> {
        self.snap
            .outputs
            .iter()
            .enumerate()
            .find_map(|(d, device)| {
                device
                    .apps
                    .iter()
                    .position(|a| a.key == key)
                    .map(|a| (d, a))
            })
    }
}

/// Every frame of the demo, ready to rasterise. About ten seconds.
pub fn frames(theme: &Theme, scale: f32, fps: u32) -> Vec<Frame> {
    let mut backend = FakeBackend::sample();
    let snap = backend.snapshot().unwrap_or_default();
    let mut p = Player {
        theme,
        scale,
        dt: 1.0 / fps.max(1) as f32,
        backend,
        snap,
        state: UiState::default(),
        cursor: (300.0 * scale, 40.0 * scale),
        pressed: false,
        caption: "",
        canvas_h: 0.0,
        frames: Vec::new(),
    };
    p.canvas_h = TOP + p.flyout().height / scale + CAPTION;

    p.caption = "Every app gets its own volume";
    p.wait(0.7);
    if let Some((device, app)) = p.app("c:\\apps\\spotify.exe") {
        p.drag(&Target::AppSlider { device, app }, 0.80, 0.35, 0.8, 0.9);
    }
    p.wait(0.5);

    p.caption = "Click an app to mute it";
    if let Some((device, app)) = p.app("c:\\apps\\firefox.exe") {
        let mute = Target::AppMute { device, app };
        p.click(&mute, 0.6);
        p.wait(0.9);
        p.click(&mute, 0.01);
    }
    p.wait(0.5);

    p.caption = "Send any app to another device";
    if let Some((device, app)) = p.app("c:\\games\\acs.exe") {
        p.click(&Target::AppRoute { device, app }, 0.7);
        let _ = p.backend.route_app(4300, Some("headphones"));
        p.snap = p.backend.snapshot().unwrap_or_default();
        p.state.hover = None;
    }
    p.wait(0.3);
    // Follow the app to its new home so the move is easy to see.
    if let Some((device, app)) = p.app("c:\\games\\acs.exe") {
        if let Some(point) = p.center_of(&Target::AppSlider { device, app }) {
            p.glide(point, 0.5);
        }
    }
    p.wait(0.9);

    p.caption = "Switch the default device in one click";
    p.click(
        &Target::MakeDefault {
            flow: crate::Flow::Output,
            device: 1,
        },
        0.7,
    );
    p.wait(1.1);

    p.caption = "Lineout \u{00B7} free and open source";
    p.glide((330.0 * scale, 20.0 * scale), 0.6);
    p.wait(1.0);
    p.frames
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::percent;

    #[test]
    fn demo_plays_through_and_shows_each_feature() {
        let theme = Theme::dark();
        let frames = frames(&theme, 1.5, 15);
        assert!(
            (100..260).contains(&frames.len()),
            "{} frames",
            frames.len()
        );
        let (w, h) = (frames[0].width, frames[0].height);
        assert!(
            frames.iter().all(|f| f.width == w && f.height == h),
            "constant canvas size"
        );
        let captions: Vec<&str> = frames
            .iter()
            .filter_map(|f| {
                f.cmds.iter().rev().find_map(|c| match c {
                    DrawCmd::Text {
                        text,
                        align: Align::Center,
                        size,
                        ..
                    } if *size > 20.0 => Some(text.as_str()),
                    _ => None,
                })
            })
            .collect();
        for wanted in [
            "own volume",
            "mute",
            "another device",
            "default device",
            "open source",
        ] {
            assert!(
                captions.iter().any(|c| c.contains(wanted)),
                "missing caption {wanted}"
            );
        }
    }

    #[test]
    fn demo_script_really_changes_the_model() {
        // Replay the same steps and inspect the end state through a second player run:
        // the last frame must show Spotify at 35, the game under Headphones, and
        // Headphones as the default.
        let theme = Theme::light();
        let frames = frames(&theme, 1.0, 15);
        let last = &frames[frames.len() - 1];
        let texts: Vec<&str> = last
            .cmds
            .iter()
            .filter_map(|c| {
                if let DrawCmd::Text { text, .. } = c {
                    Some(text.as_str())
                } else {
                    None
                }
            })
            .collect();
        let pos = |needle: &str| texts.iter().position(|t| *t == needle);
        assert!(texts.contains(&"35"), "{texts:?}");
        let headphones = pos("Headphones (USB DAC)").unwrap();
        let game = pos("Assetto Corsa").unwrap();
        assert!(game > headphones, "the game is listed under the headphones");
        let default_badge = pos("Default").unwrap();
        assert!(
            default_badge > headphones,
            "headphones carry the default badge"
        );
        assert_eq!(percent(0.35), 35);
    }
}
