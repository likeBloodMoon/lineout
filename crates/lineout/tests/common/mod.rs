//! Shared helpers for the tests that talk to a real sound card.
#![allow(dead_code)]

use std::sync::{Mutex, MutexGuard};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};

static AUDIO: Mutex<()> = Mutex::new(());

/// COM for the current test thread, plus a lock so tests that change the machine's audio
/// state never overlap.
pub struct Session {
    _lock: MutexGuard<'static, ()>,
}

impl Session {
    pub fn start() -> Self {
        let lock = AUDIO
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .expect("COM")
        };
        Self { _lock: lock }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// CI sets this once it has installed a virtual sound card, so a missing device is a
/// failure there and a skip on a machine without one.
pub fn audio_required() -> bool {
    std::env::var_os("LINEOUT_REQUIRE_AUDIO").is_some()
}

/// Plays silence on the default output, which makes this test process show up in the
/// mixer like any app would.
pub struct SilentStream {
    client: IAudioClient,
    _render: IAudioRenderClient,
}

impl SilentStream {
    pub fn open() -> Option<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).ok()?;
            let format = client.GetMixFormat().ok()?;
            let initialised =
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 10_000_000, 0, format, None);
            CoTaskMemFree(Some(format as *const _));
            initialised.ok()?;
            let render: IAudioRenderClient = client.GetService().ok()?;
            let frames = client.GetBufferSize().ok()?;
            render.GetBuffer(frames).ok()?;
            render
                .ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
                .ok()?;
            client.Start().ok()?;
            Some(Self {
                client,
                _render: render,
            })
        }
    }
}

impl Drop for SilentStream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
