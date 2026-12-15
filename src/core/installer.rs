use super::{
    github::{build_api_agent, build_download_agent, parse_expected_sha256},
    model::{
        AppSource, CatalogApp, InstallKind, InstalledApp, ReleaseAsset, ReleaseInfo, ShelfConfig,
        TaskPhase, TaskProgress, unix_now,
    },
    storage::StoragePaths,
};
use crate::platform;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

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

    let asset = release
        .selected_asset
        .as_ref()
        .ok_or_else(|| format!("No compatible Windows release asset found for {}", app.name))?;

    let stage_root = paths
        .staging_dir
        .join(format!("{}-{}", app.id, unix_now()));
    fs::create_dir_all(&stage_root)
        .map_err(|e| format!("Failed creating staging dir: {e}"))?;

    let result = (|| {
        let artifact_path = stage_root.join(&asset.name);
        let computed_sha = download_file_with_hash(
            &asset.download_url,
            &artifact_path,
            asset.size,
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
    let AppSource::GithubRelease {
        executable,
        silent_args,
        ..
    } = &app.source;

    let kind = release.detected_kind;
    let payload_dir = stage_root.join("payload");
    fs::create_dir_all(&payload_dir)
        .map_err(|e| format!("Failed creating payload dir: {e}"))?;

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
            let staged_exe = payload_dir.join(&exe_name);
            fs::copy(artifact_path, &staged_exe)
                .map_err(|e| format!("Failed staging executable: {e}"))?;

            let target_dir = paths.apps_dir.join(&app.id);
            atomic_swap_dir(&payload_dir, &target_dir, &app.name)?;

            InstalledApp {
                id: app.id.clone(),
                version: release.version.clone(),
                install_kind: InstallKind::PortableExe,
                install_dir: target_dir.clone(),
                executable_path: target_dir.join(exe_name),
                uninstall_command: None,
                sha256: Some(computed_sha.to_string()),
                shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
                installed_at_unix: unix_now(),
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

            let target_dir = paths.apps_dir.join(&app.id);
            atomic_swap_dir(&payload_dir, &target_dir, &app.name)?;

            InstalledApp {
                id: app.id.clone(),
                version: release.version.clone(),
                install_kind: InstallKind::PortableZip,
                install_dir: target_dir.clone(),
                executable_path: target_dir.join(rel_exe),
                uninstall_command: None,
                sha256: Some(computed_sha.to_string()),
                shortcuts: existing.map(|e| e.shortcuts.clone()).unwrap_or_default(),
                installed_at_unix: unix_now(),
            }
        }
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
        ensure_start_menu_shortcut(app, &mut installed);
    }

    Ok(installed)
}

fn ensure_start_menu_shortcut(app: &CatalogApp, installed: &mut InstalledApp) {
    if let Some(dir) = platform::start_menu_shelf_dir() {
        let lnk = dir.join(format!("{}.lnk", app.name));
        if platform::create_shortcut(&installed.executable_path, &lnk, &app.tagline).is_ok()
            && !installed.shortcuts.contains(&lnk)
        {
            installed.shortcuts.push(lnk);
        }
    }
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
    let before = platform::snapshot_uninstall_registry();

    let mut cmd = if kind == InstallKind::MsiInstaller
        || artifact_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("msi"))
    {
        let mut c = Command::new("msiexec.exe");
        c.arg("/i").arg(artifact_path).arg("/qn").arg("/norestart");
        if let Some(extra) = silent_args {
            c.args(extra);
        }
        c
    } else {
        let mut c = Command::new(artifact_path);
        if let Some(extra) = silent_args {
            c.args(extra);
        } else {
            c.arg("/S");
        }
        c
    };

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
    let entry = platform::diff_uninstall_registry(&before, &after).or_else(|| {
        after.values().find(|e| {
            e.display_name
                .to_ascii_lowercase()
                .contains(&app.name.to_ascii_lowercase())
        }).cloned()
    });

    let exe_name = expected_exe.unwrap_or("app.exe");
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
        if let Some(icon_exe) = reg.display_icon.filter(|p| {
            p.exists()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        }) {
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
    })
}

fn default_programs_dir(app_name: &str) -> PathBuf {
    directories::BaseDirs::new()
        .map(|b| b.data_local_dir().join("Programs").join(app_name))
        .unwrap_or_else(|| PathBuf::from(app_name))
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

    for shortcut in &installed.shortcuts {
        platform::remove_shortcut(shortcut);
    }

    if installed.install_kind.is_portable() || installed.uninstall_command.is_none() {
        if installed.install_dir.exists() {
            // Rename first so a locked running executable fails cleanly before deleting sibling files.
            let trash = installed.install_dir.with_extension("old");
            if trash.exists() {
                let _ = fs::remove_dir_all(&trash);
            }
            if let Err(err) = fs::rename(&installed.install_dir, &trash) {
                if err.kind() == std::io::ErrorKind::PermissionDenied {
                    return Err(format!(
                        "{app_name} appears to be running. Close it and try uninstalling again."
                    ));
                }
                return Err(format!(
                    "Failed removing {}: {err}",
                    installed.install_dir.display()
                ));
            }
            if let Err(err) = fs::remove_dir_all(&trash) {
                let _ = fs::rename(&trash, &installed.install_dir);
                return Err(format!(
                    "Could not finish deleting {app_name} files: {err}"
                ));
            }
        }
        return Ok(());
    }

    if let Some(cmd) = &installed.uninstall_command {
        let mut adjusted = cmd.clone();
        if !adjusted.to_ascii_lowercase().contains("/s")
            && !adjusted.to_ascii_lowercase().contains("/qn")
            && adjusted.to_ascii_lowercase().contains("uninstall")
        {
            adjusted.push_str(" /S");
        }
        platform::run_silent_command(&adjusted)?;
    }

    Ok(())
}

fn download_file_with_hash(
    url: &str,
    dest: &Path,
    expected_size: u64,
    token: Option<&str>,
    cancel: &AtomicBool,
    on_progress: &impl Fn(TaskProgress),
) -> Result<String, String> {
    let agent = build_download_agent();
    let mut req = agent
        .get(url)
        .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")));
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty())
        && url.contains("api.github.com")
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
        .or((expected_size > 0).then_some(expected_size));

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

    Ok(hex::encode(hasher.finalize()))
}

pub fn verify_remote_checksum(
    checksum_asset: &ReleaseAsset,
    target_filename: &str,
    computed_sha: &str,
    token: Option<&str>,
) -> Result<(), String> {
    let agent = build_api_agent();
    let mut req = agent
        .get(&checksum_asset.download_url)
        .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")));
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty())
        && checksum_asset.download_url.contains("api.github.com")
    {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }

    let mut resp = req
        .call()
        .map_err(|e| format!("Failed fetching checksum {}: {e}", checksum_asset.name))?;
    if resp.status().as_u16() != 200 {
        return Err(format!(
            "Checksum download HTTP {}",
            resp.status().as_u16()
        ));
    }

    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Failed reading checksum file: {e}"))?;

    let expected = parse_expected_sha256(&text, target_filename).ok_or_else(|| {
        format!(
            "Checksum asset {} did not contain an entry for {target_filename}",
            checksum_asset.name
        )
    })?;

    if !expected.eq_ignore_ascii_case(computed_sha) {
        return Err(format!(
            "SHA-256 verification failed for {target_filename} (expected {expected}, got {computed_sha})"
        ));
    }

    Ok(())
}

/// Safely extracts a ZIP archive into `dest`, rejecting path traversal (Zip-Slip).
pub fn extract_zip_safe(zip_path: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("Failed creating extract dir: {e}"))?;
    let file = fs::File::open(zip_path)
        .map_err(|e| format!("Failed opening archive {}: {e}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Invalid ZIP archive {}: {e}", zip_path.display()))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading ZIP entry #{i}: {e}"))?;

        let rel = entry
            .enclosed_name()
            .ok_or_else(|| format!("Rejected unsafe ZIP entry path: {}", entry.name()))?
            .to_path_buf();

        // Extra defense-in-depth check on path components.
        if rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(format!("Rejected unsafe ZIP path: {}", rel.display()));
        }

        let out_path = dest.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed creating extracted dir {}: {e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating parent dir {}: {e}", parent.display()))?;
            }
            let mut out_file = fs::File::create(&out_path)
                .map_err(|e| format!("Failed creating {}: {e}", out_path.display()))?;
            std::io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Failed extracting {}: {e}", out_path.display()))?;
        }
    }

    Ok(())
}

fn unwrap_single_root_dir(dir: &Path) -> Result<PathBuf, String> {
    let entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("Failed inspecting extracted dir: {e}"))?
        .filter_map(Result::ok)
        .collect();
    if entries.len() == 1 && entries[0].path().is_dir() {
        return Ok(entries[0].path());
    }
    Ok(dir.to_path_buf())
}

fn move_dir_contents(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("Dir entry error: {e}"))?;
        let target = dst.join(entry.file_name());
        fs::rename(entry.path(), &target)
            .map_err(|e| format!("Failed moving {} -> {}: {e}", entry.path().display(), target.display()))?;
    }
    Ok(())
}

/// Atomically swaps `payload_dir` into `target_dir`, rolling back if activation fails.
pub fn atomic_swap_dir(payload_dir: &Path, target_dir: &Path, app_name: &str) -> Result<(), String> {
    if let Some(parent) = target_dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating apps dir {}: {e}", parent.display()))?;
    }

    if !target_dir.exists() {
        return fs::rename(payload_dir, target_dir)
            .map_err(|e| format!("Failed placing {app_name} into {}: {e}", target_dir.display()));
    }

    let backup = target_dir.with_extension("old");
    if backup.exists() {
        let _ = fs::remove_dir_all(&backup);
    }

    if let Err(err) = fs::rename(target_dir, &backup) {
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            return Err(format!(
                "{app_name} appears to be running. Please close it before updating."
            ));
        }
        return Err(format!("Failed preparing update swap for {app_name}: {err}"));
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

/// Locates the main `.exe` relative to `root`, matching `preferred` or falling back to largest shallowest `.exe`.
pub fn find_main_executable(root: &Path, preferred: Option<&str>) -> Result<PathBuf, String> {
    let mut exes: Vec<(usize, u64, PathBuf)> = Vec::new();
    collect_exes(root, root, 0, &mut exes);

    if exes.is_empty() {
        return Err(format!("No .exe found inside {}", root.display()));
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

fn collect_exes(root: &Path, cur: &Path, depth: usize, out: &mut Vec<(usize, u64, PathBuf)>) {
    let Ok(entries) = fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_exes(root, &path, depth + 1, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            && let Ok(rel) = path.strip_prefix(root)
        {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push((depth, size, rel.to_path_buf()));
        }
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
            accent_split: None,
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
            },
            user_added: false,
        }
    }

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let f = fs::File::create(path).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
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
                size: 9,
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
            windows_assets: Vec::new(),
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
        assert_eq!(fs::read(&installed.executable_path).unwrap(), b"notepad-exe");

        // Zip-Slip check
        let evil_zip = tmp.path().join("evil.zip");
        make_zip(&evil_zip, &[("../escaped.txt", b"bad")]);
        let evil_dest = tmp.path().join("evil_out");
        assert!(extract_zip_safe(&evil_zip, &evil_dest).is_err());
        assert!(!tmp.path().join("escaped.txt").exists());
    }
}
