use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=Canopus.toml");
    let manifest = fs::read_to_string("Canopus.toml")
        .expect("read Canopus.toml")
        .parse::<toml::Table>()
        .expect("parse Canopus.toml");
    let module = &manifest["module"];
    let version = env::var("CARGO_PKG_VERSION").expect("Cargo package version");
    assert_eq!(
        module["version"].as_str(),
        Some(version.as_str()),
        "Cargo.toml and Canopus.toml must declare the same application version"
    );
    restore_launcher_icon();
}

/// The launcher icon is a binary LVGL image; the source repository stores
/// it as base64 text (`resources/bandauth_launcher.bin.b64`) and the raw
/// `.bin` is git-ignored. Regenerate the `.bin` from the `.b64` whenever
/// it is missing or differs, so a fresh checkout builds without a manual
/// decode step. See tools/make_launcher_icon.py for how the image itself
/// is produced from the upstream logo.
fn restore_launcher_icon() {
    let encoded_path = Path::new("resources/bandauth_launcher.bin.b64");
    let icon_path = Path::new("resources/bandauth_launcher.bin");
    println!("cargo:rerun-if-changed={}", encoded_path.display());
    // Also watch the generated file: if it is deleted (or never existed in
    // a fresh checkout), cargo reruns this script and restores it instead
    // of reusing a cached build-script run.
    println!("cargo:rerun-if-changed={}", icon_path.display());
    let encoded = fs::read_to_string(encoded_path).expect("read launcher icon base64");
    let decoded = decode_base64(&encoded);
    assert_eq!(
        decoded.len(),
        17_420,
        "launcher icon must decode to the 128x128 LVGL I8 image (17420 bytes)"
    );
    if fs::read(icon_path).ok().as_deref() != Some(decoded.as_slice()) {
        fs::write(icon_path, &decoded).expect("write restored launcher icon");
    }
}

/// Minimal standard-alphabet base64 decoder (std only, no extra
/// build-dependency). Ignores ASCII whitespace; panics on invalid input,
/// which is fine for a checked-in constant.
fn decode_base64(input: &str) -> Vec<u8> {
    fn value(byte: u8) -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some(u32::from(byte - b'A')),
            b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut accumulator: u32 = 0;
    let mut bits = 0;
    for &byte in input.as_bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            break;
        }
        let digit = value(byte).expect("invalid base64 in launcher icon");
        accumulator = (accumulator << 6) | digit;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((accumulator >> bits) as u8);
        }
    }
    out
}
