//! One daemon per data directory, enforced with a PID file.

use anyhow::{Context, Result, bail};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Whether a process exists. It never signals or terminates the process.
#[cfg(windows)]
pub fn is_pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return false;
    }
    // SAFETY: the handle is checked, used for one query and closed here.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0;
        let ok = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        ok != 0 && code == STILL_ACTIVE as u32
    }
}

/// Whether a process exists. Signal 0 only checks; it delivers nothing.
#[cfg(unix)]
pub fn is_pid_alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    if pid <= 0 {
        return false;
    }
    // SAFETY: kill with signal 0 has no effect on the target process.
    let result = unsafe { libc::kill(pid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[derive(Debug)]
pub struct SingletonLock {
    path: PathBuf,
}

impl SingletonLock {
    pub fn read_pid(path: &Path) -> Option<u32> {
        fs::read_to_string(path).ok()?.split_whitespace().next()?.parse().ok()
    }

    /// Takes the lock, replacing one left behind by a process that died.
    pub fn acquire(path: &Path) -> Result<Self> {
        let path = std::path::absolute(path)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        }
        for _ in 0..5 {
            match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    writeln!(file, "{}", std::process::id())?;
                    return Ok(Self { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e).with_context(|| format!("cannot lock {}", path.display())),
            }
            match Self::read_pid(&path) {
                Some(pid) if pid != std::process::id() && is_pid_alive(pid) => {
                    bail!("Another daemon is running with PID {pid} (lock file at {})", path.display())
                }
                // Another process may be between creating the file and writing its PID.
                None if fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() < 2)) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
                _ => {
                    let _ = fs::remove_file(&path);
                }
            }
        }
        bail!("Another daemon is starting (lock file at {})", path.display())
    }
}

impl Drop for SingletonLock {
    fn drop(&mut self) {
        if Self::read_pid(&self.path) == Some(std::process::id()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dead_pid() -> u32 {
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        child.wait().unwrap();
        child.id()
    }

    #[test]
    fn detects_live_and_dead_processes() {
        assert!(is_pid_alive(std::process::id()));
        assert!(!is_pid_alive(0));
        assert!(!is_pid_alive(dead_pid()));
    }

    #[test]
    fn replaces_a_stale_lock_and_removes_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meta").join("daemon.lock");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("{}\n", dead_pid())).unwrap();
        let lock = SingletonLock::acquire(&path).unwrap();
        assert_eq!(SingletonLock::read_pid(&path), Some(std::process::id()));
        drop(lock);
        assert!(!path.exists());
    }

    #[test]
    fn refuses_while_another_process_holds_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.lock");
        let mut other = if cfg!(windows) {
            std::process::Command::new("ping")
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
        } else {
            std::process::Command::new("sleep").arg("30").spawn()
        }
        .unwrap();
        fs::write(&path, other.id().to_string()).unwrap();
        let error = SingletonLock::acquire(&path).unwrap_err().to_string();
        assert!(error.contains(&format!("PID {}", other.id())), "{error}");
        assert!(other.try_wait().unwrap().is_none(), "checking must not end the process");
        assert!(path.exists());
        other.kill().unwrap();
        other.wait().unwrap();
    }
}
