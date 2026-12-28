//! Names for screen readers, where a control's own text does not say enough.

use ad150_windows::wide;
use std::{
    ffi::c_void,
    ptr::{null_mut, read},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, S_OK},
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx},
        UI::{Accessibility::CLSID_AccPropServices, WindowsAndMessaging::OBJID_CLIENT},
    },
    core::{GUID, HRESULT, PCWSTR},
};

const IID_ACC_PROP_SERVICES: GUID = GUID::from_u128(0x6e26e776_04f0_495d_80e4_3330352e3169);
const PROPID_ACC_NAME: GUID = GUID::from_u128(0x608d3df8_8128_4aa7_a428_f55e49267291);

type Release = unsafe extern "system" fn(this: *mut c_void) -> u32;
type SetHwndPropStr = unsafe extern "system" fn(
    this: *mut c_void,
    window: HWND,
    object: u32,
    child: u32,
    property: GUID,
    text: PCWSTR,
) -> HRESULT;

/// Has screen readers call the control this. Without it they read its text, so a failure changes little.
pub fn name(control: HWND, name: &str) {
    // SAFETY: the calls are those at the 3rd and 8th place in `IAccPropServices`, as in Windows' own
    // `oleacc.h`. What it gives is released once.
    unsafe {
        CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let mut service: *mut c_void = null_mut();
        let made = CoCreateInstance(
            &CLSID_AccPropServices,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ACC_PROP_SERVICES,
            &mut service,
        );
        if made != S_OK || service.is_null() {
            return;
        }
        let calls = read(service.cast::<*const *const c_void>());
        let set: SetHwndPropStr = std::mem::transmute(read(calls.add(7)));
        let release: Release = std::mem::transmute(read(calls.add(2)));
        set(service, control, OBJID_CLIENT as u32, 0, PROPID_ACC_NAME, wide(name).as_ptr());
        release(service);
    }
}
