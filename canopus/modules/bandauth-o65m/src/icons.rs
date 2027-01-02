use bandtotp_core::{icons, sync::SyncReceiver, wire::Frame, Vault};
use canopus_abi::{CanopusContext, FS_CREATE, FS_READ, FS_TRUNC, FS_WRITE};
use canopus_runtime::fs::{self, File};

const STAGING: &str = "brand-upload.tmp";

pub(crate) struct Upload {
    tx: u32,
    index: u8,
    next: u8,
    file: Option<File>,
}

pub(crate) fn filename(path: &[u8; 43]) -> &str {
    core::str::from_utf8(&path[..42]).unwrap()
}

/// Whether a complete provider icon is stored under `path`.
///
/// Verified by reading the file back (header bytes + exact pixel
/// length), not by `stat` size: on device every icon upload was
/// rejected at the final chunk while the token store's sync+rename
/// worked, so one of the finishing steps cannot be trusted on o65m.
/// The supervisor's stat hook decodes a fixed stock `struct stat`
/// layout whose size offset is only statically recovered for this
/// firmware, and its bundled-resource shadowing can also make stat
/// answer for a different path. Opening and reading the private file
/// is the same path the detail page image and the token store use.
pub(crate) fn cached(context: *const CanopusContext, path: &[u8; 43]) -> bool {
    let Ok(mut file) = File::open(context, filename(path), FS_READ) else {
        return false;
    };
    let mut header = [0u8; icons::HEADER.len()];
    if !read_exact(&mut file, &mut header) || header != icons::HEADER {
        return false;
    }
    let mut remaining = icons::PIXELS;
    let mut buf = [0u8; 256];
    while remaining > 0 {
        let want = remaining.min(buf.len());
        match file.read(&mut buf[..want]) {
            Ok(count) if count > 0 && count <= want => remaining -= count,
            _ => return false,
        }
    }
    // Exactly one icon: a longer file is a stale/corrupt leftover.
    matches!(file.read(&mut buf[..1]), Ok(0))
}

fn read_exact(file: &mut File, mut output: &mut [u8]) -> bool {
    while !output.is_empty() {
        match file.read(output) {
            Ok(count) if count > 0 && count <= output.len() => {
                output = &mut output[count..];
            }
            _ => return false,
        }
    }
    true
}

pub(crate) fn prune(context: *const CanopusContext, previous: &[[u8; 43]], vault: &Vault) {
    let current = vault
        .iter()
        .map(|entry| icons::path(entry.issuer.as_str()))
        .collect::<heapless::Vec<_, { bandtotp_core::MAX_ENTRIES }>>();
    for path in previous.iter().filter(|path| !current.contains(path)) {
        let _ = fs::remove(context, filename(path));
    }
}

pub(crate) fn receive(
    context: *const CanopusContext,
    receiver: &SyncReceiver,
    upload: &mut Option<Upload>,
    (tx, index, part, pixels): (u32, u8, u8, &[u8]),
) -> (Frame, bool) {
    let Some(issuer) = receiver.listed_issuer(tx, index) else {
        return (icons::reply(tx, index, part, icons::FAILED), false);
    };
    let path = icons::path(issuer);
    let (status, published) = if cached(context, &path) {
        (icons::PRESENT, false)
    } else if part == 0 {
        if !upload
            .as_ref()
            .is_some_and(|active| active.tx == tx && active.index == index)
        {
            *upload = Some(Upload {
                tx,
                index,
                next: 1,
                file: None,
            });
        }
        (icons::MISSING, false)
    } else if let Some(active) = upload
        .as_mut()
        .filter(|active| active.tx == tx && active.index == index)
    {
        if part + 1 == active.next {
            (icons::MISSING, false)
        } else if part != active.next {
            (icons::FAILED, false)
        } else if active
            .save_chunk(context, filename(&path), part, pixels)
            .is_err()
        {
            *upload = None;
            // Keep a complete staging file when only the finishing
            // step failed: the pixels are all on disk, the next probe
            // re-uploads over it (part 1 truncates), and deleting it
            // would only destroy the evidence of a complete transfer.
            if part != icons::LAST {
                let _ = fs::remove(context, STAGING);
            }
            (icons::FAILED, false)
        } else if part == icons::LAST {
            *upload = None;
            if cached(context, &path) {
                (icons::PRESENT, true)
            } else {
                (icons::FAILED, false)
            }
        } else {
            active.next += 1;
            (icons::MISSING, false)
        }
    } else {
        (icons::FAILED, false)
    };
    (icons::reply(tx, index, part, status), published)
}

impl Upload {
    fn save_chunk(
        &mut self,
        context: *const CanopusContext,
        path: &str,
        part: u8,
        pixels: &[u8],
    ) -> Result<(), i32> {
        if part == 1 {
            let mut file = File::open(context, STAGING, FS_WRITE | FS_CREATE | FS_TRUNC)?;
            crate::storage::write_all(&mut file, &icons::HEADER)?;
            self.file = Some(file);
        }
        let file = self.file.as_mut().ok_or(-22)?;
        crate::storage::write_all(file, pixels)?;
        if part == icons::LAST {
            // Best-effort only: the supervisor returns UNSUPPORTED when
            // the platform has no file_sync, and fsync of a 10.8 KB
            // file can fail on its own. The data is already written;
            // closing the file is what publishes it to readers, and
            // `cached` verifies the result by reading it back.
            let _ = file.sync();
            drop(self.file.take());
            publish(context, path)?;
        }
        Ok(())
    }
}

/// Moves the completed staging icon to its final name, with fallbacks
/// for the rename behaviours seen on NuttX filesystems (see
/// `bandtotp_core::icons::publish`).
fn publish(context: *const CanopusContext, path: &str) -> Result<(), i32> {
    icons::publish(
        || fs::rename(context, STAGING, path),
        || {
            let _ = fs::remove(context, path);
        },
        || copy_staging(context, path),
    )
}

fn copy_staging(context: *const CanopusContext, path: &str) -> Result<(), i32> {
    let mut source = File::open(context, STAGING, FS_READ)?;
    let mut target = File::open(context, path, FS_WRITE | FS_CREATE | FS_TRUNC)?;
    let mut buf = [0u8; 256];
    loop {
        let count = source.read(&mut buf)?;
        if count == 0 {
            break;
        }
        crate::storage::write_all(&mut target, &buf[..count])?;
    }
    let _ = target.sync();
    drop(target);
    drop(source);
    let _ = fs::remove(context, STAGING);
    Ok(())
}
