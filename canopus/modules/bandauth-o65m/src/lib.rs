//! BandAuth for REDMI Watch 5 eSIM (o65m 3.110.078).
//!
//! Port of qihe114514/BandAuth (GPL-3.0-or-later): TOTP/Steam codes on the
//! watch, entries managed from the AstroBox BandAuth plugin over the same
//! CanopusConnect sync protocol and module id (`bandauth`) as upstream.
//! The UI is pure Canopus Managed UI (declarative rows, home-screen
//! launcher entry); provider icons synced by the plugin are shown in the
//! home list and on the detail page through the declarative IMAGE node.
#![cfg_attr(all(feature = "device", target_os = "none"), no_std)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(all(feature = "device", not(target_arch = "wasm32")))]
mod band;
#[cfg(all(feature = "device", not(target_arch = "wasm32")))]
mod icons;
#[cfg(all(feature = "device", not(target_arch = "wasm32")))]
mod pill;
#[cfg(any(test, all(feature = "device", not(target_arch = "wasm32"))))]
mod services;
#[cfg(all(feature = "device", not(target_arch = "wasm32")))]
mod storage;

#[cfg(all(feature = "device", target_os = "none"))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
