//! Read-only RC2 installation binding. No paths or pins from the IPC peer.
use crate::telemetry::Check;
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::*;

const DIR: &str =
    r"C:\Program Files (x86)\Steam\steamapps\common\wallpaper_engine\projects\myprojects\Jarvis_Ferrum_J04\data";
const BAD: &str = "bad_binding";
pub(super) struct Binding {
    pub pin: String,
    pub key: Vec<u8>,
    pub raw: Vec<u8>,
}

fn plain(path: &Path, max: u64) -> Check<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| "unavailable")?;
    let m = file.metadata().map_err(|_| BAD)?;
    if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || m.len() > max {
        return Err(BAD);
    }
    let mut b = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut b)
        .map_err(|_| "unavailable")?;
    if b.len() as u64 > max {
        return Err(BAD);
    }
    Ok(b)
}
fn parse(s: &str) -> Check<(&str, [u32; 3])> {
    let fields: Vec<_> = s.split('\n').collect();
    let ["Ferrum-RC2-1", DIR, keep, enabled, binding, checksum, ""] = fields.as_slice() else {
        return Err(BAD);
    };
    let flag = |s: &str| s.parse::<bool>().map_err(|_| BAD);
    flag(keep)?;
    let body = &s[..s.len() - checksum.len() - 1];
    if format!("{:x}", Sha256::digest(body)) != *checksum {
        return Err(BAD);
    }
    if !flag(enabled)? {
        return Err("export_disabled");
    }
    let parts: Vec<_> = binding.split(' ').collect();
    let [pin, a, b, c] = parts.as_slice() else {
        return Err(BAD);
    };
    if pin.len() != 64
        || pin.bytes().all(|v| v == b'0')
        || !pin
            .bytes()
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
    {
        return Err(BAD);
    }
    let num = |n: &str| {
        n.parse::<u32>()
            .ok()
            .filter(|v| v.to_string() == n)
            .ok_or(BAD)
    };
    Ok((pin, [num(a)?, num(b)?, num(c)?]))
}

fn dirs(dir: &Path) -> Check<Vec<File>> {
    if !dir.is_absolute() || dir.to_string_lossy().starts_with(r"\\") {
        return Err(BAD);
    }
    let mut locks = vec![];
    for p in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let f = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(p)
            .map_err(|_| "unavailable")?;
        let m = f.metadata().map_err(|_| BAD)?;
        if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(BAD);
        }
        locks.push(f);
    }
    Ok(locks)
}
pub(super) fn read() -> Check<Binding> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("unavailable")?)
        .join("FERRUM LABS/Ferrum Core");
    let _settings = dirs(&root)?;
    let path = root.join("ferrum-rc2.settings");
    if !matches!(fs::symlink_metadata(path.with_extension("settings.new")), Err(e) if e.kind()==std::io::ErrorKind::NotFound)
    {
        return Err(BAD);
    }
    let bytes = plain(&path, 1024)?;
    let (pin, id) = parse(std::str::from_utf8(&bytes).map_err(|_| BAD)?)?;
    let dir = Path::new(DIR);
    let held = dirs(dir)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: held owns the directory throughout the call and info is writable.
    if unsafe { GetFileInformationByHandle(held.last().ok_or(BAD)?.as_raw_handle(), &mut info) }
        == 0
        || [
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ] != id
    {
        return Err(BAD);
    }
    let line = plain(&dir.join("j04-pubkey.b64"), 128)?;
    let line = std::str::from_utf8(&line).map_err(|_| BAD)?;
    let key = STANDARD
        .decode(
            line.strip_suffix("\r\n")
                .or_else(|| line.strip_suffix('\n'))
                .unwrap_or(line),
        )
        .map_err(|_| BAD)?;
    if key.len() != 91 || format!("{:x}", Sha256::digest(&key)) != pin {
        return Err("untrusted_key");
    }
    let raw = plain(&dir.join("j04-snapshot.json"), 16384)?;
    Ok(Binding {
        pin: pin.to_owned(),
        key,
        raw,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_binding() {
        let body = format!(
            "Ferrum-RC2-1\n{DIR}\nfalse\ntrue\n{} 1 2 3\n",
            "a".repeat(64)
        );
        let seal = |s: &str| format!("{s}{:x}\n", Sha256::digest(s));
        assert_eq!(parse(&seal(&body)).unwrap().1, [1, 2, 3]);
        assert_eq!(
            parse(&seal(&body.replace("true", "false"))),
            Err("export_disabled")
        );
        assert!(parse(&seal(&body).replace("1 2 3", "1 2 4")).is_err());
        assert!(parse(&seal(&body.replace(DIR, "untrusted"))).is_err());
        assert!(parse(&seal(&body.replace("1 2 3", "01 2 3"))).is_err());
    }
}
