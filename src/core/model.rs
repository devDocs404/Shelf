use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

/// Severity of a Community catalog takedown tombstone.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RemovalSeverity {
    Delisted,
    Security,
}

/// Tombstone record for an app removed from the Community catalog.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemovedApp {
    pub id: String,
    pub removed_at: String,
    pub reason: String,
    pub severity: RemovalSeverity,
}

/// Top-level catalog JSON document (embedded starter or remote sync).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Catalog {
    pub version: u32,
    pub name: String,
    pub apps: Vec<CatalogApp>,
    #[serde(default)]
    pub removed_apps: Vec<RemovedApp>,
}

/// Publisher-authored installer configuration inside `shelf.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShelfManifestInstaller {
    pub asset_patterns: Vec<String>,
    #[serde(default)]
    pub exclude_patterns: Vec<String>,
    #[serde(default)]
    pub checksum_patterns: Vec<String>,
    pub executable: String,
    pub install_kind: InstallKind,
    #[serde(default)]
    pub silent_args: Option<Vec<String>>,
}

/// Target operating system for multi-platform app manifests and asset selection.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TargetOs {
    Windows,
    Macos,
    Linux,
}

impl TargetOs {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Windows
        }
    }

    pub const fn all() -> [Self; 3] {
        [Self::Windows, Self::Macos, Self::Linux]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Macos => "macOS",
            Self::Linux => "Linux",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Windows => "Win",
            Self::Macos => "macOS",
            Self::Linux => "Linux",
        }
    }
}

/// Per-OS installer configuration inside `AppSource::GithubRelease::platforms`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct PlatformSourceConfig {
    pub asset_patterns: Vec<String>,
    pub exclude_patterns: Vec<String>,
    pub checksum_patterns: Vec<String>,
    pub executable: Option<String>,
    pub install_kind: InstallKind,
    pub silent_args: Option<Vec<String>>,
}

impl PlatformSourceConfig {
    pub fn from_manifest(inst: &ShelfManifestInstaller) -> Self {
        Self {
            asset_patterns: inst.asset_patterns.clone(),
            exclude_patterns: inst.exclude_patterns.clone(),
            checksum_patterns: inst.checksum_patterns.clone(),
            executable: Some(inst.executable.trim().to_string()),
            install_kind: inst.install_kind,
            silent_args: inst.silent_args.clone(),
        }
    }
}

/// Standardized repository-root `shelf.json` manifest required for Community apps.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShelfManifest {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub category: String,
    pub accent: String,
    pub icon: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub installer: Option<ShelfManifestInstaller>,
    #[serde(default)]
    pub platforms: BTreeMap<TargetOs, ShelfManifestInstaller>,
}

impl ShelfManifest {
    /// Validates and converts this manifest into a `CatalogApp` for the given repository.
    pub fn into_catalog_app(&self, repo_slug: &str, author: &str) -> Result<CatalogApp, String> {
        validate_shelf_manifest(self)?;
        let slug = normalize_repo_slug(repo_slug)?;
        let author_trimmed = author.trim();
        let author = if author_trimmed.is_empty() {
            slug.split('/').next().unwrap_or(&slug).to_string()
        } else {
            author_trimmed.to_string()
        };
        let icon_url = format!(
            "https://raw.githubusercontent.com/{slug}/HEAD/{}",
            self.icon.trim()
        );
        let homepage = self
            .homepage
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| Some(format!("https://github.com/{slug}")));

        let mut platforms_map = BTreeMap::new();
        for (&os, inst) in &self.platforms {
            platforms_map.insert(os, PlatformSourceConfig::from_manifest(inst));
        }

        let primary = self
            .installer
            .as_ref()
            .or_else(|| self.platforms.get(&TargetOs::Windows))
            .or_else(|| self.platforms.values().next());

        let (
            asset_patterns,
            exclude_patterns,
            checksum_patterns,
            executable,
            install_kind,
            silent_args,
        ) = if let Some(inst) = primary {
            (
                inst.asset_patterns.clone(),
                inst.exclude_patterns.clone(),
                inst.checksum_patterns.clone(),
                Some(inst.executable.trim().to_string()),
                inst.install_kind,
                inst.silent_args.clone(),
            )
        } else {
            (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                None,
                InstallKind::Auto,
                None,
            )
        };

        let app = CatalogApp {
            id: self.id.clone(),
            name: self.name.trim().to_string(),
            tagline: self.tagline.trim().to_string(),
            author,
            category: self.category.trim().to_string(),
            accent: self.accent.clone(),
            icon_url: Some(icon_url),
            homepage,
            source: AppSource::GithubRelease {
                repo: slug,
                asset_patterns,
                exclude_patterns,
                checksum_patterns,
                executable,
                install_kind,
                silent_args,
                platforms: platforms_map,
            },
            user_added: false,
            from_personal_sync: false,
        };
        validate_community_app(&app)?;
        Ok(app)
    }
}

/// Application entry displayed on Shelf.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogApp {
    pub id: String,
    pub name: String,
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
    /// Runtime-only marker for entries loaded from the user's attached GitHub `shelf.json`.
    #[serde(default, skip_serializing)]
    pub from_personal_sync: bool,
}

impl CatalogApp {
    pub fn supports_os(&self, os: TargetOs) -> bool {
        self.source.resolve_for_os(os, !self.user_added).is_some()
    }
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
    MacosDmg,
    MacosAppZip,
    MacosPkg,
    #[serde(rename = "linux_appimage")]
    LinuxAppImage,
    LinuxTarball,
    LinuxDeb,
    LinuxRpm,
    PortableBinary,
}

impl InstallKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::PortableExe => "Portable EXE",
            Self::PortableZip => "Portable ZIP",
            Self::NsisInstaller => "Windows Installer",
            Self::MsiInstaller => "MSI Installer",
            Self::MacosDmg => "macOS DMG",
            Self::MacosAppZip => "macOS App Archive",
            Self::MacosPkg => "macOS PKG",
            Self::LinuxAppImage => "AppImage",
            Self::LinuxTarball => "Tarball Archive",
            Self::LinuxDeb => "Debian (.deb)",
            Self::LinuxRpm => "RPM (.rpm)",
            Self::PortableBinary => "Portable Binary",
        }
    }

    pub fn is_portable(self) -> bool {
        matches!(
            self,
            Self::PortableExe
                | Self::PortableZip
                | Self::MacosDmg
                | Self::MacosAppZip
                | Self::LinuxAppImage
                | Self::LinuxTarball
                | Self::PortableBinary
        )
    }

    pub fn is_setup_installer(self) -> bool {
        matches!(self, Self::NsisInstaller | Self::MsiInstaller)
    }

    pub fn is_community_allowed_for(self, os: TargetOs) -> bool {
        match os {
            TargetOs::Windows => matches!(self, Self::NsisInstaller | Self::MsiInstaller),
            TargetOs::Macos => matches!(self, Self::MacosDmg | Self::MacosAppZip | Self::MacosPkg),
            TargetOs::Linux => matches!(
                self,
                Self::LinuxAppImage | Self::LinuxTarball | Self::LinuxDeb | Self::LinuxRpm
            ),
        }
    }

    pub fn is_valid_for_os(self, os: TargetOs) -> bool {
        if matches!(self, Self::Auto | Self::PortableBinary) {
            return true;
        }
        match os {
            TargetOs::Windows => matches!(
                self,
                Self::PortableExe | Self::PortableZip | Self::NsisInstaller | Self::MsiInstaller
            ),
            TargetOs::Macos => {
                matches!(self, Self::MacosDmg | Self::MacosAppZip | Self::MacosPkg)
            }
            TargetOs::Linux => matches!(
                self,
                Self::LinuxAppImage | Self::LinuxTarball | Self::LinuxDeb | Self::LinuxRpm
            ),
        }
    }

    pub fn available_for_os(os: TargetOs) -> &'static [Self] {
        match os {
            TargetOs::Windows => &[
                Self::Auto,
                Self::PortableExe,
                Self::PortableZip,
                Self::NsisInstaller,
                Self::MsiInstaller,
            ],
            TargetOs::Macos => &[
                Self::Auto,
                Self::MacosDmg,
                Self::MacosAppZip,
                Self::MacosPkg,
                Self::PortableBinary,
            ],
            TargetOs::Linux => &[
                Self::Auto,
                Self::LinuxAppImage,
                Self::LinuxTarball,
                Self::PortableBinary,
                Self::LinuxDeb,
                Self::LinuxRpm,
            ],
        }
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
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        platforms: BTreeMap<TargetOs, PlatformSourceConfig>,
    },
}

impl AppSource {
    pub fn repo(&self) -> &str {
        match self {
            Self::GithubRelease { repo, .. } => repo,
        }
    }

    /// Resolves the effective installer config for `os`.
    ///
    /// Legacy v1 Community entries without `platforms` are treated as Windows-only so non-Windows
    /// users do not see dead Install buttons. Personal apps gracefully fall back to `Auto`.
    pub fn resolve_for_os(&self, os: TargetOs, is_community: bool) -> Option<PlatformSourceConfig> {
        let Self::GithubRelease {
            asset_patterns,
            exclude_patterns,
            checksum_patterns,
            executable,
            install_kind,
            silent_args,
            platforms,
            ..
        } = self;

        if !platforms.is_empty() {
            if let Some(cfg) = platforms.get(&os) {
                return Some(cfg.clone());
            }
            if !is_community
                && os == TargetOs::Windows
                && (!asset_patterns.is_empty() || install_kind.is_valid_for_os(os))
            {
                return Some(PlatformSourceConfig {
                    asset_patterns: asset_patterns.clone(),
                    exclude_patterns: exclude_patterns.clone(),
                    checksum_patterns: checksum_patterns.clone(),
                    executable: executable.clone(),
                    install_kind: *install_kind,
                    silent_args: silent_args.clone(),
                });
            }
            if is_community {
                if install_kind.is_community_allowed_for(os) && !asset_patterns.is_empty() {
                    return Some(PlatformSourceConfig {
                        asset_patterns: asset_patterns.clone(),
                        exclude_patterns: exclude_patterns.clone(),
                        checksum_patterns: checksum_patterns.clone(),
                        executable: executable.clone(),
                        install_kind: *install_kind,
                        silent_args: silent_args.clone(),
                    });
                }
                return None;
            }
            // Personal app without explicit entry for this OS: auto-detect from release assets.
            return Some(PlatformSourceConfig {
                asset_patterns: Vec::new(),
                exclude_patterns: Vec::new(),
                checksum_patterns: if checksum_patterns.is_empty() {
                    vec!["*.sha256".into(), "*checksum*".into()]
                } else {
                    checksum_patterns.clone()
                },
                executable: None,
                install_kind: InstallKind::Auto,
                silent_args: None,
            });
        }

        if is_community {
            if install_kind.is_community_allowed_for(os) {
                return Some(PlatformSourceConfig {
                    asset_patterns: asset_patterns.clone(),
                    exclude_patterns: exclude_patterns.clone(),
                    checksum_patterns: checksum_patterns.clone(),
                    executable: executable.clone(),
                    install_kind: *install_kind,
                    silent_args: silent_args.clone(),
                });
            }
            return None;
        }

        if install_kind.is_valid_for_os(os) {
            Some(PlatformSourceConfig {
                asset_patterns: asset_patterns.clone(),
                exclude_patterns: exclude_patterns.clone(),
                checksum_patterns: checksum_patterns.clone(),
                executable: executable.clone(),
                install_kind: *install_kind,
                silent_args: silent_args.clone(),
            })
        } else {
            Some(PlatformSourceConfig {
                asset_patterns: Vec::new(),
                exclude_patterns: Vec::new(),
                checksum_patterns: if checksum_patterns.is_empty() {
                    vec!["*.sha256".into(), "*checksum*".into()]
                } else {
                    checksum_patterns.clone()
                },
                executable: None,
                install_kind: InstallKind::Auto,
                silent_args: None,
            })
        }
    }

    pub fn supported_oses(&self, is_community: bool) -> Vec<TargetOs> {
        TargetOs::all()
            .into_iter()
            .filter(|&os| self.resolve_for_os(os, is_community).is_some())
            .collect()
    }
}

/// Downloadable file attached to a GitHub release.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    #[serde(default)]
    pub api_url: Option<String>,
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
    #[serde(default, alias = "windows_assets")]
    pub platform_assets: Vec<ReleaseAsset>,
    #[serde(default)]
    pub detected_oses: Vec<TargetOs>,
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
/// Compatible with both local import/export and Personal GitHub `shelf.json` Sync.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShelfExportBundle {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_schema_version")]
    pub version: u32,
    #[serde(default)]
    pub exported_at_unix: u64,
    pub apps: Vec<CatalogApp>,
}

fn default_schema_version() -> u32 {
    1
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
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub was_community: bool,
}

fn default_true() -> bool {
    true
}

/// How much Shelf's UI may move.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MotionMode {
    #[default]
    System,
    Reduced,
    Full,
}

/// Appearance mode preference for Shelf's UI.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::System => "System",
        }
    }
}

/// Persisted grid/list layout choice.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SavedViewMode {
    #[default]
    Grid,
    List,
}

/// Persisted source filter choice.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SavedSourceFilter {
    #[default]
    All,
    Community,
    MyApps,
}

/// Persisted main window dimensions and maximized state.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WindowPlacement {
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Default for WindowPlacement {
    fn default() -> Self {
        Self {
            width: 1140,
            height: 700,
            maximized: false,
        }
    }
}

impl WindowPlacement {
    pub fn clamped(self) -> Self {
        Self {
            width: self.width.clamp(760, 7680),
            height: self.height.clamp(520, 4320),
            maximized: self.maximized,
        }
    }
}

/// User configuration persisted in `config.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ShelfConfig {
    pub catalog_url: Option<String>,
    #[serde(default)]
    pub personal_shelf_url: Option<String>,
    pub apps_dir: Option<PathBuf>,
    /// Never serialized to `config.json`; persisted via OS-native secure storage (DPAPI / Keychain / Secret Service).
    #[serde(skip_serializing, default)]
    pub github_token: Option<String>,
    pub custom_apps: Vec<CatalogApp>,
    pub hidden_app_ids: Vec<String>,
    #[serde(default = "default_true")]
    pub enable_community_apps: bool,
    pub check_updates_on_startup: bool,
    pub create_start_menu_shortcuts: bool,
    pub shelf_self_repo: Option<String>,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    /// Colors from the suite's shared theme file, if there is one.
    #[serde(default = "default_true")]
    pub use_suite_theme: bool,
    #[serde(default)]
    pub motion_mode: MotionMode,
    #[serde(default = "default_true")]
    pub notify_on_updates: bool,
    #[serde(default)]
    pub window_placement: WindowPlacement,
    #[serde(default)]
    pub view_mode: SavedViewMode,
    #[serde(default)]
    pub source_filter: SavedSourceFilter,
}

impl Default for ShelfConfig {
    fn default() -> Self {
        Self {
            catalog_url: None,
            personal_shelf_url: None,
            apps_dir: None,
            github_token: None,
            custom_apps: Vec::new(),
            hidden_app_ids: Vec::new(),
            enable_community_apps: true,
            check_updates_on_startup: true,
            create_start_menu_shortcuts: true,
            shelf_self_repo: None,
            theme_mode: ThemeMode::System,
            use_suite_theme: true,
            motion_mode: MotionMode::System,
            notify_on_updates: true,
            window_placement: WindowPlacement::default(),
            view_mode: SavedViewMode::Grid,
            source_filter: SavedSourceFilter::All,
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

    let nums: Vec<u64> = core
        .split('.')
        .map(|p| p.parse::<u64>())
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if nums.is_empty() || nums.len() > 3 {
        return None;
    }

    let normalized = match nums.as_slice() {
        [major] => format!("{major}.0.0{rest}"),
        [major, minor] => format!("{major}.{minor}.0{rest}"),
        [major, minor, patch] => format!("{major}.{minor}.{patch}{rest}"),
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

/// Turn an ISO-8601 timestamp into a short date such as "Dec 25, 2026".
/// Anything that isn't a plain date comes back as its first ten characters.
pub fn format_short_date(iso: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let date: String = iso.trim().chars().take(10).collect();
    let parts: Vec<&str> = date.split('-').collect();
    if let [year, month, day] = parts[..]
        && let (Ok(year), Ok(month), Ok(day)) = (
            year.parse::<u16>(),
            month.parse::<usize>(),
            day.parse::<u8>(),
        )
        && let Some(name) = month.checked_sub(1).and_then(|m| MONTHS.get(m))
    {
        return format!("{name} {day}, {year}");
    }
    date
}

fn is_windows_reserved_stem(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or(s).trim_end();
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Returns true if `id` is a safe single path segment with no separators or reserved Windows names.
pub fn is_valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !is_windows_reserved_stem(id)
}

pub fn validate_app_id(id: &str) -> Result<&str, String> {
    if is_valid_app_id(id) {
        Ok(id)
    } else {
        Err(format!("Invalid app ID: {id:?}"))
    }
}

/// Validates that `raw` is a safe single Windows filename (no traversal, separators, or reserved names).
pub fn validate_filename(raw: &str) -> Result<&str, String> {
    if raw.is_empty()
        || raw != raw.trim()
        || raw == "."
        || raw == ".."
        || raw.ends_with('.')
        || raw.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        || is_windows_reserved_stem(raw)
    {
        return Err(format!("Invalid file name: {raw:?}"));
    }
    let mut comps = Path::new(raw).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(raw),
        _ => Err(format!("Invalid file name: {raw:?}")),
    }
}

fn is_valid_repo_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg.len() <= 100
        && seg != "."
        && seg != ".."
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Validates a bare `owner/repo` slug (no scheme, extra path segments, whitespace, or traversal).
pub fn validate_repo_slug(repo: &str) -> Result<(), String> {
    if repo.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("Invalid GitHub repository slug: {repo:?}"));
    }
    let Some((owner, name)) = repo.split_once('/') else {
        return Err(format!("Invalid GitHub repository slug: {repo:?}"));
    };
    if name.contains('/') || !is_valid_repo_segment(owner) || !is_valid_repo_segment(name) {
        return Err(format!("Invalid GitHub repository slug: {repo:?}"));
    }
    Ok(())
}

/// Normalizes `owner/repo` or `https://github.com/owner/repo(.git)` into a validated `owner/repo`.
pub fn normalize_repo_slug(input: &str) -> Result<String, String> {
    let mut s = input.trim();
    if s.is_empty() {
        return Err("Repository cannot be empty".into());
    }
    if s.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("Invalid GitHub repository slug: {input:?}"));
    }
    let mut had_prefix = false;
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "github.com/",
        "git@github.com:",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            had_prefix = true;
            break;
        }
    }
    let s = s.trim_end_matches('/').trim_end_matches(".git");
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 || (!had_prefix && parts.len() != 2) {
        return Err("Use 'owner/repo' or a GitHub repository URL".into());
    }
    if !is_valid_repo_segment(parts[0]) || !is_valid_repo_segment(parts[1]) {
        return Err(format!("Invalid GitHub repository slug: {input:?}"));
    }
    Ok(format!("{}/{}", parts[0], parts[1]))
}

/// Derives a valid app ID (<= 120 bytes, never a reserved Windows device name) from a repo name.
pub fn make_safe_app_id(raw_name: &str) -> String {
    let mut id: String = raw_name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    if id.len() > 120 {
        id.truncate(120);
        id = id.trim_end_matches('-').to_string();
    }
    if id.is_empty() {
        "custom-app".into()
    } else if !is_valid_app_id(&id) {
        format!("app-{id}")
    } else {
        id
    }
}

/// Returns a valid app ID <= 128 bytes that does not collide with `exists`.
pub fn unique_valid_app_id(base: &str, exists: impl Fn(&str) -> bool) -> String {
    let seed = if is_valid_app_id(base) {
        base.to_string()
    } else {
        make_safe_app_id(base)
    };
    if !exists(&seed) {
        return seed;
    }
    let with_suffix = |suffix: &str| {
        let max_prefix = 128usize.saturating_sub(suffix.len());
        let end = seed.len().min(max_prefix);
        let prefix = seed[..end].trim_end_matches('-');
        let prefix = if prefix.is_empty() { "app" } else { prefix };
        format!("{prefix}{suffix}")
    };
    let first = with_suffix("-custom");
    if !exists(&first) {
        return first;
    }
    let mut n = 2usize;
    loop {
        let cand = with_suffix(&format!("-custom-{n}"));
        if !exists(&cand) {
            return cand;
        }
        n += 1;
    }
}

/// Validates a native installer silent flag (rejects property assignments, paths, URLs, and MSI action flags).
pub fn validate_silent_arg(arg: &str) -> Result<&str, String> {
    if arg.len() < 2
        || arg.len() > 32
        || !matches!(arg.as_bytes()[0], b'/' | b'-')
        || !arg
            .bytes()
            .skip(1)
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || !arg.bytes().skip(1).any(|b| b.is_ascii_alphanumeric())
    {
        return Err(format!("Rejected unsafe installer argument: {arg:?}"));
    }
    let flag = arg[1..].to_ascii_lowercase();
    if matches!(
        flag.as_str(),
        "i" | "x" | "a" | "j" | "p" | "f" | "y" | "z" | "u"
    ) {
        return Err(format!("Rejected unsafe installer flag: {arg:?}"));
    }
    Ok(arg)
}

/// Sanitizes a human-readable app name for `.lnk` shortcut stems and fallback folder names.
pub fn sanitize_path_label(raw: &str) -> String {
    let replaced: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(['.', ' ']);
    if trimmed.is_empty() || is_windows_reserved_stem(trimmed) {
        "App".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Validates that `id` conforms to the strict Community catalog format (`^[a-z0-9-]+$`).
pub fn is_schema_catalog_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Validates a `#RRGGBB` hex accent string.
pub fn is_valid_hex_accent(hex: &str) -> bool {
    hex.len() == 7 && hex.starts_with('#') && hex[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Validates a repo-relative PNG icon path inside `shelf.json` (no traversal, absolute paths, or whitespace).
pub fn validate_relative_icon_path(raw: &str) -> Result<&str, String> {
    if raw.is_empty()
        || raw != raw.trim()
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || raw.contains('\\')
        || raw.contains(':')
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(format!("Invalid manifest icon path: {raw:?}"));
    }
    if !raw.to_ascii_lowercase().ends_with(".png") {
        return Err(format!("Manifest icon must be a .png file: {raw:?}"));
    }
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!("Invalid segment in manifest icon path: {raw:?}"));
        }
    }
    Ok(raw)
}

fn validate_manifest_installer(inst: &ShelfManifestInstaller, os: TargetOs) -> Result<(), String> {
    if !inst.install_kind.is_community_allowed_for(os) {
        return Err(format!(
            "Community manifest install_kind {:?} is not allowed for {}",
            inst.install_kind,
            os.label()
        ));
    }
    if inst.asset_patterns.is_empty() || inst.asset_patterns.iter().any(|p| p.trim().is_empty()) {
        return Err(format!(
            "Manifest installer.asset_patterns for {} must contain at least one non-empty pattern",
            os.label()
        ));
    }
    validate_filename(&inst.executable)?;
    if let Some(args) = &inst.silent_args {
        for arg in args {
            validate_silent_arg(arg)?;
        }
    }
    Ok(())
}

/// Validates a repository-root `shelf.json` manifest against the unified Community standard.
pub fn validate_shelf_manifest(manifest: &ShelfManifest) -> Result<(), String> {
    if manifest.schema_version != 1 {
        return Err(format!(
            "Unsupported shelf.json schema_version {} (expected 1)",
            manifest.schema_version
        ));
    }
    if !is_schema_catalog_id(&manifest.id) {
        return Err(format!(
            "Manifest id must contain only lowercase a-z, 0-9, and '-': {:?}",
            manifest.id
        ));
    }
    validate_app_id(&manifest.id)?;
    for (field, val) in [
        ("name", manifest.name.as_str()),
        ("tagline", manifest.tagline.as_str()),
        ("category", manifest.category.as_str()),
    ] {
        if val.trim().is_empty() {
            return Err(format!("Manifest field '{field}' cannot be empty"));
        }
    }
    if !is_valid_hex_accent(&manifest.accent) {
        return Err(format!(
            "Manifest accent must be a #RRGGBB hex color: {:?}",
            manifest.accent
        ));
    }
    validate_relative_icon_path(&manifest.icon)?;
    if let Some(homepage) = manifest
        .homepage
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        super::github::validate_https_url(homepage)?;
    }

    if manifest.installer.is_none() && manifest.platforms.is_empty() {
        return Err("Manifest must define 'installer' or at least one entry in 'platforms'".into());
    }
    if let Some(inst) = &manifest.installer {
        validate_manifest_installer(inst, TargetOs::Windows)?;
    }
    for (&os, inst) in &manifest.platforms {
        validate_manifest_installer(inst, os)?;
    }
    Ok(())
}

/// Validates untrusted catalog app fields used to construct filesystem paths, URLs, or installer flags.
pub fn validate_catalog_app(app: &CatalogApp) -> Result<(), String> {
    validate_app_id(&app.id)?;
    let AppSource::GithubRelease {
        repo,
        executable,
        silent_args,
        platforms,
        ..
    } = &app.source;
    validate_repo_slug(repo)?;
    if let Some(exe) = executable.as_deref().filter(|s| !s.is_empty()) {
        validate_filename(exe)?;
    }
    if let Some(args) = silent_args {
        for arg in args {
            validate_silent_arg(arg)?;
        }
    }
    for (&os, cfg) in platforms {
        if !cfg.install_kind.is_valid_for_os(os) {
            return Err(format!(
                "Invalid install_kind {:?} for {}",
                cfg.install_kind,
                os.label()
            ));
        }
        if let Some(exe) = cfg.executable.as_deref().filter(|s| !s.is_empty()) {
            validate_filename(exe)?;
        }
        if let Some(args) = &cfg.silent_args {
            for arg in args {
                validate_silent_arg(arg)?;
            }
        }
    }
    if let Some(icon_url) = app.icon_url.as_deref().filter(|u| !u.trim().is_empty()) {
        super::github::validate_https_url(icon_url)?;
    }
    Ok(())
}

fn validate_community_platform_config(
    app_id: &str,
    os: TargetOs,
    asset_patterns: &[String],
    executable: Option<&str>,
    install_kind: InstallKind,
) -> Result<(), String> {
    if !install_kind.is_community_allowed_for(os) {
        return Err(format!(
            "Community app {app_id} install_kind {:?} is not allowed for {}",
            install_kind,
            os.label()
        ));
    }
    if asset_patterns.is_empty() || asset_patterns.iter().any(|p| p.trim().is_empty()) {
        return Err(format!(
            "Community app {app_id} ({}) must specify at least one non-empty asset_patterns entry",
            os.label()
        ));
    }
    let exe = executable
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            format!(
                "Community app {app_id} ({}) must specify an executable filename",
                os.label()
            )
        })?;
    validate_filename(exe)?;
    Ok(())
}

/// Enforces the single unified Community standard on a catalog app entry.
pub fn validate_community_app(app: &CatalogApp) -> Result<(), String> {
    validate_catalog_app(app)?;
    if !is_schema_catalog_id(&app.id) {
        return Err(format!(
            "Community app id must contain only lowercase a-z, 0-9, and '-': {:?}",
            app.id
        ));
    }
    for (field, val) in [
        ("name", app.name.as_str()),
        ("tagline", app.tagline.as_str()),
        ("author", app.author.as_str()),
        ("category", app.category.as_str()),
    ] {
        if val.trim().is_empty() {
            return Err(format!("Community app '{field}' cannot be empty"));
        }
    }
    if !is_valid_hex_accent(&app.accent) {
        return Err(format!(
            "Community app accent must be a #RRGGBB hex color: {:?}",
            app.accent
        ));
    }
    let icon_url = app
        .icon_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .ok_or_else(|| "Community app requires an https:// icon_url".to_string())?;
    super::github::validate_https_url(icon_url)?;
    if let Some(homepage) = app
        .homepage
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        super::github::validate_https_url(homepage)?;
    }
    let AppSource::GithubRelease {
        asset_patterns,
        executable,
        install_kind,
        platforms,
        ..
    } = &app.source;
    if platforms.is_empty() {
        validate_community_platform_config(
            &app.id,
            TargetOs::Windows,
            asset_patterns,
            executable.as_deref(),
            *install_kind,
        )?;
    } else {
        for (&os, cfg) in platforms {
            validate_community_platform_config(
                &app.id,
                os,
                &cfg.asset_patterns,
                cfg.executable.as_deref(),
                cfg.install_kind,
            )?;
        }
    }
    Ok(())
}

/// Validates every entry and tombstone in a catalog document before caching or merging.
pub fn validate_catalog(catalog: &Catalog) -> Result<(), String> {
    let mut app_ids = std::collections::HashSet::new();
    for app in &catalog.apps {
        validate_catalog_app(app)?;
        if !app_ids.insert(app.id.as_str()) {
            return Err(format!("Duplicate catalog app id: {}", app.id));
        }
    }
    let mut removed_ids = std::collections::HashSet::new();
    for removed in &catalog.removed_apps {
        validate_app_id(&removed.id)?;
        if !is_schema_catalog_id(&removed.id) {
            return Err(format!(
                "Removed app id must contain only lowercase a-z, 0-9, and '-': {:?}",
                removed.id
            ));
        }
        if removed.removed_at.trim().is_empty() {
            return Err(format!("Removed app {} is missing removed_at", removed.id));
        }
        if removed.reason.trim().is_empty() {
            return Err(format!("Removed app {} is missing reason", removed.id));
        }
        if !removed_ids.insert(removed.id.as_str()) {
            return Err(format!("Duplicate removed app id: {}", removed.id));
        }
        if app_ids.contains(removed.id.as_str()) {
            return Err(format!(
                "App {} cannot be in both apps and removed_apps",
                removed.id
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_dates_are_readable_and_survive_bad_input() {
        assert_eq!(format_short_date("2026-12-05T10:00:00Z"), "Dec 5, 2026");
        assert_eq!(format_short_date("2026-01-31"), "Jan 31, 2026");
        assert_eq!(format_short_date("2026-13-01"), "2026-13-01");
        assert_eq!(format_short_date("soon"), "soon");
        assert_eq!(format_short_date(""), "");
    }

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
            parse_semver_loose("release-2.1.0-rc.1")
                .unwrap()
                .to_string(),
            "2.1.0-rc.1"
        );
        assert_eq!(
            parse_semver_loose("v2026.03.05"),
            Some(semver::Version::new(2026, 3, 5))
        );
    }

    #[test]
    fn compares_versions_accurately() {
        assert!(is_update_available("0.1.0", "v0.2.0"));
        assert!(is_update_available("0.2.0-rc.1", "0.2.0"));
        assert!(!is_update_available("0.10.0", "v0.9.2"));
        assert!(!is_update_available("0.2.3", "v0.2.3"));
        assert!(!is_update_available("2026.03.05", "v2026.3.5"));
        assert!(!is_update_available("2026.04.01", "v2026.03.05"));
        assert!(is_update_available("2026.03.05", "v2026.04.01"));
    }

    #[test]
    fn formats_compact_counts_and_dates() {
        assert_eq!(format_compact_count(42), "42");
        assert_eq!(format_compact_count(1_540), "1.5k");
        assert_eq!(format_compact_count(125_400), "125.4k");
        assert_eq!(format_compact_count(2_350_000), "2.4m");
        assert_eq!(format_short_date("2026-11-12T18:30:00Z"), "Nov 12, 2026");
    }

    #[test]
    fn validates_app_ids_filenames_and_path_labels() {
        let max_id = "a".repeat(128);
        let too_long_id = "a".repeat(129);
        assert!(is_valid_app_id("flow-launcher"));
        assert!(is_valid_app_id("My_App_2"));
        assert!(is_valid_app_id(&max_id));
        for bad in [
            "",
            "../docs",
            r"..\evil",
            r"C:\Users\x\Desktop",
            "foo/bar",
            "..",
            "CON",
            "con",
            "COM1",
            "lpt9",
            "nul.exe",
            "-bad",
            "app\0id",
            too_long_id.as_str(),
        ] {
            assert!(!is_valid_app_id(bad), "id should be rejected: {bad:?}");
        }

        assert_eq!(validate_filename("app.exe"), Ok("app.exe"));
        assert_eq!(validate_filename("My-App_1.0.zip"), Ok("My-App_1.0.zip"));
        for bad in [
            "",
            ".",
            "..",
            "../evil.exe",
            r"sub\app.exe",
            r"\absolute.exe",
            "C:evil.exe",
            "app.exe.",
            "app.exe ",
            " app.exe",
            "CON",
            "CON .exe",
            "nul.exe",
            "a:b.exe",
            "app\0.exe",
        ] {
            assert!(
                validate_filename(bad).is_err(),
                "filename should be rejected: {bad:?}"
            );
        }

        assert_eq!(sanitize_path_label("Flow Launcher"), "Flow Launcher");
        assert_eq!(sanitize_path_label("PowerToys"), "PowerToys");
        assert_eq!(sanitize_path_label(r"..\..\Startup\evil"), "Startup evil");
        assert_eq!(sanitize_path_label("CON"), "App");
        assert_eq!(sanitize_path_label("CON .bar"), "App");
        assert_eq!(sanitize_path_label("..."), "App");
    }

    #[test]
    fn validates_repo_slugs_safe_ids_and_silent_args() {
        assert_eq!(
            normalize_repo_slug("Flow-Launcher/Flow.Launcher").unwrap(),
            "Flow-Launcher/Flow.Launcher"
        );
        assert_eq!(
            normalize_repo_slug("https://github.com/devDocs404/Forma.git").unwrap(),
            "devDocs404/Forma"
        );
        for bad in [
            "../user#",
            "../..",
            "owner/repo?x=1",
            "owner/repo/extra",
            "https://evil.com/a/b",
            "https://github.com/owner/repo/foo\r\nbar",
        ] {
            assert!(
                normalize_repo_slug(bad).is_err(),
                "repo slug should be rejected: {bad:?}"
            );
        }

        assert!(validate_repo_slug("owner/repo").is_ok());
        assert!(validate_repo_slug("Flow-Launcher/Flow.Launcher").is_ok());
        for bad in [
            "https://github.com/owner/repo",
            "owner/repo/extra",
            "../user#",
            "owner/repo ",
        ] {
            assert!(
                validate_repo_slug(bad).is_err(),
                "strict repo slug should be rejected: {bad:?}"
            );
        }

        assert_eq!(make_safe_app_id("con"), "app-con");
        let long_base = "a".repeat(125);
        let dedup = unique_valid_app_id(&long_base, |cand| cand == long_base);
        assert!(dedup.len() <= 128);
        assert!(is_valid_app_id(&dedup));

        for ok in [
            "/S",
            "/VERYSILENT",
            "/quiet",
            "/norestart",
            "/SP-",
            "--silent",
            "-q",
        ] {
            assert_eq!(validate_silent_arg(ok), Ok(ok));
        }
        for bad in [
            r"TRANSFORMS=\\evil\x.mst",
            "/i",
            "/y",
            "https://evil.com/a.msi",
            r"/DIR=C:\x",
            "/S & calc",
            "--",
            "/-",
            "---",
        ] {
            assert!(
                validate_silent_arg(bad).is_err(),
                "silent arg should be rejected: {bad:?}"
            );
        }
    }

    #[test]
    fn validates_shelf_manifest_and_converts_to_community_app() {
        let manifest = ShelfManifest {
            schema_version: 1,
            id: "my-tool".into(),
            name: "MyTool".into(),
            tagline: "Fast Windows utility".into(),
            category: "Utilities".into(),
            accent: "#58A6FF".into(),
            icon: "assets/icon.png".into(),
            homepage: Some("https://example.com".into()),
            installer: Some(ShelfManifestInstaller {
                asset_patterns: vec!["*windows-x64-setup.exe".into()],
                exclude_patterns: vec!["*arm64*".into()],
                checksum_patterns: vec!["*.sha256".into()],
                executable: "mytool.exe".into(),
                install_kind: InstallKind::NsisInstaller,
                silent_args: Some(vec!["/VERYSILENT".into()]),
            }),
            platforms: BTreeMap::new(),
        };
        let app = manifest.into_catalog_app("owner/my-tool", "owner").unwrap();
        assert_eq!(app.id, "my-tool");
        assert!(!app.user_added);
        assert_eq!(
            app.icon_url.as_deref(),
            Some("https://raw.githubusercontent.com/owner/my-tool/HEAD/assets/icon.png")
        );
        assert!(validate_community_app(&app).is_ok());

        for bad_icon in [
            "/assets/icon.png",
            "../icon.png",
            "assets/../icon.png",
            r"assets\icon.png",
            "assets/icon.ico",
            "assets/my icon.png",
        ] {
            assert!(
                validate_relative_icon_path(bad_icon).is_err(),
                "should reject icon path: {bad_icon:?}"
            );
        }

        let mut portable_manifest = manifest.clone();
        portable_manifest.installer.as_mut().unwrap().install_kind = InstallKind::PortableZip;
        assert!(validate_shelf_manifest(&portable_manifest).is_err());

        let mut empty_patterns = manifest;
        empty_patterns
            .installer
            .as_mut()
            .unwrap()
            .asset_patterns
            .clear();
        assert!(validate_shelf_manifest(&empty_patterns).is_err());
    }

    #[test]
    fn validate_catalog_rejects_overlap_and_invalid_removed_apps() {
        let app = CatalogApp {
            id: "clip".into(),
            name: "Clip".into(),
            tagline: "Clipboard tool".into(),
            author: "devDocs404".into(),
            category: "Utilities".into(),
            accent: "#D95136".into(),
            icon_url: Some("https://example.com/clip.png".into()),
            homepage: None,
            source: AppSource::GithubRelease {
                repo: "devDocs404/Clip".into(),
                asset_patterns: vec!["*setup.exe".into()],
                exclude_patterns: vec![],
                checksum_patterns: vec![],
                executable: Some("clip.exe".into()),
                install_kind: InstallKind::NsisInstaller,
                silent_args: None,
                platforms: BTreeMap::new(),
            },
            user_added: false,
            from_personal_sync: false,
        };
        let overlap = Catalog {
            version: 1,
            name: "Test".into(),
            apps: vec![app.clone()],
            removed_apps: vec![RemovedApp {
                id: "clip".into(),
                removed_at: "2026-12-25".into(),
                reason: "Withdrawn".into(),
                severity: RemovalSeverity::Delisted,
            }],
        };
        assert!(validate_catalog(&overlap).is_err());

        let missing_reason = Catalog {
            version: 1,
            name: "Test".into(),
            apps: vec![],
            removed_apps: vec![RemovedApp {
                id: "old-app".into(),
                removed_at: "2026-12-25".into(),
                reason: "   ".into(),
                severity: RemovalSeverity::Security,
            }],
        };
        assert!(validate_catalog(&missing_reason).is_err());

        let valid = Catalog {
            version: 1,
            name: "Test".into(),
            apps: vec![app],
            removed_apps: vec![RemovedApp {
                id: "old-app".into(),
                removed_at: "2026-12-25".into(),
                reason: "Withdrawn by publisher".into(),
                severity: RemovalSeverity::Delisted,
            }],
        };
        assert!(validate_catalog(&valid).is_ok());
    }

    #[test]
    fn theme_mode_defaults_to_system_and_round_trips() {
        let legacy: ShelfConfig =
            serde_json::from_str(r#"{"enable_community_apps":true}"#).unwrap();
        assert_eq!(legacy.theme_mode, ThemeMode::System);

        for (mode, expected_json) in [
            (ThemeMode::Light, "\"light\""),
            (ThemeMode::Dark, "\"dark\""),
            (ThemeMode::System, "\"system\""),
        ] {
            let cfg = ShelfConfig {
                theme_mode: mode,
                ..Default::default()
            };
            let json = serde_json::to_string(&cfg).unwrap();
            assert!(json.contains(&format!("\"theme_mode\":{expected_json}")));
            let parsed: ShelfConfig = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed.theme_mode, mode);
        }
    }

    #[test]
    fn window_view_source_and_notify_default_and_round_trip() {
        let legacy: ShelfConfig = serde_json::from_str("{}").unwrap();
        assert!(legacy.notify_on_updates);
        assert_eq!(legacy.window_placement, WindowPlacement::default());
        assert_eq!(legacy.view_mode, SavedViewMode::Grid);
        assert_eq!(legacy.source_filter, SavedSourceFilter::All);

        let cfg = ShelfConfig {
            notify_on_updates: false,
            window_placement: WindowPlacement {
                width: 1440,
                height: 900,
                maximized: true,
            },
            view_mode: SavedViewMode::List,
            source_filter: SavedSourceFilter::MyApps,
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: ShelfConfig = serde_json::from_str(&json).unwrap();
        assert!(!parsed.notify_on_updates);
        assert_eq!(parsed.window_placement, cfg.window_placement);
        assert_eq!(parsed.view_mode, SavedViewMode::List);
        assert_eq!(parsed.source_filter, SavedSourceFilter::MyApps);

        assert_eq!(
            WindowPlacement {
                width: 100,
                height: 100,
                maximized: true,
            }
            .clamped(),
            WindowPlacement {
                width: 760,
                height: 520,
                maximized: true,
            }
        );
    }
}
