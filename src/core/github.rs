use super::model::{
    AppSource, CatalogApp, InstallKind, ReadmeCacheEntry, ReleaseAsset, ReleaseInfo, RepoMetadata,
    normalize_version_string, unix_now,
};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const USER_AGENT: &str = concat!("Shelf/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone)]
pub enum ReleaseFetchOutcome {
    Updated(ReleaseInfo),
    NotModified(ReleaseInfo),
}

impl ReleaseFetchOutcome {
    pub fn into_info(self) -> ReleaseInfo {
        match self {
            Self::Updated(info) | Self::NotModified(info) => info,
        }
    }
}

#[derive(Debug, Clone)]
pub enum RepoFetchOutcome {
    Updated(RepoMetadata),
    NotModified(RepoMetadata),
}

impl RepoFetchOutcome {
    pub fn into_meta(self) -> RepoMetadata {
        match self {
            Self::Updated(meta) | Self::NotModified(meta) => meta,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ReadmeFetchOutcome {
    Updated(Option<ReadmeCacheEntry>),
    NotModified(ReadmeCacheEntry),
}

/// Clean parsed block from README or release notes markdown for native GPUI rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading { level: u8, text: String },
    Paragraph(String),
    Bullet(String),
    Blockquote(String),
    CodeBlock(String),
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    content_type: Option<String>,
    #[serde(default)]
    download_count: u64,
}

#[derive(Debug, Deserialize)]
struct GhLicense {
    #[serde(default)]
    spdx_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhRepo {
    name: String,
    full_name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    homepage: Option<String>,
    html_url: String,
    owner: GhOwner,
    #[serde(default)]
    stargazers_count: u64,
    #[serde(default)]
    forks_count: u64,
    #[serde(default)]
    open_issues_count: u64,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    topics: Vec<String>,
    #[serde(default)]
    license: Option<GhLicense>,
    #[serde(default)]
    pushed_at: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhOwner {
    login: String,
}

pub fn build_api_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(25)))
        .build();
    config.into()
}

pub fn build_download_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .build();
    config.into()
}

pub fn host_arch() -> &'static str {
    std::env::consts::ARCH
}

/// Normalizes `owner/repo` or `https://github.com/owner/repo(.git)` into `owner/repo`.
pub fn normalize_repo_slug(input: &str) -> Result<String, String> {
    let mut s = input.trim();
    if s.is_empty() {
        return Err("Repository cannot be empty".into());
    }
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "github.com/",
        "git@github.com:",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    let s = s.trim_end_matches('/').trim_end_matches(".git");
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return Err("Use 'owner/repo' or a GitHub repository URL".into());
    }
    Ok(format!("{}/{}", parts[0], parts[1]))
}

pub fn fetch_latest_release(
    source: &AppSource,
    cached: Option<&ReleaseInfo>,
    token: Option<&str>,
) -> Result<ReleaseFetchOutcome, String> {
    let AppSource::GithubRelease { repo, .. } = source;
    let slug = normalize_repo_slug(repo)?;
    let agent = build_api_agent();

    let latest_url = format!("https://api.github.com/repos/{slug}/releases/latest");
    let etag = cached
        .filter(|c| c.repo.eq_ignore_ascii_case(&slug))
        .and_then(|c| c.etag.as_deref());

    let (status, resp_etag, body) = call_github_json(&agent, &latest_url, etag, token)?;

    if status == 304
        && let Some(mut prev) = cached.cloned()
    {
        prev.checked_at_unix = unix_now();
        return Ok(ReleaseFetchOutcome::NotModified(prev));
    }

    let (final_status, final_etag, final_body) = if status == 404 {
        // Fallback when a repo only has prereleases.
        let list_url = format!("https://api.github.com/repos/{slug}/releases?per_page=1");
        let (st, et, bd) = call_github_json(&agent, &list_url, None, token)?;
        if st != 200 {
            return Err(format_github_error(st, &slug, &bd));
        }
        let mut releases: Vec<GhRelease> = serde_json::from_str(&bd)
            .map_err(|e| format!("Failed to parse releases list for {slug}: {e}"))?;
        let first = releases
            .drain(..)
            .next()
            .ok_or_else(|| format!("No GitHub releases found for {slug}"))?;
        let info = build_release_info(&slug, first, source, et);
        return Ok(ReleaseFetchOutcome::Updated(info));
    } else {
        (status, resp_etag, body)
    };

    if final_status != 200 {
        return Err(format_github_error(final_status, &slug, &final_body));
    }

    let gh: GhRelease = serde_json::from_str(&final_body)
        .map_err(|e| format!("Failed to parse latest release for {slug}: {e}"))?;
    Ok(ReleaseFetchOutcome::Updated(build_release_info(
        &slug, gh, source, final_etag,
    )))
}

fn call_github_request(
    agent: &ureq::Agent,
    url: &str,
    accept: &str,
    etag: Option<&str>,
    token: Option<&str>,
) -> Result<(u16, Option<String>, String), String> {
    let mut req = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", accept)
        .header("X-GitHub-Api-Version", "2022-11-28");

    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }
    if let Some(tag) = etag {
        req = req.header("If-None-Match", tag);
    }

    let mut resp = req
        .call()
        .map_err(|e| format!("GitHub request failed: {e}"))?;
    let status = resp.status().as_u16();
    let resp_etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = if status == 304 {
        String::new()
    } else {
        resp.body_mut()
            .read_to_string()
            .map_err(|e| format!("Failed to read GitHub response: {e}"))?
    };

    Ok((status, resp_etag, body))
}

fn call_github_json(
    agent: &ureq::Agent,
    url: &str,
    etag: Option<&str>,
    token: Option<&str>,
) -> Result<(u16, Option<String>, String), String> {
    call_github_request(agent, url, "application/vnd.github+json", etag, token)
}

/// Fetches GitHub repository stats & metadata with ETag (`304 Not Modified`) caching.
pub fn fetch_repo_metadata(
    repo: &str,
    cached: Option<&RepoMetadata>,
    token: Option<&str>,
) -> Result<RepoFetchOutcome, String> {
    let slug = normalize_repo_slug(repo)?;
    let agent = build_api_agent();
    let url = format!("https://api.github.com/repos/{slug}");
    let etag = cached
        .filter(|c| c.repo.eq_ignore_ascii_case(&slug))
        .and_then(|c| c.etag.as_deref());

    let (status, resp_etag, body) = call_github_json(&agent, &url, etag, token)?;
    if status == 304
        && let Some(mut prev) = cached.cloned()
    {
        prev.checked_at_unix = unix_now();
        return Ok(RepoFetchOutcome::NotModified(prev));
    }
    if status != 200 {
        return Err(format_github_error(status, &slug, &body));
    }

    let gh_repo: GhRepo = serde_json::from_str(&body)
        .map_err(|e| format!("Failed to parse GitHub repository metadata for {slug}: {e}"))?;
    Ok(RepoFetchOutcome::Updated(build_repo_metadata(
        &slug, gh_repo, resp_etag,
    )))
}

fn build_repo_metadata(slug: &str, gh_repo: GhRepo, etag: Option<String>) -> RepoMetadata {
    let license = gh_repo.license.and_then(|lic| {
        lic.spdx_id
            .filter(|id| !id.trim().is_empty() && id != "NOASSERTION")
            .or_else(|| lic.name.filter(|n| !n.trim().is_empty() && n != "Other"))
    });

    RepoMetadata {
        repo: slug.to_string(),
        stars: gh_repo.stargazers_count,
        forks: gh_repo.forks_count,
        open_issues: gh_repo.open_issues_count,
        license,
        language: gh_repo.language.filter(|l| !l.trim().is_empty()),
        topics: gh_repo.topics,
        description: gh_repo.description.filter(|d| !d.trim().is_empty()),
        homepage: gh_repo.homepage.filter(|h| !h.trim().is_empty()),
        updated_at: gh_repo.pushed_at.or(gh_repo.updated_at),
        etag,
        checked_at_unix: unix_now(),
    }
}

/// Fetches raw README content for a GitHub repo on demand with ETag (`304 Not Modified`) caching.
///
/// Tries `raw.githubusercontent.com/{slug}/HEAD/{candidate}` first (uses zero GitHub REST API quota),
/// and falls back to `GET /repos/{slug}/readme` only when raw CDN URLs return 404 (e.g. private repos).
pub fn fetch_repo_readme(
    repo: &str,
    cached: Option<&ReadmeCacheEntry>,
    token: Option<&str>,
) -> Result<ReadmeFetchOutcome, String> {
    const RAW_CANDIDATES: &[&str] = &[
        "README.md",
        "readme.md",
        "Readme.md",
        "README.rst",
        "README.txt",
    ];

    let slug = normalize_repo_slug(repo)?;
    let agent = build_api_agent();
    let etag = cached
        .filter(|c| c.repo.eq_ignore_ascii_case(&slug))
        .and_then(|c| c.etag.as_deref());

    let mut had_transport_error: Option<String> = None;

    for (idx, candidate) in RAW_CANDIDATES.iter().enumerate() {
        let raw_url = format!("https://raw.githubusercontent.com/{slug}/HEAD/{candidate}");
        let cond_etag = if idx == 0 { etag } else { None };
        let mut req = agent.get(&raw_url).header("User-Agent", USER_AGENT);
        if let Some(tag) = cond_etag {
            req = req.header("If-None-Match", tag);
        }

        match req.call() {
            Ok(mut resp) => {
                let status = resp.status().as_u16();
                if status == 304
                    && let Some(mut prev) = cached.cloned()
                {
                    prev.checked_at_unix = unix_now();
                    return Ok(ReadmeFetchOutcome::NotModified(prev));
                }
                if status == 200 {
                    let resp_etag = resp
                        .headers()
                        .get("etag")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    let body = resp
                        .body_mut()
                        .read_to_string()
                        .map_err(|e| format!("Failed reading README from GitHub: {e}"))?;
                    return Ok(ReadmeFetchOutcome::Updated(Some(ReadmeCacheEntry {
                        repo: slug,
                        content: truncate_readme(body),
                        etag: resp_etag,
                        checked_at_unix: unix_now(),
                    })));
                }
            }
            Err(err) => {
                had_transport_error = Some(format!("Failed reaching GitHub: {err}"));
                break;
            }
        }
    }

    // Fallback to REST API (e.g. private repo with DPAPI token or non-standard README path).
    let has_token = token.is_some_and(|t| !t.trim().is_empty());
    if let Some(err) = had_transport_error
        && !has_token
    {
        return Err(err);
    }

    let api_url = format!("https://api.github.com/repos/{slug}/readme");
    let (status, resp_etag, body) = call_github_request(
        &agent,
        &api_url,
        "application/vnd.github.raw+json",
        etag,
        token,
    )?;

    if status == 304
        && let Some(mut prev) = cached.cloned()
    {
        prev.checked_at_unix = unix_now();
        return Ok(ReadmeFetchOutcome::NotModified(prev));
    }
    if status == 404 {
        return Ok(ReadmeFetchOutcome::Updated(None));
    }
    if status != 200 {
        return Err(format_github_error(status, &slug, &body));
    }

    Ok(ReadmeFetchOutcome::Updated(Some(ReadmeCacheEntry {
        repo: slug,
        content: truncate_readme(body),
        etag: resp_etag,
        checked_at_unix: unix_now(),
    })))
}

fn truncate_readme(body: String) -> String {
    const MAX_README_BYTES: usize = 64 * 1024;
    if body.len() > MAX_README_BYTES {
        let mut end = MAX_README_BYTES;
        while !body.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        format!("{}\n\n...", &body[..end])
    } else {
        body
    }
}

fn format_github_error(status: u16, slug: &str, body: &str) -> String {
    if status == 403 && body.to_ascii_lowercase().contains("rate limit") {
        return "GitHub API rate limit exceeded. Add an optional GitHub token in Settings.".into();
    }
    if status == 404 {
        return format!("Repository or release not found for {slug}");
    }
    format!("GitHub API returned HTTP {status} for {slug}")
}

fn build_release_info(
    repo: &str,
    gh: GhRelease,
    source: &AppSource,
    etag: Option<String>,
) -> ReleaseInfo {
    let assets: Vec<ReleaseAsset> = gh
        .assets
        .into_iter()
        .map(|a| ReleaseAsset {
            name: a.name,
            download_url: a.browser_download_url,
            size: a.size,
            content_type: a.content_type,
            download_count: a.download_count,
        })
        .collect();

    let total_downloads: u64 = assets.iter().map(|a| a.download_count).sum();
    let (selected_asset, detected_kind) = select_best_windows_asset(&assets, source, host_arch());
    let windows_assets = collect_windows_assets(&assets, source, host_arch(), selected_asset.as_ref());
    let checksum_asset =
        selected_asset
            .as_ref()
            .and_then(|selected| select_checksum_asset(&assets, selected, source));

    let version = normalize_version_string(&gh.tag_name);

    ReleaseInfo {
        repo: repo.to_string(),
        tag_name: gh.tag_name,
        version,
        published_at: gh.published_at,
        release_notes: gh.body.unwrap_or_default(),
        html_url: gh.html_url,
        selected_asset,
        checksum_asset,
        detected_kind,
        total_downloads,
        windows_assets,
        etag,
        checked_at_unix: unix_now(),
    }
}

/// Probes any `owner/repo` on GitHub and returns a pre-filled `CatalogApp` draft, latest release, and repo stats.
pub fn probe_repo(
    input: &str,
    token: Option<&str>,
) -> Result<(CatalogApp, Option<ReleaseInfo>, RepoMetadata), String> {
    let slug = normalize_repo_slug(input)?;
    let agent = build_api_agent();
    let url = format!("https://api.github.com/repos/{slug}");
    let (status, etag, body) = call_github_json(&agent, &url, None, token)?;
    if status != 200 {
        return Err(format_github_error(status, &slug, &body));
    }

    let gh_repo: GhRepo = serde_json::from_str(&body)
        .map_err(|e| format!("Failed to parse GitHub repository metadata: {e}"))?;

    let id = gh_repo
        .name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();

    let source = AppSource::GithubRelease {
        repo: gh_repo.full_name.clone(),
        asset_patterns: Vec::new(),
        exclude_patterns: Vec::new(),
        checksum_patterns: vec!["*.sha256".into(), "*checksum*".into()],
        executable: None,
        install_kind: InstallKind::Auto,
        silent_args: None,
    };

    let release = fetch_latest_release(&source, None, token)
        .ok()
        .map(ReleaseFetchOutcome::into_info);

    let homepage = gh_repo
        .homepage
        .clone()
        .filter(|h| !h.trim().is_empty())
        .or_else(|| Some(gh_repo.html_url.clone()));

    let app = CatalogApp {
        id: if id.is_empty() {
            "custom-app".into()
        } else {
            id
        },
        name: gh_repo.name.clone(),
        accent_split: None,
        tagline: gh_repo
            .description
            .clone()
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| "GitHub release application".into()),
        author: gh_repo.owner.login.clone(),
        category: "Utilities".into(),
        accent: "#58A6FF".into(),
        icon_url: discover_repo_icon_url(&gh_repo.full_name),
        homepage,
        source,
        user_added: true,
    };

    let meta = build_repo_metadata(&slug, gh_repo, etag);
    Ok((app, release, meta))
}

/// Selects the best Windows installer or portable asset from a GitHub release.
pub fn select_best_windows_asset(
    assets: &[ReleaseAsset],
    source: &AppSource,
    arch: &str,
) -> (Option<ReleaseAsset>, InstallKind) {
    let AppSource::GithubRelease {
        asset_patterns,
        exclude_patterns,
        install_kind,
        ..
    } = source;

    let mut best: Option<(i32, &ReleaseAsset, InstallKind)> = None;

    for asset in assets {
        let lower = asset.name.to_ascii_lowercase();

        if is_non_installable_or_other_os(&lower) {
            continue;
        }
        if !matches_architecture(&lower, arch) {
            continue;
        }
        if exclude_patterns
            .iter()
            .any(|pat| glob_match::glob_match(&pat.to_ascii_lowercase(), &lower))
        {
            continue;
        }

        let Some(kind) = infer_kind(&lower, *install_kind) else {
            continue;
        };

        let mut score: i32 = 0;

        // Explicit catalog pattern priority (earlier pattern = higher bonus).
        if !asset_patterns.is_empty() {
            if let Some(idx) = asset_patterns
                .iter()
                .position(|pat| glob_match::glob_match(&pat.to_ascii_lowercase(), &lower))
            {
                score += 10_000 - (idx as i32 * 250);
            } else {
                // Keep non-matching Windows assets as low-priority fallback only when kind is Auto.
                if *install_kind != InstallKind::Auto {
                    continue;
                }
                score -= 500;
            }
        }

        // Preference order when Auto: portable zip/exe > setup exe > msi.
        score += match kind {
            InstallKind::PortableZip => 500,
            InstallKind::PortableExe => 450,
            InstallKind::NsisInstaller => 250,
            InstallKind::MsiInstaller => 150,
            InstallKind::Auto => 0,
        };

        if lower.contains("portable") {
            score += 120;
        }
        if lower.contains("win") || lower.contains("x64") || lower.contains("x86_64") {
            score += 80;
        }
        if matches_exact_arch_token(&lower, arch) {
            score += 60;
        }

        let replace = best
            .as_ref()
            .is_none_or(|(best_score, _, _)| score > *best_score);
        if replace {
            best = Some((score, asset, kind));
        }
    }

    match best {
        Some((_, asset, kind)) => (Some(asset.clone()), kind),
        None => (None, *install_kind),
    }
}

/// Collects all compatible Windows installable assets (selected asset placed first).
pub fn collect_windows_assets(
    assets: &[ReleaseAsset],
    source: &AppSource,
    arch: &str,
    selected: Option<&ReleaseAsset>,
) -> Vec<ReleaseAsset> {
    let AppSource::GithubRelease {
        exclude_patterns, ..
    } = source;

    let mut list: Vec<ReleaseAsset> = assets
        .iter()
        .filter(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            !is_non_installable_or_other_os(&lower)
                && matches_architecture(&lower, arch)
                && !exclude_patterns
                    .iter()
                    .any(|pat| glob_match::glob_match(&pat.to_ascii_lowercase(), &lower))
                && (lower.ends_with(".zip") || lower.ends_with(".exe") || lower.ends_with(".msi"))
        })
        .cloned()
        .collect();

    if let Some(sel) = selected {
        list.sort_by_key(|a| if a.name == sel.name { 0 } else { 1 });
    }
    list
}

fn is_non_installable_or_other_os(lower: &str) -> bool {
    const NON_INSTALL_EXTS: &[&str] = &[
        ".sha256",
        ".sha512",
        ".sig",
        ".asc",
        ".json",
        ".txt",
        ".md",
        ".blockmap",
        ".dmg",
        ".pkg",
        ".appimage",
        ".deb",
        ".rpm",
        ".tar.gz",
        ".tar.xz",
        ".tar.zst",
        ".tgz",
    ];
    if NON_INSTALL_EXTS.iter().any(|ext| lower.ends_with(ext)) {
        return true;
    }

    const OTHER_OS_TOKENS: &[&str] = &["linux", "darwin", "macos", "osx", "ubuntu", "fedora"];
    OTHER_OS_TOKENS.iter().any(|tok| lower.contains(tok))
}

fn matches_architecture(lower: &str, arch: &str) -> bool {
    let is_arm_name =
        lower.contains("arm64") || lower.contains("arm-64") || lower.contains("aarch64");
    let is_x64_name = lower.contains("x86_64")
        || lower.contains("x86-64")
        || lower.contains("x64")
        || lower.contains("amd64")
        || lower.contains("win64");
    let is_x86_only = (lower.contains("i686") || lower.contains("x86") || lower.contains("win32"))
        && !lower.contains("x86_64")
        && !lower.contains("x86-64");

    match arch {
        "x86_64" => !is_arm_name && !is_x86_only,
        "aarch64" => !is_x64_name && !is_x86_only,
        _ => true,
    }
}

fn matches_exact_arch_token(lower: &str, arch: &str) -> bool {
    match arch {
        "x86_64" => {
            lower.contains("x86_64")
                || lower.contains("x86-64")
                || lower.contains("x64")
                || lower.contains("amd64")
        }
        "aarch64" => {
            lower.contains("arm64") || lower.contains("arm-64") || lower.contains("aarch64")
        }
        _ => false,
    }
}

fn infer_kind(lower: &str, configured: InstallKind) -> Option<InstallKind> {
    if lower.ends_with(".msi") {
        return Some(InstallKind::MsiInstaller);
    }
    if lower.ends_with(".zip") {
        return Some(InstallKind::PortableZip);
    }
    if lower.ends_with(".exe") {
        return match configured {
            InstallKind::NsisInstaller => Some(InstallKind::NsisInstaller),
            InstallKind::PortableExe => Some(InstallKind::PortableExe),
            _ => {
                if lower.contains("setup") || lower.contains("installer") {
                    Some(InstallKind::NsisInstaller)
                } else {
                    Some(InstallKind::PortableExe)
                }
            }
        };
    }
    None
}

/// Finds a companion checksum asset (`.sha256` or `checksums` manifest) for the selected binary.
pub fn select_checksum_asset(
    assets: &[ReleaseAsset],
    selected: &ReleaseAsset,
    source: &AppSource,
) -> Option<ReleaseAsset> {
    let exact_name = format!("{}.sha256", selected.name).to_ascii_lowercase();
    if let Some(exact) = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase() == exact_name)
    {
        return Some(exact.clone());
    }

    let AppSource::GithubRelease {
        checksum_patterns, ..
    } = source;

    let mut patterns: Vec<String> = checksum_patterns
        .iter()
        .map(|p| p.to_ascii_lowercase())
        .collect();
    if patterns.is_empty() {
        patterns.push("*.sha256".into());
        patterns.push("*checksum*".into());
        patterns.push("sha256sums*".into());
    }

    for pat in patterns {
        if let Some(found) = assets
            .iter()
            .find(|a| glob_match::glob_match(&pat, &a.name.to_ascii_lowercase()))
        {
            return Some(found.clone());
        }
    }
    None
}

/// Extracts a 64-char lowercase hex SHA-256 digest matching `asset_filename` from checksum text.
pub fn parse_expected_sha256(content: &str, asset_filename: &str) -> Option<String> {
    let target_lower = asset_filename.to_ascii_lowercase();
    let lines: Vec<&str> = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();

    // Multi-line or named entries: `<hash>  <filename>`, `<hash> *<filename>`, or `SHA256 (<file>) = <hash>`.
    for line in &lines {
        if let Some((hash, name_part)) = parse_named_checksum_line(line) {
            let file_only = Path::new(name_part)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(name_part)
                .to_ascii_lowercase();
            if file_only == target_lower {
                return Some(hash);
            }
        }
    }

    // Bare single-hash `.sha256` file (e.g. `deadbeef...` or `deadbeef...  ClipOxide.exe`).
    if lines.len() == 1
        && let Some(tok) = lines[0].split_whitespace().next()
        && is_sha256_hex(tok)
    {
        return Some(tok.to_ascii_lowercase());
    }

    None
}

fn parse_named_checksum_line(line: &str) -> Option<(String, &str)> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() >= 2 && is_sha256_hex(parts[0]) {
        let name = parts[1].trim_start_matches('*');
        return Some((parts[0].to_ascii_lowercase(), name));
    }
    if parts.len() >= 2 && is_sha256_hex(parts[parts.len() - 1]) {
        let name = parts[0]
            .trim_end_matches(':')
            .trim_start_matches('(')
            .trim_end_matches(')');
        return Some((parts[parts.len() - 1].to_ascii_lowercase(), name));
    }
    None
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Builds prioritized candidate `raw.githubusercontent.com` icon URLs for a repository slug.
pub fn candidate_repo_icon_urls(repo_slug: &str) -> Vec<String> {
    let slug = normalize_repo_slug(repo_slug).unwrap_or_else(|_| repo_slug.trim().to_string());
    let repo_lower = slug
        .split('/')
        .nth(1)
        .unwrap_or_default()
        .to_ascii_lowercase();

    let mut candidates = vec![
        "src-tauri/icons/128x128.png".to_string(),
        "src-tauri/icons/icon.png".to_string(),
        "app-icon.png".to_string(),
        "assets/icon.png".to_string(),
        "assets/logo.png".to_string(),
    ];
    if !repo_lower.is_empty() {
        candidates.push(format!("assets/{repo_lower}.png"));
        candidates.push(format!("assets/{repo_lower}-256.png"));
    }
    candidates.extend([
        "assets/icons/icon.png".to_string(),
        "docs/icon.png".to_string(),
        "docs/logo.png".to_string(),
        "resources/icon.png".to_string(),
        "build/icon.png".to_string(),
        "public/icon.png".to_string(),
        "icon.png".to_string(),
        "logo.png".to_string(),
        "src-tauri/icons/icon.ico".to_string(),
        "assets/icon.ico".to_string(),
        "icon.ico".to_string(),
    ]);

    let mut urls = Vec::with_capacity(candidates.len());
    for rel in candidates {
        let url = format!("https://raw.githubusercontent.com/{slug}/HEAD/{rel}");
        if !urls.contains(&url) {
            urls.push(url);
        }
    }
    urls
}

/// Probes common repository icon locations on raw CDN (0 GitHub API quota).
pub fn discover_repo_icon_url(repo_slug: &str) -> Option<String> {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(12)))
        .build();
    let agent: ureq::Agent = config.into();

    for url in candidate_repo_icon_urls(repo_slug) {
        if let Ok(resp) = agent.head(&url).header("User-Agent", USER_AGENT).call()
            && resp.status().as_u16() == 200
        {
            return Some(url);
        }
    }
    None
}

/// Downloads an app icon (`png`, `ico`, `webp`, `jpg`), normalizes it to <= 96x96 PNG, and caches it.
pub fn fetch_and_cache_icon(icon_url: &str, dest_png: &Path) -> Result<PathBuf, String> {
    let agent = build_api_agent();
    let mut resp = agent
        .get(icon_url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("Icon fetch failed: {e}"))?;

    if resp.status().as_u16() != 200 {
        return Err(format!("Icon download HTTP {}", resp.status().as_u16()));
    }

    let bytes = resp
        .body_mut()
        .read_to_vec()
        .map_err(|e| format!("Failed reading icon bytes: {e}"))?;

    let img = image::load_from_memory(&bytes)
        .map_err(|e| format!("Failed decoding icon image: {e}"))?;
    let resized = if img.width() > 96 || img.height() > 96 {
        img.resize(96, 96, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };

    if let Some(parent) = dest_png.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating icon cache dir: {e}"))?;
    }

    let mut out_bytes = Vec::new();
    resized
        .write_to(&mut std::io::Cursor::new(&mut out_bytes), image::ImageFormat::Png)
        .map_err(|e| format!("Failed encoding PNG icon: {e}"))?;

    super::storage::write_bytes_atomic(dest_png, &out_bytes)?;
    Ok(dest_png.to_path_buf())
}

/// Converts raw GitHub README or Release Notes Markdown into clean readable blocks,
/// stripping raw HTML tags, shield/badge image rows, and cluttered inline syntax.
pub fn parse_markdown_blocks(raw: &str) -> Vec<MdBlock> {
    const MAX_BLOCKS: usize = 120;
    let mut blocks = Vec::new();
    let mut para_buf: Vec<String> = Vec::new();
    let mut in_code = false;
    let mut code_buf: Vec<String> = Vec::new();

    let flush_para = |buf: &mut Vec<String>, out: &mut Vec<MdBlock>| {
        if buf.is_empty() {
            return;
        }
        let joined = buf.join(" ");
        let cleaned = strip_inline_markdown(&joined);
        if !cleaned.is_empty() {
            out.push(MdBlock::Paragraph(cleaned));
        }
        buf.clear();
    };

    for raw_line in raw.lines() {
        if blocks.len() >= MAX_BLOCKS {
            break;
        }
        let trimmed = raw_line.trim();

        if trimmed.starts_with("```") {
            flush_para(&mut para_buf, &mut blocks);
            if in_code {
                let code = code_buf.join("\n").trim().to_string();
                if !code.is_empty() {
                    blocks.push(MdBlock::CodeBlock(code));
                }
                code_buf.clear();
                in_code = false;
            } else {
                in_code = true;
            }
            continue;
        }

        if in_code {
            code_buf.push(raw_line.to_string());
            continue;
        }

        if trimmed.is_empty() {
            flush_para(&mut para_buf, &mut blocks);
            continue;
        }

        // Skip horizontal rules, comment blocks, HTML tags, and pure badge/image rows.
        if trimmed.starts_with("<!--")
            || trimmed.starts_with('<') && trimmed.ends_with('>')
            || trimmed == "---"
            || trimmed == "***"
            || trimmed == "___"
            || is_image_or_badge_line(trimmed)
        {
            flush_para(&mut para_buf, &mut blocks);
            continue;
        }

        if let Some((level, rest)) = parse_heading(trimmed) {
            flush_para(&mut para_buf, &mut blocks);
            let title = strip_inline_markdown(rest);
            if !title.is_empty() {
                blocks.push(MdBlock::Heading { level, text: title });
            }
            continue;
        }

        if let Some(quote_body) = trimmed.strip_prefix("> ") {
            flush_para(&mut para_buf, &mut blocks);
            let text = strip_inline_markdown(quote_body.trim());
            if !text.is_empty() {
                blocks.push(MdBlock::Blockquote(text));
            }
            continue;
        }

        if let Some(bullet_body) = parse_bullet(trimmed) {
            flush_para(&mut para_buf, &mut blocks);
            let text = strip_inline_markdown(bullet_body);
            if !text.is_empty() {
                blocks.push(MdBlock::Bullet(text));
            }
            continue;
        }

        let line_no_html = strip_html_tags(trimmed);
        if !line_no_html.trim().is_empty() {
            para_buf.push(line_no_html);
        }
    }

    if in_code && !code_buf.is_empty() && blocks.len() < MAX_BLOCKS {
        let code = code_buf.join("\n").trim().to_string();
        if !code.is_empty() {
            blocks.push(MdBlock::CodeBlock(code));
        }
    }
    flush_para(&mut para_buf, &mut blocks);
    blocks
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = line[hashes..].trim_start();
    if rest.is_empty() {
        return None;
    }
    Some((hashes as u8, rest.trim_end_matches('#').trim()))
}

fn parse_bullet(line: &str) -> Option<&str> {
    if let Some(rest) = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("+ "))
    {
        return Some(rest.trim());
    }
    let digits = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && let Some(rest) = line[digits..].strip_prefix(". ")
    {
        return Some(rest.trim());
    }
    None
}

fn is_image_or_badge_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("![") || t.starts_with("[![")
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn strip_inline_markdown(input: &str) -> String {
    let without_html = strip_html_tags(input);
    // Strip markdown images `![alt](url)` and simplify `[label](url)` -> `label`.
    let mut res = String::with_capacity(without_html.len());
    let chars: Vec<char> = without_html.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        if chars[i] == '!'
            && i + 1 < chars.len()
            && chars[i + 1] == '['
            && let Some(end_link) = find_closing_paren_after_bracket(&chars, i + 1)
        {
            i = end_link + 1;
            continue;
        }
        if chars[i] == '['
            && let Some((label, end_link)) = parse_markdown_link(&chars, i)
        {
            res.push_str(&label);
            i = end_link + 1;
            continue;
        }
        if !matches!(chars[i], '*' | '`') {
            res.push(chars[i]);
        }
        i += 1;
    }

    res.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find_closing_paren_after_bracket(chars: &[char], open_bracket: usize) -> Option<usize> {
    let mut j = open_bracket + 1;
    while j < chars.len() && chars[j] != ']' {
        j += 1;
    }
    if j + 1 < chars.len() && chars[j] == ']' && chars[j + 1] == '(' {
        let mut k = j + 2;
        while k < chars.len() && chars[k] != ')' {
            k += 1;
        }
        if k < chars.len() {
            return Some(k);
        }
    }
    None
}

fn parse_markdown_link(chars: &[char], open_bracket: usize) -> Option<(String, usize)> {
    let mut j = open_bracket + 1;
    while j < chars.len() && chars[j] != ']' {
        j += 1;
    }
    if j + 1 < chars.len() && chars[j] == ']' && chars[j + 1] == '(' {
        let label: String = chars[open_bracket + 1..j].iter().collect();
        let mut k = j + 2;
        while k < chars.len() && chars[k] != ')' {
            k += 1;
        }
        if k < chars.len() {
            return Some((label, k));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.into(),
            download_url: format!("https://example.com/{name}"),
            size: 1024,
            content_type: None,
            download_count: 10,
        }
    }

    #[test]
    fn normalizes_github_urls_and_slugs() {
        assert_eq!(
            normalize_repo_slug("devDocs404/ClipOxide").unwrap(),
            "devDocs404/ClipOxide"
        );
        assert_eq!(
            normalize_repo_slug("https://github.com/devDocs404/Forma.git").unwrap(),
            "devDocs404/Forma"
        );
        assert!(normalize_repo_slug("invalid").is_err());
    }

    #[test]
    fn selects_portable_over_setup_and_excludes_arm64_and_other_os() {
        let assets = vec![
            asset("RENotepad-0.15.1-arm64-portable.zip"),
            asset("RENotepad-0.15.1-arm64-setup.exe"),
            asset("RENotepad-0.15.1-setup.exe"),
            asset("RENotepad-0.15.1-portable.zip"),
        ];
        let src = AppSource::GithubRelease {
            repo: "devDocs404/RENotepad".into(),
            asset_patterns: vec!["*portable.zip".into(), "*setup.exe".into()],
            exclude_patterns: vec!["*arm64*".into(), "*.sha256".into()],
            checksum_patterns: vec![],
            executable: Some("RENotepad.exe".into()),
            install_kind: InstallKind::Auto,
            silent_args: None,
        };

        let (picked, kind) = select_best_windows_asset(&assets, &src, "x86_64");
        assert_eq!(picked.unwrap().name, "RENotepad-0.15.1-portable.zip");
        assert_eq!(kind, InstallKind::PortableZip);
    }

    #[test]
    fn excludes_hyphenated_arm_64_for_x64_host() {
        let assets = vec![
            asset("LocalSend-1.19.1-windows-arm-64.zip"),
            asset("LocalSend-1.19.1-windows-x86-64.zip"),
        ];
        let src = AppSource::GithubRelease {
            repo: "localsend/localsend".into(),
            asset_patterns: vec!["*windows-x86-64.zip".into()],
            exclude_patterns: vec!["*arm64*".into(), "*arm-64*".into()],
            checksum_patterns: vec![],
            executable: Some("localsend_app.exe".into()),
            install_kind: InstallKind::Auto,
            silent_args: None,
        };
        let (picked, kind) = select_best_windows_asset(&assets, &src, "x86_64");
        assert_eq!(picked.unwrap().name, "LocalSend-1.19.1-windows-x86-64.zip");
        assert_eq!(kind, InstallKind::PortableZip);
    }

    #[test]
    fn selects_forma_setup_ignoring_sig_and_json() {
        let assets = vec![
            asset("Forma_0.2.3_x64-setup.exe.sig"),
            asset("latest.json"),
            asset("Forma_0.2.3_x64-setup.exe"),
        ];
        let src = AppSource::GithubRelease {
            repo: "devDocs404/Forma".into(),
            asset_patterns: vec!["*x64-setup.exe".into()],
            exclude_patterns: vec!["*.sig".into(), "*.json".into()],
            checksum_patterns: vec![],
            executable: Some("forma.exe".into()),
            install_kind: InstallKind::NsisInstaller,
            silent_args: None,
        };

        let (picked, kind) = select_best_windows_asset(&assets, &src, "x86_64");
        assert_eq!(picked.unwrap().name, "Forma_0.2.3_x64-setup.exe");
        assert_eq!(kind, InstallKind::NsisInstaller);
    }

    #[test]
    fn parses_sha256_single_and_manifest_formats() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);

        let manifest = format!("{h1}  rustcalc-v0.10.0-linux.tar.gz\n{h2} *rustcalc-v0.10.0-windows-x86_64.zip\n");
        assert_eq!(
            parse_expected_sha256(&manifest, "rustcalc-v0.10.0-windows-x86_64.zip"),
            Some(h2.clone())
        );

        let single = format!("{}  ClipOxide-windows-x86_64.exe\n", h1.to_uppercase());
        assert_eq!(
            parse_expected_sha256(&single, "ClipOxide-windows-x86_64.exe"),
            Some(h1.clone())
        );

        let bare = format!("{h1}\n");
        assert_eq!(parse_expected_sha256(&bare, "anything.exe"), Some(h1));
    }

    #[test]
    fn parses_markdown_blocks_and_strips_badges() {
        let md = r#"
# Shelf

[![Build](https://img.shields.io/badge/build-passing-green)](https://example.com)

Fast **native** [launcher](https://example.com) for Windows.

> Important callout note.

## Features
- Portable `zip` extraction
- Clean layout

```powershell
cargo test
```
"#;
        let blocks = parse_markdown_blocks(md);
        assert!(matches!(
            &blocks[0],
            MdBlock::Heading { level: 1, text } if text == "Shelf"
        ));
        assert!(matches!(
            &blocks[1],
            MdBlock::Paragraph(p) if p == "Fast native launcher for Windows."
        ));
        assert!(matches!(
            &blocks[2],
            MdBlock::Blockquote(q) if q == "Important callout note."
        ));
        assert!(matches!(
            &blocks[3],
            MdBlock::Heading { level: 2, text } if text == "Features"
        ));
        assert!(matches!(&blocks[4], MdBlock::Bullet(b) if b == "Portable zip extraction"));
        assert!(matches!(&blocks[6], MdBlock::CodeBlock(c) if c == "cargo test"));
    }

    #[test]
    fn generates_deduplicated_repo_icon_candidates() {
        let urls = candidate_repo_icon_urls("devDocs404/Bench");
        assert_eq!(
            urls.first().map(String::as_str),
            Some("https://raw.githubusercontent.com/devDocs404/Bench/HEAD/src-tauri/icons/128x128.png")
        );
        assert!(urls.iter().any(|u| u.ends_with("/app-icon.png")));
        assert!(urls.iter().any(|u| u.ends_with("/assets/bench.png")));

        let unique: std::collections::HashSet<&String> = urls.iter().collect();
        assert_eq!(unique.len(), urls.len());
    }
}
