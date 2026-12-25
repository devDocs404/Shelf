use super::UninstallEntry;
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

pub use super::unix::{
    SingleInstanceGuard, apply_dark_window_chrome, desktop_dir, is_path_writable, remove_shortcut,
    toggle_window_maximize, wait_for_process_exit,
};

const KEYRING_SERVICE: &str = "devDocs404.Shelf";

pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    super::unix::acquire_flock_instance()
}

pub fn secret_storage_label() -> &'static str {
    "System Keyring"
}

fn fallback_secret_path(secrets_file: &Path) -> PathBuf {
    secrets_file.with_file_name("secrets.key")
}

/// Stores a secret in Linux Secret Service via `keyring`, falling back to a `0600` file
/// on minimal desktops or headless environments without a keyring daemon.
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
            Err(_) => super::unix::write_private_file(
                &fallback_secret_path(secrets_file),
                plaintext.as_bytes(),
            ),
        },
        Err(_) => super::unix::write_private_file(
            &fallback_secret_path(secrets_file),
            plaintext.as_bytes(),
        ),
    }
}

/// Loads a secret from Linux Secret Service or falls back to the `0600` local file.
pub fn load_secret(account_key: &str, secrets_file: &Path) -> Option<String> {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, account_key)
        && let Ok(secret) = entry.get_password()
    {
        return Some(secret);
    }
    let bytes = fs::read(fallback_secret_path(secrets_file)).ok()?;
    String::from_utf8(bytes).ok()
}

/// Deletes a secret from Linux Secret Service and removes any fallback file.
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
    directories::BaseDirs::new().map(|b| b.data_local_dir().join("applications"))
}

pub fn desktop_shortcut_path(desk_dir: &Path, app_name: &str) -> PathBuf {
    let safe = crate::core::model::sanitize_path_label(app_name);
    desk_dir.join(format!("{safe}.desktop"))
}

pub fn app_menu_shortcut_path(app_id: &str, _app_name: &str) -> Option<PathBuf> {
    start_menu_shelf_dir().map(|dir| dir.join(format!("shelf-{app_id}.desktop")))
}

fn freedesktop_category(category: &str) -> &'static str {
    match category.trim().to_ascii_lowercase().as_str() {
        "browser" | "networking" | "communication" => "Network",
        "developer" | "editors" => "Development",
        "media" => "AudioVideo",
        "design" | "capture" => "Graphics",
        "terminal" => "System",
        "productivity" => "Office",
        _ => "Utility",
    }
}

fn escape_desktop_exec(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' | '"' | '`' | '$' => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn sanitize_desktop_value(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn build_desktop_entry(
    target: &Path,
    app_name: &str,
    description: &str,
    icon_path: Option<&Path>,
    category: &str,
) -> String {
    let name = sanitize_desktop_value(app_name);
    let comment = sanitize_desktop_value(description);
    let exec = escape_desktop_exec(target);
    let icon = icon_path
        .map(|p| sanitize_desktop_value(&p.to_string_lossy()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "application-x-executable".to_string());
    let cat = freedesktop_category(category);

    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName={name}\nComment={comment}\nExec={exec}\nIcon={icon}\nTerminal=false\nCategories={cat};\n"
    )
}

pub fn create_app_shortcut(
    target: &Path,
    shortcut_path: &Path,
    app_name: &str,
    description: &str,
    icon_path: Option<&Path>,
    category: &str,
) -> Result<(), String> {
    if let Some(parent) = shortcut_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed creating shortcut directory {}: {e}",
                parent.display()
            )
        })?;
    }
    let display_name = if app_name.trim().is_empty() {
        shortcut_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
    } else {
        app_name
    };
    let contents = build_desktop_entry(target, display_name, description, icon_path, category);
    fs::write(shortcut_path, contents).map_err(|e| {
        format!(
            "Failed writing desktop entry {}: {e}",
            shortcut_path.display()
        )
    })?;

    // Desktop icons require executable bit on GNOME/KDE/XFCE.
    if let Some(parent) = shortcut_path.parent() {
        if desktop_dir().is_some_and(|d| d == parent) {
            let _ = fs::set_permissions(shortcut_path, fs::Permissions::from_mode(0o755));
        }
        if parent
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "applications")
        {
            let _ = Command::new("update-desktop-database").arg(parent).status();
        }
    }
    Ok(())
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

pub fn launch_executable(exe_path: &Path, work_dir: &Path) -> Result<u32, String> {
    if !exe_path.exists() {
        return Err(format!("Executable not found: {}", exe_path.display()));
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
    Command::new("xdg-open")
        .arg(target)
        .spawn()
        .map_err(|e| format!("Failed to open file manager for {}: {e}", target.display()))?;
    Ok(())
}

/// GNOME and desktops that follow its settings; others keep animations on.
pub fn prefers_reduced_motion() -> bool {
    Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "false")
}

pub fn open_url(url: &str) -> Result<(), String> {
    let validated = super::validate_http_url(url)?;
    Command::new("xdg-open")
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

/// Runs a privileged system package command via `pkexec`.
pub fn run_privileged(args: &[&str]) -> Result<(), String> {
    let status = Command::new("pkexec").args(args).status().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "pkexec is not installed. Install or remove this system package manually.".to_string()
        } else {
            format!("Failed launching pkexec: {e}")
        }
    })?;
    if !status.success() {
        return Err(format!(
            "Privileged command failed with status {} (authentication may have been cancelled)",
            status.code().unwrap_or(-1)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::build_desktop_entry;
    use std::path::Path;

    #[test]
    fn builds_valid_freedesktop_entry() {
        let entry = build_desktop_entry(
            Path::new("/home/user/.local/share/Shelf/apps/demo/Demo App.AppImage"),
            "Demo\nApp",
            "Test utility",
            Some(Path::new(
                "/home/user/.local/share/Shelf/cache/icons/demo.png",
            )),
            "Developer",
        );
        assert!(entry.contains("[Desktop Entry]"));
        assert!(entry.contains("Name=Demo App"));
        assert!(
            entry.contains("Exec=\"/home/user/.local/share/Shelf/apps/demo/Demo App.AppImage\"")
        );
        assert!(entry.contains("Categories=Development;"));
        assert!(entry.contains("Icon=/home/user/.local/share/Shelf/cache/icons/demo.png"));
    }
}
