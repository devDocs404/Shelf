use super::UninstallEntry;
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

pub use super::unix::{
    SingleInstanceGuard, apply_dark_window_chrome, desktop_dir, is_path_writable, remove_shortcut,
    toggle_window_maximize, wait_for_process_exit,
};

const KEYRING_SERVICE: &str = "devDocs404.Shelf";

/// Acquires the per-user Unix flock lock; activates the running Shelf.app if already open.
pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    let guard = super::unix::acquire_flock_instance()?;
    if guard.is_none() {
        let _ = Command::new("open").args(["-a", "Shelf"]).spawn();
    }
    Ok(guard)
}

pub fn secret_storage_label() -> &'static str {
    "macOS Keychain"
}

fn fallback_secret_path(secrets_file: &Path) -> PathBuf {
    secrets_file.with_file_name("secrets.key")
}

/// Stores a secret in macOS Keychain, falling back to a `0600` local file only if Keychain is unavailable.
pub fn store_secret(account_key: &str, secrets_file: &Path, plaintext: &str) -> Result<(), String> {
    if plaintext.is_empty() {
        return delete_secret(account_key, secrets_file);
    }
    match keyring::Entry::new(KEYRING_SERVICE, account_key) {
        Ok(entry) => match entry.set_password(plaintext) {
            Ok(()) => {
                let _ = fs::remove_file(fallback_secret_path(secrets_file));
                Ok(())
            }
            Err(keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_)) => {
                super::unix::write_private_file(
                    &fallback_secret_path(secrets_file),
                    plaintext.as_bytes(),
                )
            }
            Err(err) => Err(format!("Failed saving secret to macOS Keychain: {err}")),
        },
        Err(_) => super::unix::write_private_file(
            &fallback_secret_path(secrets_file),
            plaintext.as_bytes(),
        ),
    }
}

/// Loads a secret from macOS Keychain (or fallback `0600` file if Keychain was unavailable).
pub fn load_secret(account_key: &str, secrets_file: &Path) -> Option<String> {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, account_key)
        && let Ok(secret) = entry.get_password()
    {
        return Some(secret);
    }
    let bytes = fs::read(fallback_secret_path(secrets_file)).ok()?;
    String::from_utf8(bytes).ok()
}

/// Deletes a secret from macOS Keychain and removes any fallback file.
pub fn delete_secret(account_key: &str, secrets_file: &Path) -> Result<(), String> {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, account_key) {
        let _ = entry.delete_credential();
    }
    let fallback = fallback_secret_path(secrets_file);
    if fallback.exists() {
        fs::remove_file(&fallback)
            .map_err(|e| format!("Failed removing {}: {e}", fallback.display()))?;
    }
    Ok(())
}

pub fn start_menu_shelf_dir() -> Option<PathBuf> {
    directories::UserDirs::new().map(|u| u.home_dir().join("Applications"))
}

pub fn desktop_shortcut_path(desk_dir: &Path, app_name: &str) -> PathBuf {
    let safe = crate::core::model::sanitize_path_label(app_name);
    desk_dir.join(safe)
}

pub fn app_menu_shortcut_path(_app_id: &str, app_name: &str) -> Option<PathBuf> {
    let safe = crate::core::model::sanitize_path_label(app_name);
    start_menu_shelf_dir().map(|dir| dir.join(format!("{safe}.app")))
}

pub fn create_app_shortcut(
    target: &Path,
    shortcut_path: &Path,
    _app_name: &str,
    _description: &str,
    _icon_path: Option<&Path>,
    _category: &str,
) -> Result<(), String> {
    if let Some(parent) = shortcut_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed creating shortcut directory {}: {e}",
                parent.display()
            )
        })?;
    }
    if shortcut_path.symlink_metadata().is_ok() {
        let _ = fs::remove_file(shortcut_path);
    }
    symlink(target, shortcut_path).map_err(|e| {
        format!(
            "Failed creating symlink {} -> {}: {e}",
            shortcut_path.display(),
            target.display()
        )
    })
}

pub fn create_shortcut(
    target_exe: &Path,
    shortcut_path: &Path,
    description: &str,
) -> Result<(), String> {
    create_app_shortcut(
        target_exe,
        shortcut_path,
        "",
        description,
        None,
        "Utilities",
    )
}

pub fn snapshot_uninstall_registry() -> BTreeMap<String, UninstallEntry> {
    BTreeMap::new()
}

/// Finds the enclosing `*.app` bundle directory for `path`, if any.
pub fn resolve_app_bundle(path: &Path) -> Option<PathBuf> {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("app"))
        {
            return Some(p.to_path_buf());
        }
        cur = p.parent();
    }
    None
}

pub fn launch_executable(exe_path: &Path, work_dir: &Path) -> Result<u32, String> {
    if !exe_path.exists() {
        return Err(format!("Application not found: {}", exe_path.display()));
    }
    if let Some(bundle) = resolve_app_bundle(exe_path) {
        let child = Command::new("open")
            .arg(&bundle)
            .spawn()
            .map_err(|e| format!("Failed to open {}: {e}", bundle.display()))?;
        return Ok(child.id());
    }
    super::unix::ensure_executable(exe_path)?;
    let dir = if work_dir.exists() {
        work_dir
    } else {
        exe_path.parent().unwrap_or_else(|| Path::new("."))
    };
    let mut cmd = Command::new(exe_path);
    cmd.current_dir(dir);
    super::unix::spawn_detached(&mut cmd)
}

pub fn open_folder_in_explorer(path: &Path) -> Result<(), String> {
    let target = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    Command::new("open")
        .arg(target)
        .spawn()
        .map_err(|e| format!("Failed to open Finder for {}: {e}", target.display()))?;
    Ok(())
}

/// System Settings > Accessibility > Display > Reduce motion.
pub fn prefers_reduced_motion() -> bool {
    Command::new("defaults")
        .args(["read", "com.apple.universalaccess", "reduceMotion"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "1")
}

pub fn open_url(url: &str) -> Result<(), String> {
    let validated = super::validate_http_url(url)?;
    Command::new("open")
        .arg(validated)
        .spawn()
        .map_err(|e| format!("Failed to open URL {validated}: {e}"))?;
    Ok(())
}

pub fn run_silent_command(cmd_line: &str) -> Result<(), String> {
    let trimmed = cmd_line.trim();
    if trimmed.is_empty() {
        return Err("Empty command".into());
    }
    let (exe, args) = super::split_command_line(trimmed);
    let status = Command::new(&exe)
        .args(&args)
        .status()
        .map_err(|e| format!("Failed running {exe}: {e}"))?;
    if !status.success() {
        return Err(format!(
            "Command `{exe}` exited with status {}",
            status.code().unwrap_or(-1)
        ));
    }
    Ok(())
}

/// RAII guard for a mounted macOS `.dmg` volume; detaches automatically on drop.
pub struct DmgMount {
    mount_point: PathBuf,
    temp_root: PathBuf,
}

impl DmgMount {
    pub fn path(&self) -> &Path {
        &self.mount_point
    }
}

impl Drop for DmgMount {
    fn drop(&mut self) {
        let _ = Command::new("hdiutil")
            .args(["detach", "-force"])
            .arg(&self.mount_point)
            .status();
        let _ = fs::remove_dir_all(&self.temp_root);
    }
}

/// Attaches a `.dmg` read-only without showing it in Finder.
pub fn mount_dmg(dmg_path: &Path) -> Result<DmgMount, String> {
    let temp_root = std::env::temp_dir().join(format!(
        "shelf-dmg-{}-{}",
        std::process::id(),
        crate::core::model::unix_now()
    ));
    let mount_point = temp_root.join("mnt");
    fs::create_dir_all(&mount_point).map_err(|e| format!("Failed creating DMG mountpoint: {e}"))?;

    let output = Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&mount_point)
        .arg(dmg_path)
        .output()
        .map_err(|e| format!("Failed running hdiutil: {e}"))?;

    if !output.status.success() {
        let _ = fs::remove_dir_all(&temp_root);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Failed mounting {}: {}",
            dmg_path.display(),
            stderr.trim()
        ));
    }

    Ok(DmgMount {
        mount_point,
        temp_root,
    })
}
