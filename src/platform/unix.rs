use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::{fs::PermissionsExt, io::AsRawFd, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// Holds an exclusive `flock` single-instance lockfile for the lifetime of the process.
pub struct SingleInstanceGuard(File);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        // Closing the file descriptor automatically releases the flock.
        let _ = unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

fn lock_file_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR")
        && !runtime_dir.is_empty()
    {
        return PathBuf::from(runtime_dir).join("shelf.lock");
    }
    let uid = unsafe { libc::geteuid() };
    std::env::temp_dir().join(format!("shelf-{uid}.lock"))
}

/// Acquires a non-blocking exclusive `flock` scoped to the current user.
/// Returns `Ok(None)` if another Shelf instance already holds the lock.
pub fn acquire_flock_instance() -> Result<Option<SingleInstanceGuard>, String> {
    let path = lock_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("Failed to open lockfile {}: {e}", path.display()))?;

    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(Some(SingleInstanceGuard(file)));
    }
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EWOULDBLOCK) {
        return Ok(None);
    }
    Err(format!("Failed to lock {}: {err}", path.display()))
}

/// Waits up to `timeout` for another process to exit by polling `kill(pid, 0)`.
pub fn wait_for_process_exit(pid: u32, timeout: Duration) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    let Ok(pid_t) = libc::pid_t::try_from(pid) else {
        return;
    };
    let deadline = Instant::now() + timeout;
    loop {
        let rc = unsafe { libc::kill(pid_t, 0) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ESRCH) {
                return;
            }
            // EPERM or other error means we cannot inspect it cleanly; stop waiting.
            return;
        }
        if Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Ensures the file at `path` has executable permission bits set (`0755` masked with existing mode).
pub fn ensure_executable(path: &Path) -> Result<(), String> {
    let meta = fs::metadata(path)
        .map_err(|e| format!("Failed inspecting permissions for {}: {e}", path.display()))?;
    let mut perms = meta.permissions();
    let mode = perms.mode();
    let next = mode | 0o755;
    if next != mode {
        perms.set_mode(next);
        fs::set_permissions(path, perms)
            .map_err(|e| format!("Failed setting executable bit on {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Spawns a command detached in its own session with null stdio so it survives Shelf exiting.
pub fn spawn_detached(cmd: &mut Command) -> Result<u32, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: `setsid` is async-signal-safe and runs between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch process: {e}"))?;
    Ok(child.id())
}

/// Writes `bytes` atomically to a file readable/writable only by the current user (`0600`).
pub fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating directory {}: {e}", parent.display()))?;
    }
    let temp = path.with_file_name(format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("secret"),
        std::process::id()
    ));
    let res = (|| {
        let mut opts = OpenOptions::new();
        opts.create(true).truncate(true).write(true);
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        let mut file = opts
            .open(&temp)
            .map_err(|e| format!("Failed creating private file {}: {e}", temp.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("Failed writing private file {}: {e}", temp.display()))?;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        let _ = file.sync_all();
        Ok::<(), String>(())
    })();
    if let Err(err) = res {
        let _ = fs::remove_file(&temp);
        return Err(err);
    }
    fs::rename(&temp, path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("Failed replacing private file {}: {e}", path.display())
    })
}

/// Checks whether `dir` is writable by the current user via a tiny sibling probe file.
#[allow(dead_code)]
pub fn is_path_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".shelf-write-test-{}", std::process::id()));
    match OpenOptions::new().create_new(true).write(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Removes a shortcut file or symlink cleanly.
pub fn remove_shortcut(shortcut_path: &Path) {
    let _ = fs::remove_file(shortcut_path);
}

/// No-op on Unix; GPUI configures native macOS/Linux window chrome.
pub fn apply_dark_window_chrome(
    _window: &gpui::Window,
    _light: bool,
    _bg: u32,
    _text: u32,
    _border: u32,
) {
}

/// Toggles zoom/maximize state via GPUI's cross-platform window API.
pub fn toggle_window_maximize(window: &gpui::Window) {
    window.zoom_window();
}

pub fn desktop_dir() -> Option<PathBuf> {
    directories::UserDirs::new().and_then(|u| u.desktop_dir().map(PathBuf::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn write_private_file_sets_0600_mode() {
        let tmp = tempfile::TempDir::new().unwrap();
        let target = tmp.path().join("secret.key");
        write_private_file(&target, b"ghp_test").unwrap();
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(fs::read(&target).unwrap(), b"ghp_test");
    }

    #[test]
    fn ensure_executable_adds_exec_bits() {
        let tmp = tempfile::TempDir::new().unwrap();
        let bin = tmp.path().join("tool");
        fs::write(&bin, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o644)).unwrap();
        ensure_executable(&bin).unwrap();
        let mode = fs::metadata(&bin).unwrap().permissions().mode() & 0o111;
        assert_eq!(mode, 0o111);
    }

    #[test]
    fn wait_for_process_exit_handles_zero_and_self() {
        wait_for_process_exit(0, Duration::from_secs(1));
        wait_for_process_exit(std::process::id(), Duration::from_secs(1));
    }
}
