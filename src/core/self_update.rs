use super::{
    github::{ReleaseFetchOutcome, build_api_agent, build_download_agent, fetch_latest_release, parse_expected_sha256},
    model::{AppSource, InstallKind, ReleaseInfo, TaskPhase, TaskProgress, is_update_available},
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Removes `<current_exe>.old` left behind by a previous self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_backup_path(&exe);
        if old.exists() {
            let _ = fs::remove_file(old);
        }
    }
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

/// Checks Shelf's configured GitHub repository for a newer version of Shelf itself.
pub fn check_shelf_update(repo: &str, token: Option<&str>) -> Result<Option<ReleaseInfo>, String> {
    let trimmed = repo.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let source = AppSource::GithubRelease {
        repo: trimmed.to_string(),
        asset_patterns: vec!["*shelf*windows*x86_64*.exe".into(), "*shelf*.exe".into()],
        exclude_patterns: vec!["*setup*".into(), "*.sha256".into(), "*arm64*".into()],
        checksum_patterns: vec!["*.sha256".into(), "*checksum*".into()],
        executable: Some("shelf.exe".into()),
        install_kind: InstallKind::PortableExe,
        silent_args: None,
    };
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

    let agent = build_download_agent();
    let mut req = agent
        .get(&asset.download_url)
        .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")));
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty())
        && asset.download_url.contains("api.github.com")
    {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }

    let mut resp = req
        .call()
        .map_err(|e| format!("Self-update download failed: {e}"))?;
    if resp.status().as_u16() != 200 {
        return Err(format!(
            "Self-update download returned HTTP {}",
            resp.status().as_u16()
        ));
    }

    let mut reader = resp.body_mut().as_reader();
    let mut out = fs::File::create(&staged)
        .map_err(|e| format!("Failed creating {}: {e}", staged.display()))?;

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut done: u64 = 0;

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(&staged);
            return Err("Self-update cancelled".into());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Self-update stream error: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])
            .map_err(|e| format!("Failed writing self-update: {e}"))?;
        hasher.update(&buf[..n]);
        done += n as u64;

        on_progress(TaskProgress {
            phase: TaskPhase::Downloading,
            bytes_done: done,
            bytes_total: (asset.size > 0).then_some(asset.size),
            message: format!("Updating Shelf ({})", super::model::format_bytes(done)),
        });
    }
    let _ = out.flush();
    drop(out);

    let sha = hex::encode(hasher.finalize());
    if let Some(cs) = &release.checksum_asset {
        let cs_agent = build_api_agent();
        let mut resp = cs_agent
            .get(&cs.download_url)
            .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")))
            .call()
            .map_err(|e| format!("Failed fetching Shelf checksum: {e}"))?;
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| format!("Failed reading Shelf checksum: {e}"))?;
        let expected = parse_expected_sha256(&text, &asset.name)
            .ok_or_else(|| "Checksum file missing Shelf entry".to_string())?;
        if !expected.eq_ignore_ascii_case(&sha) {
            let _ = fs::remove_file(&staged);
            return Err("Shelf self-update SHA-256 mismatch".into());
        }
    }

    apply_self_update_from_file(&current_exe, &staged)?;

    Command::new(&current_exe)
        .arg("--cleanup-old")
        .spawn()
        .map_err(|e| format!("Updated Shelf binary, but failed to relaunch: {e}"))?;

    Ok(())
}

#[allow(dead_code)]
fn _touch(_: ReleaseFetchOutcome) {}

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
}
