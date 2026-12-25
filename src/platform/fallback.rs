use super::UninstallEntry;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub struct SingleInstanceGuard;

pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    Ok(Some(SingleInstanceGuard))
}

pub fn prefers_reduced_motion() -> bool {
    false
}

pub fn wait_for_process_exit(_pid: u32, _timeout: std::time::Duration) {}

pub fn apply_dark_window_chrome(
    _window: &gpui::Window,
    _light: bool,
    _bg: u32,
    _text: u32,
    _border: u32,
) {
}

pub fn toggle_window_maximize(window: &gpui::Window) {
    window.zoom_window();
}

pub fn secret_storage_label() -> &'static str {
    "Local file"
}

pub fn store_secret(
    _account_key: &str,
    secrets_file: &Path,
    plaintext: &str,
) -> Result<(), String> {
    if plaintext.is_empty() {
        return delete_secret(_account_key, secrets_file);
    }
    crate::core::storage::write_bytes_atomic(secrets_file, plaintext.as_bytes())
}

pub fn load_secret(_account_key: &str, secrets_file: &Path) -> Option<String> {
    let bytes = fs::read(secrets_file).ok()?;
    String::from_utf8(bytes).ok()
}

pub fn delete_secret(_account_key: &str, secrets_file: &Path) -> Result<(), String> {
    if secrets_file.exists() {
        fs::remove_file(secrets_file)
            .map_err(|e| format!("Failed removing {}: {e}", secrets_file.display()))?;
    }
    Ok(())
}

pub fn start_menu_shelf_dir() -> Option<PathBuf> {
    None
}

pub fn desktop_dir() -> Option<PathBuf> {
    None
}

pub fn desktop_shortcut_path(desk_dir: &Path, app_name: &str) -> PathBuf {
    desk_dir.join(crate::core::model::sanitize_path_label(app_name))
}

pub fn app_menu_shortcut_path(_app_id: &str, _app_name: &str) -> Option<PathBuf> {
    None
}

pub fn create_app_shortcut(
    _target: &Path,
    _shortcut_path: &Path,
    _app_name: &str,
    _description: &str,
    _icon_path: Option<&Path>,
    _category: &str,
) -> Result<(), String> {
    Ok(())
}

pub fn create_shortcut(
    _target_exe: &Path,
    _shortcut_path: &Path,
    _description: &str,
) -> Result<(), String> {
    Ok(())
}

pub fn remove_shortcut(_shortcut_path: &Path) {}

pub fn snapshot_uninstall_registry() -> BTreeMap<String, UninstallEntry> {
    BTreeMap::new()
}

pub fn launch_executable(_exe_path: &Path, _work_dir: &Path) -> Result<u32, String> {
    Err("Launching executables is not supported on this platform".into())
}

pub fn open_folder_in_explorer(_path: &Path) -> Result<(), String> {
    Ok(())
}

pub fn open_url(url: &str) -> Result<(), String> {
    super::validate_http_url(url)?;
    Ok(())
}

pub fn run_silent_command(_cmd: &str) -> Result<(), String> {
    Err("Command execution is not supported on this platform".into())
}
