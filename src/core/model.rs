use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

/// Top-level catalog JSON document (embedded starter or remote sync).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Catalog {
    pub version: u32,
    pub name: String,
    pub apps: Vec<CatalogApp>,
}

/// Application entry displayed on Shelf.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogApp {
    pub id: String,
    pub name: String,
    /// Optional character index splitting the title into primary + accent-tinted suffix.
    #[serde(default)]
    pub accent_split: Option<usize>,
    pub tagline: String,
    pub author: String,
    pub category: String,
    pub accent: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    pub source: AppSource,
    #[serde(default)]
    pub user_added: bool,
}

/// Packaging/installation strategy for a release artifact.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum InstallKind {
    #[default]
    Auto,
    PortableExe,
    PortableZip,
    NsisInstaller,
    MsiInstaller,
}

impl InstallKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::PortableExe => "Portable EXE",
            Self::PortableZip => "Portable ZIP",
            Self::NsisInstaller => "Windows Installer",
            Self::MsiInstaller => "MSI Installer",
        }
    }

    pub fn is_portable(self) -> bool {
        matches!(self, Self::PortableExe | Self::PortableZip)
    }
}

/// Upstream distribution source for an application.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AppSource {
    GithubRelease {
        repo: String,
        #[serde(default)]
        asset_patterns: Vec<String>,
        #[serde(default)]
        exclude_patterns: Vec<String>,
        #[serde(default)]
        checksum_patterns: Vec<String>,
        #[serde(default)]
        executable: Option<String>,
        #[serde(default)]
        install_kind: InstallKind,
        #[serde(default)]
        silent_args: Option<Vec<String>>,
    },
}

impl AppSource {
    pub fn repo(&self) -> &str {
        match self {
            Self::GithubRelease { repo, .. } => repo,
        }
    }
}

/// Downloadable file attached to a GitHub release.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub download_count: u64,
}

/// Cached latest release metadata for an app or Shelf itself.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub repo: String,
    pub tag_name: String,
    pub version: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub release_notes: String,
    pub html_url: String,
    #[serde(default)]
    pub selected_asset: Option<ReleaseAsset>,
    #[serde(default)]
    pub checksum_asset: Option<ReleaseAsset>,
    #[serde(default)]
    pub detected_kind: InstallKind,
    #[serde(default)]
    pub total_downloads: u64,
    #[serde(default)]
    pub windows_assets: Vec<ReleaseAsset>,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub checked_at_unix: u64,
}

/// Cached GitHub repository metadata (stars, forks, license, language, topics).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct RepoMetadata {
    pub repo: String,
    pub stars: u64,
    pub forks: u64,
    pub open_issues: u64,
    pub license: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub updated_at: Option<String>,
    pub etag: Option<String>,
    pub checked_at_unix: u64,
}

/// Cached repository metadata per app persisted in `cache/repos.json`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct RepoCache {
    pub entries: BTreeMap<String, RepoMetadata>,
}

/// Cached README text per app persisted in `cache/readme/<app_id>.json`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ReadmeCacheEntry {
    pub repo: String,
    pub content: String,
    pub etag: Option<String>,
    pub checked_at_unix: u64,
}

/// Privacy-safe export bundle containing only a user's personal "My Apps" entries.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShelfExportBundle {
    pub version: u32,
    pub exported_at_unix: u64,
    pub apps: Vec<CatalogApp>,
}

/// Persistent record for an installed application.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledApp {
    pub id: String,
    pub version: String,
    pub install_kind: InstallKind,
    pub install_dir: PathBuf,
    pub executable_path: PathBuf,
    #[serde(default)]
    pub uninstall_command: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub shortcuts: Vec<PathBuf>,
    pub installed_at_unix: u64,
}

fn default_true() -> bool {
    true
}

/// User configuration persisted in `config.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ShelfConfig {
    pub catalog_url: Option<String>,
    pub apps_dir: Option<PathBuf>,
    /// Never serialized to `config.json`; persisted encrypted via Windows DPAPI in `secrets.dpapi`.
    #[serde(skip_serializing, default)]
    pub github_token: Option<String>,
    pub custom_apps: Vec<CatalogApp>,
    pub hidden_app_ids: Vec<String>,
    #[serde(default = "default_true")]
    pub enable_community_apps: bool,
    pub check_updates_on_startup: bool,
    pub create_start_menu_shortcuts: bool,
    pub shelf_self_repo: Option<String>,
}

impl Default for ShelfConfig {
    fn default() -> Self {
        Self {
            catalog_url: None,
            apps_dir: None,
            github_token: None,
            custom_apps: Vec::new(),
            hidden_app_ids: Vec::new(),
            enable_community_apps: true,
            check_updates_on_startup: true,
            create_start_menu_shortcuts: true,
            shelf_self_repo: None,
        }
    }
}

/// Installed application registry persisted in `state.json`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ShelfState {
    pub installed: BTreeMap<String, InstalledApp>,
}

/// Cached GitHub release metadata persisted in `cache/releases.json`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ReleaseCache {
    pub entries: BTreeMap<String, ReleaseInfo>,
}

/// Active lifecycle operation stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskPhase {
    Downloading,
    Verifying,
    Extracting,
    Installing,
    Uninstalling,
}

impl TaskPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Downloading => "Downloading",
            Self::Verifying => "Verifying SHA-256",
            Self::Extracting => "Extracting",
            Self::Installing => "Installing",
            Self::Uninstalling => "Uninstalling",
        }
    }
}

/// Progress snapshot emitted from background workers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskProgress {
    pub phase: TaskPhase,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub message: String,
}

impl TaskProgress {
    pub fn fraction(&self) -> f32 {
        match self.bytes_total {
            Some(total) if total > 0 => (self.bytes_done as f32 / total as f32).clamp(0.0, 1.0),
            _ => match self.phase {
                TaskPhase::Downloading => 0.25,
                TaskPhase::Verifying => 0.72,
                TaskPhase::Extracting => 0.84,
                TaskPhase::Installing => 0.94,
                TaskPhase::Uninstalling => 0.55,
            },
        }
    }
}

/// Computed status of an app shown on its card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppStatus<'a> {
    NotInstalled,
    InstalledUpToDate(&'a InstalledApp),
    UpdateAvailable {
        installed: &'a InstalledApp,
        latest_version: String,
    },
}

/// Parse loose release tags like `v0.15.1`, `0.2.3`, `v1.0`, or `release-1.2.3-beta.1`.
pub fn parse_semver_loose(raw: &str) -> Option<semver::Version> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let stripped = trimmed
        .strip_prefix("release-")
        .or_else(|| trimmed.strip_prefix("version-"))
        .unwrap_or(trimmed);
    let stripped = stripped.trim_start_matches(['v', 'V']);

    if let Ok(v) = semver::Version::parse(stripped) {
        return Some(v);
    }

    // Split off pre-release or build metadata if present before normalizing core digits.
    let (core, rest) = match stripped.find(['-', '+']) {
        Some(idx) => (&stripped[..idx], &stripped[idx..]),
        None => (stripped, ""),
    };

    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|p| p.parse::<u64>().is_err()) {
        return None;
    }

    let normalized = match parts.len() {
        1 => format!("{}.0.0{rest}", parts[0]),
        2 => format!("{}.{}.0{rest}", parts[0], parts[1]),
        3 => format!("{}.{}.{}{rest}", parts[0], parts[1], parts[2]),
        _ => return None,
    };

    semver::Version::parse(&normalized).ok()
}

/// Normalize a release tag into a clean display version string (without leading `v`).
pub fn normalize_version_string(tag: &str) -> String {
    if let Some(v) = parse_semver_loose(tag) {
        return v.to_string();
    }
    tag.trim().trim_start_matches(['v', 'V']).to_string()
}

/// Returns true when `latest` represents a strictly newer version than `installed`.
pub fn is_update_available(installed_version: &str, latest_tag_or_ver: &str) -> bool {
    match (
        parse_semver_loose(installed_version),
        parse_semver_loose(latest_tag_or_ver),
    ) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => {
            let a = normalize_version_string(installed_version);
            let b = normalize_version_string(latest_tag_or_ver);
            !b.is_empty() && a != b
        }
    }
}

/// Evaluate the card status for an app given optional installed state and cached release.
pub fn compute_app_status<'a>(
    installed: Option<&'a InstalledApp>,
    release: Option<&ReleaseInfo>,
) -> AppStatus<'a> {
    let Some(inst) = installed else {
        return AppStatus::NotInstalled;
    };
    if let Some(rel) = release
        && is_update_available(&inst.version, &rel.version)
    {
        return AppStatus::UpdateAvailable {
            installed: inst,
            latest_version: rel.version.clone(),
        };
    }
    AppStatus::InstalledUpToDate(inst)
}

/// Current UNIX timestamp in seconds.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Format byte sizes cleanly for UI badges (`10.8 MB`, `842 KB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Format compact counts (`842`, `1.4k`, `12.8k`, `1.2m`).
pub fn format_compact_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}m", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Extract YYYY-MM-DD from an ISO-8601 timestamp string.
pub fn format_short_date(iso: &str) -> String {
    let trimmed = iso.trim();
    if let Some((date_part, _)) = trimmed.split_once('T') {
        return date_part.to_string();
    }
    trimmed.chars().take(10).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_various_semver_tags() {
        assert_eq!(
            parse_semver_loose("v0.15.1"),
            Some(semver::Version::new(0, 15, 1))
        );
        assert_eq!(
            parse_semver_loose("0.2.3"),
            Some(semver::Version::new(0, 2, 3))
        );
        assert_eq!(
            parse_semver_loose("V1.4"),
            Some(semver::Version::new(1, 4, 0))
        );
        assert_eq!(
            parse_semver_loose("release-2.1.0-rc.1").unwrap().to_string(),
            "2.1.0-rc.1"
        );
    }

    #[test]
    fn compares_versions_accurately() {
        assert!(is_update_available("0.1.0", "v0.2.0"));
        assert!(is_update_available("0.2.0-rc.1", "0.2.0"));
        assert!(!is_update_available("0.10.0", "v0.9.2"));
        assert!(!is_update_available("0.2.3", "v0.2.3"));
    }

    #[test]
    fn formats_compact_counts_and_dates() {
        assert_eq!(format_compact_count(42), "42");
        assert_eq!(format_compact_count(1_540), "1.5k");
        assert_eq!(format_compact_count(125_400), "125.4k");
        assert_eq!(format_compact_count(2_350_000), "2.4m");
        assert_eq!(format_short_date("2026-11-12T18:30:00Z"), "2026-11-12");
    }
}
