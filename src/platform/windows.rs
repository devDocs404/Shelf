use super::UninstallEntry;
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LocalFree},
    Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DwmSetWindowAttribute,
    },
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
    System::{
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ,
            RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
        },
        Threading::{CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    },
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            FindWindowW, IsZoomed, SPI_GETCLIENTAREAANIMATION, SW_MAXIMIZE, SW_RESTORE,
            SW_SHOWNORMAL, SetForegroundWindow, ShowWindow, ShowWindowAsync, SystemParametersInfoW,
        },
    },
};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Holds the named single-instance Win32 mutex for the lifetime of the process.
pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Acquires `Local\ShelfLauncher_SingleInstance`. Returns `Ok(None)` if another instance
/// is already running (after attempting to focus its window).
pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    acquire_named_single_instance("Local\\ShelfLauncher_SingleInstance", true)
}

pub(crate) fn acquire_named_single_instance(
    name: &str,
    focus_existing: bool,
) -> Result<Option<SingleInstanceGuard>, String> {
    let wide = to_wide_nul(name);
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 string.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    if handle.is_null() {
        return Err("Failed to create single-instance mutex".into());
    }

    let err = unsafe { GetLastError() };
    if err == ERROR_ALREADY_EXISTS {
        unsafe {
            CloseHandle(handle);
        }
        if focus_existing {
            focus_existing_shelf_window();
        }
        return Ok(None);
    }

    Ok(Some(SingleInstanceGuard(handle)))
}

/// Waits up to `timeout` for another process to exit so mutex/file locks are released before startup.
pub fn wait_for_process_exit(pid: u32, timeout: std::time::Duration) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    // SAFETY: Opening a PID with `PROCESS_SYNCHRONIZE` returns a waitable handle or null if gone.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return;
    }
    let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
    unsafe {
        WaitForSingleObject(handle, ms);
        CloseHandle(handle);
    }
}

fn focus_existing_shelf_window() {
    let title = to_wide_nul("Shelf");
    // SAFETY: `title` is a valid NUL-terminated UTF-16 string.
    let hwnd: HWND = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if !hwnd.is_null() {
        unsafe {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}

/// Applies Win11 DWM light/dark mode, caption, text, and subtle border colors.
pub fn apply_dark_window_chrome(
    window: &gpui::Window,
    light: bool,
    bg: u32,
    text: u32,
    border: u32,
) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get() as HWND;

    let dark_mode: i32 = if light { 0 } else { 1 };
    let caption = suite_tokens::to_colorref(bg);
    let title_text = suite_tokens::to_colorref(text);
    let border_color = suite_tokens::to_colorref(border);

    // SAFETY: `hwnd` is a valid Win32 window handle and pointers match 4-byte attribute values.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark_mode as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            (&caption as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR as u32,
            (&title_text as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&border_color as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

pub fn start_menu_shelf_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| {
        b.data_dir()
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Shelf")
    })
}

pub fn desktop_dir() -> Option<PathBuf> {
    directories::UserDirs::new().and_then(|u| u.desktop_dir().map(PathBuf::from))
}

pub fn desktop_shortcut_path(desk_dir: &Path, app_name: &str) -> PathBuf {
    let safe_name = crate::core::model::sanitize_path_label(app_name);
    desk_dir.join(format!("{safe_name}.lnk"))
}

pub fn app_menu_shortcut_path(_app_id: &str, app_name: &str) -> Option<PathBuf> {
    let safe_name = crate::core::model::sanitize_path_label(app_name);
    start_menu_shelf_dir().map(|dir| dir.join(format!("{safe_name}.lnk")))
}

pub fn create_app_shortcut(
    target_exe: &Path,
    shortcut_path: &Path,
    _app_name: &str,
    description: &str,
    _icon_path: Option<&Path>,
    _category: &str,
) -> Result<(), String> {
    create_shortcut(target_exe, shortcut_path, description)
}

pub fn secret_storage_label() -> &'static str {
    "DPAPI encrypted"
}

pub fn store_secret(
    _account_key: &str,
    secrets_file: &Path,
    plaintext: &str,
) -> Result<(), String> {
    if plaintext.is_empty() {
        return delete_secret(_account_key, secrets_file);
    }
    let encrypted = protect_secret(plaintext)?;
    crate::core::storage::write_bytes_atomic(secrets_file, &encrypted)
}

pub fn load_secret(_account_key: &str, secrets_file: &Path) -> Option<String> {
    let bytes = fs::read(secrets_file).ok()?;
    unprotect_secret(&bytes).ok()
}

pub fn delete_secret(_account_key: &str, secrets_file: &Path) -> Result<(), String> {
    if secrets_file.exists() {
        fs::remove_file(secrets_file)
            .map_err(|e| format!("Failed removing {}: {e}", secrets_file.display()))?;
    }
    Ok(())
}

pub fn create_shortcut(
    target_exe: &Path,
    shortcut_path: &Path,
    description: &str,
) -> Result<(), String> {
    if let Some(parent) = shortcut_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed creating shortcut directory {}: {e}",
                parent.display()
            )
        })?;
    }

    let mut link = mslnk::ShellLink::new(target_exe).map_err(|e| {
        format!(
            "Failed preparing shortcut for {}: {e}",
            target_exe.display()
        )
    })?;
    if !description.is_empty() {
        link.set_name(Some(description.to_string()));
    }
    if let Some(work_dir) = target_exe.parent() {
        link.set_working_dir(work_dir.to_str().map(str::to_string));
    }
    link.create_lnk(shortcut_path)
        .map_err(|e| format!("Failed writing shortcut {}: {e}", shortcut_path.display()))
}

pub fn remove_shortcut(shortcut_path: &Path) {
    let _ = fs::remove_file(shortcut_path);
}

/// Toggles maximize/restore on Windows using `IsZoomed` so double-clicking the titlebar restores cleanly.
pub fn toggle_window_maximize(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get() as HWND;
    // SAFETY: `hwnd` is a valid Win32 window handle obtained from GPUI's window handle.
    unsafe {
        let cmd = if IsZoomed(hwnd) != 0 {
            SW_RESTORE
        } else {
            SW_MAXIMIZE
        };
        ShowWindowAsync(hwnd, cmd);
    }
}

const DPAPI_ENTROPY: &[u8] = b"ShelfLauncher-DPAPI-v1";

/// Encrypts sensitive UTF-8 text (e.g. an optional GitHub token) scoped to the current Windows user via DPAPI.
pub fn protect_secret(plaintext: &str) -> Result<Vec<u8>, String> {
    if plaintext.is_empty() {
        return Ok(Vec::new());
    }
    let mut input_bytes = plaintext.as_bytes().to_vec();
    let mut entropy_bytes = DPAPI_ENTROPY.to_vec();

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(input_bytes.len()).map_err(|_| "Secret is too large".to_string())?,
        pbData: if input_bytes.is_empty() {
            std::ptr::null_mut()
        } else {
            input_bytes.as_mut_ptr()
        },
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: entropy_bytes.len() as u32,
        pbData: entropy_bytes.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    // SAFETY: All input blobs point to valid buffers for the duration of `CryptProtectData`,
    // and any returned `out_blob.pbData` is freed via `LocalFree`.
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            std::ptr::null(),
            &entropy_blob,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("Failed to encrypt secret with Windows DPAPI".into());
    }

    let encrypted = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(out_blob.pbData.cast());
        vec
    };
    Ok(encrypted)
}

/// Decrypts a blob produced by [`protect_secret`] for the current Windows user.
pub fn unprotect_secret(blob: &[u8]) -> Result<String, String> {
    if blob.is_empty() {
        return Ok(String::new());
    }
    let mut in_bytes = blob.to_vec();
    let mut entropy_bytes = DPAPI_ENTROPY.to_vec();

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(in_bytes.len())
            .map_err(|_| "Encrypted secret blob is too large".to_string())?,
        pbData: in_bytes.as_mut_ptr(),
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: entropy_bytes.len() as u32,
        pbData: entropy_bytes.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    // SAFETY: All input blobs point to valid buffers for the duration of `CryptUnprotectData`,
    // and any returned `out_blob.pbData` is freed via `LocalFree`.
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            std::ptr::null_mut(),
            &entropy_blob,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("Failed to decrypt secret with Windows DPAPI".into());
    }

    let plain_bytes = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(out_blob.pbData.cast());
        vec
    };
    String::from_utf8(plain_bytes).map_err(|_| "Decrypted secret was not valid UTF-8".into())
}

/// Captures installed programs from HKCU & HKLM Uninstall keys (including WOW6432Node).
pub fn snapshot_uninstall_registry() -> BTreeMap<String, UninstallEntry> {
    let mut map = BTreeMap::new();
    let locations: &[(HKEY, &str, &str)] = &[
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            "HKCU",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            "HKLM",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            "HKLM32",
        ),
    ];

    for &(root, subkey, scope) in locations {
        collect_uninstall_subkey(root, subkey, scope, &mut map);
    }
    map
}

fn collect_uninstall_subkey(
    root: HKEY,
    subkey: &str,
    scope: &str,
    out: &mut BTreeMap<String, UninstallEntry>,
) {
    let wide = to_wide_nul(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(root, wide.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != 0 {
        return;
    }

    let mut index: u32 = 0;
    let mut name_buf = [0u16; 256];
    loop {
        let mut name_len = name_buf.len() as u32;
        let res = unsafe {
            RegEnumKeyExW(
                hkey,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if res != 0 {
            break;
        }
        index += 1;

        let child_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let child_path = format!(r"{subkey}\{child_name}");
        if let Some(entry) =
            read_uninstall_entry(root, &child_path, &format!("{scope}\\{child_name}"))
        {
            out.insert(entry.key_name.clone(), entry);
        }
    }

    unsafe {
        RegCloseKey(hkey);
    }
}

fn read_uninstall_entry(root: HKEY, subkey: &str, key_name: &str) -> Option<UninstallEntry> {
    let wide = to_wide_nul(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(root, wide.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != 0 {
        return None;
    }

    let display_name = read_reg_string(hkey, "DisplayName").unwrap_or_default();
    let install_location = read_reg_string(hkey, "InstallLocation")
        .filter(|s| !s.trim().is_empty())
        .map(|s| PathBuf::from(s.trim().trim_matches('"')));
    let display_icon = read_reg_string(hkey, "DisplayIcon")
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let clean = s.split(',').next().unwrap_or(&s).trim().trim_matches('"');
            PathBuf::from(clean)
        });
    let uninstall_string = read_reg_string(hkey, "UninstallString");
    let quiet_uninstall_string = read_reg_string(hkey, "QuietUninstallString");

    unsafe {
        RegCloseKey(hkey);
    }

    if display_name.is_empty() && uninstall_string.is_none() && quiet_uninstall_string.is_none() {
        return None;
    }

    Some(UninstallEntry {
        key_name: key_name.to_string(),
        display_name,
        install_location,
        display_icon,
        uninstall_string,
        quiet_uninstall_string,
    })
}

fn read_reg_string(hkey: HKEY, value_name: &str) -> Option<String> {
    let wide_name = to_wide_nul(value_name);
    let mut reg_type: u32 = 0;
    let mut size: u32 = 0;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            wide_name.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status != 0 || size == 0 || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) {
        return None;
    }

    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            wide_name.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }

    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

pub fn launch_executable(exe_path: &Path, work_dir: &Path) -> Result<u32, String> {
    if !exe_path.exists() {
        return Err(format!("Executable not found: {}", exe_path.display()));
    }
    let dir = if work_dir.exists() {
        work_dir
    } else {
        exe_path.parent().unwrap_or_else(|| Path::new("."))
    };
    let child = Command::new(exe_path)
        .current_dir(dir)
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("Failed to launch {}: {e}", exe_path.display()))?;
    Ok(child.id())
}

pub fn open_folder_in_explorer(path: &Path) -> Result<(), String> {
    let target = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    Command::new("explorer.exe")
        .arg(target)
        .spawn()
        .map_err(|e| format!("Failed to open Explorer for {}: {e}", target.display()))?;
    Ok(())
}

/// Settings > Accessibility > Visual effects > Animation effects, switched off.
pub fn prefers_reduced_motion() -> bool {
    let mut enabled: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer, which outlives the call.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    ok != 0 && enabled == 0
}

pub fn open_url(url: &str) -> Result<(), String> {
    let validated = super::validate_http_url(url)?;
    let verb = to_wide_nul("open");
    let target = to_wide_nul(validated);
    // SAFETY: `verb` and `target` are valid NUL-terminated UTF-16 strings; ShellExecuteW invokes the URL handler directly without cmd.exe.
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        return Err(format!("Failed to open URL {validated}"));
    }
    Ok(())
}

pub fn run_silent_command(cmd_line: &str) -> Result<(), String> {
    let trimmed = cmd_line.trim();
    if trimmed.is_empty() {
        return Err("Empty uninstall command".into());
    }

    let (exe, args) = super::split_command_line(trimmed);
    let status = Command::new(&exe)
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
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

#[cfg(test)]
mod tests {
    use super::{acquire_named_single_instance, open_url, wait_for_process_exit};
    use std::{os::windows::process::CommandExt, process::Command, time::Duration};

    #[test]
    fn open_url_rejects_non_http_and_shell_injection_inputs() {
        for bad in [
            "file:///C:/Windows/System32/cmd.exe",
            "calc.exe",
            "https://x.com/a & calc.exe",
            r"\\server\share\a.exe",
        ] {
            assert!(open_url(bad).is_err(), "should reject: {bad:?}");
        }
    }

    #[test]
    fn wait_for_process_exit_handles_self_zero_and_exited_child() {
        wait_for_process_exit(0, Duration::from_secs(1));
        wait_for_process_exit(std::process::id(), Duration::from_secs(1));

        let mut child = Command::new("cmd")
            .args(["/C", "exit", "0"])
            .creation_flags(super::CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let pid = child.id();
        wait_for_process_exit(pid, Duration::from_secs(5));
        let _ = child.wait();
    }

    #[test]
    fn named_single_instance_mutex_releases_on_drop() {
        let name = format!("Local\\ShelfTest_Mutex_{}", std::process::id());
        let first = acquire_named_single_instance(&name, false).unwrap();
        assert!(first.is_some());
        let second = acquire_named_single_instance(&name, false).unwrap();
        assert!(second.is_none());
        drop(first);
        let third = acquire_named_single_instance(&name, false).unwrap();
        assert!(third.is_some());
    }

    #[test]
    fn dpapi_protect_and_unprotect_round_trip_and_errors() {
        let secret = "ghp_unit_test_secret_12345";
        let encrypted = super::protect_secret(secret).unwrap();
        assert_ne!(encrypted, secret.as_bytes());
        assert_eq!(super::unprotect_secret(&encrypted).unwrap(), secret);

        assert_eq!(super::unprotect_secret(&[]).unwrap(), "");
        let empty_enc = super::protect_secret("").unwrap();
        assert_eq!(super::unprotect_secret(&empty_enc).unwrap(), "");
        assert!(super::unprotect_secret(b"not-valid-dpapi-blob").is_err());
    }

    #[test]
    fn create_and_remove_shortcut_round_trip() {
        let tmp = tempfile::TempDir::new().unwrap();
        let target = tmp.path().join("dummy.exe");
        std::fs::write(&target, b"mz").unwrap();
        let lnk = tmp.path().join("links").join("Dummy.lnk");

        super::create_shortcut(&target, &lnk, "Test shortcut").unwrap();
        assert!(lnk.exists());
        super::remove_shortcut(&lnk);
        assert!(!lnk.exists());
    }

    #[test]
    fn run_silent_command_handles_empty_success_and_nonzero_exit() {
        assert!(super::run_silent_command("   ").is_err());
        assert!(super::run_silent_command("cmd /C exit 0").is_ok());
        assert!(super::run_silent_command("cmd /C exit 1").is_err());
    }
}
