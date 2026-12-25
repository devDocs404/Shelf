use super::{
    app_files::keep_saved_files,
    github::{api_agent, download_agent, parse_expected_sha256},
    model::{
        AppSource, CatalogApp, InstallKind, InstalledApp, ReleaseAsset, ReleaseInfo, ShelfConfig,
        TaskPhase, TaskProgress, sanitize_path_label, unix_now, validate_app_id, validate_filename,
        validate_silent_arg,
    },
    storage::StoragePaths,
};
use crate::platform;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fmt::Write as _,
    fs,
    io::{BufReader, BufWriter, Read, Write},
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Archives are read and written in pieces this big. Every write is a system call that virus
/// scanners look at, so the default of 8 KB makes unpacking large apps slow.
const ARCHIVE_BUFFER: usize = 256 * 1024;
const MAX_ZIP_ENTRIES: usize = 10_000;
const CLOSE_TO_UPDATE: &str = "Please close it before updating.";
const CLOSE_TO_UNINSTALL: &str = "Close it and try uninstalling again.";
const MAX_ZIP_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Downloads, verifies, installs (or updates) an app, returning the persistent `InstalledApp`.
pub fn install_or_update_app(
    paths: &StoragePaths,
    config: &ShelfConfig,
    app: &CatalogApp,
    release: &ReleaseInfo,
    existing: Option<&InstalledApp>,
    cancel: Arc<AtomicBool>,
    on_progress: impl Fn(TaskProgress),
) -> Result<InstalledApp, String> {
    paths.ensure_dirs()?;

    let app_id = validate_app_id(&app.id)?;
    let asset = release
        .selected_asset
        .as_ref()
        .ok_or_else(|| format!("No compatible Windows release asset found for {}", app.name))?;
    let asset_name = validate_filename(&asset.name)?;
    if release.detected_kind.is_portable() {
        // Said before the download, not after it.
        ensure_closed(&paths.apps_dir.join(app_id), existing, &app.name)?;
    }

    let stage_root = paths.staging_dir.join(format!("{app_id}-{}", unix_now()));
    fs::create_dir_all(&stage_root).map_err(|e| format!("Failed creating staging dir: {e}"))?;

    let result = (|| {
        let artifact_path = stage_root.join(asset_name);
        let computed_sha = download_file_with_hash(
            asset,
            &artifact_path,
            config.github_token.as_deref(),
            &cancel,
            &on_progress,
        )?;

        if cancel.load(Ordering::Relaxed) {
            return Err("Operation cancelled".into());
        }

        if let Some(cs_asset) = &release.checksum_asset {
            on_progress(TaskProgress {
                phase: TaskPhase::Verifying,
                bytes_done: 0,
                bytes_total: None,
                message: format!("Verifying {}", cs_asset.name),
            });
            verify_remote_checksum(
                cs_asset,
                &asset.name,
                &computed_sha,
                config.github_token.as_deref(),
            )?;
        }

        install_staged_artifact(
            paths,
            config,
            app,
            release,
            &artifact_path,
            &computed_sha,
            existing,
            &stage_root,
            &on_progress,
        )
    })();

    let _ = fs::remove_dir_all(&stage_root);
    result
}

#[allow(clippy::too_many_arguments)]
pub fn install_staged_artifact(
    paths: &StoragePaths,
    config: &ShelfConfig,
    app: &CatalogApp,
    release: &ReleaseInfo,
    artifact_path: &Path,
    computed_sha: &str,
    existing: Option<&InstalledApp>,
    stage_root: &Path,
    on_progress: impl Fn(TaskProgress),
) -> Result<InstalledApp, String> {
    let app_id = validate_app_id(&app.id)?;
    let resolved_cfg = app
        .source
        .resolve_for_os(super::model::TargetOs::current(), !app.user_added);
    let (executable, silent_args) = match resolved_cfg {
        Some(cfg) => (cfg.executable, cfg.silent_args),
        None => match &app.source {
            AppSource::GithubRelease {
                executable,
                silent_args,
                ..
            } => (executable.clone(), silent_args.clone()),
        },
    };

    let kind = release.detected_kind;
    let payload_dir = stage_root.join("payload");
    fs::create_dir_all(&payload_dir).map_err(|e| format!("Failed creating payload dir: {e}"))?;

    let mut installed = match kind {
        InstallKind::PortableExe => {
            on_progress(TaskProgress {
                phase: TaskPhase::Installing,
                bytes_done: 0,
                bytes_total: None,
                message: format!("Installing {}", app.name),
            });
            let exe_name = executable
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    artifact_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("app.exe")
                        .to_string()
                });
            let exe_name = validate_filename(&exe_name)?;
            let staged_exe = payload_dir.join(exe_name);
            fs::copy(artifact_path, &staged_exe)
                .map_err(|e| format!("Failed staging executable: {e}"))?;

            let target_dir = paths.apps_dir.join(app_id);
            ensure_closed(&target_dir, existing, &app.name)?;
            keep_saved_files(&payload_dir, &target_dir, existing)?;
            atomic_swap_dir(&payload_dir, &target_dir, &app.name)?;

            InstalledApp {
                id: app_id.to_string(),
                version: release.version.clone(),
                install_kind: InstallKind::PortableExe,
                install_dir: target_dir.clone(),
                executable_path: target_dir.join(exe_name),
                uninstall_command: None,
                sha256: Some(computed_sha.to_string()),
                shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
                installed_at_unix: unix_now(),
                name: Some(app.name.clone()),
                author: Some(app.author.clone()),
                repo: Some(app.source.repo().to_string()),
                was_community: !app.user_added,
            }
        }
        InstallKind::PortableBinary | InstallKind::LinuxAppImage => {
            on_progress(TaskProgress {
                phase: TaskPhase::Installing,
                bytes_done: 0,
                bytes_total: None,
                message: format!("Installing {}", app.name),
            });
            let fallback_name = artifact_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("app")
                .to_string();
            let exe_name = executable
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(fallback_name);
            let exe_name = validate_filename(&exe_name)?;
            let staged_exe = payload_dir.join(exe_name);
            fs::copy(artifact_path, &staged_exe)
                .map_err(|e| format!("Failed staging executable: {e}"))?;
            set_unix_executable(&staged_exe)?;

            let target_dir = paths.apps_dir.join(app_id);
            ensure_closed(&target_dir, existing, &app.name)?;
            keep_saved_files(&payload_dir, &target_dir, existing)?;
            atomic_swap_dir(&payload_dir, &target_dir, &app.name)?;

            InstalledApp {
                id: app_id.to_string(),
                version: release.version.clone(),
                install_kind: kind,
                install_dir: target_dir.clone(),
                executable_path: target_dir.join(exe_name),
                uninstall_command: None,
                sha256: Some(computed_sha.to_string()),
                shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
                installed_at_unix: unix_now(),
                name: Some(app.name.clone()),
                author: Some(app.author.clone()),
                repo: Some(app.source.repo().to_string()),
                was_community: !app.user_added,
            }
        }
        InstallKind::PortableZip => {
            on_progress(TaskProgress {
                phase: TaskPhase::Extracting,
                bytes_done: 0,
                bytes_total: None,
                message: format!("Extracting {}", app.name),
            });
            let extract_dir = stage_root.join("extract");
            extract_zip_safe(artifact_path, &extract_dir)?;

            let unwrapped = unwrap_single_root_dir(&extract_dir)?;
            move_dir_contents(&unwrapped, &payload_dir)?;

            let rel_exe = find_main_executable(&payload_dir, executable.as_deref())?;
            on_progress(TaskProgress {
                phase: TaskPhase::Installing,
                bytes_done: 0,
                bytes_total: None,
                message: format!("Activating {}", app.name),
            });

            let target_dir = paths.apps_dir.join(app_id);
            ensure_closed(&target_dir, existing, &app.name)?;
            keep_saved_files(&payload_dir, &target_dir, existing)?;
            atomic_swap_dir(&payload_dir, &target_dir, &app.name)?;

            InstalledApp {
                id: app_id.to_string(),
                version: release.version.clone(),
                install_kind: InstallKind::PortableZip,
                install_dir: target_dir.clone(),
                executable_path: target_dir.join(rel_exe),
                uninstall_command: None,
                sha256: Some(computed_sha.to_string()),
                shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
                installed_at_unix: unix_now(),
                name: Some(app.name.clone()),
                author: Some(app.author.clone()),
                repo: Some(app.source.repo().to_string()),
                was_community: !app.user_added,
            }
        }
        InstallKind::LinuxTarball | InstallKind::MacosAppZip => {
            on_progress(TaskProgress {
                phase: TaskPhase::Extracting,
                bytes_done: 0,
                bytes_total: None,
                message: format!("Extracting {}", app.name),
            });
            let extract_dir = stage_root.join("extract");
            let lower_name = artifact_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if lower_name.ends_with(".zip") {
                extract_zip_safe_with_limits(
                    artifact_path,
                    &extract_dir,
                    MAX_ZIP_ENTRIES,
                    MAX_ZIP_TOTAL_BYTES,
                    true,
                )?;
            } else {
                extract_tar_safe(artifact_path, &extract_dir)?;
            }

            let unwrapped = unwrap_single_root_dir(&extract_dir)?;
            // Preserve a single root `.app` bundle directory intact instead of flattening its Contents/.
            let is_app_bundle = unwrapped
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("app"));
            if is_app_bundle {
                let bundle_name = unwrapped
                    .file_name()
                    .ok_or_else(|| "Invalid .app bundle name".to_string())?;
                fs::rename(&unwrapped, payload_dir.join(bundle_name))
                    .map_err(|e| format!("Failed staging app bundle: {e}"))?;
            } else {
                move_dir_contents(&unwrapped, &payload_dir)?;
            }

            let rel_exe = find_main_executable(&payload_dir, executable.as_deref())?;
            let staged_exe = payload_dir.join(&rel_exe);
            if staged_exe.is_file() {
                set_unix_executable(&staged_exe)?;
            }
            on_progress(TaskProgress {
                phase: TaskPhase::Installing,
                bytes_done: 0,
                bytes_total: None,
                message: format!("Activating {}", app.name),
            });

            let target_dir = paths.apps_dir.join(app_id);
            // A signed macOS bundle must stay exactly as it came.
            if !is_app_bundle {
                ensure_closed(&target_dir, existing, &app.name)?;
                keep_saved_files(&payload_dir, &target_dir, existing)?;
            }
            atomic_swap_dir(&payload_dir, &target_dir, &app.name)?;

            InstalledApp {
                id: app_id.to_string(),
                version: release.version.clone(),
                install_kind: kind,
                install_dir: target_dir.clone(),
                executable_path: target_dir.join(rel_exe),
                uninstall_command: None,
                sha256: Some(computed_sha.to_string()),
                shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
                installed_at_unix: unix_now(),
                name: Some(app.name.clone()),
                author: Some(app.author.clone()),
                repo: Some(app.source.repo().to_string()),
                was_community: !app.user_added,
            }
        }
        InstallKind::MacosDmg => install_macos_dmg(
            paths,
            app,
            release,
            artifact_path,
            &payload_dir,
            executable.as_deref(),
            computed_sha,
            existing,
            &on_progress,
        )?,
        InstallKind::MacosPkg => install_macos_pkg(
            app,
            release,
            artifact_path,
            executable.as_deref(),
            computed_sha,
            existing,
            &on_progress,
        )?,
        InstallKind::LinuxDeb | InstallKind::LinuxRpm => install_linux_package(
            app,
            release,
            artifact_path,
            kind,
            executable.as_deref(),
            computed_sha,
            existing,
            &on_progress,
        )?,
        InstallKind::NsisInstaller | InstallKind::MsiInstaller | InstallKind::Auto => {
            on_progress(TaskProgress {
                phase: TaskPhase::Installing,
                bytes_done: 0,
                bytes_total: None,
                message: format!("Running installer for {}", app.name),
            });
            run_native_installer(
                app,
                release,
                artifact_path,
                kind,
                silent_args.as_deref(),
                executable.as_deref(),
                computed_sha,
                existing,
            )?
        }
    };

    if kind.is_portable() && config.create_start_menu_shortcuts {
        ensure_start_menu_shortcut(paths, app, &mut installed);
    }

    Ok(installed)
}

fn ensure_start_menu_shortcut(
    paths: &StoragePaths,
    app: &CatalogApp,
    installed: &mut InstalledApp,
) {
    if let Some(shortcut_path) = platform::app_menu_shortcut_path(&app.id, &app.name) {
        let icon_path = paths.icons_dir.join(format!("{}.png", app.id));
        let icon_opt = icon_path.exists().then_some(icon_path.as_path());
        if platform::create_app_shortcut(
            &installed.executable_path,
            &shortcut_path,
            &app.name,
            &app.tagline,
            icon_opt,
            &app.category,
        )
        .is_ok()
            && !installed.shortcuts.contains(&shortcut_path)
        {
            installed.shortcuts.push(shortcut_path);
        }
    }
}

fn set_unix_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::metadata(path)
            .map_err(|e| format!("Failed reading permissions for {}: {e}", path.display()))?;
        let mut perms = meta.permissions();
        perms.set_mode(perms.mode() | 0o755);
        fs::set_permissions(path, perms)
            .map_err(|e| format!("Failed setting executable bit on {}: {e}", path.display()))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[cfg(target_os = "macos")]
fn install_macos_dmg(
    paths: &StoragePaths,
    app: &CatalogApp,
    release: &ReleaseInfo,
    artifact_path: &Path,
    payload_dir: &Path,
    executable: Option<&str>,
    computed_sha: &str,
    existing: Option<&InstalledApp>,
    on_progress: &impl Fn(TaskProgress),
) -> Result<InstalledApp, String> {
    on_progress(TaskProgress {
        phase: TaskPhase::Extracting,
        bytes_done: 0,
        bytes_total: None,
        message: format!("Mounting {} image", app.name),
    });
    let mount = platform::macos::mount_dmg(artifact_path)?;
    let mut app_bundle: Option<PathBuf> = None;
    for entry in fs::read_dir(mount.path())
        .map_err(|e| format!("Failed reading mounted DMG: {e}"))?
        .flatten()
    {
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("app"))
        {
            app_bundle = Some(p);
            break;
        }
    }
    let src_bundle = app_bundle
        .ok_or_else(|| format!("No .app bundle found inside {}", artifact_path.display()))?;
    let bundle_name = src_bundle
        .file_name()
        .ok_or_else(|| "Invalid .app bundle name".to_string())?;
    let dst_bundle = payload_dir.join(bundle_name);
    copy_dir_preserving_symlinks(&src_bundle, &dst_bundle)?;
    drop(mount);

    let target_dir = paths.apps_dir.join(validate_app_id(&app.id)?);
    on_progress(TaskProgress {
        phase: TaskPhase::Installing,
        bytes_done: 0,
        bytes_total: None,
        message: format!("Activating {}", app.name),
    });
    atomic_swap_dir(payload_dir, &target_dir, &app.name)?;

    let final_exe = executable
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|_| {
            let cand = target_dir.join(bundle_name);
            cand.exists().then_some(cand)
        })
        .unwrap_or_else(|| target_dir.join(bundle_name));

    Ok(InstalledApp {
        id: app.id.clone(),
        version: release.version.clone(),
        install_kind: InstallKind::MacosDmg,
        install_dir: target_dir,
        executable_path: final_exe,
        uninstall_command: None,
        sha256: Some(computed_sha.to_string()),
        shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
        installed_at_unix: unix_now(),
        name: Some(app.name.clone()),
        author: Some(app.author.clone()),
        repo: Some(app.source.repo().to_string()),
        was_community: !app.user_added,
    })
}

#[cfg(target_os = "macos")]
fn copy_dir_preserving_symlinks(src: &Path, dst: &Path) -> Result<(), String> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;
    let src_meta = fs::symlink_metadata(src).map_err(|e| e.to_string())?;
    let _ = fs::set_permissions(
        dst,
        fs::Permissions::from_mode(src_meta.permissions().mode()),
    );
    for entry in fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let s = entry.path();
        let d = dst.join(entry.file_name());
        let meta = fs::symlink_metadata(&s).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            let target = fs::read_link(&s).map_err(|e| e.to_string())?;
            symlink(&target, &d)
                .map_err(|e| format!("Failed copying symlink {}: {e}", d.display()))?;
        } else if meta.is_dir() {
            copy_dir_preserving_symlinks(&s, &d)?;
        } else {
            fs::copy(&s, &d).map_err(|e| format!("Failed copying {}: {e}", s.display()))?;
            let _ = fs::set_permissions(&d, fs::Permissions::from_mode(meta.permissions().mode()));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[cfg(not(target_os = "macos"))]
fn install_macos_dmg(
    _paths: &StoragePaths,
    _app: &CatalogApp,
    _release: &ReleaseInfo,
    _artifact_path: &Path,
    _payload_dir: &Path,
    _executable: Option<&str>,
    _computed_sha: &str,
    _existing: Option<&InstalledApp>,
    _on_progress: &impl Fn(TaskProgress),
) -> Result<InstalledApp, String> {
    Err("macOS .dmg installers are only supported on macOS".into())
}

#[allow(clippy::too_many_arguments)]
#[cfg(target_os = "macos")]
fn install_macos_pkg(
    app: &CatalogApp,
    release: &ReleaseInfo,
    artifact_path: &Path,
    executable: Option<&str>,
    computed_sha: &str,
    existing: Option<&InstalledApp>,
    on_progress: &impl Fn(TaskProgress),
) -> Result<InstalledApp, String> {
    on_progress(TaskProgress {
        phase: TaskPhase::Installing,
        bytes_done: 0,
        bytes_total: None,
        message: format!("Installing {}", app.name),
    });
    let output = Command::new("installer")
        .args(["-pkg"])
        .arg(artifact_path)
        .args(["-target", "CurrentUserHomeDirectory"])
        .output()
        .map_err(|e| format!("Failed launching macOS installer: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "macOS package installer failed (may require administrator rights): {}",
            stderr.trim()
        ));
    }
    let home_apps = directories::UserDirs::new()
        .map(|u| u.home_dir().join("Applications"))
        .unwrap_or_else(|| PathBuf::from("/Applications"));
    let exe_name = executable
        .and_then(|s| validate_filename(s).ok())
        .unwrap_or("app");
    let install_dir = existing
        .map(|e| e.install_dir.clone())
        .unwrap_or_else(|| home_apps.clone());
    let executable_path = existing
        .map(|e| e.executable_path.clone())
        .unwrap_or_else(|| install_dir.join(exe_name));
    Ok(InstalledApp {
        id: app.id.clone(),
        version: release.version.clone(),
        install_kind: InstallKind::MacosPkg,
        install_dir,
        executable_path,
        uninstall_command: existing.and_then(|e| e.uninstall_command.clone()),
        sha256: Some(computed_sha.to_string()),
        shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
        installed_at_unix: unix_now(),
        name: Some(app.name.clone()),
        author: Some(app.author.clone()),
        repo: Some(app.source.repo().to_string()),
        was_community: !app.user_added,
    })
}

#[allow(clippy::too_many_arguments)]
#[cfg(not(target_os = "macos"))]
fn install_macos_pkg(
    _app: &CatalogApp,
    _release: &ReleaseInfo,
    _artifact_path: &Path,
    _executable: Option<&str>,
    _computed_sha: &str,
    _existing: Option<&InstalledApp>,
    _on_progress: &impl Fn(TaskProgress),
) -> Result<InstalledApp, String> {
    Err("macOS .pkg installers are only supported on macOS".into())
}

#[allow(clippy::too_many_arguments)]
#[cfg(target_os = "linux")]
fn install_linux_package(
    app: &CatalogApp,
    release: &ReleaseInfo,
    artifact_path: &Path,
    kind: InstallKind,
    executable: Option<&str>,
    computed_sha: &str,
    existing: Option<&InstalledApp>,
    on_progress: &impl Fn(TaskProgress),
) -> Result<InstalledApp, String> {
    on_progress(TaskProgress {
        phase: TaskPhase::Installing,
        bytes_done: 0,
        bytes_total: None,
        message: format!("Installing {}", app.name),
    });
    let path_str = artifact_path
        .to_str()
        .ok_or_else(|| "Package path must be valid UTF-8".to_string())?;
    let (pkg_name, uninstall_cmd) = if kind == InstallKind::LinuxDeb {
        let out = Command::new("dpkg-deb")
            .args(["-f", path_str, "Package"])
            .output()
            .map_err(|e| format!("Failed inspecting .deb package: {e}"))?;
        let pkg = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if pkg.is_empty()
            || !pkg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_'))
        {
            return Err("Could not determine valid Debian package name".into());
        }
        platform::linux::run_privileged(&["apt-get", "install", "-y", path_str])?;
        (pkg.clone(), format!("apt-get remove -y {pkg}"))
    } else {
        let out = Command::new("rpm")
            .args(["-qp", "--qf", "%{NAME}", path_str])
            .output()
            .map_err(|e| format!("Failed inspecting .rpm package: {e}"))?;
        let pkg = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if pkg.is_empty()
            || !pkg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_'))
        {
            return Err("Could not determine valid RPM package name".into());
        }
        platform::linux::run_privileged(&["dnf", "install", "-y", path_str])?;
        (pkg.clone(), format!("dnf remove -y {pkg}"))
    };

    let exe_name = executable
        .and_then(|s| validate_filename(s).ok())
        .unwrap_or(&pkg_name);
    let exe_path = PathBuf::from("/usr/bin").join(exe_name);
    Ok(InstalledApp {
        id: app.id.clone(),
        version: release.version.clone(),
        install_kind: kind,
        install_dir: PathBuf::from("/usr/bin"),
        executable_path: exe_path,
        uninstall_command: Some(uninstall_cmd),
        sha256: Some(computed_sha.to_string()),
        shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
        installed_at_unix: unix_now(),
        name: Some(app.name.clone()),
        author: Some(app.author.clone()),
        repo: Some(app.source.repo().to_string()),
        was_community: !app.user_added,
    })
}

#[allow(clippy::too_many_arguments)]
#[cfg(not(target_os = "linux"))]
fn install_linux_package(
    _app: &CatalogApp,
    _release: &ReleaseInfo,
    _artifact_path: &Path,
    _kind: InstallKind,
    _executable: Option<&str>,
    _computed_sha: &str,
    _existing: Option<&InstalledApp>,
    _on_progress: &impl Fn(TaskProgress),
) -> Result<InstalledApp, String> {
    Err("Linux .deb/.rpm packages are only supported on Linux".into())
}

pub(crate) fn build_native_installer_args(
    artifact_path: &Path,
    kind: InstallKind,
    silent_args: Option<&[String]>,
) -> Result<(OsString, Vec<OsString>), String> {
    if let Some(extra) = silent_args {
        for arg in extra {
            validate_silent_arg(arg)?;
        }
    }

    let is_msi = kind == InstallKind::MsiInstaller
        || artifact_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("msi"));

    if is_msi {
        let mut args = vec![
            OsString::from("/i"),
            artifact_path.as_os_str().to_os_string(),
            OsString::from("/qn"),
            OsString::from("/norestart"),
        ];
        if let Some(extra) = silent_args {
            args.extend(extra.iter().map(OsString::from));
        }
        return Ok((OsString::from("msiexec.exe"), args));
    }

    let args = if let Some(extra) = silent_args {
        extra.iter().map(OsString::from).collect()
    } else {
        vec![OsString::from("/S")]
    };
    Ok((artifact_path.as_os_str().to_os_string(), args))
}

#[allow(clippy::too_many_arguments)]
fn run_native_installer(
    app: &CatalogApp,
    release: &ReleaseInfo,
    artifact_path: &Path,
    kind: InstallKind,
    silent_args: Option<&[String]>,
    expected_exe: Option<&str>,
    computed_sha: &str,
    existing: Option<&InstalledApp>,
) -> Result<InstalledApp, String> {
    let (program, args) = build_native_installer_args(artifact_path, kind, silent_args)?;

    let before = platform::snapshot_uninstall_registry();

    let mut cmd = Command::new(program);
    cmd.args(args);

    #[cfg(windows)]
    cmd.creation_flags(platform::CREATE_NO_WINDOW);

    let status = cmd
        .status()
        .map_err(|e| format!("Failed launching installer for {}: {e}", app.name))?;
    if !status.success() {
        return Err(format!(
            "Installer for {} exited with code {}",
            app.name,
            status.code().unwrap_or(-1)
        ));
    }

    let after = platform::snapshot_uninstall_registry();
    let entry = select_uninstall_entry(&before, &after, &app.name, expected_exe);

    let exe_name = expected_exe
        .and_then(|s| validate_filename(s).ok())
        .unwrap_or("app.exe");
    let mut install_dir = existing
        .map(|e| e.install_dir.clone())
        .unwrap_or_else(|| default_programs_dir(&app.name));
    let mut executable_path = existing
        .map(|e| e.executable_path.clone())
        .unwrap_or_else(|| install_dir.join(exe_name));
    let mut uninstall_command = existing.and_then(|e| e.uninstall_command.clone());

    if let Some(reg) = entry {
        if let Some(loc) = reg.install_location.filter(|p| p.exists()) {
            install_dir = loc;
        }
        if let Some(icon_exe) = reg.display_icon.filter(|p| is_usable_display_icon(p)) {
            executable_path = icon_exe.clone();
            if let Some(parent) = icon_exe.parent() {
                install_dir = parent.to_path_buf();
            }
        } else if install_dir.exists()
            && let Ok(found) = find_main_executable(&install_dir, expected_exe)
        {
            executable_path = install_dir.join(found);
        }

        uninstall_command = reg
            .quiet_uninstall_string
            .or(reg.uninstall_string)
            .or(uninstall_command);
    } else if install_dir.exists()
        && let Ok(found) = find_main_executable(&install_dir, expected_exe)
    {
        executable_path = install_dir.join(found);
    }

    Ok(InstalledApp {
        id: app.id.clone(),
        version: release.version.clone(),
        install_kind: kind,
        install_dir,
        executable_path,
        uninstall_command,
        sha256: Some(computed_sha.to_string()),
        shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
        installed_at_unix: unix_now(),
        name: Some(app.name.clone()),
        author: Some(app.author.clone()),
        repo: Some(app.source.repo().to_string()),
        was_community: !app.user_added,
    })
}

fn old_dir_path(dir: &Path) -> PathBuf {
    let mut os = dir.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

/// Refuses while any file of an app is in use. Windows lets the folder of a running program be
/// renamed but not emptied, so without this check an app would lose only some of its files.
fn ensure_not_running(dir: &Path, app_name: &str, retry: &str) -> Result<(), String> {
    if has_file_in_use(dir) {
        return Err(format!("{app_name} appears to be running. {retry}"));
    }
    Ok(())
}

/// The same before an update, also where the app was before the apps folder was changed in
/// Settings, since its saved files are taken from there.
fn ensure_closed(
    target_dir: &Path,
    existing: Option<&InstalledApp>,
    app_name: &str,
) -> Result<(), String> {
    if let Some(app) = existing
        && app.install_kind.is_portable()
        && app.install_dir != target_dir
    {
        ensure_not_running(&app.install_dir, app_name, CLOSE_TO_UPDATE)?;
    }
    ensure_not_running(target_dir, app_name, CLOSE_TO_UPDATE)
}

/// Opens every file the way deleting it would, which changes nothing, and reports whether another
/// program is in the way.
#[cfg(windows)]
fn has_file_in_use(dir: &Path) -> bool {
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if super::storage::is_symlink_or_reparse(&path) {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else if is_in_use(&path) {
                return true;
            }
        }
    }
    false
}

#[cfg(windows)]
fn is_in_use(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_WRITE_DATA: u32 = 0x2;
    const DELETE: u32 = 0x1_0000;
    const ERROR_SHARING_VIOLATION: i32 = 32;

    let open = || {
        fs::OpenOptions::new()
            .access_mode(FILE_WRITE_DATA | DELETE)
            .open(path)
    };
    let mut tried = open();
    // Windows refuses to open a read-only file this way before it looks at who is using it.
    if let Err(err) = &tried
        && err.kind() == std::io::ErrorKind::PermissionDenied
        && let Ok(meta) = fs::metadata(path)
        && meta.permissions().readonly()
    {
        let mut writable = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false, reason = "put back below")]
        writable.set_readonly(false);
        if fs::set_permissions(path, writable).is_ok() {
            tried = open();
            let _ = fs::set_permissions(path, meta.permissions());
        }
    }
    tried.is_err_and(|err| err.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

/// Elsewhere the files of a running program can be replaced and deleted safely.
#[cfg(not(windows))]
fn has_file_in_use(_dir: &Path) -> bool {
    false
}

fn is_system_display_icon(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('/', "\\");
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    file_name == "msiexec.exe"
        || normalized.contains(r"\windows\system32\")
        || normalized.contains(r"\windows\syswow64\")
}

fn is_usable_display_icon(path: &Path) -> bool {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    path.exists()
        && !is_system_display_icon(path)
        && !file_name.contains("unins")
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

fn tokenize_display_name(s: &str) -> Vec<String> {
    s.to_ascii_lowercase()
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '(' | ')'))
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

fn score_uninstall_entry(
    entry: &platform::UninstallEntry,
    app_name: &str,
    expected_exe: Option<&str>,
) -> u32 {
    let mut score = 0u32;
    let display = entry.display_name.trim().to_ascii_lowercase();
    let target = app_name.trim().to_ascii_lowercase();
    if !target.is_empty() {
        if display == target {
            score += 100;
        } else {
            let display_tokens = tokenize_display_name(&display);
            let target_tokens = tokenize_display_name(&target);
            if !target_tokens.is_empty()
                && display_tokens
                    .windows(target_tokens.len())
                    .any(|w| w == target_tokens.as_slice())
            {
                score += 60;
            }
        }
    }
    if let (Some(exe), Some(icon)) = (
        expected_exe.map(str::trim).filter(|s| !s.is_empty()),
        entry.display_icon.as_deref(),
    ) && !is_system_display_icon(icon)
        && icon
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(exe))
    {
        score += 80;
    }
    score
}

/// Selects the most likely uninstall registry entry for an installed/updated app.
pub(crate) fn select_uninstall_entry(
    before: &BTreeMap<String, platform::UninstallEntry>,
    after: &BTreeMap<String, platform::UninstallEntry>,
    app_name: &str,
    expected_exe: Option<&str>,
) -> Option<platform::UninstallEntry> {
    let changed: Vec<(&String, &platform::UninstallEntry)> = after
        .iter()
        .filter(|(k, v)| before.get(*k) != Some(*v))
        .collect();

    if let Some((_, best)) = changed
        .iter()
        .map(|(k, v)| (score_uninstall_entry(v, app_name, expected_exe), (*k, *v)))
        .filter(|(score, _)| *score > 0)
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.0.cmp(a.1.0)))
        .map(|(_, pair)| pair)
    {
        return Some(best.clone());
    }

    let brand_new: Vec<&platform::UninstallEntry> = after
        .iter()
        .filter(|(k, _)| !before.contains_key(*k))
        .map(|(_, v)| v)
        .collect();
    if brand_new.len() == 1 {
        return Some(brand_new[0].clone());
    }

    after
        .iter()
        .map(|(k, v)| (score_uninstall_entry(v, app_name, expected_exe), (k, v)))
        .filter(|(score, _)| *score >= 60)
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.0.cmp(a.1.0)))
        .map(|(_, (_, v))| v.clone())
}

/// Rewrites/appends silent uninstall arguments cleanly per installer family.
pub(crate) fn prepare_silent_uninstall_command(cmd: &str) -> String {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let (exe, args) = platform::split_command_line(trimmed);
    let exe_lower = exe.to_ascii_lowercase();
    let exe_name = Path::new(&exe_lower)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&exe_lower);

    let has_silent = args.iter().any(|tok| {
        let lower = tok.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "/s" | "/silent" | "/verysilent" | "/qn" | "/quiet" | "--silent" | "-s"
        )
    });

    if exe_name == "msiexec" || exe_name == "msiexec.exe" {
        let mut out_args: Vec<String> = Vec::with_capacity(args.len() + 2);
        for tok in &args {
            if tok.eq_ignore_ascii_case("/i") {
                out_args.push("/X".to_string());
            } else if let Some(rest) = tok.strip_prefix("/I").or_else(|| tok.strip_prefix("/i"))
                && rest.starts_with('{')
            {
                out_args.push(format!("/X{rest}"));
            } else {
                out_args.push(tok.clone());
            }
        }
        if !has_silent {
            out_args.push("/qn".to_string());
            out_args.push("/norestart".to_string());
        }
        let mut result = if exe.contains(char::is_whitespace) && !exe.starts_with('"') {
            format!("\"{exe}\"")
        } else {
            exe
        };
        for a in out_args {
            result.push(' ');
            if a.contains(char::is_whitespace) {
                result.push('"');
                result.push_str(&a);
                result.push('"');
            } else {
                result.push_str(&a);
            }
        }
        return result;
    }

    let mut adjusted = trimmed.to_string();
    if !has_silent {
        if exe_name.contains("uninstall") {
            adjusted.push_str(" /S");
        } else if exe_name.contains("unins") {
            adjusted.push_str(" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART");
        }
    }
    adjusted
}

fn default_programs_dir(app_name: &str) -> PathBuf {
    let safe_name = sanitize_path_label(app_name);
    directories::BaseDirs::new()
        .map(|b| b.data_local_dir().join("Programs").join(&safe_name))
        .unwrap_or_else(|| PathBuf::from(safe_name))
}

/// Uninstalls either a Shelf-managed portable app or a native Windows installer app.
pub fn uninstall_app(
    app_name: &str,
    installed: &InstalledApp,
    on_progress: impl Fn(TaskProgress),
) -> Result<(), String> {
    on_progress(TaskProgress {
        phase: TaskPhase::Uninstalling,
        bytes_done: 0,
        bytes_total: None,
        message: format!("Uninstalling {app_name}"),
    });

    if installed.install_kind.is_portable() {
        if installed.install_dir.exists() {
            ensure_not_running(&installed.install_dir, app_name, CLOSE_TO_UNINSTALL)?;
            // Renamed first, so a folder that can't be moved is left as it was.
            let trash = old_dir_path(&installed.install_dir);
            if trash.exists() {
                let _ = fs::remove_dir_all(&trash);
            }
            if let Err(err) = fs::rename(&installed.install_dir, &trash) {
                if err.kind() == std::io::ErrorKind::PermissionDenied {
                    return Err(format!(
                        "{app_name} appears to be running. {CLOSE_TO_UNINSTALL}"
                    ));
                }
                return Err(format!(
                    "Failed removing {}: {err}",
                    installed.install_dir.display()
                ));
            }
            if let Err(err) = fs::remove_dir_all(&trash) {
                let _ = fs::rename(&trash, &installed.install_dir);
                return Err(format!("Could not finish deleting {app_name} files: {err}"));
            }
        }
        for shortcut in &installed.shortcuts {
            platform::remove_shortcut(shortcut);
        }
        return Ok(());
    }

    let Some(cmd) = &installed.uninstall_command else {
        return Err(format!(
            "No uninstall command recorded for {app_name}. Uninstall it via your OS settings or package manager."
        ));
    };

    #[cfg(target_os = "linux")]
    if matches!(
        installed.install_kind,
        InstallKind::LinuxDeb | InstallKind::LinuxRpm
    ) {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        platform::linux::run_privileged(&parts)?;
        for shortcut in &installed.shortcuts {
            platform::remove_shortcut(shortcut);
        }
        return Ok(());
    }

    let adjusted = prepare_silent_uninstall_command(cmd);
    platform::run_silent_command(&adjusted)?;
    for shortcut in &installed.shortcuts {
        platform::remove_shortcut(shortcut);
    }
    Ok(())
}

pub(super) fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub(crate) fn download_file_with_hash(
    asset: &ReleaseAsset,
    dest: &Path,
    token: Option<&str>,
    cancel: &AtomicBool,
    on_progress: &impl Fn(TaskProgress),
) -> Result<String, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Download cancelled".into());
    }
    let (url, use_octet_stream) = super::github::resolve_asset_download(asset, token);
    super::github::validate_https_url(url)?;
    let agent = download_agent();
    let mut req = agent
        .get(url)
        .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")));
    if use_octet_stream {
        req = req
            .header("Accept", "application/octet-stream")
            .header("X-GitHub-Api-Version", "2022-11-28");
    }
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty())
        && super::github::is_github_token_host(url, false)
    {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }

    let mut resp = req
        .call()
        .map_err(|e| format!("Download request failed: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("Download failed with HTTP {status}"));
    }

    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .or((asset.size > 0).then_some(asset.size));

    let write_result = (|| {
        let mut reader = resp.body_mut().as_reader();
        let mut out = fs::File::create(dest)
            .map_err(|e| format!("Failed creating download file {}: {e}", dest.display()))?;

        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut done: u64 = 0;
        let mut last_emit = Instant::now() - Duration::from_millis(100);

        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Download cancelled".into());
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Download stream error: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("Failed writing download to disk: {e}"))?;
            hasher.update(&buf[..n]);
            done += n as u64;

            if last_emit.elapsed() >= Duration::from_millis(50) {
                on_progress(TaskProgress {
                    phase: TaskPhase::Downloading,
                    bytes_done: done,
                    bytes_total: total,
                    message: match total {
                        Some(t) if t > 0 => format!(
                            "{:.0}% · {} / {}",
                            (done as f64 / t as f64) * 100.0,
                            super::model::format_bytes(done),
                            super::model::format_bytes(t)
                        ),
                        _ => format!("Downloaded {}", super::model::format_bytes(done)),
                    },
                });
                last_emit = Instant::now();
            }
        }

        out.flush()
            .map_err(|e| format!("Failed flushing downloaded file: {e}"))?;

        on_progress(TaskProgress {
            phase: TaskPhase::Downloading,
            bytes_done: done,
            bytes_total: total.or(Some(done)),
            message: format!("Downloaded {}", super::model::format_bytes(done)),
        });

        Ok(encode_hex_lower(&hasher.finalize()))
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(dest);
    }
    write_result
}

pub(crate) fn verify_checksum_text(
    text: &str,
    checksum_asset_name: &str,
    target_filename: &str,
    computed_sha: &str,
) -> Result<(), String> {
    let expected = parse_expected_sha256(text, target_filename).ok_or_else(|| {
        format!(
            "Checksum asset {checksum_asset_name} did not contain an entry for {target_filename}"
        )
    })?;

    if !expected.eq_ignore_ascii_case(computed_sha) {
        return Err(format!(
            "SHA-256 verification failed for {target_filename} (expected {expected}, got {computed_sha})"
        ));
    }

    Ok(())
}

pub fn verify_remote_checksum(
    checksum_asset: &ReleaseAsset,
    target_filename: &str,
    computed_sha: &str,
    token: Option<&str>,
) -> Result<(), String> {
    let (url, use_octet_stream) = super::github::resolve_asset_download(checksum_asset, token);
    super::github::validate_https_url(url)?;
    let agent = api_agent();
    let mut req = agent
        .get(url)
        .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")));
    if use_octet_stream {
        req = req
            .header("Accept", "application/octet-stream")
            .header("X-GitHub-Api-Version", "2022-11-28");
    }
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty())
        && super::github::is_github_token_host(url, false)
    {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }

    let mut resp = req
        .call()
        .map_err(|e| format!("Failed fetching checksum {}: {e}", checksum_asset.name))?;
    if resp.status().as_u16() != 200 {
        return Err(format!("Checksum download HTTP {}", resp.status().as_u16()));
    }

    let text = super::github::read_text(&mut resp, super::github::MAX_TEXT_BYTES)
        .map_err(|e| format!("Failed reading checksum file: {e}"))?;

    verify_checksum_text(&text, &checksum_asset.name, target_filename, computed_sha)
}

/// Safely extracts a ZIP archive into `dest`, rejecting Zip-Slip, symlinks, and zip bombs.
pub fn extract_zip_safe(zip_path: &Path, dest: &Path) -> Result<(), String> {
    extract_zip_safe_with_limits(zip_path, dest, MAX_ZIP_ENTRIES, MAX_ZIP_TOTAL_BYTES, false)
}

fn validate_safe_relative_path(rel: &Path) -> Result<(), String> {
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                let seg_str = seg
                    .to_str()
                    .ok_or_else(|| format!("Rejected non-UTF-8 archive path: {}", rel.display()))?;
                validate_filename(seg_str)
                    .map_err(|_| format!("Rejected unsafe archive path: {}", rel.display()))?;
            }
            _ => return Err(format!("Rejected unsafe archive path: {}", rel.display())),
        }
    }
    Ok(())
}

/// Checks that a relative symlink placed at `link_rel` pointing to `target` never escapes the archive root.
#[cfg_attr(not(any(unix, test)), allow(dead_code))]
fn is_safe_internal_symlink(link_rel: &Path, target: &Path) -> bool {
    if target.is_absolute() || target.as_os_str().is_empty() {
        return false;
    }
    let mut stack: Vec<std::ffi::OsString> = Vec::new();
    if let Some(parent) = link_rel.parent() {
        for comp in parent.components() {
            match comp {
                Component::Normal(seg) => stack.push(seg.to_os_string()),
                Component::CurDir => {}
                _ => return false,
            }
        }
    }
    for comp in target.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => stack.push(seg.to_os_string()),
            Component::ParentDir => {
                if stack.pop().is_none() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn extract_zip_safe_with_limits(
    zip_path: &Path,
    dest: &Path,
    max_entries: usize,
    max_total_bytes: u64,
    allow_internal_symlinks: bool,
) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("Failed creating extract dir: {e}"))?;
    let file = fs::File::open(zip_path)
        .map_err(|e| format!("Failed opening archive {}: {e}", zip_path.display()))?;
    let file = BufReader::with_capacity(ARCHIVE_BUFFER, file);
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Invalid ZIP archive {}: {e}", zip_path.display()))?;

    if archive.len() > max_entries {
        return Err(format!(
            "Rejected ZIP archive with {} entries (limit is {max_entries})",
            archive.len()
        ));
    }

    let mut total_written: u64 = 0;
    for i in 0..archive.len() {
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading ZIP entry #{i}: {e}"))?;

        let rel = entry
            .enclosed_name()
            .ok_or_else(|| format!("Rejected unsafe ZIP entry path: {}", entry.name()))?
            .to_path_buf();

        validate_safe_relative_path(&rel)?;

        let out_path = dest.join(&rel);
        if entry.is_symlink() {
            if !allow_internal_symlinks {
                return Err(format!("Rejected symlink entry in ZIP: {}", entry.name()));
            }
            #[cfg(unix)]
            {
                let mut target_str = String::new();
                entry
                    .read_to_string(&mut target_str)
                    .map_err(|e| format!("Failed reading symlink target in ZIP: {e}"))?;
                let target = Path::new(target_str.trim());
                if !is_safe_internal_symlink(&rel, target) {
                    return Err(format!(
                        "Rejected escaping symlink in ZIP: {} -> {}",
                        rel.display(),
                        target.display()
                    ));
                }
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed creating parent dir {}: {e}", parent.display())
                    })?;
                }
                let _ = fs::remove_file(&out_path);
                std::os::unix::fs::symlink(target, &out_path)
                    .map_err(|e| format!("Failed creating symlink {}: {e}", out_path.display()))?;
                continue;
            }
            #[cfg(not(unix))]
            {
                return Err(format!("Rejected symlink entry in ZIP: {}", entry.name()));
            }
        }

        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| {
                format!("Failed creating extracted dir {}: {e}", out_path.display())
            })?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating parent dir {}: {e}", parent.display()))?;
            }
            #[cfg(unix)]
            let unix_mode = entry.unix_mode();
            let remaining = max_total_bytes.saturating_sub(total_written);
            let copied = write_entry(entry.take(remaining.saturating_add(1)), &out_path)?;
            if copied > remaining {
                let _ = fs::remove_file(&out_path);
                return Err(format!(
                    "Rejected ZIP archive exceeding extracted size limit ({max_total_bytes} bytes)"
                ));
            }
            #[cfg(unix)]
            if let Some(mode) = unix_mode {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(mode & 0o777));
            }
            total_written = total_written.saturating_add(copied);
        }
    }

    Ok(())
}

fn write_entry(mut entry: impl Read, out_path: &Path) -> Result<u64, String> {
    let file = fs::File::create(out_path)
        .map_err(|e| format!("Failed creating {}: {e}", out_path.display()))?;
    let mut out = BufWriter::with_capacity(ARCHIVE_BUFFER, file);
    std::io::copy(&mut entry, &mut out)
        .and_then(|copied| out.flush().map(|()| copied))
        .map_err(|e| format!("Failed extracting {}: {e}", out_path.display()))
}

/// Safely extracts a `.tar`, `.tar.gz`/`.tgz`, `.tar.xz`, or `.tar.zst` archive into `dest`.
pub fn extract_tar_safe(archive_path: &Path, dest: &Path) -> Result<(), String> {
    extract_tar_safe_with_limits(archive_path, dest, MAX_ZIP_ENTRIES, MAX_ZIP_TOTAL_BYTES)
}

fn extract_tar_safe_with_limits(
    archive_path: &Path,
    dest: &Path,
    max_entries: usize,
    max_total_bytes: u64,
) -> Result<(), String> {
    let lower = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let file = fs::File::open(archive_path)
        .map_err(|e| format!("Failed opening archive {}: {e}", archive_path.display()))?;
    let mut file = BufReader::with_capacity(ARCHIVE_BUFFER, file);

    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let dec = flate2::bufread::GzDecoder::new(file);
        extract_tar_reader_safe(dec, dest, max_entries, max_total_bytes)
    } else if lower.ends_with(".tar.xz") {
        let mut decompressed = Vec::new();
        lzma_rs::xz_decompress(&mut file, &mut decompressed)
            .map_err(|e| format!("Failed decompressing XZ archive: {e}"))?;
        extract_tar_reader_safe(
            std::io::Cursor::new(decompressed),
            dest,
            max_entries,
            max_total_bytes,
        )
    } else if lower.ends_with(".tar.zst") {
        let dec = ruzstd::StreamingDecoder::new(file)
            .map_err(|e| format!("Failed opening Zstd archive: {e}"))?;
        extract_tar_reader_safe(dec, dest, max_entries, max_total_bytes)
    } else {
        extract_tar_reader_safe(file, dest, max_entries, max_total_bytes)
    }
}

fn extract_tar_reader_safe<R: Read>(
    reader: R,
    dest: &Path,
    max_entries: usize,
    max_total_bytes: u64,
) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("Failed creating extract dir: {e}"))?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|e| format!("Failed reading TAR archive entries: {e}"))?;

    let mut count = 0usize;
    let mut total_written = 0u64;
    for entry_res in entries {
        count += 1;
        if count > max_entries {
            return Err(format!(
                "Rejected TAR archive with more than {max_entries} entries"
            ));
        }
        let entry = entry_res.map_err(|e| format!("Failed reading TAR entry: {e}"))?;
        let raw_path = entry
            .path()
            .map_err(|e| format!("Invalid TAR entry path: {e}"))?
            .to_path_buf();
        let entry_type = entry.header().entry_type();

        // Normalize leading `./` commonly emitted by `tar -czf foo.tar.gz .`
        let rel: PathBuf = raw_path
            .components()
            .filter(|c| !matches!(c, Component::CurDir))
            .collect();
        if rel.as_os_str().is_empty() {
            continue;
        }
        validate_safe_relative_path(&rel)?;

        let out_path = dest.join(&rel);
        match entry_type {
            tar::EntryType::Directory => {
                fs::create_dir_all(&out_path).map_err(|e| {
                    format!("Failed creating extracted dir {}: {e}", out_path.display())
                })?;
            }
            tar::EntryType::Regular | tar::EntryType::Continuous => {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed creating parent dir {}: {e}", parent.display())
                    })?;
                }
                #[cfg(unix)]
                let unix_mode = entry.header().mode().ok();
                let remaining = max_total_bytes.saturating_sub(total_written);
                let copied = write_entry(entry.take(remaining.saturating_add(1)), &out_path)?;
                if copied > remaining {
                    let _ = fs::remove_file(&out_path);
                    return Err(format!(
                        "Rejected TAR archive exceeding extracted size limit ({max_total_bytes} bytes)"
                    ));
                }
                #[cfg(unix)]
                if let Some(mode) = unix_mode {
                    use std::os::unix::fs::PermissionsExt;
                    let _ =
                        fs::set_permissions(&out_path, fs::Permissions::from_mode(mode & 0o777));
                }
                total_written = total_written.saturating_add(copied);
            }
            tar::EntryType::Symlink => {
                let target = entry
                    .link_name()
                    .map_err(|e| format!("Failed reading TAR symlink target: {e}"))?
                    .ok_or_else(|| "TAR symlink missing target".to_string())?
                    .to_path_buf();
                if !is_safe_internal_symlink(&rel, &target) {
                    return Err(format!(
                        "Rejected escaping symlink in TAR: {} -> {}",
                        rel.display(),
                        target.display()
                    ));
                }
                #[cfg(unix)]
                {
                    if let Some(parent) = out_path.parent() {
                        fs::create_dir_all(parent).map_err(|e| {
                            format!("Failed creating parent dir {}: {e}", parent.display())
                        })?;
                    }
                    let _ = fs::remove_file(&out_path);
                    std::os::unix::fs::symlink(&target, &out_path).map_err(|e| {
                        format!("Failed creating symlink {}: {e}", out_path.display())
                    })?;
                }
            }
            tar::EntryType::XHeader
            | tar::EntryType::XGlobalHeader
            | tar::EntryType::GNULongName
            | tar::EntryType::GNULongLink => {}
            _ => {
                return Err(format!(
                    "Rejected unsupported TAR entry type ({entry_type:?}): {}",
                    rel.display()
                ));
            }
        }
    }
    Ok(())
}

fn unwrap_single_root_dir(dir: &Path) -> Result<PathBuf, String> {
    let entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("Failed inspecting extracted dir: {e}"))?
        .filter_map(Result::ok)
        .collect();
    if entries.len() == 1
        && !super::storage::is_symlink_or_reparse(&entries[0].path())
        && entries[0].path().is_dir()
    {
        return Ok(entries[0].path());
    }
    Ok(dir.to_path_buf())
}

fn move_dir_contents(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("Dir entry error: {e}"))?;
        let target = dst.join(entry.file_name());
        fs::rename(entry.path(), &target).map_err(|e| {
            format!(
                "Failed moving {} -> {}: {e}",
                entry.path().display(),
                target.display()
            )
        })?;
    }
    Ok(())
}

/// Atomically swaps `payload_dir` into `target_dir`, rolling back if activation fails.
pub fn atomic_swap_dir(
    payload_dir: &Path,
    target_dir: &Path,
    app_name: &str,
) -> Result<(), String> {
    if let Some(parent) = target_dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating apps dir {}: {e}", parent.display()))?;
    }

    if !target_dir.exists() {
        return fs::rename(payload_dir, target_dir).map_err(|e| {
            format!(
                "Failed placing {app_name} into {}: {e}",
                target_dir.display()
            )
        });
    }

    ensure_not_running(target_dir, app_name, CLOSE_TO_UPDATE)?;
    let backup = old_dir_path(target_dir);
    if backup.exists() {
        let _ = fs::remove_dir_all(&backup);
    }

    if let Err(err) = fs::rename(target_dir, &backup) {
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            return Err(format!(
                "{app_name} appears to be running. {CLOSE_TO_UPDATE}"
            ));
        }
        return Err(format!(
            "Failed preparing update swap for {app_name}: {err}"
        ));
    }

    match fs::rename(payload_dir, target_dir) {
        Ok(()) => {
            let _ = fs::remove_dir_all(&backup);
            Ok(())
        }
        Err(err) => {
            let _ = fs::rename(&backup, target_dir);
            Err(format!("Failed activating updated {app_name}: {err}"))
        }
    }
}

/// Locates the main executable (or `.app` bundle on macOS / `.AppImage` on Linux) relative to `root`.
pub fn find_main_executable(root: &Path, preferred: Option<&str>) -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    {
        if let Some(bundle) = find_app_bundle_rel(root, preferred) {
            return Ok(bundle);
        }
    }

    let mut exes: Vec<(usize, u64, PathBuf)> = Vec::new();
    collect_exes(root, root, 0, &mut exes);

    if exes.is_empty() {
        return Err(format!("No executable found inside {}", root.display()));
    }

    if let Some(pref) = preferred.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((_, _, rel)) = exes.iter().find(|(_, _, p)| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == pref)
        }) {
            return Ok(rel.clone());
        }
        if let Some((_, _, rel)) = exes.iter().find(|(_, _, p)| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(pref))
        }) {
            return Ok(rel.clone());
        }
    }

    exes.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    Ok(exes.remove(0).2)
}

#[cfg(target_os = "macos")]
fn find_app_bundle_rel(root: &Path, preferred: Option<&str>) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut bundles = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("app"))
            && let Ok(rel) = p.strip_prefix(root)
        {
            bundles.push(rel.to_path_buf());
        }
    }
    if let Some(pref) = preferred.map(str::trim).filter(|s| !s.is_empty())
        && let Some(found) = bundles.iter().find(|b| {
            b.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(pref))
        })
    {
        return Some(found.clone());
    }
    bundles.sort();
    bundles.into_iter().next()
}

fn collect_exes(root: &Path, cur: &Path, depth: usize, out: &mut Vec<(usize, u64, PathBuf)>) {
    if depth > super::storage::MAX_WALK_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if super::storage::is_symlink_or_reparse(&path) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            collect_exes(root, &path, depth + 1, out);
        } else if meta.is_file()
            && is_candidate_executable(&path, &meta)
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push((depth, meta.len(), rel.to_path_buf()));
        }
    }
}

fn is_candidate_executable(path: &Path, meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        let _ = meta;
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if name.ends_with(".so") || name.contains(".so.") || name.ends_with(".dylib") {
            return false;
        }
        if name.ends_with(".appimage") {
            return true;
        }
        if (meta.permissions().mode() & 0o111) != 0 {
            return true;
        }
        // Fallback: inspect ELF magic on Linux so unpacked binaries missing +x still match.
        if let Ok(mut f) = fs::File::open(path) {
            let mut magic = [0u8; 4];
            if f.read_exact(&mut magic).is_ok() {
                return magic == [0x7F, b'E', b'L', b'F'];
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::ReleaseAsset;
    use tempfile::TempDir;
    use zip::write::SimpleFileOptions;

    fn sample_app(id: &str, exe: &str) -> CatalogApp {
        CatalogApp {
            id: id.into(),
            name: id.into(),
            tagline: "test app".into(),
            author: "me".into(),
            category: "Utilities".into(),
            accent: "#38BDF8".into(),
            icon_url: None,
            homepage: None,
            source: AppSource::GithubRelease {
                repo: "me/app".into(),
                asset_patterns: vec![],
                exclude_patterns: vec![],
                checksum_patterns: vec![],
                executable: Some(exe.into()),
                install_kind: InstallKind::Auto,
                silent_args: None,
                platforms: BTreeMap::new(),
            },
            user_added: false,
            from_personal_sync: false,
        }
    }

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let f = fs::File::create(path).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default().unix_permissions(0o755);
        for (name, bytes) in entries {
            w.start_file(*name, opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn portable_exe_install_update_and_uninstall() {
        let tmp = TempDir::new().unwrap();
        let paths = StoragePaths::resolve(Some(tmp.path()), None);
        paths.ensure_dirs().unwrap();
        let cfg = ShelfConfig {
            create_start_menu_shortcuts: false,
            ..Default::default()
        };

        let app = sample_app("clipoxide", "clipoxide.exe");

        // Install v0.1.0
        let stage1 = paths.staging_dir.join("s1");
        fs::create_dir_all(&stage1).unwrap();
        let art1 = stage1.join("ClipOxide-windows-x86_64.exe");
        fs::write(&art1, b"binary-v1").unwrap();
        let rel1 = ReleaseInfo {
            repo: "me/app".into(),
            tag_name: "v0.1.0".into(),
            version: "0.1.0".into(),
            published_at: None,
            release_notes: String::new(),
            html_url: String::new(),
            selected_asset: Some(ReleaseAsset {
                name: "ClipOxide-windows-x86_64.exe".into(),
                download_url: String::new(),
                api_url: None,
                size: 9,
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
        let inst1 = install_staged_artifact(
            &paths,
            &cfg,
            &app,
            &rel1,
            &art1,
            "hash1",
            None,
            &stage1,
            |_| {},
        )
        .unwrap();
        assert_eq!(fs::read(&inst1.executable_path).unwrap(), b"binary-v1");

        // Update to v0.2.0
        let stage2 = paths.staging_dir.join("s2");
        fs::create_dir_all(&stage2).unwrap();
        let art2 = stage2.join("ClipOxide-windows-x86_64.exe");
        fs::write(&art2, b"binary-v2").unwrap();
        let mut rel2 = rel1.clone();
        rel2.version = "0.2.0".into();
        let inst2 = install_staged_artifact(
            &paths,
            &cfg,
            &app,
            &rel2,
            &art2,
            "hash2",
            Some(&inst1),
            &stage2,
            |_| {},
        )
        .unwrap();
        assert_eq!(inst2.version, "0.2.0");
        assert_eq!(fs::read(&inst2.executable_path).unwrap(), b"binary-v2");

        // Uninstall
        uninstall_app(&app.name, &inst2, |_| {}).unwrap();
        assert!(!inst2.install_dir.exists());
    }

    #[test]
    fn portable_zip_unwraps_single_root_and_rejects_zip_slip() {
        let tmp = TempDir::new().unwrap();
        let paths = StoragePaths::resolve(Some(tmp.path()), None);
        paths.ensure_dirs().unwrap();
        let cfg = ShelfConfig {
            create_start_menu_shortcuts: false,
            ..Default::default()
        };

        let stage = paths.staging_dir.join("z1");
        fs::create_dir_all(&stage).unwrap();
        let zip_path = stage.join("RENotepad-portable.zip");
        make_zip(
            &zip_path,
            &[
                ("RENotepad-0.15.1/RENotepad.exe", b"notepad-exe"),
                ("RENotepad-0.15.1/README.txt", b"docs"),
            ],
        );

        let app = sample_app("renotepad", "RENotepad.exe");
        let rel = ReleaseInfo {
            repo: "me/app".into(),
            tag_name: "v0.15.1".into(),
            version: "0.15.1".into(),
            published_at: None,
            release_notes: String::new(),
            html_url: String::new(),
            selected_asset: None,
            checksum_asset: None,
            detected_kind: InstallKind::PortableZip,
            total_downloads: 0,
            platform_assets: Vec::new(),
            detected_oses: Vec::new(),
            etag: None,
            checked_at_unix: 0,
        };

        let installed = install_staged_artifact(
            &paths,
            &cfg,
            &app,
            &rel,
            &zip_path,
            "hash",
            None,
            &stage,
            |_| {},
        )
        .unwrap();
        assert!(installed.executable_path.ends_with("RENotepad.exe"));
        assert_eq!(
            fs::read(&installed.executable_path).unwrap(),
            b"notepad-exe"
        );

        // Zip-Slip check
        let evil_zip = tmp.path().join("evil.zip");
        make_zip(&evil_zip, &[("../escaped.txt", b"bad")]);
        let evil_dest = tmp.path().join("evil_out");
        assert!(extract_zip_safe(&evil_zip, &evil_dest).is_err());
        assert!(!tmp.path().join("escaped.txt").exists());
    }

    #[test]
    fn rejects_traversal_app_id_executable_and_asset_name() {
        let tmp = TempDir::new().unwrap();
        let paths = StoragePaths::resolve(Some(tmp.path()), None);
        paths.ensure_dirs().unwrap();
        let cfg = ShelfConfig {
            create_start_menu_shortcuts: false,
            ..Default::default()
        };

        let stage = paths.staging_dir.join("traversal");
        fs::create_dir_all(&stage).unwrap();
        let artifact = stage.join("good.exe");
        fs::write(&artifact, b"bin").unwrap();

        let rel = ReleaseInfo {
            repo: "me/app".into(),
            tag_name: "v1.0.0".into(),
            version: "1.0.0".into(),
            published_at: None,
            release_notes: String::new(),
            html_url: String::new(),
            selected_asset: Some(ReleaseAsset {
                name: "../outside.exe".into(),
                download_url: "https://example.invalid/outside.exe".into(),
                api_url: None,
                size: 3,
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

        for (id, exe) in [
            ("../escape", "app.exe"),
            (r"C:\escape", "app.exe"),
            ("safe-app", "../evil.exe"),
        ] {
            let app = sample_app(id, exe);
            let res = install_staged_artifact(
                &paths,
                &cfg,
                &app,
                &rel,
                &artifact,
                "hash",
                None,
                &stage,
                |_| {},
            );
            assert!(res.is_err(), "must reject ({id:?}, {exe:?})");
        }
        assert!(!tmp.path().join("escape").exists());
        assert!(!paths.apps_dir.join("safe-app").exists());

        let good_app = sample_app("safe-app", "app.exe");
        let cancel = Arc::new(AtomicBool::new(false));
        assert!(
            install_or_update_app(&paths, &cfg, &good_app, &rel, None, cancel, |_| {}).is_err()
        );

        let mut zip_rel = rel.clone();
        zip_rel.detected_kind = InstallKind::PortableZip;
        let escape_app = sample_app("../escape", "app.exe");
        assert!(
            install_staged_artifact(
                &paths,
                &cfg,
                &escape_app,
                &zip_rel,
                &artifact,
                "hash",
                None,
                &stage,
                |_| {},
            )
            .is_err()
        );

        let cancel2 = Arc::new(AtomicBool::new(false));
        let staging_before = fs::read_dir(&paths.staging_dir).unwrap().count();
        assert!(
            install_or_update_app(&paths, &cfg, &escape_app, &rel, None, cancel2, |_| {}).is_err()
        );
        assert_eq!(
            fs::read_dir(&paths.staging_dir).unwrap().count(),
            staging_before
        );

        let mut http_rel = rel.clone();
        http_rel.selected_asset = Some(ReleaseAsset {
            name: "safe.exe".into(),
            download_url: "http://example.invalid/safe.exe".into(),
            api_url: None,
            size: 3,
            content_type: None,
            download_count: 0,
        });
        let cancel3 = Arc::new(AtomicBool::new(false));
        assert!(
            install_or_update_app(&paths, &cfg, &good_app, &http_rel, None, cancel3, |_| {})
                .is_err()
        );

        let http_cs = ReleaseAsset {
            name: "safe.sha256".into(),
            download_url: "http://example.invalid/safe.sha256".into(),
            api_url: None,
            size: 64,
            content_type: None,
            download_count: 0,
        };
        assert!(verify_remote_checksum(&http_cs, "safe.exe", "abc", None).is_err());

        for reserved_entry in ["sub/CON.exe", "CON .txt"] {
            let bad_zip = tmp.path().join("reserved.zip");
            make_zip(&bad_zip, &[(reserved_entry, b"bad")]);
            assert!(
                extract_zip_safe(&bad_zip, &tmp.path().join("reserved_out")).is_err(),
                "must reject ZIP entry: {reserved_entry}"
            );
        }

        for bad_arg in [r"TRANSFORMS=\\evil\a.mst", "/i"] {
            let mut msi_app = sample_app("msi-app", "app.exe");
            let AppSource::GithubRelease { silent_args, .. } = &mut msi_app.source;
            *silent_args = Some(vec![bad_arg.into()]);
            let mut msi_rel = http_rel.clone();
            msi_rel.detected_kind = InstallKind::MsiInstaller;
            assert!(
                install_staged_artifact(
                    &paths,
                    &cfg,
                    &msi_app,
                    &msi_rel,
                    &artifact,
                    "hash",
                    None,
                    &stage,
                    |_| {},
                )
                .is_err(),
                "must reject silent arg: {bad_arg}"
            );
        }
    }

    #[test]
    fn select_uninstall_entry_scores_accurately_and_avoids_substrings() {
        let mk = |key: &str, display: &str, icon: Option<&str>| platform::UninstallEntry {
            key_name: key.into(),
            display_name: display.into(),
            install_location: None,
            display_icon: icon.map(PathBuf::from),
            uninstall_string: Some(r"C:\App\uninstall.exe".into()),
            quiet_uninstall_string: None,
        };

        let mut before = BTreeMap::new();
        before.insert(
            "HKLM\\existing".into(),
            mk("HKLM\\existing", "Existing", None),
        );

        // Multiple new entries: alphabetical first is unrelated, second matches exactly.
        let mut after = before.clone();
        after.insert(
            "HKCU\\aaa".into(),
            mk("HKCU\\aaa", "Unrelated Helper", None),
        );
        after.insert(
            "HKCU\\zzz".into(),
            mk("HKCU\\zzz", "Bench", Some(r"C:\Apps\Bench\bench.exe")),
        );
        let picked = select_uninstall_entry(&before, &after, "Bench", Some("bench.exe"));
        assert_eq!(
            picked.as_ref().map(|e| e.key_name.as_str()),
            Some("HKCU\\zzz")
        );

        // Substring traps must not match ("MySQL Workbench" != "Bench", "Notepad++" != "Notepad").
        let mut traps = before.clone();
        traps.insert("HKLM\\wb".into(), mk("HKLM\\wb", "MySQL Workbench", None));
        traps.insert("HKLM\\npp".into(), mk("HKLM\\npp", "Notepad++", None));
        assert!(select_uninstall_entry(&before, &traps, "Bench", None).is_none());
        assert!(select_uninstall_entry(&before, &traps, "Notepad", None).is_none());

        // Single brand-new entry still falls back cleanly when display name differs.
        let mut single = before.clone();
        single.insert(
            "HKCU\\weird".into(),
            mk("HKCU\\weird", "Totally Different Name", None),
        );
        assert_eq!(
            select_uninstall_entry(&before, &single, "Bench", None)
                .as_ref()
                .map(|e| e.key_name.as_str()),
            Some("HKCU\\weird")
        );

        // System display icons (msiexec.exe, System32) must not be treated as usable app exes.
        assert!(is_system_display_icon(Path::new(
            r"C:\Windows\System32\msiexec.exe"
        )));
        assert!(is_system_display_icon(Path::new(
            r"C:\Windows\SysWOW64\shell32.dll"
        )));

        // Uninstaller executables must not be selected as the app's DisplayIcon launch target.
        let tmp = TempDir::new().unwrap();
        let app_exe = tmp.path().join("MyApp.exe");
        let inno_unins = tmp.path().join("unins000.exe");
        let nsis_unins = tmp.path().join("uninstall.exe");
        for f in [&app_exe, &inno_unins, &nsis_unins] {
            fs::write(f, b"mz").unwrap();
        }
        assert!(is_usable_display_icon(&app_exe));
        assert!(!is_usable_display_icon(&inno_unins));
        assert!(!is_usable_display_icon(&nsis_unins));
    }

    #[test]
    fn uninstall_safety_and_silent_command_rewriting() {
        let tmp = TempDir::new().unwrap();
        let install_dir = tmp.path().join("my.app");
        fs::create_dir_all(&install_dir).unwrap();
        let marker = install_dir.join("keep.txt");
        fs::write(&marker, b"keep").unwrap();
        let shortcut = tmp.path().join("Native.lnk");
        fs::write(&shortcut, b"lnk").unwrap();

        assert_eq!(old_dir_path(&install_dir), tmp.path().join("my.app.old"));

        let native = InstalledApp {
            id: "native".into(),
            version: "1.0.0".into(),
            install_kind: InstallKind::NsisInstaller,
            install_dir: install_dir.clone(),
            executable_path: install_dir.join("app.exe"),
            uninstall_command: None,
            sha256: None,
            shortcuts: vec![shortcut.clone()],
            installed_at_unix: 0,
            name: Some("Native".into()),
            author: Some("me".into()),
            repo: Some("me/native".into()),
            was_community: false,
        };
        assert!(uninstall_app("Native", &native, |_| {}).is_err());
        assert!(marker.exists());
        assert!(shortcut.exists());

        assert_eq!(
            prepare_silent_uninstall_command("MsiExec.exe /I{ABC-123}"),
            "MsiExec.exe /X{ABC-123} /qn /norestart"
        );
        assert_eq!(
            prepare_silent_uninstall_command("msiexec /i {ABC-123} /qn"),
            "msiexec /X {ABC-123} /qn"
        );
        assert_eq!(
            prepare_silent_uninstall_command(r#""C:\Program Files\SomeApp\unins000.exe""#),
            r#""C:\Program Files\SomeApp\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"#
        );
        assert_eq!(
            prepare_silent_uninstall_command(r#""C:\Program Files\SomeApp\uninstall.exe""#),
            r#""C:\Program Files\SomeApp\uninstall.exe" /S"#
        );
        assert_eq!(
            prepare_silent_uninstall_command(r#""C:\Program Files\SomeApp\uninstall.exe" /S"#),
            r#""C:\Program Files\SomeApp\uninstall.exe" /S"#
        );
    }

    #[test]
    fn zip_extraction_enforces_limits_and_rejects_symlinks() {
        let tmp = TempDir::new().unwrap();

        // Byte limit rejects overflow and removes the partial file.
        let bomb_zip = tmp.path().join("bomb.zip");
        make_zip(&bomb_zip, &[("big.bin", &[b'A'; 64])]);
        let bomb_out = tmp.path().join("bomb_out");
        assert!(extract_zip_safe_with_limits(&bomb_zip, &bomb_out, 10, 32, false).is_err());
        assert!(!bomb_out.join("big.bin").exists());

        // Entry count limit rejects archives with too many entries.
        let many_zip = tmp.path().join("many.zip");
        make_zip(
            &many_zip,
            &[("a.txt", b"a"), ("b.txt", b"b"), ("c.txt", b"c")],
        );
        assert!(
            extract_zip_safe_with_limits(&many_zip, &tmp.path().join("many_out"), 2, 1024, false)
                .is_err()
        );

        // Symlink entry is rejected.
        let link_zip = tmp.path().join("symlink.zip");
        {
            let f = fs::File::create(&link_zip).unwrap();
            let mut w = zip::ZipWriter::new(f);
            w.add_symlink("evil-link", "../secret.txt", SimpleFileOptions::default())
                .unwrap();
            w.finish().unwrap();
        }
        let link_out = tmp.path().join("link_out");
        assert!(extract_zip_safe(&link_zip, &link_out).is_err());
        assert!(!link_out.join("evil-link").exists());
    }

    #[test]
    fn find_main_executable_bounds_depth_and_skips_junction_cycles() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("pkg");
        let sub = root.join("bin");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("good.exe"), b"exe").unwrap();
        set_unix_executable(&sub.join("good.exe")).unwrap();

        let mut deep = root.join("deep");
        for i in 0..=(super::super::storage::MAX_WALK_DEPTH + 2) {
            deep = deep.join(format!("d{i}"));
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("too-deep.exe"), vec![0u8; 4096]).unwrap();
        set_unix_executable(&deep.join("too-deep.exe")).unwrap();

        #[cfg(windows)]
        let junction = sub.join("loop");
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&junction)
                .arg(&root)
                .status()
                .unwrap();
            assert!(status.success(), "mklink /J failed");
        }

        let found = find_main_executable(&root, Some("too-deep.exe")).unwrap();
        assert_eq!(found, PathBuf::from("bin").join("good.exe"));

        #[cfg(windows)]
        fs::remove_dir(&junction).unwrap();
    }

    #[test]
    fn atomic_swap_dir_swaps_and_rolls_back_on_failure() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("app");
        let payload = tmp.path().join("payload");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("ver.txt"), b"v1").unwrap();
        fs::create_dir_all(&payload).unwrap();
        fs::write(payload.join("ver.txt"), b"v2").unwrap();

        atomic_swap_dir(&payload, &target, "App").unwrap();
        assert_eq!(fs::read(target.join("ver.txt")).unwrap(), b"v2");
        assert!(!old_dir_path(&target).exists());

        // Missing payload triggers rollback and leaves the original target intact.
        let missing = tmp.path().join("does-not-exist");
        assert!(atomic_swap_dir(&missing, &target, "App").is_err());
        assert_eq!(fs::read(target.join("ver.txt")).unwrap(), b"v2");
        assert!(!old_dir_path(&target).exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_running_app_is_left_whole_by_updates_and_removals() {
        use std::process::Stdio;
        let tmp = TempDir::new().unwrap();
        let install_dir = tmp.path().join("app");
        let payload = tmp.path().join("payload");
        fs::create_dir_all(install_dir.join("data")).unwrap();
        fs::create_dir_all(&payload).unwrap();
        fs::write(payload.join("new.txt"), b"v2").unwrap();
        // Sorts before the program, so it would be the first file to go.
        fs::write(install_dir.join("a.txt"), b"v1").unwrap();
        fs::write(install_dir.join("data").join("b.txt"), b"v1").unwrap();
        let exe = install_dir.join("run.exe");
        let system = std::env::var_os("SystemRoot").unwrap();
        fs::copy(PathBuf::from(system).join("System32\\cmd.exe"), &exe).unwrap();
        let shortcut = tmp.path().join("App.lnk");
        fs::write(&shortcut, b"lnk").unwrap();
        let installed = InstalledApp {
            id: "app".into(),
            version: "1.0.0".into(),
            install_kind: InstallKind::PortableZip,
            install_dir: install_dir.clone(),
            executable_path: exe.clone(),
            uninstall_command: None,
            sha256: None,
            shortcuts: vec![shortcut.clone()],
            installed_at_unix: 0,
            name: None,
            author: None,
            repo: None,
            was_community: false,
        };
        let untouched = || {
            install_dir.join("a.txt").exists()
                && install_dir.join("data").join("b.txt").exists()
                && exe.exists()
                && shortcut.exists()
                && payload.join("new.txt").exists()
                && !old_dir_path(&install_dir).exists()
        };

        let read_only = || fs::metadata(&exe).unwrap().permissions().readonly();
        for locked in [false, true] {
            let mut permissions = fs::metadata(&exe).unwrap().permissions();
            permissions.set_readonly(locked);
            fs::set_permissions(&exe, permissions).unwrap();
            // Waits for input that never comes.
            let mut running = Command::new(&exe)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let removed = uninstall_app("App", &installed, |_| {});
            let whole_after_removal = untouched();
            let updated = atomic_swap_dir(&payload, &install_dir, "App");
            // The apps folder was changed in Settings, so the new version goes elsewhere.
            let moved = ensure_closed(&tmp.path().join("new"), Some(&installed), "App");
            let whole_after_update = untouched();
            running.kill().unwrap();
            running.wait().unwrap();
            assert!(removed.unwrap_err().contains("appears to be running"));
            assert!(whole_after_removal);
            assert!(updated.unwrap_err().contains("appears to be running"));
            assert!(moved.unwrap_err().contains("appears to be running"));
            assert!(whole_after_update);
            assert_eq!(read_only(), locked);
        }
        ensure_closed(&tmp.path().join("new"), Some(&installed), "App").unwrap();
        assert!(read_only());

        // Once it is closed, both work.
        atomic_swap_dir(&payload, &install_dir, "App").unwrap();
        assert!(install_dir.join("new.txt").exists());
        uninstall_app("App", &installed, |_| {}).unwrap();
        assert!(!install_dir.exists() && !shortcut.exists());
    }

    #[test]
    fn verify_checksum_text_checks_match_case_mismatch_and_missing() {
        let digest = encode_hex_lower(&Sha256::digest(b"hello"));
        let upper = digest.to_ascii_uppercase();
        assert!(
            verify_checksum_text(
                &format!("SHA256 (My App.zip) = {upper}"),
                "SHA256SUMS",
                "My App.zip",
                &digest
            )
            .is_ok()
        );
        assert!(
            verify_checksum_text(
                &format!("{digest} *My App.zip"),
                "SHA256SUMS",
                "My App.zip",
                &digest
            )
            .is_ok()
        );
        assert!(
            verify_checksum_text(
                &format!("{digest}  My App.zip"),
                "SHA256SUMS",
                "My App.zip",
                "0000000000000000000000000000000000000000000000000000000000000000"
            )
            .is_err()
        );
        assert!(
            verify_checksum_text(
                &format!("{digest}  Other.zip"),
                "SHA256SUMS",
                "My App.zip",
                &digest
            )
            .is_err()
        );
    }

    #[test]
    fn build_native_installer_args_handles_msi_nsis_powertoys_and_invalid_args() {
        let (prog, args) =
            build_native_installer_args(Path::new("app.msi"), InstallKind::Auto, None).unwrap();
        assert_eq!(prog, OsString::from("msiexec.exe"));
        assert_eq!(
            args,
            vec![
                OsString::from("/i"),
                OsString::from("app.msi"),
                OsString::from("/qn"),
                OsString::from("/norestart"),
            ]
        );

        let (prog, args) =
            build_native_installer_args(Path::new("setup.exe"), InstallKind::NsisInstaller, None)
                .unwrap();
        assert_eq!(prog, OsString::from("setup.exe"));
        assert_eq!(args, vec![OsString::from("/S")]);

        let pt_args = vec!["/quiet".to_string(), "/norestart".to_string()];
        let (prog, args) = build_native_installer_args(
            Path::new("PowerToysSetup.exe"),
            InstallKind::NsisInstaller,
            Some(&pt_args),
        )
        .unwrap();
        assert_eq!(prog, OsString::from("PowerToysSetup.exe"));
        assert_eq!(
            args,
            vec![OsString::from("/quiet"), OsString::from("/norestart")]
        );

        assert!(
            build_native_installer_args(
                Path::new("setup.msi"),
                InstallKind::MsiInstaller,
                Some(&["/i".to_string()])
            )
            .is_err()
        );
    }

    #[test]
    fn download_file_with_hash_rejects_cancelled_and_http_without_stray_file() {
        let tmp = TempDir::new().unwrap();
        let dest = tmp.path().join("asset.bin");
        let asset = ReleaseAsset {
            name: "asset.bin".into(),
            download_url: "http://example.invalid/asset.bin".into(),
            api_url: None,
            size: 16,
            content_type: None,
            download_count: 0,
        };

        let cancelled = AtomicBool::new(true);
        assert!(download_file_with_hash(&asset, &dest, None, &cancelled, &|_| {}).is_err());
        assert!(!dest.exists());

        let active = AtomicBool::new(false);
        assert!(download_file_with_hash(&asset, &dest, None, &active, &|_| {}).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn cross_drive_install_update_and_uninstall_when_configured() {
        let Some(alt_root_os) = std::env::var_os("SHELF_TEST_CROSS_DRIVE_DIR") else {
            return;
        };
        let alt_apps_dir = PathBuf::from(alt_root_os).join("apps");
        let c_tmp = TempDir::new().unwrap();
        let paths = StoragePaths::resolve(Some(c_tmp.path()), Some(&alt_apps_dir));
        assert_eq!(paths.staging_dir, alt_apps_dir.join(".staging"));
        paths.ensure_dirs().unwrap();
        let cfg = ShelfConfig {
            create_start_menu_shortcuts: false,
            ..Default::default()
        };

        // Portable EXE install -> update -> uninstall across root (C:) and apps_dir (D:).
        let exe_app = sample_app("xdrive-exe", "xdrive.exe");
        let stage1 = paths.staging_dir.join("xd-exe-1");
        fs::create_dir_all(&stage1).unwrap();
        let art1 = stage1.join("xdrive.exe");
        fs::write(&art1, b"xdrive-v1").unwrap();
        let rel1 = ReleaseInfo {
            repo: "me/app".into(),
            tag_name: "v1.0.0".into(),
            version: "1.0.0".into(),
            published_at: None,
            release_notes: String::new(),
            html_url: String::new(),
            selected_asset: None,
            checksum_asset: None,
            detected_kind: InstallKind::PortableExe,
            total_downloads: 0,
            platform_assets: Vec::new(),
            detected_oses: Vec::new(),
            etag: None,
            checked_at_unix: 0,
        };
        let inst1 = install_staged_artifact(
            &paths,
            &cfg,
            &exe_app,
            &rel1,
            &art1,
            "sha1",
            None,
            &stage1,
            |_| {},
        )
        .unwrap();
        assert_eq!(fs::read(&inst1.executable_path).unwrap(), b"xdrive-v1");

        let stage2 = paths.staging_dir.join("xd-exe-2");
        fs::create_dir_all(&stage2).unwrap();
        let art2 = stage2.join("xdrive.exe");
        fs::write(&art2, b"xdrive-v2").unwrap();
        let mut rel2 = rel1.clone();
        rel2.version = "2.0.0".into();
        let inst2 = install_staged_artifact(
            &paths,
            &cfg,
            &exe_app,
            &rel2,
            &art2,
            "sha2",
            Some(&inst1),
            &stage2,
            |_| {},
        )
        .unwrap();
        assert_eq!(fs::read(&inst2.executable_path).unwrap(), b"xdrive-v2");
        uninstall_app(&exe_app.name, &inst2, |_| {}).unwrap();
        assert!(!inst2.install_dir.exists());

        // Portable ZIP install -> uninstall across root (C:) and apps_dir (D:).
        let zip_app = sample_app("xdrive-zip", "tool.exe");
        let stage3 = paths.staging_dir.join("xd-zip-1");
        fs::create_dir_all(&stage3).unwrap();
        let zip_path = stage3.join("tool-portable.zip");
        make_zip(&zip_path, &[("tool-1.0/tool.exe", b"zip-bin")]);
        let mut zip_rel = rel1;
        zip_rel.detected_kind = InstallKind::PortableZip;
        let inst_zip = install_staged_artifact(
            &paths,
            &cfg,
            &zip_app,
            &zip_rel,
            &zip_path,
            "sha3",
            None,
            &stage3,
            |_| {},
        )
        .unwrap();
        assert_eq!(fs::read(&inst_zip.executable_path).unwrap(), b"zip-bin");
        uninstall_app(&zip_app.name, &inst_zip, |_| {}).unwrap();
        assert!(!inst_zip.install_dir.exists());
    }

    #[test]
    fn tar_gz_extraction_and_symlink_safety() {
        let tmp = TempDir::new().unwrap();
        let tar_gz = tmp.path().join("sample.tar.gz");
        {
            let file = fs::File::create(&tar_gz).unwrap();
            let enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            let mut builder = tar::Builder::new(enc);
            let payload = b"hello-tar";
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "app/bin/tool", &payload[..])
                .unwrap();
            let enc = builder.into_inner().unwrap();
            enc.finish().unwrap();
        }
        let out = tmp.path().join("out");
        extract_tar_safe(&tar_gz, &out).unwrap();
        assert_eq!(fs::read(out.join("app/bin/tool")).unwrap(), b"hello-tar");

        // Relative symlink containment check.
        assert!(is_safe_internal_symlink(
            Path::new("Shelf.app/Contents/Frameworks/Foo.framework/Foo"),
            Path::new("Versions/Current/Foo")
        ));
        assert!(!is_safe_internal_symlink(
            Path::new("Shelf.app/Contents/evil"),
            Path::new("../../../../etc/passwd")
        ));
        assert!(!is_safe_internal_symlink(
            Path::new("Shelf.app/Contents/abs"),
            Path::new("/etc/passwd")
        ));

        // Tar-Slip rejection test (craft raw GNU header with `../escape.txt` since tar::Builder blocks it).
        let evil_tar = tmp.path().join("evil.tar");
        {
            let mut raw = [0u8; 1024];
            let path_bytes = b"../escape.txt";
            raw[..path_bytes.len()].copy_from_slice(path_bytes);
            raw[100..108].copy_from_slice(b"0000644\0");
            raw[108..116].copy_from_slice(b"0000000\0");
            raw[116..124].copy_from_slice(b"0000000\0");
            raw[124..136].copy_from_slice(b"00000000003\0");
            raw[136..148].copy_from_slice(b"00000000000\0");
            raw[148..156].copy_from_slice(b"        ");
            raw[156] = b'0';
            raw[257..263].copy_from_slice(b"ustar ");
            raw[263..265].copy_from_slice(b" \0");
            let cksum: u32 = raw[..512].iter().map(|&b| b as u32).sum();
            let cksum_str = format!("{cksum:06o}\0 ");
            raw[148..156].copy_from_slice(cksum_str.as_bytes());
            raw[512..515].copy_from_slice(b"bad");
            let mut buf = Vec::with_capacity(2048);
            buf.extend_from_slice(&raw);
            buf.extend_from_slice(&[0u8; 1024]);
            fs::write(&evil_tar, buf).unwrap();
        }
        assert!(extract_tar_safe(&evil_tar, &tmp.path().join("evil_out")).is_err());
    }
}
