use super::model::{
    Catalog, CatalogApp, ReadmeCacheEntry, ReleaseCache, RepoCache, ShelfConfig,
    ShelfExportBundle, ShelfState, unix_now,
};
use crate::platform;
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Resolved directory layout for Shelf persistence and managed apps.
#[derive(Debug, Clone)]
pub struct StoragePaths {
    pub root: PathBuf,
    pub apps_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub icons_dir: PathBuf,
    pub readme_cache_dir: PathBuf,
    pub staging_dir: PathBuf,
    pub config_file: PathBuf,
    pub secrets_file: PathBuf,
    pub state_file: PathBuf,
    pub cached_catalog_file: PathBuf,
    pub cached_releases_file: PathBuf,
    pub cached_repos_file: PathBuf,
}

impl StoragePaths {
    /// Resolve paths from explicit root, `SHELF_DATA_DIR`, or `%LOCALAPPDATA%\Shelf`.
    pub fn resolve(override_root: Option<&Path>, config_apps_dir: Option<&Path>) -> Self {
        let root = override_root
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("SHELF_DATA_DIR").map(PathBuf::from))
            .unwrap_or_else(default_data_root);

        let apps_dir = config_apps_dir
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("apps"));
        let cache_dir = root.join("cache");
        let icons_dir = cache_dir.join("icons");
        let readme_cache_dir = cache_dir.join("readme");
        let staging_dir = root.join("staging");

        Self {
            config_file: root.join("config.json"),
            secrets_file: root.join("secrets.dpapi"),
            state_file: root.join("state.json"),
            cached_catalog_file: cache_dir.join("catalog.json"),
            cached_releases_file: cache_dir.join("releases.json"),
            cached_repos_file: cache_dir.join("repos.json"),
            root,
            apps_dir,
            cache_dir,
            icons_dir,
            readme_cache_dir,
            staging_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<(), String> {
        for dir in [
            &self.root,
            &self.apps_dir,
            &self.cache_dir,
            &self.icons_dir,
            &self.readme_cache_dir,
            &self.staging_dir,
        ] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Failed to create directory {}: {e}", dir.display()))?;
        }
        Ok(())
    }

    /// Re-apply a custom `apps_dir` override from config without changing `root`.
    pub fn with_apps_dir(&self, apps_dir: Option<&Path>) -> Self {
        let mut copy = self.clone();
        copy.apps_dir = apps_dir
            .map(PathBuf::from)
            .unwrap_or_else(|| self.root.join("apps"));
        copy
    }
}

fn default_data_root() -> PathBuf {
    if let Some(base) = directories::BaseDirs::new() {
        return base.data_local_dir().join("Shelf");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".shelf-data")
}

/// Write bytes atomically by writing a sibling temp file, syncing, and renaming.
pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }

    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("shelf.tmp");
    let temp_path = path.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));

    {
        let mut file = fs::File::create(&temp_path)
            .map_err(|e| format!("Failed to create temp file {}: {e}", temp_path.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write temp file {}: {e}", temp_path.display()))?;
        let _ = file.sync_all();
    }

    replace_file(&temp_path, path)
}

fn replace_file(src: &Path, dst: &Path) -> Result<(), String> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(first_err) => {
            if !dst.exists() {
                let _ = fs::remove_file(src);
                return Err(format!(
                    "Failed to move {} -> {}: {first_err}",
                    src.display(),
                    dst.display()
                ));
            }
            let backup = dst.with_file_name(format!(
                ".{}.bak.{}",
                dst.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
                TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            fs::rename(dst, &backup).map_err(|e| {
                let _ = fs::remove_file(src);
                format!("Failed to prepare replacement for {}: {e}", dst.display())
            })?;
            match fs::rename(src, dst) {
                Ok(()) => {
                    let _ = fs::remove_file(&backup);
                    Ok(())
                }
                Err(err) => {
                    let _ = fs::rename(&backup, dst);
                    let _ = fs::remove_file(src);
                    Err(format!("Failed to replace {}: {err}", dst.display()))
                }
            }
        }
    }
}

pub fn read_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("Invalid JSON in {}: {e}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(format!("Failed to read {}: {err}", path.display())),
    }
}

pub fn read_json_optional<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("Invalid JSON in {}: {e}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("Failed to read {}: {err}", path.display())),
    }
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| format!("Failed to serialize {}: {e}", path.display()))?;
    write_bytes_atomic(path, &bytes)
}

pub fn load_config(paths: &StoragePaths) -> Result<ShelfConfig, String> {
    read_json_or_default(&paths.config_file)
}

pub fn save_config(paths: &StoragePaths, config: &ShelfConfig) -> Result<(), String> {
    write_json_atomic(&paths.config_file, config)
}

/// Loads the GitHub token encrypted via Windows DPAPI from `secrets.dpapi`.
pub fn load_github_token(paths: &StoragePaths) -> Option<String> {
    let bytes = fs::read(&paths.secrets_file).ok()?;
    let decrypted = platform::unprotect_secret(&bytes).ok()?;
    let trimmed = decrypted.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Encrypts and persists an optional GitHub token to `secrets.dpapi` (or deletes it if empty).
pub fn save_github_token(paths: &StoragePaths, token: Option<&str>) -> Result<(), String> {
    match token.map(str::trim).filter(|s| !s.is_empty()) {
        Some(tok) => {
            let encrypted = platform::protect_secret(tok)?;
            write_bytes_atomic(&paths.secrets_file, &encrypted)
        }
        None => {
            if paths.secrets_file.exists() {
                fs::remove_file(&paths.secrets_file)
                    .map_err(|e| format!("Failed removing {}: {e}", paths.secrets_file.display()))?;
            }
            Ok(())
        }
    }
}

/// Loads `config.json` and DPAPI-protected token, migrating any legacy plaintext token in `config.json`.
pub fn load_config_and_token(paths: &StoragePaths) -> Result<ShelfConfig, String> {
    let mut config = load_config(paths)?;
    if let Some(legacy_token) = config
        .github_token
        .take()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        save_github_token(paths, Some(&legacy_token))?;
        save_config(paths, &config)?;
        config.github_token = Some(legacy_token);
    } else {
        config.github_token = load_github_token(paths);
    }
    Ok(config)
}

pub fn load_state(paths: &StoragePaths) -> Result<ShelfState, String> {
    read_json_or_default(&paths.state_file)
}

pub fn save_state(paths: &StoragePaths, state: &ShelfState) -> Result<(), String> {
    write_json_atomic(&paths.state_file, state)
}

pub fn load_release_cache(paths: &StoragePaths) -> ReleaseCache {
    read_json_or_default(&paths.cached_releases_file).unwrap_or_default()
}

pub fn save_release_cache(paths: &StoragePaths, cache: &ReleaseCache) -> Result<(), String> {
    write_json_atomic(&paths.cached_releases_file, cache)
}

pub fn load_repo_cache(paths: &StoragePaths) -> RepoCache {
    read_json_or_default(&paths.cached_repos_file).unwrap_or_default()
}

pub fn save_repo_cache(paths: &StoragePaths, cache: &RepoCache) -> Result<(), String> {
    write_json_atomic(&paths.cached_repos_file, cache)
}

fn readme_cache_path(paths: &StoragePaths, app_id: &str) -> PathBuf {
    let safe_id: String = app_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    paths.readme_cache_dir.join(format!("{safe_id}.json"))
}

pub fn load_readme_cache(paths: &StoragePaths, app_id: &str) -> Option<ReadmeCacheEntry> {
    read_json_optional(&readme_cache_path(paths, app_id))
        .ok()
        .flatten()
}

pub fn save_readme_cache(
    paths: &StoragePaths,
    app_id: &str,
    entry: &ReadmeCacheEntry,
) -> Result<(), String> {
    write_json_atomic(&readme_cache_path(paths, app_id), entry)
}

/// Clears cached metadata, READMEs, remote catalog cache, and icons without touching apps or settings.
pub fn clear_cache(paths: &StoragePaths) -> Result<(), String> {
    if paths.cache_dir.exists() {
        fs::remove_dir_all(&paths.cache_dir)
            .map_err(|e| format!("Failed clearing cache {}: {e}", paths.cache_dir.display()))?;
    }
    paths.ensure_dirs()
}

/// Exports only the user's local "My Apps" entries (no tokens, no settings, no local file paths).
pub fn export_my_apps(path: &Path, apps: &[CatalogApp]) -> Result<(), String> {
    let sanitized: Vec<CatalogApp> = apps
        .iter()
        .cloned()
        .map(|mut a| {
            a.user_added = true;
            a
        })
        .collect();
    let bundle = ShelfExportBundle {
        version: 1,
        exported_at_unix: unix_now(),
        apps: sanitized,
    };
    write_json_atomic(path, &bundle)
}

/// Imports personal apps from either a `ShelfExportBundle` or raw `Vec<CatalogApp>`.
pub fn import_my_apps(path: &Path) -> Result<Vec<CatalogApp>, String> {
    let bytes = fs::read(path)
        .map_err(|e| format!("Failed reading import file {}: {e}", path.display()))?;
    let mut apps = if let Ok(bundle) = serde_json::from_slice::<ShelfExportBundle>(&bytes) {
        bundle.apps
    } else {
        serde_json::from_slice::<Vec<CatalogApp>>(&bytes)
            .map_err(|e| format!("Invalid My Apps JSON in {}: {e}", path.display()))?
    };
    for app in &mut apps {
        app.user_added = true;
    }
    Ok(apps)
}

pub fn load_cached_remote_catalog(paths: &StoragePaths) -> Option<Catalog> {
    read_json_optional(&paths.cached_catalog_file)
        .ok()
        .flatten()
}

pub fn save_cached_remote_catalog(paths: &StoragePaths, catalog: &Catalog) -> Result<(), String> {
    write_json_atomic(&paths.cached_catalog_file, catalog)
}

/// Removes leftover `staging/*` and `apps/*.old` directories from interrupted runs.
pub fn cleanup_orphaned_staging(paths: &StoragePaths) {
    if let Ok(entries) = fs::read_dir(&paths.staging_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }

    if let Ok(entries) = fs::read_dir(&paths.apps_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let is_old = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".old"));
            if is_old {
                if p.is_dir() {
                    let _ = fs::remove_dir_all(&p);
                } else {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }
}

/// Recursively calculates directory size in bytes (best-effort).
pub fn dir_size_bytes(path: &Path) -> u64 {
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{InstallKind, InstalledApp};
    use tempfile::TempDir;

    #[test]
    fn atomic_state_round_trip() {
        let tmp = TempDir::new().unwrap();
        let paths = StoragePaths::resolve(Some(tmp.path()), None);
        paths.ensure_dirs().unwrap();

        let mut state = ShelfState::default();
        state.installed.insert(
            "clipoxide".into(),
            InstalledApp {
                id: "clipoxide".into(),
                version: "0.1.0".into(),
                install_kind: InstallKind::PortableExe,
                install_dir: paths.apps_dir.join("clipoxide"),
                executable_path: paths.apps_dir.join("clipoxide/clipoxide.exe"),
                uninstall_command: None,
                sha256: Some("abc".into()),
                shortcuts: Vec::new(),
                installed_at_unix: 12345,
            },
        );

        save_state(&paths, &state).unwrap();
        // Overwrite again to exercise replacement path.
        save_state(&paths, &state).unwrap();

        let loaded = load_state(&paths).unwrap();
        assert_eq!(loaded, state);
    }

    #[test]
    fn dpapi_token_migrates_out_of_config_json() {
        let tmp = TempDir::new().unwrap();
        let paths = StoragePaths::resolve(Some(tmp.path()), None);
        paths.ensure_dirs().unwrap();

        // Simulate legacy config.json containing a plaintext token.
        let legacy_json = r#"{
            "catalog_url": null,
            "apps_dir": null,
            "github_token": "ghp_test_secret_12345",
            "custom_apps": [],
            "hidden_app_ids": [],
            "check_updates_on_startup": true,
            "create_start_menu_shortcuts": true,
            "shelf_self_repo": null
        }"#;
        fs::write(&paths.config_file, legacy_json).unwrap();

        let cfg = load_config_and_token(&paths).unwrap();
        assert_eq!(cfg.github_token.as_deref(), Some("ghp_test_secret_12345"));
        assert!(paths.secrets_file.exists());

        // Ensure config.json no longer stores the secret in plaintext.
        let rewritten = fs::read_to_string(&paths.config_file).unwrap();
        assert!(!rewritten.contains("ghp_test_secret_12345"));
        assert!(!rewritten.contains("github_token"));

        // Reloading reads token cleanly from secrets.dpapi.
        let reloaded = load_config_and_token(&paths).unwrap();
        assert_eq!(reloaded.github_token.as_deref(), Some("ghp_test_secret_12345"));

        // Removing token deletes secrets.dpapi.
        save_github_token(&paths, None).unwrap();
        assert!(!paths.secrets_file.exists());
        assert_eq!(load_github_token(&paths), None);
    }

    #[test]
    fn export_and_import_my_apps_has_no_secrets() {
        use crate::core::model::{AppSource, InstallKind};

        let tmp = TempDir::new().unwrap();
        let bundle_path = tmp.path().join("my-apps.json");
        let apps = vec![CatalogApp {
            id: "mytool".into(),
            name: "MyTool".into(),
            accent_split: None,
            tagline: "Custom utility".into(),
            author: "someone".into(),
            category: "Utilities".into(),
            accent: "#58A6FF".into(),
            icon_url: None,
            homepage: None,
            source: AppSource::GithubRelease {
                repo: "someone/mytool".into(),
                asset_patterns: vec![],
                exclude_patterns: vec![],
                checksum_patterns: vec![],
                executable: None,
                install_kind: InstallKind::Auto,
                silent_args: None,
            },
            user_added: true,
        }];

        export_my_apps(&bundle_path, &apps).unwrap();
        let raw = fs::read_to_string(&bundle_path).unwrap();
        assert!(!raw.contains("github_token"));
        assert!(!raw.contains("secrets"));

        let imported = import_my_apps(&bundle_path).unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].id, "mytool");
        assert!(imported[0].user_added);
    }
}
