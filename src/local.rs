//! CPU worker for free conversation. No tool channel or network listener.
use super::session::Event;
use ferrum_jarvis::permissions::ChatPermit;
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
        Arc,
    },
    thread,
};
use windows_sys::Win32::System::JobObjects::*;

#[derive(Clone, Copy)]
pub struct Options {
    pub threads: u32,
    pub context: u32,
    pub limit: u32,
    pub timeout: u32,
    pub keep: u32,
}
impl Options {
    pub fn read() -> Result<Self, &'static str> {
        fn setting(k: &str, d: u32, min: u32, max: u32) -> Result<u32, &'static str> {
            match env::var(k) {
                Err(env::VarError::NotPresent) => Ok(d),
                Ok(s) => s
                    .parse()
                    .ok()
                    .filter(|n| (min..=max).contains(n))
                    .ok_or("Ungültiger Parameter"),
                _ => Err("Ungültige Kodierung"),
            }
        }
        Ok(Self {
            threads: setting("JARVIS_THREADS", 4, 1, 12)?,
            context: setting("JARVIS_CONTEXT", 2048, 2048, 8192)?,
            limit: setting("JARVIS_TOKENS", 256, 8, 512)?,
            keep: setting("JARVIS_KEEP", 45, 0, 120)?,
            timeout: setting("JARVIS_TIMEOUT", 60, 1, 180)?,
        })
    }
}
pub struct Local {
    child: Child,
    _job: OwnedHandle,
    _locks: Vec<File>,
    _instance: OwnedHandle,
}

// Kernel object lifetime covers validation, startup, inference and process reap.
pub fn exclusive(name: &'static [u8]) -> io::Result<OwnedHandle> {
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
        System::Threading::CreateMutexA,
    };
    assert_eq!(name.last(), Some(&0));
    // SAFETY: NUL-terminated static name, no inherited handles or initial ownership.
    unsafe {
        let handle = CreateMutexA(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let owner = OwnedHandle::from_raw_handle(handle);
        if exists {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok(owner)
    }
}
impl Drop for Local {
    fn drop(&mut self) {
        // Dedicated disposable process, no writes. Reap before acknowledging a mode switch.
        let _ = self.child.kill();
        if self.child.wait().is_err() {
            eprintln!("Prozessende nicht bestätigt. Sitzung beendet.");
            std::process::exit(3)
        }
    }
}
fn job(child: &Child) -> io::Result<OwnedHandle> {
    // SAFETY: create one private non-inheritable handle, owned until worker teardown.
    unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let owner = OwnedHandle::from_raw_handle(h);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        if SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(owner)
    }
}
impl Local {
    pub fn id(&self) -> u32 {
        self.child.id()
    }
    pub fn start(opts: Options, cancel: &AtomicBool) -> io::Result<Self> {
        let instance = exclusive(b"Local\\Ferrum.Jarvis.LocalModel.v1\0")?;
        let root =
            std::path::PathBuf::from(env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?)
                .join("FERRUM LABS/Jarvis-AI03B");
        let dir = root.join("run");
        let mut locks = vec![];
        let mut buf = vec![0; 1024 * 1024];
        let files=include_str!("../native/runtime.sha256").lines().chain(["217002FA8008EF4FC6D548353A3AEBEF055A96E6FF8E0E2C0953EF8254A89C14 ../Qwen3.5-4B-Q4_K_M.gguf"]);
        for entry in files {
            let (hash, name) = entry.split_once(' ').ok_or(io::ErrorKind::InvalidData)?;
            let mut file = OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(dir.join(name))?;
            let mut sha = Sha256::new();
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                sha.update(&buf[..n]);
            }
            if format!("{:X}", sha.finalize()) != hash {
                return Err(io::ErrorKind::InvalidData.into());
            }
            locks.push(file);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut child = Command::new(dir.join("jarvis-c.exe"))
            .current_dir(dir)
            .env_clear()
            .env(
                "SystemRoot",
                env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?,
            )
            .args([
                opts.threads.to_string(),
                opts.context.to_string(),
                opts.limit.to_string(),
            ])
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let owner = match job(&child) {
            Ok(h) => h,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        Ok(Self {
            child,
            _job: owner,
            _locks: locks,
            _instance: instance,
        })
    }
    pub fn listen(&mut self, id: u64, tx: SyncSender<Event>) {
        let out = self.child.stdout.take().unwrap();
        thread::spawn(move || {
            let mut reader = BufReader::new(out);
            loop {
                let mut line = String::new();
                match reader.by_ref().take(2100).read_line(&mut line) {
                    Ok(1..=2099) if line.ends_with('\n') => {
                        if tx.send(Event::Data(id, line.trim_end().into())).is_err() {
                            return;
                        }
                    }
                    _ => break,
                }
            }
            let _ = tx.send(Event::Data(id, "ERROR".into()));
        });
    }
    pub fn generate(
        &mut self,
        _permit: ChatPermit,
        prompt: String,
        id: u64,
        tx: SyncSender<Event>,
    ) {
        let mut pipe = self.child.stdin.take().unwrap();
        thread::spawn(move || {
            let bytes = prompt.as_bytes();
            let result = pipe
                .write_all(&(bytes.len() as u32).to_le_bytes())
                .and_then(|_| pipe.write_all(bytes));
            let _ = tx.send(Event::Written(id, result.map(|_| pipe)));
        });
    }
}
pub fn launch(options: Options, id: u64, tx: SyncSender<Event>) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    thread::spawn(move || {
        let _ = tx.send(Event::Started(id, Local::start(options, &flag)));
    });
    cancel
}
impl Local {
    pub fn restore(&mut self, pipe: std::process::ChildStdin) {
        self.child.stdin = Some(pipe)
    }
    pub fn ready(&self) -> bool {
        self.child.stdin.is_some()
    }
}
