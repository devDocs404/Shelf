use super::model::{
    AppSource, CatalogApp, InstallKind, ReadmeCacheEntry, ReleaseAsset, ReleaseInfo, RepoMetadata,
    ShelfManifest, TargetOs, normalize_version_string, unix_now, validate_shelf_manifest,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::OnceLock,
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
    #[serde(default)]
    url: Option<String>,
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

// Each agent is shared for the life of the program, so requests to the same host reuse one
// connection instead of repeating the TLS handshake.

pub fn api_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
                .max_idle_connections_per_host(4)
                .timeout_connect(Some(Duration::from_secs(10)))
                .timeout_global(Some(Duration::from_secs(25)))
                .build()
                .into()
        })
        .clone()
}

pub fn download_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
                // Checksums and sizes describe the file as published.
                .accept_encoding("identity")
                .timeout_connect(Some(Duration::from_secs(15)))
                .timeout_recv_body(Some(Duration::from_secs(600)))
                .build()
                .into()
        })
        .clone()
}

pub fn icon_probe_agent() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
                .max_idle_connections_per_host(4)
                .timeout_connect(Some(Duration::from_secs(5)))
                .timeout_global(Some(Duration::from_secs(12)))
                .build()
                .into()
        })
        .clone()
}

/// Largest text reply Shelf accepts.
pub(crate) const MAX_TEXT_BYTES: u64 = 10 * 1024 * 1024;

/// Reads a reply of at most `max_bytes`, counted after unpacking: ureq's own limit counts the
/// compressed bytes, and a small reply can unpack into gigabytes.
pub(crate) fn read_body(
    resp: &mut ureq::http::Response<ureq::Body>,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    read_at_most(resp.body_mut().as_reader(), max_bytes)
}

pub(crate) fn read_text(
    resp: &mut ureq::http::Response<ureq::Body>,
    max_bytes: u64,
) -> Result<String, String> {
    let bytes = read_body(resp, max_bytes)?;
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned()))
}

fn read_at_most(reader: impl Read, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("the reply is larger than {max_bytes} bytes"));
    }
    Ok(bytes)
}

/// Parses and validates an HTTPS URL without control characters, whitespace, or userinfo.
pub fn validate_https_url(url: &str) -> Result<ureq::http::Uri, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL contains invalid whitespace or control characters".into());
    }
    let uri = ureq::http::Uri::try_from(trimmed).map_err(|e| format!("Invalid URL: {e}"))?;
    if !uri
        .scheme_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("https"))
    {
        return Err("Only https:// URLs are allowed".into());
    }
    if uri.host().is_none_or(str::is_empty) {
        return Err("URL is missing a host".into());
    }
    if uri.authority().is_some_and(|a| a.as_str().contains('@')) {
        return Err("URL userinfo is not allowed".into());
    }
    Ok(uri)
}

/// Returns true only for exact HTTPS GitHub API (and optionally raw CDN) hosts on port 443.
pub fn is_github_token_host(url: &str, allow_raw: bool) -> bool {
    let Ok(uri) = validate_https_url(url) else {
        return false;
    };
    if !uri.port_u16().is_none_or(|p| p == 443) {
        return false;
    }
    let Some(host) = uri.host() else {
        return false;
    };
    host.eq_ignore_ascii_case("api.github.com")
        || (allow_raw && host.eq_ignore_ascii_case("raw.githubusercontent.com"))
}

/// Resolves the download URL for a release asset. When a GitHub token is present and the asset
/// exposes a valid `api.github.com` asset URL, returns `(api_url, true)` so private release
/// assets can be fetched with `Accept: application/octet-stream`.
pub fn resolve_asset_download<'a>(asset: &'a ReleaseAsset, token: Option<&str>) -> (&'a str, bool) {
    let has_token = token.map(str::trim).is_some_and(|s| !s.is_empty());
    if has_token
        && let Some(api) = asset
            .api_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        && is_github_token_host(api, false)
    {
        return (api, true);
    }
    (asset.download_url.trim(), false)
}

pub fn host_arch() -> &'static str {
    std::env::consts::ARCH
}

pub use super::model::normalize_repo_slug;

pub fn fetch_latest_release(
    source: &AppSource,
    cached: Option<&ReleaseInfo>,
    token: Option<&str>,
) -> Result<ReleaseFetchOutcome, String> {
    let agent = api_agent();
    fetch_latest_release_with_agent(&agent, source, cached, token)
}

pub fn fetch_latest_release_with_agent(
    agent: &ureq::Agent,
    source: &AppSource,
    cached: Option<&ReleaseInfo>,
    token: Option<&str>,
) -> Result<ReleaseFetchOutcome, String> {
    let AppSource::GithubRelease { repo, .. } = source;
    let slug = normalize_repo_slug(repo)?;

    let latest_url = format!("https://api.github.com/repos/{slug}/releases/latest");
    let etag = cached
        .filter(|c| c.repo.eq_ignore_ascii_case(&slug))
        .and_then(|c| c.etag.as_deref());

    let (status, resp_etag, body) = call_github_json(agent, &latest_url, etag, token)?;

    if status == 304
        && let Some(mut prev) = cached.cloned()
    {
        prev.checked_at_unix = unix_now();
        return Ok(ReleaseFetchOutcome::NotModified(prev));
    }

    let (final_status, final_etag, final_body) = if status == 404 {
        // Fallback when a repo only has prereleases.
        let list_url = format!("https://api.github.com/repos/{slug}/releases?per_page=1");
        let (st, et, bd) = call_github_json(agent, &list_url, None, token)?;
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
        read_text(&mut resp, MAX_TEXT_BYTES)
            .map_err(|e| format!("Failed to read GitHub response: {e}"))?
    };

    Ok((status, resp_etag, body))
}

/// Pre-filled GitHub URL to create a classic personal access token with `public_repo` scope.
pub const GITHUB_CREATE_TOKEN_URL: &str =
    "https://github.com/settings/tokens/new?scopes=public_repo&description=Shelf";

/// Returned metadata when Shelf creates a GitHub issue via the API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedIssue {
    pub number: u64,
    pub html_url: String,
}

#[derive(Debug, Deserialize)]
struct GhCreatedIssue {
    number: u64,
    html_url: String,
}

/// Result of pre-flighting a Community app request against the GitHub API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommunityRequestPreflight {
    pub repo: String,
    pub license_spdx: String,
    pub has_shelf_manifest: bool,
    pub manifest_error: Option<String>,
    pub detected_oses: Vec<TargetOs>,
    pub latest_tag: Option<String>,
}

/// Verifies a repository meets basic public/license/release requirements before opening a Community request.
pub fn preflight_community_request(
    repo: &str,
    requested_oses: &[TargetOs],
    token: &str,
) -> Result<CommunityRequestPreflight, String> {
    if requested_oses.is_empty() {
        return Err("Select at least one target platform".into());
    }
    let slug = normalize_repo_slug(repo)?;
    let agent = api_agent();
    let tok = (!token.trim().is_empty()).then_some(token.trim());
    let url = format!("https://api.github.com/repos/{slug}");
    let (status, _, body) = call_github_json(&agent, &url, None, tok)?;
    if status != 200 {
        return Err(format_github_error(status, &slug, &body));
    }

    #[derive(Deserialize)]
    struct PreflightRepo {
        full_name: String,
        #[serde(default)]
        private: bool,
        #[serde(default)]
        license: Option<GhLicense>,
    }

    let gh_repo: PreflightRepo = serde_json::from_str(&body)
        .map_err(|e| format!("Failed parsing repository metadata for {slug}: {e}"))?;
    if gh_repo.private {
        return Err(format!(
            "{} is a private repository. Community apps must be public open-source repos.",
            gh_repo.full_name
        ));
    }
    let license_spdx = gh_repo
        .license
        .and_then(|l| l.spdx_id)
        .filter(|id| !id.trim().is_empty() && id != "NOASSERTION")
        .ok_or_else(|| {
            format!(
                "{} has no recognized open-source SPDX license. Add a LICENSE file before requesting.",
                gh_repo.full_name
            )
        })?;

    let (has_shelf_manifest, manifest_error) =
        match fetch_repo_manifest_with_agent(&agent, &gh_repo.full_name, tok) {
            Ok(Some(_)) => (true, None),
            Ok(None) => (false, None),
            Err(err) => (true, Some(err)),
        };

    let auto_source = AppSource::GithubRelease {
        repo: gh_repo.full_name.clone(),
        asset_patterns: Vec::new(),
        exclude_patterns: Vec::new(),
        checksum_patterns: Vec::new(),
        executable: None,
        install_kind: InstallKind::Auto,
        silent_args: None,
        platforms: BTreeMap::new(),
    };
    let release = fetch_latest_release_with_agent(&agent, &auto_source, None, tok)
        .ok()
        .map(ReleaseFetchOutcome::into_info);
    let Some(rel) = release else {
        return Err(format!(
            "{} has no published GitHub releases yet.",
            gh_repo.full_name
        ));
    };

    let detected_oses = rel.detected_oses.clone();
    let matched_any = requested_oses.iter().any(|os| detected_oses.contains(os));
    if !matched_any {
        let wanted = requested_oses
            .iter()
            .map(|o| o.label())
            .collect::<Vec<_>>()
            .join(", ");
        let found = if detected_oses.is_empty() {
            "none".to_string()
        } else {
            detected_oses
                .iter()
                .map(|o| o.label())
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Err(format!(
            "Latest release ({}) has no matching packages for {wanted} (detected: {found}).",
            rel.tag_name
        ));
    }

    Ok(CommunityRequestPreflight {
        repo: gh_repo.full_name,
        license_spdx,
        has_shelf_manifest,
        manifest_error,
        detected_oses,
        latest_tag: Some(rel.tag_name),
    })
}

/// Validates inputs and builds the JSON payload for an in-app Community request issue.
pub fn build_community_request_payload(
    app_name: &str,
    repo: &str,
    notes: &str,
    target_oses: &[TargetOs],
    preflight: Option<&CommunityRequestPreflight>,
) -> Result<serde_json::Value, String> {
    let clean_name = app_name.trim();
    if clean_name.is_empty() {
        return Err("App name is required".into());
    }
    if target_oses.is_empty() {
        return Err("Select at least one target platform".into());
    }
    let slug = normalize_repo_slug(repo)?;
    let repo_url = format!("https://github.com/{slug}");
    let notes_text = if notes.trim().is_empty() {
        "_No additional notes provided._".to_string()
    } else {
        notes.trim().to_string()
    };
    let platforms_text = target_oses
        .iter()
        .map(|os| os.label())
        .collect::<Vec<_>>()
        .join(", ");

    let mut body = format!(
        "### App name\n{clean_name}\n\n### GitHub repository\n{repo_url}\n\n### Target platforms\n{platforms_text}\n\n### Why should this app be added?\n{notes_text}"
    );
    if let Some(pf) = preflight {
        let detected = if pf.detected_oses.is_empty() {
            "None".to_string()
        } else {
            pf.detected_oses
                .iter()
                .map(|o| o.label())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let manifest_status = match (pf.has_shelf_manifest, pf.manifest_error.as_deref()) {
            (true, None) => "Valid `shelf.json` detected",
            (true, Some(_)) => "`shelf.json` present (needs fixes)",
            (false, _) => "No `shelf.json` yet",
        };
        let tag = pf.latest_tag.as_deref().unwrap_or("unknown");
        body.push_str(&format!(
            "\n\n### Automated pre-check\n- License: `{}`\n- Latest release: `{tag}`\n- Detected platform assets: {detected}\n- Manifest: {manifest_status}",
            pf.license_spdx
        ));
    }

    Ok(serde_json::json!({
        "title": format!("[Request]: {clean_name}"),
        "body": body,
        "labels": ["community-catalog", "app-request"]
    }))
}

/// Posts a Community app request issue directly to `devDocs404/Shelf` using the user's GitHub token.
pub fn create_community_app_request(
    app_name: &str,
    repo: &str,
    notes: &str,
    target_oses: &[TargetOs],
    preflight: Option<&CommunityRequestPreflight>,
    token: &str,
) -> Result<CreatedIssue, String> {
    let payload = build_community_request_payload(app_name, repo, notes, target_oses, preflight)?;
    post_shelf_issue(&payload, token)
}

/// Validates inputs and builds the JSON payload for an in-app Community takedown issue.
pub fn build_community_takedown_payload(
    app_id: &str,
    app_name: &str,
    repo: &str,
    requester_role: &str,
    reason: &str,
    details: &str,
) -> Result<serde_json::Value, String> {
    let clean_id = app_id.trim();
    if clean_id.is_empty() {
        return Err("Catalog app ID is required".into());
    }
    let clean_name = app_name.trim();
    if clean_name.is_empty() {
        return Err("App name is required".into());
    }
    let slug = normalize_repo_slug(repo)?;
    let repo_url = format!("https://github.com/{slug}");
    let clean_role = requester_role.trim();
    if clean_role.is_empty() {
        return Err("Requester role is required".into());
    }
    let clean_reason = reason.trim();
    if clean_reason.is_empty() {
        return Err("Reason for takedown is required".into());
    }
    let clean_details = details.trim();
    if clean_details.is_empty() {
        return Err("Supporting details are required".into());
    }
    let body = format!(
        "### Catalog app ID\n{clean_id}\n\n### GitHub repository\n{repo_url}\n\n### Requester role\n{clean_role}\n\n### Reason for takedown\n{clean_reason}\n\n### Supporting details\n{clean_details}"
    );
    Ok(serde_json::json!({
        "title": format!("[Takedown]: {clean_name}"),
        "body": body,
        "labels": ["community-catalog", "takedown"]
    }))
}

/// Posts a Community app takedown issue directly to `devDocs404/Shelf` using the user's GitHub token.
pub fn create_community_takedown_request(
    app_id: &str,
    app_name: &str,
    repo: &str,
    requester_role: &str,
    reason: &str,
    details: &str,
    token: &str,
) -> Result<CreatedIssue, String> {
    let payload =
        build_community_takedown_payload(app_id, app_name, repo, requester_role, reason, details)?;
    post_shelf_issue(&payload, token)
}

fn post_shelf_issue(payload: &serde_json::Value, token: &str) -> Result<CreatedIssue, String> {
    let tok = token.trim();
    if tok.is_empty() {
        return Err(
            "Add a GitHub token in Settings -> GitHub to submit requests from Shelf".into(),
        );
    }
    let bytes = serde_json::to_vec(payload)
        .map_err(|e| format!("Failed to encode request payload: {e}"))?;

    let agent = api_agent();
    let mut resp = agent
        .post("https://api.github.com/repos/devDocs404/Shelf/issues")
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .header("Content-Type", "application/json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("Authorization", &format!("Bearer {tok}"))
        .send(bytes.as_slice())
        .map_err(|e| format!("GitHub request failed: {e}"))?;

    let status = resp.status().as_u16();
    let body = read_text(&mut resp, MAX_TEXT_BYTES)
        .map_err(|e| format!("Failed to read GitHub response: {e}"))?;

    if status == 201 {
        let created: GhCreatedIssue = serde_json::from_str(&body)
            .map_err(|e| format!("Failed to parse GitHub issue response: {e}"))?;
        return Ok(CreatedIssue {
            number: created.number,
            html_url: created.html_url,
        });
    }
    if status == 401 {
        return Err(
            "Your GitHub token is invalid or expired. Generate a new classic token with 'public_repo' checked.".into(),
        );
    }
    if status == 403 {
        return Err(
            "Your GitHub token doesn't have permission to create issues here. Use a classic token with 'public_repo' checked.".into(),
        );
    }
    Err(format_github_error(status, "devDocs404/Shelf", &body))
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
    let agent = api_agent();
    fetch_repo_metadata_with_agent(&agent, repo, cached, token)
}

pub fn fetch_repo_metadata_with_agent(
    agent: &ureq::Agent,
    repo: &str,
    cached: Option<&RepoMetadata>,
    token: Option<&str>,
) -> Result<RepoFetchOutcome, String> {
    let slug = normalize_repo_slug(repo)?;
    let url = format!("https://api.github.com/repos/{slug}");
    let etag = cached
        .filter(|c| c.repo.eq_ignore_ascii_case(&slug))
        .and_then(|c| c.etag.as_deref());

    let (status, resp_etag, body) = call_github_json(agent, &url, etag, token)?;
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
    let agent = api_agent();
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
                    let body = read_text(&mut resp, MAX_TEXT_BYTES)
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
            api_url: a.url,
            size: a.size,
            content_type: a.content_type,
            download_count: a.download_count,
        })
        .collect();

    let total_downloads: u64 = assets.iter().map(|a| a.download_count).sum();
    let current_os = TargetOs::current();
    let arch = host_arch();
    let (selected_asset, detected_kind) = select_best_asset(&assets, source, current_os, arch);
    let platform_assets =
        collect_platform_assets(&assets, source, current_os, arch, selected_asset.as_ref());
    let detected_oses = detect_available_oses(&assets);
    let checksum_asset = selected_asset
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
        platform_assets,
        detected_oses,
        etag,
        checked_at_unix: unix_now(),
    }
}

/// Fetches and validates a repository-root `shelf.json` manifest.
///
/// Uses `raw.githubusercontent.com/{slug}/HEAD/shelf.json` first (0 REST API quota) and falls back
/// to the GitHub Contents API only when a token is present and raw returns 404 (e.g. private repos).
/// Returns `Ok(None)` if no `shelf.json` exists, or `Err(...)` if `shelf.json` exists but is invalid.
pub fn fetch_repo_manifest(
    repo: &str,
    token: Option<&str>,
) -> Result<Option<ShelfManifest>, String> {
    let agent = api_agent();
    fetch_repo_manifest_with_agent(&agent, repo, token)
}

pub fn fetch_repo_manifest_with_agent(
    agent: &ureq::Agent,
    repo: &str,
    token: Option<&str>,
) -> Result<Option<ShelfManifest>, String> {
    let slug = normalize_repo_slug(repo)?;
    let raw_url = format!("https://raw.githubusercontent.com/{slug}/HEAD/shelf.json");
    let raw_res = agent.get(&raw_url).header("User-Agent", USER_AGENT).call();

    match raw_res {
        Ok(mut resp) => {
            let status = resp.status().as_u16();
            if status == 200 {
                let body = read_text(&mut resp, MAX_TEXT_BYTES)
                    .map_err(|e| format!("Failed reading shelf.json for {slug}: {e}"))?;
                let manifest: ShelfManifest = serde_json::from_str(&body)
                    .map_err(|e| format!("Invalid shelf.json in {slug}: {e}"))?;
                validate_shelf_manifest(&manifest)?;
                return Ok(Some(manifest));
            }
            if status != 404 {
                return Err(format!(
                    "Failed fetching shelf.json for {slug}: HTTP {status}"
                ));
            }
        }
        Err(err) => {
            let has_token = token.is_some_and(|t| !t.trim().is_empty());
            if !has_token {
                return Err(format!("Failed reaching GitHub for shelf.json: {err}"));
            }
        }
    }

    let has_token = token.is_some_and(|t| !t.trim().is_empty());
    if !has_token {
        return Ok(None);
    }

    let api_url = format!("https://api.github.com/repos/{slug}/contents/shelf.json");
    let (status, _, body) = call_github_request(
        agent,
        &api_url,
        "application/vnd.github.raw+json",
        None,
        token,
    )?;
    if status == 404 {
        return Ok(None);
    }
    if status != 200 {
        return Err(format_github_error(status, &slug, &body));
    }
    let manifest: ShelfManifest =
        serde_json::from_str(&body).map_err(|e| format!("Invalid shelf.json in {slug}: {e}"))?;
    validate_shelf_manifest(&manifest)?;
    Ok(Some(manifest))
}

/// Probes any `owner/repo` on GitHub and returns a pre-filled `CatalogApp` draft, latest release, and repo stats.
///
/// If the repository publishes a valid root `shelf.json`, its metadata and installer patterns are
/// used immediately (with `user_added = true` for the Personal App draft).
pub fn probe_repo(
    input: &str,
    token: Option<&str>,
) -> Result<(CatalogApp, Option<ReleaseInfo>, RepoMetadata), String> {
    let slug = normalize_repo_slug(input)?;
    let agent = api_agent();
    let url = format!("https://api.github.com/repos/{slug}");
    let (status, etag, body) = call_github_json(&agent, &url, None, token)?;
    if status != 200 {
        return Err(format_github_error(status, &slug, &body));
    }

    let gh_repo: GhRepo = serde_json::from_str(&body)
        .map_err(|e| format!("Failed to parse GitHub repository metadata: {e}"))?;

    let app = match fetch_repo_manifest_with_agent(&agent, &gh_repo.full_name, token) {
        Ok(Some(manifest)) => {
            let mut from_manifest =
                manifest.into_catalog_app(&gh_repo.full_name, &gh_repo.owner.login)?;
            from_manifest.user_added = true;
            from_manifest
        }
        _ => {
            let id = super::model::make_safe_app_id(&gh_repo.name);
            let source = AppSource::GithubRelease {
                repo: gh_repo.full_name.clone(),
                asset_patterns: Vec::new(),
                exclude_patterns: Vec::new(),
                checksum_patterns: vec!["*.sha256".into(), "*checksum*".into()],
                executable: None,
                install_kind: InstallKind::Auto,
                silent_args: None,
                platforms: BTreeMap::new(),
            };
            let homepage = gh_repo
                .homepage
                .clone()
                .filter(|h| !h.trim().is_empty())
                .or_else(|| Some(gh_repo.html_url.clone()));

            CatalogApp {
                id,
                name: gh_repo.name.clone(),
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
                from_personal_sync: false,
            }
        }
    };

    let release = fetch_latest_release_with_agent(&agent, &app.source, None, token)
        .ok()
        .map(ReleaseFetchOutcome::into_info);

    let meta = build_repo_metadata(&slug, gh_repo, etag);
    Ok((app, release, meta))
}

/// Detects which operating systems have at least one installable asset in `assets` (any arch).
pub fn detect_available_oses(assets: &[ReleaseAsset]) -> Vec<TargetOs> {
    TargetOs::all()
        .into_iter()
        .filter(|&os| {
            assets.iter().any(|a| {
                let lower = a.name.to_ascii_lowercase();
                !is_non_installable_or_other_os(&lower, os)
                    && infer_kind(&lower, InstallKind::Auto, os).is_some()
            })
        })
        .collect()
}

/// Selects the best Windows installer or portable asset from a GitHub release.
pub fn select_best_windows_asset(
    assets: &[ReleaseAsset],
    source: &AppSource,
    arch: &str,
) -> (Option<ReleaseAsset>, InstallKind) {
    select_best_asset(assets, source, TargetOs::Windows, arch)
}

/// Selects the best installer or portable asset for `(os, arch)` from a GitHub release.
pub fn select_best_asset(
    assets: &[ReleaseAsset],
    source: &AppSource,
    os: TargetOs,
    arch: &str,
) -> (Option<ReleaseAsset>, InstallKind) {
    let Some(cfg) = source.resolve_for_os(os, false) else {
        return (None, InstallKind::Auto);
    };
    let asset_patterns = &cfg.asset_patterns;
    let exclude_patterns = &cfg.exclude_patterns;
    let install_kind = cfg.install_kind;

    let mut best: Option<(i32, &ReleaseAsset, InstallKind)> = None;

    for asset in assets {
        let lower = asset.name.to_ascii_lowercase();

        if is_non_installable_or_other_os(&lower, os) {
            continue;
        }
        if !matches_architecture(&lower, arch, os) {
            continue;
        }
        if exclude_patterns
            .iter()
            .any(|pat| glob_match::glob_match(&pat.to_ascii_lowercase(), &lower))
        {
            continue;
        }

        let Some(kind) = infer_kind(&lower, install_kind, os) else {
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
                if install_kind != InstallKind::Auto {
                    continue;
                }
                score -= 500;
            }
        }

        // Preference order when Auto (per-user zero-root packages prioritized).
        score += match kind {
            InstallKind::PortableZip => 500,
            InstallKind::PortableExe => 450,
            InstallKind::NsisInstaller => 250,
            InstallKind::MsiInstaller => 150,
            InstallKind::MacosDmg => 500,
            InstallKind::MacosAppZip => 460,
            InstallKind::MacosPkg => 300,
            InstallKind::LinuxAppImage => 520,
            InstallKind::LinuxTarball => 440,
            InstallKind::PortableBinary => match os {
                TargetOs::Macos => 220,
                TargetOs::Linux => 380,
                TargetOs::Windows => 300,
            },
            InstallKind::LinuxDeb | InstallKind::LinuxRpm => 200,
            InstallKind::Auto => 0,
        };

        if lower.contains("portable") {
            score += 120;
        }
        match os {
            TargetOs::Windows => {
                if lower.contains("win") || lower.contains("x64") || lower.contains("x86_64") {
                    score += 80;
                }
            }
            TargetOs::Macos => {
                if lower.contains("macos") || lower.contains("darwin") {
                    score += 80;
                }
                if lower.contains(".app.") || lower.contains("app-") {
                    score += 40;
                }
                if lower.contains("universal") || lower.contains("universal2") {
                    score += 40;
                }
            }
            TargetOs::Linux => {
                if lower.contains("linux") {
                    score += 80;
                }
            }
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
        None => (None, install_kind),
    }
}

/// Collects all compatible Windows installable assets (selected asset placed first).
#[allow(dead_code)]
pub fn collect_windows_assets(
    assets: &[ReleaseAsset],
    source: &AppSource,
    arch: &str,
    selected: Option<&ReleaseAsset>,
) -> Vec<ReleaseAsset> {
    collect_platform_assets(assets, source, TargetOs::Windows, arch, selected)
}

/// Collects all compatible installable assets for `(os, arch)` (selected asset placed first).
pub fn collect_platform_assets(
    assets: &[ReleaseAsset],
    source: &AppSource,
    os: TargetOs,
    arch: &str,
    selected: Option<&ReleaseAsset>,
) -> Vec<ReleaseAsset> {
    let exclude_patterns = source
        .resolve_for_os(os, false)
        .map(|c| c.exclude_patterns)
        .unwrap_or_default();

    let mut list: Vec<ReleaseAsset> = assets
        .iter()
        .filter(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            !is_non_installable_or_other_os(&lower, os)
                && matches_architecture(&lower, arch, os)
                && !exclude_patterns
                    .iter()
                    .any(|pat| glob_match::glob_match(&pat.to_ascii_lowercase(), &lower))
                && infer_kind(&lower, InstallKind::Auto, os).is_some()
        })
        .cloned()
        .collect();

    if let Some(sel) = selected {
        list.sort_by_key(|a| if a.name == sel.name { 0 } else { 1 });
    }
    list
}

fn is_non_installable_or_other_os(lower: &str, os: TargetOs) -> bool {
    const COMMON_NON_INSTALL_EXTS: &[&str] = &[
        ".sha256",
        ".sha512",
        ".sha256sum",
        ".sig",
        ".asc",
        ".json",
        ".txt",
        ".md",
        ".blockmap",
        ".sbom",
        ".spdx",
        ".yml",
        ".yaml",
        ".toml",
        ".pem",
        ".crt",
        ".dwp",
        ".pdb",
        ".dsym",
        // Arch Linux packages, which pacman installs.
        ".pkg.tar.zst",
        ".pkg.tar.xz",
    ];
    if COMMON_NON_INSTALL_EXTS
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        return true;
    }

    match os {
        TargetOs::Windows => {
            const BAD_EXTS: &[&str] = &[
                ".dmg",
                ".pkg",
                ".appimage",
                ".deb",
                ".rpm",
                ".tar.gz",
                ".tar.xz",
                ".tar.zst",
                ".tgz",
                ".flatpak",
                ".snap",
            ];
            const OTHER_OS_TOKENS: &[&str] = &[
                "linux", "darwin", "macos", "osx", "ubuntu", "fedora", "debian", "freebsd",
                "android",
            ];
            BAD_EXTS.iter().any(|ext| lower.ends_with(ext))
                || OTHER_OS_TOKENS.iter().any(|tok| lower.contains(tok))
        }
        TargetOs::Macos => {
            const BAD_EXTS: &[&str] = &[
                ".exe",
                ".msi",
                ".msix",
                ".appimage",
                ".deb",
                ".rpm",
                ".flatpak",
                ".snap",
            ];
            const OTHER_OS_TOKENS: &[&str] = &[
                "windows", "win32", "win64", "win-", "_win", "linux", "ubuntu", "fedora", "debian",
                "freebsd", "android",
            ];
            BAD_EXTS.iter().any(|ext| lower.ends_with(ext))
                || OTHER_OS_TOKENS.iter().any(|tok| lower.contains(tok))
        }
        TargetOs::Linux => {
            const BAD_EXTS: &[&str] = &[".exe", ".msi", ".msix", ".dmg", ".pkg"];
            const OTHER_OS_TOKENS: &[&str] = &[
                "windows", "win32", "win64", "win-", "_win", "darwin", "macos", "osx", "apple",
                "freebsd", "android",
            ];
            BAD_EXTS.iter().any(|ext| lower.ends_with(ext))
                || OTHER_OS_TOKENS.iter().any(|tok| lower.contains(tok))
        }
    }
}

fn matches_architecture(lower: &str, arch: &str, os: TargetOs) -> bool {
    if os == TargetOs::Macos
        && (lower.contains("universal") || lower.contains("universal2") || lower.contains("-all."))
    {
        return true;
    }

    let is_arm_name = lower.contains("arm64")
        || lower.contains("arm-64")
        || lower.contains("aarch64")
        || lower.contains("apple-silicon");
    let is_x64_name = lower.contains("x86_64")
        || lower.contains("x86-64")
        || lower.contains("x64")
        || lower.contains("amd64")
        || lower.contains("win64");
    let is_x86_only = (lower.contains("i686")
        || lower.contains("i386")
        || lower.contains("x86")
        || lower.contains("win32"))
        && !is_x64_name
        && !is_arm_name;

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

fn is_tarball_ext(lower: &str) -> bool {
    lower.ends_with(".tar.gz")
        || lower.ends_with(".tgz")
        || lower.ends_with(".tar.xz")
        || lower.ends_with(".tar.zst")
        || lower.ends_with(".tar")
}

fn infer_kind(lower: &str, configured: InstallKind, os: TargetOs) -> Option<InstallKind> {
    match os {
        TargetOs::Windows => match configured {
            InstallKind::NsisInstaller => {
                if lower.ends_with(".exe") {
                    Some(InstallKind::NsisInstaller)
                } else if lower.ends_with(".msi") {
                    Some(InstallKind::MsiInstaller)
                } else {
                    None
                }
            }
            InstallKind::MsiInstaller => {
                lower.ends_with(".msi").then_some(InstallKind::MsiInstaller)
            }
            InstallKind::PortableZip => lower.ends_with(".zip").then_some(InstallKind::PortableZip),
            InstallKind::PortableExe => lower.ends_with(".exe").then_some(InstallKind::PortableExe),
            InstallKind::PortableBinary => {
                lower.ends_with(".exe").then_some(InstallKind::PortableExe)
            }
            InstallKind::Auto => {
                if lower.ends_with(".msi") {
                    Some(InstallKind::MsiInstaller)
                } else if lower.ends_with(".zip") {
                    Some(InstallKind::PortableZip)
                } else if lower.ends_with(".exe") {
                    if lower.contains("setup") || lower.contains("installer") {
                        Some(InstallKind::NsisInstaller)
                    } else {
                        Some(InstallKind::PortableExe)
                    }
                } else {
                    None
                }
            }
            _ => None,
        },
        TargetOs::Macos => match configured {
            InstallKind::MacosDmg => lower.ends_with(".dmg").then_some(InstallKind::MacosDmg),
            InstallKind::MacosPkg => lower.ends_with(".pkg").then_some(InstallKind::MacosPkg),
            InstallKind::MacosAppZip => (lower.ends_with(".zip") || is_tarball_ext(lower))
                .then_some(InstallKind::MacosAppZip),
            InstallKind::PortableBinary => {
                (!lower.ends_with(".dmg") && !lower.ends_with(".pkg") && !lower.contains('.'))
                    .then_some(InstallKind::PortableBinary)
            }
            InstallKind::Auto => {
                if lower.ends_with(".dmg") {
                    Some(InstallKind::MacosDmg)
                } else if lower.ends_with(".pkg") {
                    Some(InstallKind::MacosPkg)
                } else if lower.ends_with(".zip") || is_tarball_ext(lower) {
                    Some(InstallKind::MacosAppZip)
                } else if (lower.contains("macos") || lower.contains("darwin"))
                    && !lower.contains('.')
                {
                    Some(InstallKind::PortableBinary)
                } else {
                    None
                }
            }
            _ => None,
        },
        TargetOs::Linux => match configured {
            InstallKind::LinuxAppImage => lower
                .ends_with(".appimage")
                .then_some(InstallKind::LinuxAppImage),
            InstallKind::LinuxDeb => lower.ends_with(".deb").then_some(InstallKind::LinuxDeb),
            InstallKind::LinuxRpm => lower.ends_with(".rpm").then_some(InstallKind::LinuxRpm),
            InstallKind::LinuxTarball => (is_tarball_ext(lower) || lower.ends_with(".zip"))
                .then_some(InstallKind::LinuxTarball),
            InstallKind::PortableBinary => {
                (!lower.ends_with(".deb") && !lower.ends_with(".rpm") && !lower.contains('.'))
                    .then_some(InstallKind::PortableBinary)
            }
            InstallKind::Auto => {
                if lower.ends_with(".appimage") {
                    Some(InstallKind::LinuxAppImage)
                } else if is_tarball_ext(lower) || lower.ends_with(".zip") {
                    Some(InstallKind::LinuxTarball)
                } else if lower.ends_with(".deb") {
                    Some(InstallKind::LinuxDeb)
                } else if lower.ends_with(".rpm") {
                    Some(InstallKind::LinuxRpm)
                } else if lower.contains("linux") && !lower.contains('.') {
                    Some(InstallKind::PortableBinary)
                } else {
                    None
                }
            }
            _ => None,
        },
    }
}

/// Finds a companion checksum asset (`.sha256` or `checksums` manifest) for the selected binary.
pub fn select_checksum_asset(
    assets: &[ReleaseAsset],
    selected: &ReleaseAsset,
    source: &AppSource,
) -> Option<ReleaseAsset> {
    let selected_lower = selected.name.to_ascii_lowercase();
    for suffix in [".sha256", ".sha256sum", ".sha256.txt"] {
        let exact_name = format!("{selected_lower}{suffix}");
        if let Some(exact) = assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase() == exact_name)
        {
            return Some(exact.clone());
        }
    }

    let other_asset_prefixes: Vec<String> = assets
        .iter()
        .filter(|a| !a.name.eq_ignore_ascii_case(&selected.name))
        .map(|a| format!("{}.", a.name.to_ascii_lowercase()))
        .collect();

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
        if let Some(found) = assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            !other_asset_prefixes.iter().any(|p| lower.starts_with(p))
                && glob_match::glob_match(&pat, &lower)
        }) {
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

    // Multi-line or named entries: `<hash>  <filename>`, `<hash> *<filename>`, BSD `SHA256 (<file>) = <hash>`, or `<file>: <hash>`.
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

    // Bare single-hash `.sha256` file (only accept when the entire line is a standalone digest).
    if lines.len() == 1 && is_sha256_hex(lines[0]) {
        return Some(lines[0].to_ascii_lowercase());
    }

    None
}

fn parse_named_checksum_line(line: &str) -> Option<(String, &str)> {
    // BSD format: `SHA256 (file name.zip) = <hash>` or `SHA-256 (file name.zip) = <hash>`.
    if let Some((prefix, rest)) = line.split_once('(')
        && matches!(
            prefix.trim().to_ascii_uppercase().as_str(),
            "SHA256" | "SHA-256"
        )
        && let Some((name, hash_part)) = rest.rsplit_once(')')
        && let Some(hash) = hash_part.trim().strip_prefix('=').map(str::trim)
        && is_sha256_hex(hash)
    {
        return Some((hash.to_ascii_lowercase(), name.trim()));
    }

    // GNU / coreutils format: `<hash> <filename>` or `<hash> *<filename>` (preserves spaces).
    if let Some((left, right)) = line.split_once(char::is_whitespace)
        && is_sha256_hex(left)
    {
        let name = right.trim().trim_start_matches('*');
        if !name.is_empty() {
            return Some((left.to_ascii_lowercase(), name));
        }
    }

    // Generic trailing-hash format: `<filename>: <hash>` or `<filename> = <hash>`.
    if let Some((left, right)) = line.rsplit_once(char::is_whitespace)
        && is_sha256_hex(right)
    {
        let name = left.trim().trim_end_matches([':', '=']).trim();
        if !name.is_empty() {
            return Some((right.to_ascii_lowercase(), name));
        }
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
    let agent = icon_probe_agent();
    discover_repo_icon_url_with_agent(&agent, repo_slug)
}

pub fn discover_repo_icon_url_with_agent(agent: &ureq::Agent, repo_slug: &str) -> Option<String> {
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
    let agent = api_agent();
    fetch_and_cache_icon_with_agent(&agent, icon_url, dest_png)
}

const MAX_ICON_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ICON_DIMENSION: u32 = 4096;
const MAX_ICON_DECODE_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn decode_and_resize_icon(bytes: &[u8]) -> Result<Vec<u8>, String> {
    decode_and_resize_icon_with_limits(bytes, MAX_ICON_DIMENSION, MAX_ICON_DECODE_BYTES)
}

fn decode_and_resize_icon_with_limits(
    bytes: &[u8],
    max_dim: u32,
    max_alloc: u64,
) -> Result<Vec<u8>, String> {
    encode_png(&decode_within(bytes, max_dim, max_alloc, 96)?)
}

/// Decodes untrusted image bytes with hard limits and shrinks the result to fit `fit` pixels.
fn decode_within(
    bytes: &[u8],
    max_dim: u32,
    max_alloc: u64,
    fit: u32,
) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("Failed detecting image format: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_dim);
    limits.max_image_height = Some(max_dim);
    limits.max_alloc = Some(max_alloc);
    reader.limits(limits);

    let img = reader
        .decode()
        .map_err(|e| format!("Failed decoding image: {e}"))?;
    Ok(if img.width() > fit || img.height() > fit {
        img.resize(fit, fit, image::imageops::FilterType::Lanczos3)
    } else {
        img
    })
}

fn encode_png(img: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let mut out_bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut out_bytes),
        image::ImageFormat::Png,
    )
    .map_err(|e| format!("Failed encoding PNG: {e}"))?;
    Ok(out_bytes)
}

pub fn fetch_and_cache_icon_with_agent(
    agent: &ureq::Agent,
    icon_url: &str,
    dest_png: &Path,
) -> Result<PathBuf, String> {
    let bytes = download_image(agent, icon_url, MAX_ICON_DOWNLOAD_BYTES)?;
    save_image(dest_png, &decode_and_resize_icon(&bytes)?)?;
    Ok(dest_png.to_path_buf())
}

fn download_image(agent: &ureq::Agent, url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
    let url = url.trim();
    validate_https_url(url)?;
    let mut resp = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("Image fetch failed: {e}"))?;
    if resp.status().as_u16() != 200 {
        return Err(format!("Image download HTTP {}", resp.status().as_u16()));
    }
    read_body(&mut resp, max_bytes).map_err(|e| format!("Failed reading image bytes: {e}"))
}

fn save_image(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating image cache dir: {e}"))?;
    }
    // Not as a plain cache file: a picture cut short by a power cut would look finished.
    super::storage::write_bytes_atomic(dest, bytes)
}

/// Whether a picture Shelf saved is not a whole PNG. False when it cannot be read at all, since
/// another program may only be holding it for a moment.
pub fn is_damaged_png(path: &Path) -> bool {
    fs::read(path).is_ok_and(|bytes| {
        !(bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.ends_with(b"IEND\xaeB`\x82"))
    })
}

const MAX_SHOT_DOWNLOAD_BYTES: u64 = 12 * 1024 * 1024;
const MAX_SHOT_DIMENSION: u32 = 8192;
const MAX_SHOT_DECODE_BYTES: u64 = 256 * 1024 * 1024;
const SHOT_FIT: u32 = 1920;
/// Anything smaller is an icon or a divider, not a screenshot.
const MIN_SHOT_WIDTH: u32 = 280;
const MIN_SHOT_HEIGHT: u32 = 140;

/// A screenshot saved in the cache, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    pub path: PathBuf,
    pub caption: String,
    pub width: u32,
    pub height: u32,
}

/// Returns the cached copy of a README picture, downloading it first when needed.
pub fn fetch_screenshot(
    agent: &ureq::Agent,
    image: &super::markdown::MdImage,
    cache_dir: &Path,
) -> Result<Screenshot, String> {
    let path = cache_dir.join(screenshot_file_name(&image.url));
    if image::image_dimensions(&path).is_err() {
        let bytes = download_image(agent, &image.url, MAX_SHOT_DOWNLOAD_BYTES)?;
        save_image(&path, &decode_screenshot(&bytes)?)?;
    }
    let (width, height) =
        image::image_dimensions(&path).map_err(|e| format!("Failed reading screenshot: {e}"))?;
    Ok(Screenshot {
        path,
        caption: image.caption.clone(),
        width,
        height,
    })
}

fn decode_screenshot(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let img = decode_within(bytes, MAX_SHOT_DIMENSION, MAX_SHOT_DECODE_BYTES, SHOT_FIT)?;
    if img.width() < MIN_SHOT_WIDTH || img.height() < MIN_SHOT_HEIGHT {
        return Err("Too small to be a screenshot".into());
    }
    encode_png(&img)
}

fn screenshot_file_name(url: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(url.as_bytes());
    let name: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("{name}.png")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.into(),
            download_url: format!("https://example.com/{name}"),
            api_url: None,
            size: 1024,
            content_type: None,
            download_count: 10,
        }
    }

    #[test]
    fn small_replies_that_unpack_into_huge_ones_are_refused() {
        let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut packer, &vec![0; 4 * 1024 * 1024]).unwrap();
        let packed = packer.finish().unwrap();
        assert!(packed.len() < 8 * 1024);
        let unpacked = || flate2::read::GzDecoder::new(packed.as_slice());
        assert!(read_at_most(unpacked(), 1024 * 1024).is_err());
        assert_eq!(
            read_at_most(unpacked(), 4 * 1024 * 1024).unwrap().len(),
            4 * 1024 * 1024
        );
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
            platforms: BTreeMap::new(),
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
            platforms: BTreeMap::new(),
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
            platforms: BTreeMap::new(),
        };

        let (picked, kind) = select_best_windows_asset(&assets, &src, "x86_64");
        assert_eq!(picked.unwrap().name, "Forma_0.2.3_x64-setup.exe");
        assert_eq!(kind, InstallKind::NsisInstaller);
    }

    #[test]
    fn parses_sha256_single_and_manifest_formats() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);

        let manifest = format!(
            "{h1}  rustcalc-v0.10.0-linux.tar.gz\n{h2} *rustcalc-v0.10.0-windows-x86_64.zip\n"
        );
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
    fn generates_deduplicated_repo_icon_candidates() {
        let urls = candidate_repo_icon_urls("devDocs404/Bench");
        assert_eq!(
            urls.first().map(String::as_str),
            Some(
                "https://raw.githubusercontent.com/devDocs404/Bench/HEAD/src-tauri/icons/128x128.png"
            )
        );
        assert!(urls.iter().any(|u| u.ends_with("/app-icon.png")));
        assert!(urls.iter().any(|u| u.ends_with("/assets/bench.png")));

        let unique: std::collections::HashSet<&String> = urls.iter().collect();
        assert_eq!(unique.len(), urls.len());
    }

    #[test]
    fn restricts_github_token_to_exact_https_hosts() {
        assert!(is_github_token_host(
            "https://api.github.com/repos/a/b",
            false
        ));
        assert!(is_github_token_host(
            "HTTPS://API.GITHUB.COM/repos/a/b",
            false
        ));
        assert!(is_github_token_host(
            "https://api.github.com:443/repos/a/b",
            true
        ));
        assert!(!is_github_token_host(
            "https://raw.githubusercontent.com/a/b/main/c.json",
            false
        ));
        assert!(is_github_token_host(
            "https://raw.githubusercontent.com/a/b/main/c.json",
            true
        ));

        for bad in [
            "http://api.github.com/repos/a/b",
            "http://raw.githubusercontent.com/a/b/main/c.json",
            "https://evil.com/api.github.com",
            "https://api.github.com.evil.com/x",
            "https://api.github.com@evil.com/x",
            r"https://api.github.com\@evil.com/x",
            "https://api.github.com./repos/a/b",
            "https://evil.com/?api.github.com",
            "https://api.github.com:8443/x",
            "https://example.com/catalog.json",
        ] {
            assert!(
                !is_github_token_host(bad, true),
                "must reject token host: {bad}"
            );
        }

        assert!(
            fetch_and_cache_icon("http://127.0.0.1:8080/icon.png", Path::new("unused.png"))
                .is_err()
        );
    }

    #[test]
    fn checksum_selection_and_parser_handle_bsd_spaces_and_wrong_assets() {
        let x64 = asset("App-x64.zip");
        let arm64 = asset("App-arm64.zip");
        let arm64_cs = asset("App-arm64.zip.sha256");
        let sums = asset("SHA256SUMS.txt");
        let src = AppSource::GithubRelease {
            repo: "me/app".into(),
            asset_patterns: vec![],
            exclude_patterns: vec![],
            checksum_patterns: vec![],
            executable: None,
            install_kind: InstallKind::Auto,
            silent_args: None,
            platforms: BTreeMap::new(),
        };

        let picked = select_checksum_asset(
            &[x64.clone(), arm64.clone(), arm64_cs.clone(), sums.clone()],
            &x64,
            &src,
        );
        assert_eq!(
            picked.as_ref().map(|a| a.name.as_str()),
            Some("SHA256SUMS.txt")
        );

        // Exact `.sha256sum` companion beats generic manifest.
        let exact_sum = asset("App-x64.zip.sha256sum");
        let picked_exact =
            select_checksum_asset(&[x64.clone(), arm64_cs, sums, exact_sum], &x64, &src);
        assert_eq!(
            picked_exact.as_ref().map(|a| a.name.as_str()),
            Some("App-x64.zip.sha256sum")
        );

        let h1 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let h2 = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

        // BSD format with and without spaces in filenames.
        assert_eq!(
            parse_expected_sha256(&format!("SHA256 (My App x64.zip) = {h1}"), "My App x64.zip"),
            Some(h1.to_string())
        );
        assert_eq!(
            parse_expected_sha256(&format!("SHA-256 (App-x64.zip) = {h2}"), "App-x64.zip"),
            Some(h2.to_string())
        );
        // GNU format with spaces in filename.
        assert_eq!(
            parse_expected_sha256(&format!("{h1} *My App x64.zip"), "My App x64.zip"),
            Some(h1.to_string())
        );
        // Single-line named file for a different asset must be rejected.
        assert_eq!(
            parse_expected_sha256(&format!("{h1}  App-arm64.zip"), "App-x64.zip"),
            None
        );
        assert_eq!(
            parse_expected_sha256(&format!("SHA256 (App-arm64.zip) = {h1}"), "App-x64.zip"),
            None
        );
        // Bare single-line digest still works.
        assert_eq!(
            parse_expected_sha256(h1, "App-x64.zip"),
            Some(h1.to_string())
        );
    }

    #[test]
    fn resolve_asset_download_and_legacy_json_and_win32_x64_matching() {
        let mut a = asset("app.exe");
        a.api_url = Some("https://api.github.com/repos/me/app/releases/assets/42".into());
        assert_eq!(
            resolve_asset_download(&a, Some("ghp_tok")),
            (
                "https://api.github.com/repos/me/app/releases/assets/42",
                true
            )
        );
        assert_eq!(
            resolve_asset_download(&a, None),
            ("https://example.com/app.exe", false)
        );
        a.api_url = Some("https://evil.example/assets/42".into());
        assert_eq!(
            resolve_asset_download(&a, Some("ghp_tok")),
            ("https://example.com/app.exe", false)
        );

        let legacy: ReleaseAsset = serde_json::from_str(
            r#"{"name":"app.exe","download_url":"https://example.com/app.exe","size":1}"#,
        )
        .unwrap();
        assert_eq!(legacy.api_url, None);

        assert!(matches_architecture(
            "app-win32-x64.zip",
            "x86_64",
            TargetOs::Windows
        ));
        assert!(matches_architecture(
            "app-win32-arm64.zip",
            "aarch64",
            TargetOs::Windows
        ));
        assert!(!matches_architecture(
            "app-win32-ia32.zip",
            "x86_64",
            TargetOs::Windows
        ));
        assert!(!matches_architecture(
            "app-win32.zip",
            "x86_64",
            TargetOs::Windows
        ));
        assert!(!matches_architecture(
            "app-x86.zip",
            "x86_64",
            TargetOs::Windows
        ));
    }

    #[test]
    fn decode_and_resize_icon_resizes_valid_png_and_rejects_oversized_dimensions() {
        let img = image::RgbaImage::new(128, 128);
        let mut raw = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut raw), image::ImageFormat::Png)
            .unwrap();

        let resized_bytes = decode_and_resize_icon(&raw).unwrap();
        let decoded = image::load_from_memory(&resized_bytes).unwrap();
        assert!(decoded.width() <= 96 && decoded.height() <= 96);

        assert!(decode_and_resize_icon_with_limits(&raw, 64, MAX_ICON_DECODE_BYTES).is_err());
    }

    #[test]
    fn pictures_cut_short_are_noticed() {
        let tmp = tempfile::TempDir::new().unwrap();
        let path = tmp.path().join("icon.png");
        let whole = encode_png(&image::DynamicImage::new_rgb8(96, 96)).unwrap();
        save_image(&path, &whole).unwrap();
        assert!(!is_damaged_png(&path));
        let mut tail_missing = whole.clone();
        tail_missing[whole.len() / 2..].fill(0);
        for bad in [vec![], vec![0; whole.len()], tail_missing] {
            fs::write(&path, bad).unwrap();
            assert!(is_damaged_png(&path));
        }
        assert!(!is_damaged_png(&tmp.path().join("missing.png")));
    }

    #[test]
    fn screenshots_are_shrunk_and_tiny_or_broken_pictures_refused() {
        let png =
            |w, h| encode_png(&image::DynamicImage::ImageRgb8(image::RgbImage::new(w, h))).unwrap();
        let shrunk =
            image::load_from_memory(&decode_screenshot(&png(3840, 2160)).unwrap()).unwrap();
        assert_eq!((shrunk.width(), shrunk.height()), (1920, 1080));
        assert!(decode_screenshot(&png(64, 64)).is_err());
        assert!(decode_screenshot(b"<html>not found</html>").is_err());

        let name = screenshot_file_name("https://github.com/a/b/../x.png");
        assert_eq!(name.len(), 36);
        assert!(
            name.trim_end_matches(".png")
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        );
    }

    #[test]
    fn infer_kind_enforces_configured_installer_family() {
        let assets = vec![
            asset("MyApp-1.0-windows-x86_64.zip"),
            asset("MyApp-1.0-windows-x86_64-setup.exe"),
            asset("MyApp-1.0-x64.msi"),
        ];

        let nsis_src = AppSource::GithubRelease {
            repo: "owner/myapp".into(),
            asset_patterns: vec!["*windows*x86_64*.zip".into(), "*setup.exe".into()],
            exclude_patterns: vec![],
            checksum_patterns: vec![],
            executable: Some("myapp.exe".into()),
            install_kind: InstallKind::NsisInstaller,
            silent_args: None,
            platforms: BTreeMap::new(),
        };
        let (picked, kind) = select_best_windows_asset(&assets, &nsis_src, "x86_64");
        assert_eq!(picked.unwrap().name, "MyApp-1.0-windows-x86_64-setup.exe");
        assert_eq!(kind, InstallKind::NsisInstaller);

        let msi_src = AppSource::GithubRelease {
            repo: "owner/myapp".into(),
            asset_patterns: vec!["*.msi".into()],
            exclude_patterns: vec![],
            checksum_patterns: vec![],
            executable: Some("myapp.exe".into()),
            install_kind: InstallKind::MsiInstaller,
            silent_args: None,
            platforms: BTreeMap::new(),
        };
        let (picked_msi, kind_msi) = select_best_windows_asset(&assets, &msi_src, "x86_64");
        assert_eq!(picked_msi.unwrap().name, "MyApp-1.0-x64.msi");
        assert_eq!(kind_msi, InstallKind::MsiInstaller);

        let msi_rejects_exe = select_best_windows_asset(
            &[asset("MyApp-1.0-windows-x86_64-setup.exe")],
            &msi_src,
            "x86_64",
        );
        assert!(msi_rejects_exe.0.is_none());

        assert_eq!(
            infer_kind("app-x64.zip", InstallKind::NsisInstaller, TargetOs::Windows),
            None
        );
        assert_eq!(
            infer_kind("app-x64.zip", InstallKind::Auto, TargetOs::Windows),
            Some(InstallKind::PortableZip)
        );
    }

    #[test]
    fn shelf_manifest_deserializes_and_converts() {
        let raw = r##"{
            "schema_version": 1,
            "id": "demo-app",
            "name": "Demo App",
            "tagline": "Fast demo app",
            "category": "Utilities",
            "accent": "#58A6FF",
            "icon": "assets/icon.png",
            "installer": {
                "asset_patterns": ["DemoApp-*-setup.exe"],
                "exclude_patterns": ["*arm64*"],
                "checksum_patterns": ["*.sha256"],
                "executable": "demo.exe",
                "install_kind": "nsis_installer",
                "silent_args": ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
            }
        }"##;
        let manifest: ShelfManifest = serde_json::from_str(raw).unwrap();
        let app = manifest.into_catalog_app("acme/demo-app", "acme").unwrap();
        assert_eq!(app.id, "demo-app");
        assert_eq!(
            app.homepage.as_deref(),
            Some("https://github.com/acme/demo-app")
        );
        assert_eq!(
            app.icon_url.as_deref(),
            Some("https://raw.githubusercontent.com/acme/demo-app/HEAD/assets/icon.png")
        );
    }

    #[test]
    fn build_community_request_payload_formats_and_validates() {
        let payload = super::build_community_request_payload(
            "LocalSend",
            "https://github.com/localsend/localsend.git",
            "Great cross-device sharing app",
            &[TargetOs::Windows, TargetOs::Macos, TargetOs::Linux],
            None,
        )
        .unwrap();
        assert_eq!(payload["title"], "[Request]: LocalSend");
        assert_eq!(
            payload["labels"],
            serde_json::json!(["community-catalog", "app-request"])
        );
        let body = payload["body"].as_str().unwrap();
        assert!(body.contains("LocalSend"));
        assert!(body.contains("https://github.com/localsend/localsend"));
        assert!(body.contains("Windows, macOS, Linux"));
        assert!(body.contains("Great cross-device sharing app"));

        assert!(
            super::build_community_request_payload("   ", "a/b", "", &[TargetOs::Windows], None)
                .is_err()
        );
        assert!(
            super::build_community_request_payload(
                "App",
                "not-a-repo",
                "",
                &[TargetOs::Windows],
                None
            )
            .is_err()
        );
        assert!(super::build_community_request_payload("App", "a/b", "", &[], None).is_err());
    }

    #[test]
    fn selects_macos_and_linux_assets_including_universal_and_appimage() {
        let assets = vec![
            asset("Shelf-v0.3.0-windows-x86_64-setup.exe"),
            asset("Shelf-v0.3.0-macos-universal.dmg"),
            asset("Shelf-macos-universal.tar.gz"),
            asset("Shelf-v0.3.0-linux-x86_64.AppImage"),
            asset("Shelf-v0.3.0-linux-x86_64.deb"),
            asset("Shelf-v0.3.0-linux-x86_64.rpm"),
            asset("Shelf-v0.3.0-linux-x86_64.pkg.tar.zst"),
            asset("Shelf-linux-x86_64.tar.gz"),
            asset("Shelf-v0.3.0-linux-aarch64.AppImage"),
            asset("SHA256SUMS.txt"),
        ];
        let auto = AppSource::GithubRelease {
            repo: "devDocs404/Shelf".into(),
            asset_patterns: vec![],
            exclude_patterns: vec![],
            checksum_patterns: vec![],
            executable: None,
            install_kind: InstallKind::Auto,
            silent_args: None,
            platforms: BTreeMap::new(),
        };

        let detected = detect_available_oses(&assets);
        assert_eq!(
            detected,
            vec![TargetOs::Windows, TargetOs::Macos, TargetOs::Linux]
        );

        let (mac_arm, mac_arm_kind) = select_best_asset(&assets, &auto, TargetOs::Macos, "aarch64");
        assert_eq!(mac_arm.unwrap().name, "Shelf-v0.3.0-macos-universal.dmg");
        assert_eq!(mac_arm_kind, InstallKind::MacosDmg);

        let (mac_x64, _) = select_best_asset(&assets, &auto, TargetOs::Macos, "x86_64");
        assert_eq!(mac_x64.unwrap().name, "Shelf-v0.3.0-macos-universal.dmg");

        let (lin_x64, lin_x64_kind) = select_best_asset(&assets, &auto, TargetOs::Linux, "x86_64");
        assert_eq!(lin_x64.unwrap().name, "Shelf-v0.3.0-linux-x86_64.AppImage");
        assert_eq!(lin_x64_kind, InstallKind::LinuxAppImage);

        let (lin_arm, _) = select_best_asset(&assets, &auto, TargetOs::Linux, "aarch64");
        assert_eq!(lin_arm.unwrap().name, "Shelf-v0.3.0-linux-aarch64.AppImage");
    }

    #[test]
    fn build_community_takedown_payload_formats_and_validates() {
        let payload = super::build_community_takedown_payload(
            "localsend",
            "LocalSend",
            "https://github.com/localsend/localsend.git",
            "Publisher / Repository owner",
            "Publisher withdrawal",
            "App is moving to a new maintainer.",
        )
        .unwrap();
        assert_eq!(payload["title"], "[Takedown]: LocalSend");
        assert_eq!(
            payload["labels"],
            serde_json::json!(["community-catalog", "takedown"])
        );
        let body = payload["body"].as_str().unwrap();
        assert!(body.contains("localsend"));
        assert!(body.contains("https://github.com/localsend/localsend"));
        assert!(body.contains("Publisher / Repository owner"));
        assert!(body.contains("Publisher withdrawal"));
        assert!(body.contains("App is moving to a new maintainer."));

        assert!(
            super::build_community_takedown_payload(
                "",
                "LocalSend",
                "a/b",
                "Community member",
                "Security / Malware",
                "details",
            )
            .is_err()
        );
        assert!(
            super::build_community_takedown_payload(
                "id",
                "LocalSend",
                "a/b",
                "Community member",
                "Security / Malware",
                "   ",
            )
            .is_err()
        );
        assert!(
            super::build_community_takedown_payload(
                "id",
                "LocalSend",
                "not-a-repo",
                "Community member",
                "Security / Malware",
                "details",
            )
            .is_err()
        );
    }
}
