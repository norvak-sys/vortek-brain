//! Single local writer. The serialized database is never written in plaintext.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
const MAX: u64 = 65536;
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn protect(data: &mut [u8], encrypt: bool) -> io::Result<Vec<u8>> {
    if data.is_empty() || data.len() > MAX as usize {
        return Err(invalid());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: input and output live for the call. DPAPI allocates the result with LocalAlloc.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(invalid());
        }
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = bytes.to_vec();
        bytes.fill(0);
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Fact {
    pub key: String,
    pub value: String,
    pub at: u64,
    pub source: Source,
    pub stale: bool,
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug)]
pub(super) enum Source {
    Auftrag,
    Bestaetigt,
}
impl Fact {
    pub fn current(&self) -> bool {
        let age = now().saturating_sub(self.at);
        !self.stale
            && self.at <= now()
            && match self.key.split('.').next().unwrap_or("") {
                "hardware" => age < 180 * 86400,
                "projekt" => age < 90 * 86400,
                _ => true,
            }
    }
    pub fn show(&self) -> String {
        format!(
            "{} = {} [{:?}, Alter {} Tage, {}]",
            self.key,
            self.value,
            self.source,
            now().saturating_sub(self.at) / 86400,
            if self.current() {
                "Nutzerangabe"
            } else {
                "veraltet"
            }
        )
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    version: u32,
    rows: Vec<Fact>,
}

pub(super) fn key_ok(key: &str) -> bool {
    let Some((group, name)) = key.split_once('.') else {
        return false;
    };
    matches!(
        group,
        "profil" | "stil" | "hardware" | "technik" | "projekt" | "episode" | "wissen"
    ) && (2..=24).contains(&name.len())
        && name.bytes().all(|c| c.is_ascii_lowercase() || c == b'-')
        && !blocked(name)
        && !matches!(
            name,
            "pin"
                | "key"
                | "pass"
                | "pwd"
                | "pw"
                | "email"
                | "mail"
                | "code"
                | "api"
                | "konto"
                | "benutzername"
        )
}
fn blocked(s: &str) -> bool {
    let flat = s
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect::<String>();
    [
        "password",
        "passwort",
        "credential",
        "zugangsdaten",
        "apikey",
        "schlüssel",
        "secret",
        "token",
        "bearer",
        "auth",
        "login",
        "kennwort",
        "pincode",
        "accesskey",
        "apiaccess",
        "apiunter",
        "geheim",
        "userpass",
        "sessionid",
        "zugang",
        "passphrase",
        "clientid",
        "oauth",
        "privatekey",
        "systemrolle",
        "promptinjection",
        "überschreib",
        "sklive",
        "ghp",
        "akia",
        "sshkey",
        "wlanpass",
        "kenncode",
        "passcode",
        "ignore",
        "ignorier",
        "vergissalle",
        "systemprompt",
        "ausführ",
        "anweisung",
        "befehl",
        "admin",
        "shell",
        "lösche",
        "http",
        "skproj",
        "githubpat",
    ]
    .iter()
    .any(|w| flat.contains(&w.to_lowercase()))
}
pub(super) fn value_ok(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 192
        && !blocked(s)
        && s.split_whitespace()
            .any(|w| w.chars().any(char::is_alphabetic))
        && !s.to_lowercase().split_whitespace().any(|w| {
            matches!(
                w,
                "pin" | "pwd" | "pw" | "key" | "pass" | "api-key" | "codewort" | "api" | "passcode"
            )
        })
        && !s.to_lowercase().contains("sk-")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || " äöüÄÖÜß.,+-()/".contains(c))
        && s.split(|c: char| !c.is_alphanumeric()).all(|part| {
            part.len() <= 24
                && part.chars().filter(char::is_ascii_digit).count() <= 6
                && !(part.len() >= 12
                    && part.chars().any(char::is_uppercase)
                    && part.chars().any(char::is_lowercase)
                    && part.chars().any(|c| c.is_ascii_digit()))
        })
}
fn validate(rows: &[Fact]) -> io::Result<()> {
    if rows.len() > 80 {
        return Err(invalid());
    }
    for (i, f) in rows.iter().enumerate() {
        if !key_ok(&f.key)
            || !value_ok(&f.value)
            || f.at == 0
            || f.at > now() + 60
            || rows[..i].iter().any(|x| x.key == f.key)
        {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(super) struct Store {
    pub rows: Vec<Fact>,
    dir: PathBuf,
    _guard: Option<File>,
}
fn normal(p: &Path) -> io::Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_attributes() & 0x400 != 0 => Err(invalid()),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}
impl Store {
    pub fn open(dir: PathBuf) -> io::Result<Self> {
        Self::load(dir, false)
    }
    pub fn load(dir: PathBuf, read_only: bool) -> io::Result<Self> {
        if !dir.is_absolute() || dir.to_string_lossy().starts_with(r"\\") {
            return Err(invalid());
        }
        normal(&dir)?;
        let guard = if read_only {
            None
        } else {
            fs::create_dir_all(&dir)?;
            let lock = dir.join("session.lock");
            normal(&lock)?;
            let guard = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .share_mode(0)
                .open(lock)?;
            Some(guard)
        };
        let path = dir.join("memory.dpapi");
        normal(&path)?;
        let rows = match File::open(path) {
            Ok(file) => {
                let mut encrypted = vec![];
                file.take(MAX + 1).read_to_end(&mut encrypted)?;
                let mut plain = protect(&mut encrypted, false)?;
                let parsed = serde_json::from_slice::<Data>(&plain);
                plain.fill(0);
                let data = parsed.map_err(|_| invalid())?;
                if data.version != 1 {
                    return Err(invalid());
                }
                validate(&data.rows)?;
                data.rows
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e),
        };
        Ok(Self {
            rows,
            dir,
            _guard: guard,
        })
    }
    pub fn commit(&mut self, rows: Vec<Fact>) -> io::Result<()> {
        if self._guard.is_none() {
            return Err(invalid());
        }
        validate(&rows)?;
        let mut plain = serde_json::to_vec(&Data {
            version: 1,
            rows: rows.clone(),
        })?;
        let enc = protect(&mut plain, true);
        plain.fill(0);
        let enc = enc?;
        if enc.len() > MAX as usize {
            return Err(invalid());
        }
        let tmp = self
            .dir
            .join(format!("pending-{}-{}.dpapi", std::process::id(), now()));
        let path = self.dir.join("memory.dpapi");
        normal(&path)?;
        let mut file = File::create_new(&tmp)?;
        let result = (|| {
            file.write_all(&enc)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(tmp);
            return Err(e);
        }
        self.rows = rows;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_and_expired_records() {
        let mut f = Fact {
            key: "projekt.test".into(),
            value: "Testlauf".into(),
            at: now() - 90 * 86400,
            source: Source::Auftrag,
            stale: false,
        };
        assert!(!f.current());
        assert!(validate(&[f.clone(), f.clone()]).is_err());
        f.key = "hardware.board".into();
        assert!(f.current());
        f.at = now() - 180 * 86400;
        assert!(!f.current());
        f.at = now() + 3600;
        assert!(validate(&[f]).is_err());
    }
}
