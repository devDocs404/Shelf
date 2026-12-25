use super::{
    github::{fetch_latest_release, host_arch},
    installer::{download_file_with_hash, verify_remote_checksum},
    model::{AppSource, InstallKind, ReleaseInfo, TargetOs, TaskProgress, is_update_available},
};
use std::{
    collections::BTreeMap,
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
        let removed = if old.is_dir() {
            fs::remove_dir_all(&old)
        } else {
            fs::remove_file(&old)
        };
        if removed.is_ok() {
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

pub(crate) fn shelf_release_source_for(
    repo: &str,
    os: TargetOs,
    arch: &str,
    is_appimage: bool,
) -> AppSource {
    let (asset_patterns, exclude_patterns, executable, install_kind) = match os {
        TargetOs::Windows => (
            vec![format!("*shelf*windows*{arch}*.exe"), "*shelf*.exe".into()],
            vec!["*setup*".into(), "*.sha256".into(), "*arm64*".into()],
            Some("shelf.exe".into()),
            InstallKind::PortableExe,
        ),
        TargetOs::Macos => (
            vec![
                "*shelf*macos*universal*.tar.gz".into(),
                format!("*shelf*macos*{arch}*.tar.gz"),
            ],
            vec!["*.sha256".into(), "*.dmg".into()],
            Some("Shelf.app".into()),
            InstallKind::MacosAppZip,
        ),
        TargetOs::Linux if is_appimage => (
            vec![
                format!("*shelf*linux*{arch}*.appimage"),
                "*shelf*linux*.appimage".into(),
            ],
            vec!["*.sha256".into()],
            Some("Shelf.AppImage".into()),
            InstallKind::LinuxAppImage,
        ),
        TargetOs::Linux => (
            vec![
                format!("*shelf*linux*{arch}*.tar.gz"),
                "*shelf*linux*.tar.gz".into(),
            ],
            vec!["*.sha256".into(), "*.deb".into(), "*.rpm".into()],
            Some("shelf".into()),
            InstallKind::LinuxTarball,
        ),
    };

    AppSource::GithubRelease {
        repo: repo.trim().to_string(),
        asset_patterns,
        exclude_patterns,
        checksum_patterns: vec!["*.sha256".into(), "*checksum*".into()],
        executable,
        install_kind,
        silent_args: None,
        platforms: BTreeMap::new(),
    }
}

pub(crate) fn shelf_release_source(repo: &str) -> AppSource {
    let is_appimage = std::env::var_os("APPIMAGE").is_some_and(|v| !v.is_empty());
    shelf_release_source_for(repo, TargetOs::current(), host_arch(), is_appimage)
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

/// Downloads the updated Shelf binary/bundle, verifies optional SHA-256, swaps it in-place, and relaunches it.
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
        .ok_or_else(|| "No compatible Shelf update asset found in release".to_string())?;

    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;

    #[cfg(target_os = "macos")]
    if let Some(bundle_path) = crate::platform::macos::resolve_app_bundle(&current_exe) {
        return download_and_apply_macos_bundle_update(
            &bundle_path,
            asset,
            release.checksum_asset.as_ref(),
            token,
            data_dir_override,
            cancel,
            on_progress,
        );
    }

    #[cfg(target_os = "linux")]
    let target_path = if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty())
    {
        PathBuf::from(appimage)
    } else {
        current_exe.clone()
    };
    #[cfg(not(target_os = "linux"))]
    let target_path = current_exe.clone();

    #[cfg(unix)]
    if let Some(parent) = target_path.parent()
        && !crate::platform::is_path_writable(parent)
    {
        return Err(
            "Shelf is installed in a read-only system directory. Update via your package manager or GitHub Releases.".into(),
        );
    }

    let staged = new_staged_path(&target_path);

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

    // Extract standalone Linux binary if the release asset is a tarball.
    #[cfg(target_os = "linux")]
    let final_staged = if asset.name.to_ascii_lowercase().ends_with(".tar.gz") {
        let extract_dir =
            target_path.with_file_name(format!(".shelf-update-{}", super::model::unix_now()));
        if let Err(err) = super::installer::extract_tar_safe(&staged, &extract_dir) {
            let _ = fs::remove_file(&staged);
            let _ = fs::remove_dir_all(&extract_dir);
            return Err(err);
        }
        let _ = fs::remove_file(&staged);
        let rel = match super::installer::find_main_executable(&extract_dir, Some("shelf")) {
            Ok(r) => r,
            Err(err) => {
                let _ = fs::remove_dir_all(&extract_dir);
                return Err(err);
            }
        };
        let bin_src = extract_dir.join(rel);
        let bin_staged = new_staged_path(&target_path);
        if let Err(err) = fs::rename(&bin_src, &bin_staged) {
            let _ = fs::remove_dir_all(&extract_dir);
            return Err(format!("Failed preparing updated binary: {err}"));
        }
        let _ = fs::remove_dir_all(&extract_dir);
        bin_staged
    } else {
        staged
    };
    #[cfg(not(target_os = "linux"))]
    let final_staged = staged;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&final_staged) {
            let mut perms = meta.permissions();
            perms.set_mode(perms.mode() | 0o755);
            let _ = fs::set_permissions(&final_staged, perms);
        }
    }

    if let Err(err) = apply_self_update_from_file(&target_path, &final_staged) {
        let _ = fs::remove_file(&final_staged);
        return Err(err);
    }

    Command::new(&target_path)
        .args(build_relaunch_args(std::process::id(), data_dir_override))
        .spawn()
        .map_err(|e| format!("Updated Shelf binary, but failed to relaunch: {e}"))?;

    Ok(())
}

#[cfg(target_os = "macos")]
fn download_and_apply_macos_bundle_update(
    bundle_path: &Path,
    asset: &super::model::ReleaseAsset,
    checksum_asset: Option<&super::model::ReleaseAsset>,
    token: Option<&str>,
    data_dir_override: Option<&Path>,
    cancel: Arc<AtomicBool>,
    on_progress: impl Fn(TaskProgress),
) -> Result<(), String> {
    let parent = bundle_path
        .parent()
        .ok_or_else(|| "Invalid Shelf.app bundle path".to_string())?;
    if !crate::platform::is_path_writable(parent) {
        return Err(
            "Shelf.app is in a read-only folder. Move it to /Applications or ~/Applications to self-update.".into(),
        );
    }

    let stage_root = parent.join(format!(".shelf-update-{}", super::model::unix_now()));
    fs::create_dir_all(&stage_root)
        .map_err(|e| format!("Failed creating macOS update staging dir: {e}"))?;

    let result = (|| {
        let archive = stage_root.join(&asset.name);
        let sha = download_file_with_hash(asset, &archive, token, cancel.as_ref(), &|p| {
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
        if let Some(cs) = checksum_asset {
            verify_remote_checksum(cs, &asset.name, &sha, token)?;
        }
        let extract_dir = stage_root.join("extract");
        super::installer::extract_tar_safe(&archive, &extract_dir)?;
        let rel_bundle = super::installer::find_main_executable(&extract_dir, Some("Shelf.app"))?;
        let new_bundle = extract_dir.join(rel_bundle);
        apply_self_update_from_file(bundle_path, &new_bundle)?;

        let mut args = vec![
            OsString::from("-n"),
            bundle_path.as_os_str().to_os_string(),
            OsString::from("--args"),
        ];
        args.extend(build_relaunch_args(std::process::id(), data_dir_override));
        Command::new("open")
            .args(args)
            .spawn()
            .map_err(|e| format!("Updated Shelf.app, but failed to relaunch: {e}"))?;
        Ok(())
    })();

    let _ = fs::remove_dir_all(&stage_root);
    result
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
            platform_assets: Vec::new(),
            detected_oses: Vec::new(),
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
            download_url: format!(
                "https://github.com/devDocs404/Shelf/releases/download/v0.2.0/{name}"
            ),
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
        let source = shelf_release_source_for(
            effective_self_repo(None),
            TargetOs::Windows,
            "x86_64",
            false,
        );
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

    #[test]
    fn shelf_release_source_matches_macos_and_linux_assets() {
        use super::super::{github::select_best_asset, model::ReleaseAsset};

        let mk = |name: &str| ReleaseAsset {
            name: name.into(),
            download_url: format!(
                "https://github.com/devDocs404/Shelf/releases/download/v0.3.0/{name}"
            ),
            api_url: None,
            size: 1024,
            content_type: None,
            download_count: 0,
        };
        let assets = vec![
            mk("Shelf-v0.3.0-macos-universal.dmg"),
            mk("Shelf-macos-universal.tar.gz"),
            mk("Shelf-v0.3.0-linux-x86_64.AppImage"),
            mk("Shelf-linux-x86_64.tar.gz"),
            mk("Shelf-v0.3.0-linux-x86_64.deb"),
        ];

        let mac_src =
            shelf_release_source_for("devDocs404/Shelf", TargetOs::Macos, "aarch64", false);
        let (mac_sel, mac_kind) = select_best_asset(&assets, &mac_src, TargetOs::Macos, "aarch64");
        assert_eq!(mac_sel.unwrap().name, "Shelf-macos-universal.tar.gz");
        assert_eq!(mac_kind, InstallKind::MacosAppZip);

        let lin_appimage =
            shelf_release_source_for("devDocs404/Shelf", TargetOs::Linux, "x86_64", true);
        let (ai_sel, ai_kind) =
            select_best_asset(&assets, &lin_appimage, TargetOs::Linux, "x86_64");
        assert_eq!(ai_sel.unwrap().name, "Shelf-v0.3.0-linux-x86_64.AppImage");
        assert_eq!(ai_kind, InstallKind::LinuxAppImage);

        let lin_tar =
            shelf_release_source_for("devDocs404/Shelf", TargetOs::Linux, "x86_64", false);
        let (tar_sel, tar_kind) = select_best_asset(&assets, &lin_tar, TargetOs::Linux, "x86_64");
        assert_eq!(tar_sel.unwrap().name, "Shelf-linux-x86_64.tar.gz");
        assert_eq!(tar_kind, InstallKind::LinuxTarball);
    }
}
