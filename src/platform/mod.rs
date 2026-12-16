#[cfg(windows)]
pub mod windows;

#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod stub {
    use std::{collections::BTreeMap, path::Path, path::PathBuf};

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct UninstallEntry {
        pub key_name: String,
        pub display_name: String,
        pub install_location: Option<PathBuf>,
        pub display_icon: Option<PathBuf>,
        pub uninstall_string: Option<String>,
        pub quiet_uninstall_string: Option<String>,
    }

    pub struct SingleInstanceGuard;

    pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
        Ok(Some(SingleInstanceGuard))
    }

    pub fn apply_dark_window_chrome(_window: &gpui::Window, _light: bool, _p: suite_tokens::Palette) {}

    pub fn toggle_window_maximize(_window: &gpui::Window) {}

    pub fn protect_secret(plaintext: &str) -> Result<Vec<u8>, String> {
        Ok(plaintext.as_bytes().to_vec())
    }

    pub fn unprotect_secret(blob: &[u8]) -> Result<String, String> {
        String::from_utf8(blob.to_vec()).map_err(|_| "Invalid UTF-8".into())
    }

    pub fn start_menu_shelf_dir() -> Option<PathBuf> {
        None
    }

    pub fn desktop_dir() -> Option<PathBuf> {
        None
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

    pub fn diff_uninstall_registry(
        _before: &BTreeMap<String, UninstallEntry>,
        _after: &BTreeMap<String, UninstallEntry>,
    ) -> Option<UninstallEntry> {
        None
    }

    pub fn launch_executable(_exe_path: &Path, _work_dir: &Path) -> Result<u32, String> {
        Err("Launching Windows executables is only supported on Windows".into())
    }

    pub fn open_folder_in_explorer(_path: &Path) -> Result<(), String> {
        Ok(())
    }

    pub fn open_url(_url: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn run_silent_command(_cmd: &str) -> Result<(), String> {
        Err("Windows command execution is only supported on Windows".into())
    }
}

#[cfg(not(windows))]
pub use stub::*;
