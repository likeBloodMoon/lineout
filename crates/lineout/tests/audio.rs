//! Tests against the machine's real audio stack. In CI that is a virtual sound card; on a
//! developer machine it is whatever is plugged in. Every test puts back what it changes,
//! and none of them ever raises a volume above where it found it.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{audio_required, Session, SilentStream};
use lineout::win::audio::{extract_icon, WasapiBackend};
use lineout_core::backend::AudioBackend;
use lineout_core::model::{App, Device, Flow, Snapshot};
use std::time::{Duration, Instant};

/// Backend and first snapshot, or `None` (skip) when the machine has no output device.
fn backend() -> Option<(WasapiBackend, Snapshot)> {
    let mut backend = WasapiBackend::new().expect("audio service");
    let snapshot = backend.snapshot().expect("snapshot");
    if snapshot.outputs.is_empty() {
        assert!(
            !audio_required(),
            "LINEOUT_REQUIRE_AUDIO is set but no output device was found"
        );
        eprintln!("skipped: no output device");
        return None;
    }
    Some((backend, snapshot))
}

fn default_output(snapshot: &Snapshot) -> Device {
    snapshot
        .default_device(Flow::Output)
        .unwrap_or(&snapshot.outputs[0])
        .clone()
}

fn own_app(backend: &mut WasapiBackend) -> Option<(String, App)> {
    let me = std::process::id();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let snapshot = backend.snapshot().expect("snapshot");
        for device in &snapshot.outputs {
            if let Some(app) = device.apps.iter().find(|a| a.pid == me) {
                return Some((device.id.clone(), app.clone()));
            }
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.011
}

#[test]
fn snapshot_is_well_formed() {
    let _session = Session::start();
    let Some((_, snapshot)) = backend() else {
        return;
    };
    for device in snapshot.outputs.iter().chain(snapshot.inputs.iter()) {
        assert!(!device.id.is_empty() && !device.name.is_empty());
        assert!((0.0..=1.0).contains(&device.volume) && (0.0..=1.0).contains(&device.peak));
        for app in &device.apps {
            assert!(!app.key.is_empty() && !app.name.is_empty());
            assert!((0.0..=1.0).contains(&app.volume));
        }
    }
    assert!(snapshot.outputs.iter().filter(|d| d.is_default).count() <= 1);
    assert!(snapshot.inputs.iter().filter(|d| d.is_default).count() <= 1);
    println!(
        "outputs {} inputs {} routing {}",
        snapshot.outputs.len(),
        snapshot.inputs.len(),
        snapshot.routing_available
    );
}

#[test]
fn snapshots_are_stable_when_repeated() {
    let _session = Session::start();
    let Some((mut backend, first)) = backend() else {
        return;
    };
    for _ in 0..200 {
        let again = backend.snapshot().expect("snapshot");
        let ids = |s: &Snapshot| s.outputs.iter().map(|d| d.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&first),
            ids(&again),
            "device order must not change between refreshes"
        );
    }
}

#[test]
fn device_volume_round_trips_and_is_restored() {
    let _session = Session::start();
    let Some((mut backend, snapshot)) = backend() else {
        return;
    };
    let device = default_output(&snapshot);
    let lower = device.volume * 0.5;
    backend
        .set_device_volume(Flow::Output, &device.id, lower)
        .expect("set");
    let seen = default_output(&backend.snapshot().expect("snapshot")).volume;
    backend
        .set_device_volume(Flow::Output, &device.id, device.volume)
        .expect("restore");
    let restored = default_output(&backend.snapshot().expect("snapshot")).volume;
    assert!(close(seen, lower), "wanted {lower}, device reported {seen}");
    assert!(
        close(restored, device.volume),
        "restore: wanted {}, got {restored}",
        device.volume
    );
}

#[test]
fn device_mute_round_trips_and_is_restored() {
    let _session = Session::start();
    let Some((mut backend, snapshot)) = backend() else {
        return;
    };
    let device = default_output(&snapshot);
    backend
        .set_device_mute(Flow::Output, &device.id, !device.muted)
        .expect("set");
    let seen = default_output(&backend.snapshot().expect("snapshot")).muted;
    backend
        .set_device_mute(Flow::Output, &device.id, device.muted)
        .expect("restore");
    let restored = default_output(&backend.snapshot().expect("snapshot")).muted;
    assert_eq!(seen, !device.muted);
    assert_eq!(restored, device.muted);
}

#[test]
fn microphone_mute_toggles_and_is_restored() {
    let _session = Session::start();
    let Some((mut backend, snapshot)) = backend() else {
        return;
    };
    let Some(mic) = snapshot.default_device(Flow::Input).cloned() else {
        eprintln!("skipped: no input device");
        return;
    };
    let now = backend.toggle_microphone_mute().expect("toggle");
    assert_eq!(now, !mic.muted);
    let back = backend.toggle_microphone_mute().expect("toggle back");
    assert_eq!(back, mic.muted);
}

#[test]
fn this_process_appears_as_an_app_and_can_be_controlled() {
    let _session = Session::start();
    let Some((mut backend, _)) = backend() else {
        return;
    };
    let stream =
        SilentStream::open().expect("could not open a silent stream on the default output");
    let (device_id, app) =
        own_app(&mut backend).expect("this process should be listed once it plays");
    assert!(
        app.key.ends_with(".exe"),
        "key should be the executable path, got {}",
        app.key
    );

    backend
        .set_app_volume(&device_id, &app.key, 0.33)
        .expect("set app volume");
    backend
        .set_app_mute(&device_id, &app.key, true)
        .expect("mute app");
    let (_, changed) = own_app(&mut backend).expect("still listed");
    assert!(
        close(changed.volume, 0.33),
        "app volume was {}",
        changed.volume
    );
    assert!(changed.muted);

    backend
        .adjust_process(std::process::id(), Some(-0.10))
        .expect("adjust by pid");
    let (_, nudged) = own_app(&mut backend).expect("still listed");
    assert!(
        close(nudged.volume, 0.23),
        "after nudge the volume was {}",
        nudged.volume
    );

    backend
        .set_app_mute(&device_id, &app.key, false)
        .expect("unmute");
    backend
        .set_app_volume(&device_id, &app.key, app.volume)
        .expect("restore");
    drop(stream);
}

#[test]
fn peaks_stay_in_range_over_many_refreshes() {
    let _session = Session::start();
    let Some((mut backend, mut snapshot)) = backend() else {
        return;
    };
    let _stream = SilentStream::open();
    for _ in 0..300 {
        backend.refresh_peaks(&mut snapshot);
        for device in snapshot.outputs.iter().chain(snapshot.inputs.iter()) {
            assert!((0.0..=1.0).contains(&device.peak));
            assert!(device.apps.iter().all(|a| (0.0..=1.0).contains(&a.peak)));
        }
    }
}

#[test]
fn default_device_can_be_set_and_is_restored() {
    let _session = Session::start();
    let Some((mut backend, snapshot)) = backend() else {
        return;
    };
    let original = default_output(&snapshot);
    // With one device this still exercises the call; with several it really switches.
    let target = snapshot
        .outputs
        .iter()
        .find(|d| d.id != original.id)
        .unwrap_or(&original)
        .clone();
    backend
        .set_default_device(Flow::Output, &target.id)
        .expect("set default");
    let seen = default_output(&backend.snapshot().expect("snapshot")).id;
    backend
        .set_default_device(Flow::Output, &original.id)
        .expect("restore default");
    let restored = default_output(&backend.snapshot().expect("snapshot")).id;
    assert_eq!(seen, target.id);
    assert_eq!(restored, original.id);
}

#[test]
fn cycling_outputs_comes_back_to_the_start() {
    let _session = Session::start();
    let Some((mut backend, snapshot)) = backend() else {
        return;
    };
    let original = default_output(&snapshot).id;
    for _ in 0..snapshot.outputs.len() {
        backend.cycle_default_output(true).expect("cycle");
    }
    assert_eq!(
        default_output(&backend.snapshot().expect("snapshot")).id,
        original
    );
    backend.cycle_default_output(false).expect("cycle back");
    backend.cycle_default_output(true).expect("cycle forward");
    assert_eq!(
        default_output(&backend.snapshot().expect("snapshot")).id,
        original
    );
}

#[test]
fn routing_pins_this_process_and_clears_again() {
    let _session = Session::start();
    let Some((mut backend, snapshot)) = backend() else {
        return;
    };
    if !backend.routing_available() {
        assert!(
            !audio_required(),
            "routing interface missing on a CI image that should have it"
        );
        eprintln!("skipped: this Windows build has no per-app routing interface");
        return;
    }
    let _stream = SilentStream::open();
    let me = std::process::id();
    let device = default_output(&snapshot);
    assert_eq!(backend.route_of(me), None, "nothing pinned before the test");
    backend.route_app(me, Some(&device.id)).expect("pin");
    let pinned = backend.route_of(me);
    backend.route_app(me, None).expect("unpin");
    let cleared = backend.route_of(me);
    assert!(
        pinned
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(&device.id)),
        "pinned to {pinned:?}"
    );
    assert_eq!(cleared, None);
}

#[test]
fn bad_requests_are_errors_not_crashes() {
    let _session = Session::start();
    let Some((mut backend, snapshot)) = backend() else {
        return;
    };
    let device = default_output(&snapshot);
    assert!(backend
        .set_device_volume(Flow::Output, "no-such-device", 0.5)
        .is_err());
    assert!(backend
        .set_device_mute(Flow::Input, "no-such-device", true)
        .is_err());
    assert!(backend
        .set_app_volume(&device.id, "no-such-app", 0.5)
        .is_err());
    assert!(backend
        .set_app_mute("no-such-device", "no-such-app", true)
        .is_err());
    assert!(backend
        .set_default_device(Flow::Output, "no-such-device")
        .is_err());
    assert!(
        backend.route_app(0, Some(&device.id)).is_err(),
        "system sounds cannot be routed"
    );
    assert!(
        backend.adjust_process(4, Some(0.1)).is_err(),
        "the System process plays nothing"
    );
    // The device must be exactly as we found it.
    let after = default_output(&backend.snapshot().expect("snapshot"));
    assert!(
        close(after.volume, device.volume) && after.muted == device.muted && after.id == device.id
    );
}

#[test]
fn icons_come_out_of_real_executables_at_the_size_asked_for() {
    let _session = Session::start();
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let explorer = format!("{windows}\\explorer.exe");
    for size in [22u32, 33, 44, 64] {
        let icon = extract_icon(&explorer, size).expect("explorer.exe has an icon");
        assert_eq!(icon.size, size);
        assert_eq!(icon.bgra.len(), (size * size * 4) as usize);
        let alphas = || icon.bgra.iter().skip(3).step_by(4);
        let visible = alphas().filter(|a| **a > 0).count();
        let solid = alphas().filter(|a| **a >= 128).count();
        println!(
            "explorer.exe at {size}px: {visible} visible, {solid} mostly opaque of {}",
            size * size
        );
        assert!(
            visible > (size * size / 10) as usize,
            "only {visible} visible pixels at {size}px"
        );
        assert!(
            solid > (size * size / 20) as usize,
            "only {solid} solid pixels at {size}px: icon too faint"
        );
        // Premultiplied: no colour channel may exceed its alpha.
        assert!(icon
            .bgra
            .chunks(4)
            .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    }
}

#[test]
fn files_without_an_icon_fall_back_quietly() {
    let _session = Session::start();
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    assert!(extract_icon("C:\\no\\such\\program.exe", 32).is_none());
    assert!(extract_icon(&format!("{windows}\\win.ini"), 32).is_none());
    assert!(extract_icon("", 32).is_none());
    assert!(extract_icon(&format!("C:\\{}.exe", "x".repeat(300)), 32).is_none());
    assert!(extract_icon(&format!("{windows}\\explorer.exe"), 0).is_none());
    assert!(extract_icon(&format!("{windows}\\explorer.exe"), 4096).is_none());
}

#[test]
fn a_snapshot_only_extracts_icons_when_asked() {
    let _session = Session::start();
    let Some((mut backend, _)) = backend() else {
        return;
    };
    let _stream = SilentStream::open().expect("silent stream");
    let (_, app) = own_app(&mut backend).expect("listed");
    assert!(
        !app.has_icon,
        "icon_size is zero by default, so nothing is extracted"
    );
    assert!(backend.icon(&app.key).is_none());
    backend.icon_size = 32;
    let (_, app) = own_app(&mut backend).expect("listed");
    // The test executable has no icon resource; what matters is that asking is harmless
    // and the answer is consistent.
    assert_eq!(app.has_icon, backend.icon(&app.key).is_some());
}
