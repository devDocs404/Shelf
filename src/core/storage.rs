use super::model::{
    Catalog, CatalogApp, ReadmeCacheEntry, ReleaseCache, RepoCache, ShelfConfig, ShelfExportBundle,
    ShelfState, unix_now, validate_catalog, validate_catalog_app,
};
use crate::platform;
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
pub(crate) const MAX_WALK_DEPTH: usize = 32;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Resolved directory layout for Shelf persistence and managed apps.
#[derive(Debug, Clone)]
pub struct StoragePaths {
    pub root: PathBuf,
    pub apps_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub icons_dir: PathBuf,
    pub readme_cache_dir: PathBuf,
    pub screenshots_dir: PathBuf,
    pub staging_dir: PathBuf,
    pub config_file: PathBuf,
    pub secrets_file: PathBuf,
    pub state_file: PathBuf,
    pub cached_catalog_file: PathBuf,
    pub cached_personal_shelf_file: PathBuf,
    pub cached_personal_shelf_meta_file: PathBuf,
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
        let screenshots_dir = cache_dir.join("screenshots");
        let staging_dir = apps_dir.join(".staging");

        Self {
            config_file: root.join("config.json"),
            secrets_file: root.join("secrets.dpapi"),
            state_file: root.join("state.json"),
            cached_catalog_file: cache_dir.join("catalog.json"),
            cached_personal_shelf_file: cache_dir.join("personal-shelf.json"),
            cached_personal_shelf_meta_file: cache_dir.join("personal-shelf-meta.json"),
            cached_releases_file: cache_dir.join("releases.json"),
            cached_repos_file: cache_dir.join("repos.json"),
            root,
            apps_dir,
            cache_dir,
            icons_dir,
            readme_cache_dir,
            screenshots_dir,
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
            &self.screenshots_dir,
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
        copy.staging_dir = copy.apps_dir.join(".staging");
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
    write_bytes_replacing(path, bytes, true)
}

/// For files Shelf can fetch again: still replaced in one step, but without waiting for the
/// disk. After a power cut the worst case is an unreadable cache, which loads as empty.
fn write_cache_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec(value)
        .map_err(|e| format!("Failed to serialize {}: {e}", path.display()))?;
    write_bytes_replacing(path, &bytes, false)
}

fn write_bytes_replacing(path: &Path, bytes: &[u8], sync: bool) -> Result<(), String> {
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

    let write_res = (|| {
        let mut file = fs::File::create(&temp_path)
            .map_err(|e| format!("Failed to create temp file {}: {e}", temp_path.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write temp file {}: {e}", temp_path.display()))?;
        if sync {
            let _ = file.sync_all();
        }
        Ok::<(), String>(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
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

pub const CONFIG_WRITE_BLOCKED_MSG: &str =
    "Refusing to overwrite unreadable config.json; fix or remove it and restart Shelf.";
pub const STATE_WRITE_BLOCKED_MSG: &str =
    "Refusing to overwrite unreadable state.json; fix or remove it and restart Shelf.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadOutcome<T> {
    pub value: T,
    pub load_error: Option<String>,
    pub backup_path: Option<PathBuf>,
}

/// Copies an unreadable config/state file to a sibling `.corrupt.<ts>` backup without modifying it.
pub fn backup_unreadable_file(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let file_name = path.file_name()?.to_str()?;
    let ts = unix_now();
    let mut backup = path.with_file_name(format!("{file_name}.corrupt.{ts}"));
    if backup.exists() {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        backup = path.with_file_name(format!("{file_name}.corrupt.{ts}.{seq}"));
    }
    fs::copy(path, &backup).ok()?;
    Some(backup)
}

pub fn load_config_safely(paths: &StoragePaths) -> LoadOutcome<ShelfConfig> {
    match load_config_and_token(paths) {
        Ok(value) => LoadOutcome {
            value,
            load_error: None,
            backup_path: None,
        },
        Err(err) => {
            let backup_path = backup_unreadable_file(&paths.config_file);
            let value = ShelfConfig {
                github_token: load_github_token(paths),
                ..Default::default()
            };
            LoadOutcome {
                value,
                load_error: Some(err),
                backup_path,
            }
        }
    }
}

pub fn load_state_safely(paths: &StoragePaths) -> LoadOutcome<ShelfState> {
    match load_state(paths) {
        Ok(value) => LoadOutcome {
            value,
            load_error: None,
            backup_path: None,
        },
        Err(err) => {
            let backup_path = backup_unreadable_file(&paths.state_file);
            LoadOutcome {
                value: ShelfState::default(),
                load_error: Some(err),
                backup_path,
            }
        }
    }
}

pub fn save_config_guarded(
    paths: &StoragePaths,
    config: &ShelfConfig,
    load_failed: bool,
) -> Result<(), String> {
    if load_failed {
        return Err(CONFIG_WRITE_BLOCKED_MSG.into());
    }
    save_config(paths, config)
}

pub fn save_state_guarded(
    paths: &StoragePaths,
    state: &ShelfState,
    load_failed: bool,
) -> Result<(), String> {
    if load_failed {
        return Err(STATE_WRITE_BLOCKED_MSG.into());
    }
    save_state(paths, state)
}

pub fn load_config(paths: &StoragePaths) -> Result<ShelfConfig, String> {
    read_json_or_default(&paths.config_file)
}

pub fn save_config(paths: &StoragePaths, config: &ShelfConfig) -> Result<(), String> {
    write_json_atomic(&paths.config_file, config)
}

fn secret_account_key(paths: &StoragePaths) -> String {
    if paths.root == default_data_root() {
        return "github-token".to_string();
    }
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(paths.root.to_string_lossy().as_bytes());
    let mut hex = String::with_capacity(16);
    for b in &hash[..8] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    format!("github-token-{hex}")
}

/// Loads the GitHub token from OS-native secure storage (DPAPI / macOS Keychain / Secret Service).
pub fn load_github_token(paths: &StoragePaths) -> Option<String> {
    let key = secret_account_key(paths);
    let decrypted = platform::load_secret(&key, &paths.secrets_file)?;
    let trimmed = decrypted.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Persists an optional GitHub token in OS-native secure storage (or deletes it if empty).
pub fn save_github_token(paths: &StoragePaths, token: Option<&str>) -> Result<(), String> {
    let key = secret_account_key(paths);
    match token.map(str::trim).filter(|s| !s.is_empty()) {
        Some(tok) => platform::store_secret(&key, &paths.secrets_file, tok),
        None => platform::delete_secret(&key, &paths.secrets_file),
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
    write_cache_json(&paths.cached_releases_file, cache)
}

pub fn load_repo_cache(paths: &StoragePaths) -> RepoCache {
    read_json_or_default(&paths.cached_repos_file).unwrap_or_default()
}

pub fn save_repo_cache(paths: &StoragePaths, cache: &RepoCache) -> Result<(), String> {
    write_cache_json(&paths.cached_repos_file, cache)
}

fn readme_cache_path(paths: &StoragePaths, app_id: &str) -> PathBuf {
    let safe_id: String = app_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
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
    write_cache_json(&readme_cache_path(paths, app_id), entry)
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
        schema_version: 1,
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
        validate_catalog_app(app)?;
        app.user_added = true;
    }
    Ok(apps)
}

pub fn load_cached_remote_catalog(paths: &StoragePaths) -> Option<Catalog> {
    read_json_optional(&paths.cached_catalog_file)
        .ok()
        .flatten()
        .filter(|cat| validate_catalog(cat).is_ok())
}

pub fn save_cached_remote_catalog(paths: &StoragePaths, catalog: &Catalog) -> Result<(), String> {
    write_cache_json(&paths.cached_catalog_file, catalog)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct PersonalShelfCacheMeta {
    pub url: String,
    pub etag: Option<String>,
    pub checked_at_unix: u64,
}

pub fn load_cached_personal_shelf(
    paths: &StoragePaths,
) -> (Vec<CatalogApp>, Option<PersonalShelfCacheMeta>) {
    let meta = read_json_optional::<PersonalShelfCacheMeta>(&paths.cached_personal_shelf_meta_file)
        .ok()
        .flatten();
    let apps = read_json_optional::<Vec<CatalogApp>>(&paths.cached_personal_shelf_file)
        .ok()
        .flatten()
        .map(|mut list| {
            list.retain(|a| super::model::validate_catalog_app(a).is_ok());
            for a in &mut list {
                a.user_added = true;
                a.from_personal_sync = true;
            }
            list
        })
        .unwrap_or_default();
    (apps, meta)
}

pub fn save_cached_personal_shelf(
    paths: &StoragePaths,
    apps: &[CatalogApp],
    meta: &PersonalShelfCacheMeta,
) -> Result<(), String> {
    write_cache_json(&paths.cached_personal_shelf_file, &apps)?;
    write_cache_json(&paths.cached_personal_shelf_meta_file, meta)
}

pub fn clear_cached_personal_shelf(paths: &StoragePaths) {
    let _ = fs::remove_file(&paths.cached_personal_shelf_file);
    let _ = fs::remove_file(&paths.cached_personal_shelf_meta_file);
}

/// Returns true if `path` is a symlink or (on Windows) a reparse point such as a junction.
pub(crate) fn is_symlink_or_reparse(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| is_link(&meta))
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return true;
    }
    meta.file_type().is_symlink()
}

fn clear_dir_entries(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if is_symlink_or_reparse(&p) {
            if fs::remove_dir(&p).is_err() {
                let _ = fs::remove_file(&p);
            }
        } else if p.is_dir() {
            let _ = fs::remove_dir_all(&p);
        } else {
            let _ = fs::remove_file(&p);
        }
    }
}

/// Removes leftover staging entries (including legacy `root/staging`) and `apps/*.old` backups.
pub fn cleanup_orphaned_staging(paths: &StoragePaths) {
    clear_dir_entries(&paths.staging_dir);
    let legacy_staging = paths.root.join("staging");
    if legacy_staging != paths.staging_dir && legacy_staging.exists() {
        clear_dir_entries(&legacy_staging);
    }

    if let Ok(entries) = fs::read_dir(&paths.apps_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let is_old = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".old"));
            if is_old {
                if is_symlink_or_reparse(&p) {
                    if fs::remove_dir(&p).is_err() {
                        let _ = fs::remove_file(&p);
                    }
                } else if p.is_dir() {
                    let _ = fs::remove_dir_all(&p);
                } else {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }
}

/// Recursively calculates directory size in bytes (best-effort, skipping symlinks/junctions).
pub fn dir_size_bytes(path: &Path) -> u64 {
    match fs::symlink_metadata(path) {
        Ok(meta) if is_link(&meta) => 0,
        Ok(meta) if meta.is_file() => meta.len(),
        Ok(meta) if meta.is_dir() => dir_entries_size(path, 0),
        _ => 0,
    }
}

fn dir_entries_size(dir: &Path, depth: usize) -> u64 {
    if depth > MAX_WALK_DEPTH {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        // On Windows this comes with the listing itself, so files cost no further disk access.
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if is_link(&meta) {
            continue;
        }
        let size = if meta.is_dir() {
            dir_entries_size(&entry.path(), depth + 1)
        } else {
            meta.len()
        };
        total = total.saturating_add(size);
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
                name: Some("ClipOxide".into()),
                author: Some("devDocs404".into()),
                repo: Some("devDocs404/ClipOxide".into()),
                was_community: true,
            },
        );

        save_state(&paths, &state).unwrap();
        // Overwrite again to exercise replacement path.
        save_state(&paths, &state).unwrap();

        let loaded = load_state(&paths).unwrap();
        assert_eq!(loaded, state);
    }

    #[test]
    fn token_migrates_out_of_config_json() {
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
        // Elsewhere the token goes to the system's keyring.
        #[cfg(windows)]
        assert!(paths.secrets_file.exists());

        // Ensure config.json no longer stores the secret in plaintext.
        let rewritten = fs::read_to_string(&paths.config_file).unwrap();
        assert!(!rewritten.contains("ghp_test_secret_12345"));
        assert!(!rewritten.contains("github_token"));

        // Reloading reads the token from where it went.
        let reloaded = load_config_and_token(&paths).unwrap();
        assert_eq!(
            reloaded.github_token.as_deref(),
            Some("ghp_test_secret_12345")
        );

        // Removing the token leaves nothing behind.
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
                platforms: std::collections::BTreeMap::new(),
            },
            user_added: true,
            from_personal_sync: false,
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

    #[test]
    fn import_and_cached_catalog_reject_path_traversal() {
        use crate::core::model::{AppSource, InstallKind};

        let tmp = TempDir::new().unwrap();
        let paths = StoragePaths::resolve(Some(tmp.path()), None);
        paths.ensure_dirs().unwrap();

        let make_app = |id: &str, exe: Option<&str>| CatalogApp {
            id: id.into(),
            name: "Bad".into(),
            tagline: "bad".into(),
            author: "me".into(),
            category: "Utilities".into(),
            accent: "#58A6FF".into(),
            icon_url: None,
            homepage: None,
            source: AppSource::GithubRelease {
                repo: "me/bad".into(),
                asset_patterns: vec![],
                exclude_patterns: vec![],
                checksum_patterns: vec![],
                executable: exe.map(str::to_string),
                install_kind: InstallKind::Auto,
                silent_args: None,
                platforms: std::collections::BTreeMap::new(),
            },
            user_added: true,
            from_personal_sync: false,
        };

        for bad in [
            make_app("../escape", None),
            make_app(r"C:\escape", None),
            make_app("safe", Some("../evil.exe")),
        ] {
            let p = tmp.path().join("bad-import.json");
            write_json_atomic(&p, &vec![bad]).unwrap();
            assert!(import_my_apps(&p).is_err());
        }

        let bundle_path = tmp.path().join("bad-bundle.json");
        let bundle = ShelfExportBundle {
            schema_version: 1,
            version: 1,
            exported_at_unix: 0,
            apps: vec![make_app("../escape", None)],
        };
        write_json_atomic(&bundle_path, &bundle).unwrap();
        assert!(import_my_apps(&bundle_path).is_err());

        let poisoned = Catalog {
            version: 1,
            name: "Poisoned".into(),
            apps: vec![make_app("../escape", None)],
            removed_apps: Vec::new(),
        };
        save_cached_remote_catalog(&paths, &poisoned).unwrap();
        assert!(load_cached_remote_catalog(&paths).is_none());
    }

    #[test]
    fn corrupt_config_and_state_are_backed_up_and_not_overwritten() {
        let tmp = TempDir::new().unwrap();
        let paths = StoragePaths::resolve(Some(tmp.path()), None);
        paths.ensure_dirs().unwrap();

        // Fresh directory loads cleanly without errors or backups.
        let fresh_cfg = load_config_safely(&paths);
        assert!(fresh_cfg.load_error.is_none());
        assert!(fresh_cfg.backup_path.is_none());
        assert!(save_config_guarded(&paths, &fresh_cfg.value, false).is_ok());

        let fresh_state = load_state_safely(&paths);
        assert!(fresh_state.load_error.is_none());
        assert!(fresh_state.backup_path.is_none());
        assert!(save_state_guarded(&paths, &fresh_state.value, false).is_ok());

        // Corrupt config preserves DPAPI token in memory, creates backup, and refuses overwrite.
        save_github_token(&paths, Some("ghp_keep_me")).unwrap();
        let bad_cfg = b"{ not valid json";
        fs::write(&paths.config_file, bad_cfg).unwrap();
        let cfg_outcome = load_config_safely(&paths);
        assert!(cfg_outcome.load_error.is_some());
        assert_eq!(
            cfg_outcome.value.github_token.as_deref(),
            Some("ghp_keep_me")
        );
        let cfg_backup = cfg_outcome.backup_path.expect("config backup created");
        assert_eq!(fs::read(&cfg_backup).unwrap(), bad_cfg);
        assert!(save_config_guarded(&paths, &cfg_outcome.value, true).is_err());
        assert_eq!(fs::read(&paths.config_file).unwrap(), bad_cfg);

        // Corrupt state creates backup and refuses overwrite.
        let bad_state = b"{ broken state";
        fs::write(&paths.state_file, bad_state).unwrap();
        let state_outcome = load_state_safely(&paths);
        assert!(state_outcome.load_error.is_some());
        let state_backup = state_outcome.backup_path.expect("state backup created");
        assert_eq!(fs::read(&state_backup).unwrap(), bad_state);
        assert!(save_state_guarded(&paths, &state_outcome.value, true).is_err());
        assert_eq!(fs::read(&paths.state_file).unwrap(), bad_state);
    }

    #[test]
    fn staging_dir_tracks_apps_dir_and_cleans_legacy_staging() {
        let root_tmp = TempDir::new().unwrap();
        let apps_tmp = TempDir::new().unwrap();

        let resolved = StoragePaths::resolve(Some(root_tmp.path()), Some(apps_tmp.path()));
        assert_eq!(resolved.staging_dir, apps_tmp.path().join(".staging"));

        let base = StoragePaths::resolve(Some(root_tmp.path()), None);
        assert_eq!(base.staging_dir, base.apps_dir.join(".staging"));
        let overridden = base.with_apps_dir(Some(apps_tmp.path()));
        assert_eq!(overridden.staging_dir, apps_tmp.path().join(".staging"));
        overridden.ensure_dirs().unwrap();

        let new_leftover = overridden.staging_dir.join("new-temp");
        fs::write(&new_leftover, b"tmp").unwrap();
        let legacy_dir = overridden.root.join("staging");
        fs::create_dir_all(&legacy_dir).unwrap();
        let legacy_leftover = legacy_dir.join("old-temp");
        fs::write(&legacy_leftover, b"old").unwrap();

        cleanup_orphaned_staging(&overridden);
        assert!(!new_leftover.exists());
        assert!(!legacy_leftover.exists());
    }

    #[test]
    fn dir_size_bytes_bounds_depth_and_skips_junction_cycles() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("scan");
        let nested = root.join("sub");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("data.bin"), vec![1u8; 32]).unwrap();

        // Depth cap check: file placed deeper than MAX_WALK_DEPTH is ignored.
        let mut deep = root.join("deep");
        for i in 0..=(MAX_WALK_DEPTH + 2) {
            deep = deep.join(format!("d{i}"));
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("ignored.bin"), vec![2u8; 1024]).unwrap();

        #[cfg(windows)]
        let junction = nested.join("loop");
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&junction)
                .arg(&root)
                .status()
                .unwrap();
            assert!(status.success(), "mklink /J failed");
            assert!(is_symlink_or_reparse(&junction));
        }

        let size = dir_size_bytes(&root);
        assert_eq!(size, 32);

        #[cfg(windows)]
        fs::remove_dir(&junction).unwrap();
    }
}
