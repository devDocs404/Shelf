use super::{
    github::fetch_latest_release,
    installer::{download_file_with_hash, verify_remote_checksum},
    model::{AppSource, InstallKind, ReleaseInfo, TaskProgress, is_update_available},
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliArgs {
    pub cleanup_old: bool,
    pub wait_pid: Option<u32>,
    pub data_dir: Option<PathBuf>,
}

/// Parses launch flags, advancing past option values so paths are not re-read as flags.
pub fn parse_cli_args(args: &[String]) -> CliArgs {
    let mut parsed = CliArgs::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cleanup-old" => parsed.cleanup_old = true,
            "--wait-pid" => {
                if let Some(val) = args.get(i + 1) {
                    parsed.wait_pid = val.parse::<u32>().ok().filter(|&pid| pid > 0);
                    i += 1;
                }
            }
            "--data-dir" => {
                if let Some(val) = args.get(i + 1) {
                    if !val.is_empty() {
                        parsed.data_dir = Some(PathBuf::from(val));
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    parsed
}

/// Builds relaunch arguments forwarding parent PID and any custom `--data-dir`.
pub fn build_relaunch_args(parent_pid: u32, data_dir: Option<&Path>) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--cleanup-old"),
        OsString::from("--wait-pid"),
        OsString::from(parent_pid.to_string()),
    ];
    if let Some(dir) = data_dir {
        args.push(OsString::from("--data-dir"));
        args.push(dir.as_os_str().to_os_string());
    }
    args
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Removes `<current_exe>.old` left behind by a previous self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        cleanup_old_binary_at(&exe, 1, Duration::ZERO);
    }
}

/// Retries removing `<current_exe>.old` while the old process finishes shutting down.
pub fn cleanup_old_binary_with_retry() {
    if let Ok(exe) = std::env::current_exe() {
        cleanup_old_binary_at(&exe, 15, Duration::from_millis(100));
    }
}

pub fn cleanup_old_binary_at(exe: &Path, retries: usize, retry_delay: Duration) -> bool {
    let old = old_backup_path(exe);
    let attempts = retries.max(1);
    for attempt in 0..attempts {
        if !old.exists() {
            return true;
        }
        if fs::remove_file(&old).is_ok() {
            return true;
        }
        if attempt + 1 < attempts && !retry_delay.is_zero() {
            std::thread::sleep(retry_delay);
        }
    }
    !old.exists()
}

fn old_backup_path(exe: &Path) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

fn new_staged_path(exe: &Path) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(".new");
    PathBuf::from(os)
}

/// Default GitHub repository checked for Shelf self-updates when unset in Settings.
pub const DEFAULT_SHELF_SELF_REPO: &str = "devDocs404/Shelf";

/// Resolves the effective self-update repository slug (`configured` or [`DEFAULT_SHELF_SELF_REPO`]).
pub fn effective_self_repo(configured: Option<&str>) -> &str {
    configured
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_SHELF_SELF_REPO)
}

pub(crate) fn shelf_release_source(repo: &str) -> AppSource {
    AppSource::GithubRelease {
        repo: repo.trim().to_string(),
        asset_patterns: vec!["*shelf*windows*x86_64*.exe".into(), "*shelf*.exe".into()],
        exclude_patterns: vec!["*setup*".into(), "*.sha256".into(), "*arm64*".into()],
        checksum_patterns: vec!["*.sha256".into(), "*checksum*".into()],
        executable: Some("shelf.exe".into()),
        install_kind: InstallKind::PortableExe,
        silent_args: None,
    }
}

/// Checks Shelf's configured GitHub repository for a newer version of Shelf itself.
pub fn check_shelf_update(repo: &str, token: Option<&str>) -> Result<Option<ReleaseInfo>, String> {
    let trimmed = repo.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let source = shelf_release_source(trimmed);
    let info = fetch_latest_release(&source, None, token)?.into_info();
    if is_update_available(current_version(), &info.version) && info.selected_asset.is_some() {
        Ok(Some(info))
    } else {
        Ok(None)
    }
}

/// Performs an atomic Windows rename-swap (`current_exe` -> `.old`, `new_exe` -> `current_exe`).
pub fn apply_self_update_from_file(current_exe: &Path, new_exe: &Path) -> Result<PathBuf, String> {
    let backup = old_backup_path(current_exe);
    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }

    fs::rename(current_exe, &backup)
        .map_err(|e| format!("Failed moving running Shelf binary to backup: {e}"))?;

    if let Err(err) = fs::rename(new_exe, current_exe) {
        let _ = fs::rename(&backup, current_exe);
        return Err(format!("Failed activating updated Shelf binary: {err}"));
    }

    Ok(backup)
}

/// Downloads the updated `shelf.exe`, verifies optional SHA-256, swaps it in-place, and spawns it.
pub fn download_and_apply_self_update(
    release: &ReleaseInfo,
    token: Option<&str>,
    data_dir_override: Option<&Path>,
    cancel: Arc<AtomicBool>,
    on_progress: impl Fn(TaskProgress),
) -> Result<(), String> {
    let asset = release
        .selected_asset
        .as_ref()
        .ok_or_else(|| "No standalone shelf.exe asset found in release".to_string())?;

    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;
    let staged = new_staged_path(&current_exe);

    let sha = download_file_with_hash(asset, &staged, token, cancel.as_ref(), &|p| {
        on_progress(TaskProgress {
            phase: p.phase,
            bytes_done: p.bytes_done,
            bytes_total: p.bytes_total,
            message: format!(
                "Updating Shelf ({})",
                super::model::format_bytes(p.bytes_done)
            ),
        });
    })?;

    if let Some(cs) = &release.checksum_asset
        && let Err(err) = verify_remote_checksum(cs, &asset.name, &sha, token)
    {
        let _ = fs::remove_file(&staged);
        return Err(err);
    }

    if let Err(err) = apply_self_update_from_file(&current_exe, &staged) {
        let _ = fs::remove_file(&staged);
        return Err(err);
    }

    Command::new(&current_exe)
        .args(build_relaunch_args(std::process::id(), data_dir_override))
        .spawn()
        .map_err(|e| format!("Updated Shelf binary, but failed to relaunch: {e}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn rename_swap_replaces_binary_and_cleans_up() {
        let tmp = TempDir::new().unwrap();
        let current = tmp.path().join("shelf.exe");
        let new_bin = tmp.path().join("shelf.exe.new");
        fs::write(&current, b"old-shelf").unwrap();
        fs::write(&new_bin, b"new-shelf").unwrap();

        let backup = apply_self_update_from_file(&current, &new_bin).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"new-shelf");
        assert_eq!(fs::read(&backup).unwrap(), b"old-shelf");

        fs::remove_file(&backup).unwrap();
        assert!(!backup.exists());
    }

    #[test]
    fn self_update_rejects_plaintext_http_url() {
        let rel = ReleaseInfo {
            repo: "owner/shelf".into(),
            tag_name: "v9.9.9".into(),
            version: "9.9.9".into(),
            published_at: None,
            release_notes: String::new(),
            html_url: String::new(),
            selected_asset: Some(super::super::model::ReleaseAsset {
                name: "shelf.exe".into(),
                download_url: "http://example.invalid/shelf.exe".into(),
                api_url: None,
                size: 10,
                content_type: None,
                download_count: 0,
            }),
            checksum_asset: None,
            detected_kind: InstallKind::PortableExe,
            total_downloads: 0,
            windows_assets: Vec::new(),
            etag: None,
            checked_at_unix: 0,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        assert!(download_and_apply_self_update(&rel, None, None, cancel, |_| {}).is_err());
        let staged = new_staged_path(&std::env::current_exe().unwrap());
        assert!(!staged.exists());

        let pre_cancelled = Arc::new(AtomicBool::new(true));
        let mut https_rel = rel;
        https_rel.selected_asset.as_mut().unwrap().download_url =
            "https://example.invalid/shelf.exe".into();
        assert!(
            download_and_apply_self_update(&https_rel, None, None, pre_cancelled, |_| {}).is_err()
        );
        assert!(!staged.exists());
    }

    #[test]
    fn relaunch_args_round_trip_and_handle_invalid_wait_pid() {
        let raw_no_dir: Vec<String> = build_relaunch_args(4242, None)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        let parsed = parse_cli_args(&raw_no_dir);
        assert_eq!(
            parsed,
            CliArgs {
                cleanup_old: true,
                wait_pid: Some(4242),
                data_dir: None,
            }
        );

        let custom_dir = Path::new(r"C:\My Shelf Data");
        let raw_with_dir: Vec<String> = build_relaunch_args(9001, Some(custom_dir))
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            parse_cli_args(&raw_with_dir),
            CliArgs {
                cleanup_old: true,
                wait_pid: Some(9001),
                data_dir: Some(custom_dir.to_path_buf()),
            }
        );

        let bad_pid = vec![
            "--wait-pid".to_string(),
            "0".to_string(),
            "--data-dir".to_string(),
            "--cleanup-old".to_string(),
        ];
        assert_eq!(
            parse_cli_args(&bad_pid),
            CliArgs {
                cleanup_old: false,
                wait_pid: None,
                data_dir: Some(PathBuf::from("--cleanup-old")),
            }
        );

        let empty_dir = vec!["--data-dir".to_string(), String::new()];
        assert_eq!(parse_cli_args(&empty_dir), CliArgs::default());
    }

    #[test]
    fn cleanup_old_binary_at_removes_backup_and_handles_missing() {
        let tmp = TempDir::new().unwrap();
        let exe = tmp.path().join("shelf.exe");
        let old = tmp.path().join("shelf.exe.old");
        assert!(cleanup_old_binary_at(&exe, 2, Duration::ZERO));
        fs::write(&old, b"old-binary").unwrap();
        assert!(cleanup_old_binary_at(&exe, 2, Duration::ZERO));
        assert!(!old.exists());
    }

    #[test]
    fn shelf_release_source_matches_real_v020_release_assets() {
        use super::super::{
            github::{select_best_windows_asset, select_checksum_asset},
            model::ReleaseAsset,
        };

        let mk = |name: &str| ReleaseAsset {
            name: name.into(),
            download_url: format!("https://github.com/devDocs404/Shelf/releases/download/v0.2.0/{name}"),
            api_url: None,
            size: 1024,
            content_type: None,
            download_count: 0,
        };
        let assets = vec![
            mk("SHA256SUMS.txt"),
            mk("Shelf-v0.2.0-windows-x86_64-setup.exe"),
            mk("Shelf-v0.2.0-windows-x86_64-setup.exe.sha256"),
            mk("Shelf-windows-x86_64.exe"),
            mk("Shelf-windows-x86_64.exe.sha256"),
        ];
        let source = shelf_release_source(effective_self_repo(None));
        let (selected, kind) = select_best_windows_asset(&assets, &source, "x86_64");
        let selected = selected.expect("should match standalone Shelf exe");
        assert_eq!(selected.name, "Shelf-windows-x86_64.exe");
        assert_eq!(kind, InstallKind::PortableExe);

        let checksum = select_checksum_asset(&assets, &selected, &source)
            .expect("should match standalone checksum");
        assert_eq!(checksum.name, "Shelf-windows-x86_64.exe.sha256");
        assert_eq!(effective_self_repo(Some("  ")), DEFAULT_SHELF_SELF_REPO);
        assert_eq!(effective_self_repo(Some("custom/repo")), "custom/repo");
    }
}
