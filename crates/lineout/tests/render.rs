//! The drawing code, rasterised to PNG files without a window.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::Session;
use lineout::win::render::Renderer;
use lineout_core::backend::{AudioBackend, FakeBackend};
use lineout_core::theme::Theme;
use lineout_core::ui::{self, UiState, View};
use std::path::PathBuf;

fn out(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("lineout-tests");
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.join(name)
}

/// Width and height from a PNG's header.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "not a PNG");
    let word =
        |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    (word(16), word(20))
}

#[test]
fn flyout_renders_in_both_themes_at_several_scales() {
    let _session = Session::start();
    let mut backend = FakeBackend::sample();
    backend.clock = 2.0;
    let snapshot = backend.snapshot().expect("snapshot");
    let mut renderer = Renderer::new().expect("renderer");
    for (name, theme) in [("dark", Theme::dark()), ("light", Theme::light())] {
        for scale in [1.0f32, 1.5, 2.0] {
            let view = View {
                theme: &theme,
                scale,
                max_height: 4000.0,
                show_inputs: true,
                corner_radius: 9.0,
            };
            let frame = ui::build(&snapshot, &UiState::default(), &view);
            let file = out(&format!("flyout-{name}-{scale}.png"));
            renderer.png(&frame, &file).expect("png");
            let bytes = std::fs::read(&file).expect("read png");
            assert_eq!(png_size(&bytes), (frame.width as u32, frame.height as u32));
            assert!(
                bytes.len() > 3000,
                "{} is suspiciously small: {} bytes",
                file.display(),
                bytes.len()
            );
        }
    }
}

#[test]
fn empty_and_clipped_frames_render() {
    let _session = Session::start();
    let theme = Theme::dark();
    let mut renderer = Renderer::new().expect("renderer");
    let empty = lineout_core::Snapshot::default();
    let full = FakeBackend::sample().snapshot().expect("snapshot");
    for (name, snapshot, max_height) in [("empty", &empty, 4000.0), ("clipped", &full, 150.0)] {
        let view = View {
            theme: &theme,
            scale: 1.0,
            max_height,
            show_inputs: true,
            corner_radius: 0.0,
        };
        let frame = ui::build(snapshot, &UiState::default(), &view);
        let file = out(&format!("flyout-{name}.png"));
        renderer.png(&frame, &file).expect("png");
        assert_eq!(
            png_size(&std::fs::read(&file).expect("read")),
            (frame.width as u32, frame.height as u32)
        );
    }
}

#[test]
fn demo_frames_render() {
    let _session = Session::start();
    let theme = Theme::dark();
    let mut renderer = Renderer::new().expect("renderer");
    let frames = lineout_core::demo::frames(&theme, 1.0, 4);
    assert!(frames.len() > 20);
    for (i, frame) in frames.iter().enumerate().step_by(7) {
        let file = out(&format!("demo-{i}.png"));
        renderer.png(frame, &file).expect("png");
        assert!(std::fs::metadata(&file).expect("file").len() > 3000);
    }
}
