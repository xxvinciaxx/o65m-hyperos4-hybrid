//! Super-island ("Dynamic Pill") toast via o65m_core's shared runtime
//! ABI (`o65m_motion_vg.h` in motion-vg-o65m, published by o65m_core at
//! `/tmp/motion_vg.abi`). Same client pattern as sleep-h4-o65m's
//! Managed UI refresh toast: discover the API table fresh on every use
//! (never cache the pointer — o65m_core may be updated/unloaded, which
//! would leave a dangling function table), validate magic/version/
//! checksum/struct_size, and silently do nothing when o65m_core is not
//! installed or the descriptor does not validate.
//!
//! Only the `show_pill` entry is used; its signature is integer/pointer
//! only, so no float crosses the soft-float/hard-float FFI boundary.
//! Callers must be on the UI thread (the pill draws on `lv_layer_top`);
//! BandAuth calls this from its Supervisor-dispatched 1 s tick, the
//! same owner thread that runs the Managed UI callbacks.

use canopus_abi::{CanopusContext, FS_READ};
use canopus_runtime::fs::File;
use core::ffi::{c_char, c_void};

const ABI_PATH: &str = "/tmp/motion_vg.abi";
/// `O65M_MVG_ABI_MAGIC` ("OMV1").
const ABI_MAGIC: u32 = 0x3156_4D4F;
const ABI_VERSION: u32 = 1;
/// Bytes of `o65m_mvg_api_v1_t` up to and including `show_pill`:
/// magic, version, struct_size, draw_vmot, draw_capsule, show_pill.
const API_PREFIX_SIZE: u32 = 24;

/// `o65m_mvg_abi_desc_t`: the 16-byte descriptor o65m_core publishes.
#[repr(C)]
struct AbiDesc {
    magic: u32,
    version: u32,
    api_ptr: u32,
    checksum: u32,
}

/// Prefix of `o65m_mvg_api_v1_t` through `show_pill`. The draw entries
/// are never called (they take float arguments); they only occupy
/// their slots so `show_pill` lands at the documented offset.
#[repr(C)]
struct MvgApiV1Prefix {
    magic: u32,
    version: u32,
    struct_size: u32,
    draw_vmot: *const c_void,
    draw_capsule: *const c_void,
    show_pill: Option<unsafe extern "C" fn(*const c_char, u32) -> i32>,
}

/// Shows the pill toast if o65m_core is present; no-op otherwise.
pub(crate) fn show_pill(context: *const CanopusContext, text: &core::ffi::CStr, duration_ms: u32) {
    let Some(api) = discover(context) else {
        return;
    };
    if let Some(show) = unsafe { (*api).show_pill } {
        let _ = unsafe { show(text.as_ptr(), duration_ms) };
    }
}

fn discover(context: *const CanopusContext) -> Option<*const MvgApiV1Prefix> {
    let mut file = File::open(context, ABI_PATH, FS_READ).ok()?;
    let mut bytes = [0u8; 16];
    let mut filled = 0;
    while filled < bytes.len() {
        match file.read(&mut bytes[filled..]) {
            Ok(count) if count > 0 => filled += count,
            _ => return None,
        }
    }
    let desc = AbiDesc {
        magic: u32::from_le_bytes(bytes[0..4].try_into().ok()?),
        version: u32::from_le_bytes(bytes[4..8].try_into().ok()?),
        api_ptr: u32::from_le_bytes(bytes[8..12].try_into().ok()?),
        checksum: u32::from_le_bytes(bytes[12..16].try_into().ok()?),
    };
    if desc.magic != ABI_MAGIC || desc.version != ABI_VERSION || desc.api_ptr == 0 {
        return None;
    }
    if (desc.magic ^ desc.version ^ desc.api_ptr) != desc.checksum {
        return None;
    }
    let api = desc.api_ptr as usize as *const MvgApiV1Prefix;
    // The descriptor checksum only proves the pointer was published by
    // o65m_core; re-validate the table header before trusting it, as
    // o65m_mvg_discover_api does.
    let header_ok = unsafe {
        (*api).magic == ABI_MAGIC
            && (*api).version == ABI_VERSION
            && (*api).struct_size >= API_PREFIX_SIZE
    };
    header_ok.then_some(api)
}
