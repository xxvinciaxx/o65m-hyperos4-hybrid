use bandtotp_core::{wire, Vault, MAX_ENTRIES};
use canopus_abi::{CanopusContext, FS_CREATE, FS_READ, FS_TRUNC, FS_WRITE};
use canopus_runtime::fs::{self, File};

const DATA_PATH: &str = "tokens-v1.bin";
const STAGING_PATH: &str = "tokens-v1.tmp";
const MAGIC: &[u8; 4] = b"BTV1";
const MAX_FRAME: usize = 480;

pub fn load(context: *const CanopusContext, entries: &mut Vault) -> Result<(), i32> {
    let mut file = match File::open(context, DATA_PATH, FS_READ) {
        Ok(file) => file,
        Err(-2) => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut header = [0; 5];
    read_exact(&mut file, &mut header)?;
    let count = usize::from(header[4]);
    if &header[..4] != MAGIC || count > MAX_ENTRIES {
        return Err(-22);
    }
    let mut frame = [0; MAX_FRAME];
    for expected in 0..count {
        let mut length = [0; 2];
        read_exact(&mut file, &mut length)?;
        let bytes = frame
            .get_mut(..usize::from(u16::from_le_bytes(length)))
            .ok_or(-22)?;
        read_exact(&mut file, bytes)?;
        let Ok(wire::Message::Put {
            tx: 0,
            index,
            entry,
        }) = wire::decode(bytes)
        else {
            return Err(-22);
        };
        if usize::from(index) != expected {
            return Err(-22);
        }
        entries.push(entry).map_err(|_| -22)?;
    }
    match file.read(&mut frame[..1])? {
        0 => Ok(()),
        _ => Err(-22),
    }
}

pub fn save(context: *const CanopusContext, entries: &Vault) -> Result<(), i32> {
    let result =
        save_staged(context, entries).and_then(|()| fs::rename(context, STAGING_PATH, DATA_PATH));
    if result.is_err() {
        let _ = fs::remove(context, STAGING_PATH);
    }
    result
}

fn save_staged(context: *const CanopusContext, entries: &Vault) -> Result<(), i32> {
    let mut file = File::open(context, STAGING_PATH, FS_WRITE | FS_CREATE | FS_TRUNC)?;
    write_all(&mut file, MAGIC)?;
    write_all(&mut file, &[entries.len() as u8])?;
    for (index, entry) in entries.iter().enumerate() {
        let frame = wire::put(0, index as u8, entry).map_err(|_| -22)?;
        write_all(&mut file, &(frame.len() as u16).to_le_bytes())?;
        write_all(&mut file, &frame)?;
    }
    // Best-effort only, like the icon upload: a supervisor without
    // file_sync answers UNSUPPORTED, and failing the whole save (and
    // deleting the staging file) over a durability hint would lose
    // entries that were already written. Close + rename publishes.
    let _ = file.sync();
    Ok(())
}

fn read_exact(file: &mut File, mut output: &mut [u8]) -> Result<(), i32> {
    while !output.is_empty() {
        let count = file.read(output)?;
        if count == 0 || count > output.len() {
            return Err(-5);
        }
        output = &mut output[count..];
    }
    Ok(())
}

pub(crate) fn write_all(file: &mut File, mut input: &[u8]) -> Result<(), i32> {
    while !input.is_empty() {
        let count = file.write(input)?;
        if count == 0 || count > input.len() {
            return Err(-5);
        }
        input = &input[count..];
    }
    Ok(())
}

const SETTINGS_PATH: &str = "settings-v1.bin";
const SETTINGS_STAGING_PATH: &str = "settings-v1.tmp";
const SETTINGS_MAGIC: &[u8; 4] = b"BAS1";

/// Super-island refresh-toast switch, persisted in the module data
/// directory so it survives reboot and overwrite installs. Missing
/// or unreadable settings mean the default: off.
pub fn load_pill_enabled(context: *const CanopusContext) -> bool {
    let Ok(mut file) = File::open(context, SETTINGS_PATH, FS_READ) else {
        return false;
    };
    let mut buf = [0; 5];
    read_exact(&mut file, &mut buf).is_ok() && &buf[..4] == SETTINGS_MAGIC && buf[4] != 0
}

pub fn save_pill_enabled(context: *const CanopusContext, enabled: bool) -> Result<(), i32> {
    let staged = (|| {
        let mut file = File::open(
            context,
            SETTINGS_STAGING_PATH,
            FS_WRITE | FS_CREATE | FS_TRUNC,
        )?;
        write_all(&mut file, SETTINGS_MAGIC)?;
        write_all(&mut file, &[u8::from(enabled)])?;
        let _ = file.sync();
        Ok(())
    })();
    let result = staged.and_then(|()| fs::rename(context, SETTINGS_STAGING_PATH, SETTINGS_PATH));
    if result.is_err() {
        let _ = fs::remove(context, SETTINGS_STAGING_PATH);
    }
    result
}
