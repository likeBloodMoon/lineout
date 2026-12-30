//! The two things Windows offers no documented API for: changing the default device, and
//! sending one app to a specific device. Both go through the same COM interfaces the
//! Settings app uses. Each interface is requested by its exact IID, so if a future Windows
//! build changes the layout the request fails and the feature switches off instead of
//! calling into the wrong place.

use super::com::{vtable_slot, wide};
use lineout_core::model::Flow;
use lineout_core::routing;
use std::ffi::c_void;
use windows::core::{IUnknown, Interface, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Media::Audio::{eCapture, eConsole, eMultimedia, eRender, EDataFlow, ERole};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::WinRT::RoGetActivationFactory;

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
/// IUnknown (3) + ten format/property methods come before SetDefaultEndpoint.
const SLOT_SET_DEFAULT_ENDPOINT: usize = 13;

const IID_AUDIO_POLICY_FACTORY: GUID = GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324);
/// Windows 10 before 21H2 used a different IID for the same layout.
const IID_AUDIO_POLICY_FACTORY_LEGACY: GUID =
    GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258);
/// IInspectable (6) + nineteen volume-group and chat methods come first.
const SLOT_SET_PERSISTED: usize = 25;
const SLOT_GET_PERSISTED: usize = 26;

fn dataflow(flow: Flow) -> EDataFlow {
    match flow {
        Flow::Output => eRender,
        Flow::Input => eCapture,
    }
}

/// Ask `unknown` for the interface `iid`. The returned value owns the reference.
fn query(unknown: &IUnknown, iid: &GUID) -> Option<IUnknown> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: plain QueryInterface; on success `raw` is an owned interface pointer, and
    // every COM interface starts with IUnknown, so holding it as one is sound.
    unsafe {
        if unknown.query(iid, &mut raw).is_ok() && !raw.is_null() {
            Some(IUnknown::from_raw(raw))
        } else {
            None
        }
    }
}

/// Make `device_id` the default for the given roles.
pub fn set_default_endpoint(device_id: &str, roles: &[ERole]) -> windows::core::Result<()> {
    type SetDefaultEndpoint = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;
    let id = wide(device_id);
    // SAFETY: `policy` was obtained by QueryInterface for IPolicyConfig, whose 14th vtable
    // entry has exactly this signature. `id` outlives the calls.
    unsafe {
        let client: IUnknown = CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        let policy = query(&client, &IID_POLICY_CONFIG)
            .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(0x80004002u32 as i32)))?;
        let call: SetDefaultEndpoint = vtable_slot(policy.as_raw(), SLOT_SET_DEFAULT_ENDPOINT);
        for role in roles {
            call(policy.as_raw(), PCWSTR(id.as_ptr()), *role).ok()?;
        }
    }
    Ok(())
}

/// Per-app routing. `None` when this Windows build does not expose the interface.
pub struct Router {
    factory: IUnknown,
}

impl Router {
    pub fn new() -> Option<Self> {
        let name = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        // SAFETY: standard WinRT activation; COM is initialised on this thread.
        let base: IUnknown = unsafe { RoGetActivationFactory(&name) }.ok()?;
        let factory = query(&base, &IID_AUDIO_POLICY_FACTORY)
            .or_else(|| query(&base, &IID_AUDIO_POLICY_FACTORY_LEGACY))?;
        Some(Self { factory })
    }

    /// Send `pid`'s sound to `device_id`, or back to the default device with `None`.
    pub fn set(&self, pid: u32, device_id: Option<&str>) -> windows::core::Result<()> {
        type SetPersisted =
            unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut c_void) -> HRESULT;
        let id = device_id.map(|id| HSTRING::from(routing::to_policy_id(Flow::Output, id)));
        // SAFETY: the factory answered to an IID whose vtable has this entry at this index.
        // An HSTRING is a single pointer; a null one means "no device", which clears the
        // route. `id` stays alive across the calls.
        unsafe {
            let handle: *mut c_void = match &id {
                Some(h) => std::mem::transmute_copy(h),
                None => std::ptr::null_mut(),
            };
            let call: SetPersisted = vtable_slot(self.factory.as_raw(), SLOT_SET_PERSISTED);
            for role in [eMultimedia, eConsole] {
                call(
                    self.factory.as_raw(),
                    pid,
                    dataflow(Flow::Output),
                    role,
                    handle,
                )
                .ok()?;
            }
        }
        Ok(())
    }

    /// The device `pid` is pinned to, if any.
    pub fn get(&self, pid: u32) -> Option<String> {
        type GetPersisted = unsafe extern "system" fn(
            *mut c_void,
            u32,
            EDataFlow,
            ERole,
            *mut *mut c_void,
        ) -> HRESULT;
        // SAFETY: as in `set`. On success the out value is an HSTRING we now own; turning it
        // into `HSTRING` frees it on drop.
        unsafe {
            let call: GetPersisted = vtable_slot(self.factory.as_raw(), SLOT_GET_PERSISTED);
            let mut handle: *mut c_void = std::ptr::null_mut();
            let hr = call(
                self.factory.as_raw(),
                pid,
                dataflow(Flow::Output),
                eMultimedia,
                &mut handle,
            );
            if hr.is_err() || handle.is_null() {
                return None;
            }
            let owned: HSTRING = std::mem::transmute(handle);
            let text = owned.to_string_lossy();
            routing::from_policy_id(Flow::Output, &text).map(str::to_string)
        }
    }
}
