use crate::{
    MAX_ENTRIES,
    wire::{self, Frame},
};

pub const SIDE: usize = 52;
pub const PIXELS: usize = SIDE * SIDE * 4;
pub const HEADER: [u8; 12] = [0x19, 0x10, 0, 0, 52, 0, 52, 0, 208, 0, 0, 0];
pub const CHUNK: usize = 468;
pub const LAST: u8 = PIXELS.div_ceil(CHUNK) as u8;
pub const MISSING: u8 = 0;
pub const PRESENT: u8 = 1;
pub const FAILED: u8 = 2;

pub fn path(issuer: &str) -> [u8; 43] {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(issuer.as_bytes());
    let mut path = *b"brand-00000000000000000000000000000000.bin\0";
    let hex = b"0123456789abcdef";
    for (index, byte) in hash[..16].iter().copied().enumerate() {
        path[6 + 2 * index] = hex[usize::from(byte >> 4)];
        path[7 + 2 * index] = hex[usize::from(byte & 15)];
    }
    path
}

pub fn range(part: u8) -> core::ops::Range<usize> {
    let offset = usize::from(part.saturating_sub(1)) * CHUNK;
    offset..(offset + CHUNK).min(PIXELS)
}

pub fn request(tx: u32, index: u8, part: u8, pixels: &[u8]) -> Frame {
    let mut body = heapless::Vec::<u8, { CHUNK + 2 }>::new();
    body.extend_from_slice(&[index, part]).unwrap();
    body.extend_from_slice(pixels).unwrap();
    wire::frame(13, tx, &body)
}

pub fn read_request(bytes: &[u8]) -> Option<(u32, u8, u8, &[u8])> {
    let (tx, body) = wire::payload(bytes, 13)?;
    let [index, part, pixels @ ..] = body else {
        return None;
    };
    if usize::from(*index) >= MAX_ENTRIES || *part > LAST {
        return None;
    }
    let expected = if *part == 0 { 0 } else { range(*part).len() };
    (pixels.len() == expected).then_some((tx, *index, *part, pixels))
}

pub fn reply(tx: u32, index: u8, part: u8, status: u8) -> Frame {
    wire::frame(14, tx, &[index, part, status])
}

pub fn read_reply(bytes: &[u8]) -> Option<(u32, u8, u8, u8)> {
    let (tx, body) = wire::payload(bytes, 14)?;
    let [index, part, status @ 0..=FAILED] = *body else {
        return None;
    };
    Some((tx, index, part, status))
}

/// Publishes a fully written staging icon file under its final name.
///
/// On o65m the last upload chunk was rejected on device even though all
/// chunks were accepted, i.e. one of the finishing steps (sync, rename,
/// or the cached-file check) fails there while the same sync+rename
/// pattern works for the small token store. The caller therefore makes
/// sync best-effort and verifies the result by reading the file back;
/// this helper covers the rename step: try rename, then remove any
/// stale target and rename again (NuttX rename may refuse to overwrite
/// an existing file, which matters on re-upload after a failed check),
/// and finally fall back to copying the staging file over the target.
pub fn publish<R, M, C>(mut rename: R, mut remove_target: M, mut copy: C) -> Result<(), i32>
where
    R: FnMut() -> Result<(), i32>,
    M: FnMut(),
    C: FnMut() -> Result<(), i32>,
{
    if rename().is_ok() {
        return Ok(());
    }
    remove_target();
    if rename().is_ok() {
        return Ok(());
    }
    copy()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn publish_renames_once_when_rename_works() {
        let renames = Cell::new(0);
        let result = publish(
            || {
                renames.set(renames.get() + 1);
                Ok(())
            },
            || panic!("remove must not run"),
            || panic!("copy must not run"),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(renames.get(), 1);
    }

    #[test]
    fn publish_removes_stale_target_and_retries_rename() {
        // Simulates NuttX rename refusing to overwrite an existing icon
        // left behind by an earlier failed upload.
        let target_exists = Cell::new(true);
        let result = publish(
            || if target_exists.get() { Err(-17) } else { Ok(()) },
            || target_exists.set(false),
            || panic!("copy must not run"),
        );
        assert_eq!(result, Ok(()));
        assert!(!target_exists.get());
    }

    #[test]
    fn publish_falls_back_to_copy_when_rename_never_works() {
        let copied = Cell::new(false);
        let result = publish(
            || Err(-38),
            || {},
            || {
                copied.set(true);
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert!(copied.get());
    }

    #[test]
    fn publish_reports_copy_error_when_everything_fails() {
        let result = publish(|| Err(-38), || {}, || Err(-28));
        assert_eq!(result, Err(-28));
    }

    #[test]
    fn last_chunk_is_the_short_remainder() {
        assert_eq!(LAST, 24);
        assert_eq!(range(LAST).len(), PIXELS - 23 * CHUNK);
        assert_eq!(HEADER.len() + PIXELS, 10_828);
    }
}
