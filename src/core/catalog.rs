use super::model::{
    AppSource, Catalog, CatalogApp, InstalledApp, RemovedApp, ShelfConfig, ShelfExportBundle,
    ShelfManifest, TargetOs, is_schema_catalog_id, is_valid_hex_accent, normalize_repo_slug,
    validate_catalog, validate_catalog_app, validate_community_app, validate_repo_slug,
};
use std::collections::{BTreeMap, HashSet};

const MAX_PERSONAL_SHELF_BYTES: usize = 2 * 1024 * 1024;
const MAX_PERSONAL_SHELF_APPS: usize = 500;

/// Normalized fetch descriptor for a user-attached personal GitHub `shelf.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedPersonalShelfUrl {
    pub display_url: String,
    pub raw_url: String,
    pub api_fallback_url: Option<String>,
    pub gist_api_url: Option<String>,
    pub fallback_repo: Option<String>,
}

/// Validated personal `shelf.json` payload synced from GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalShelfSyncData {
    pub apps: Vec<CatalogApp>,
    pub etag: Option<String>,
}

/// Outcome of fetching the user's attached personal GitHub `shelf.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonalShelfFetchOutcome {
    Updated(PersonalShelfSyncData),
    NotModified,
}

fn is_safe_git_ref_or_path(s: &str) -> bool {
    !s.is_empty()
        && !s.contains("..")
        && !s.contains('\\')
        && !s.starts_with('/')
        && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Normalizes a user-supplied GitHub repo, blob URL, raw URL, or Gist URL pointing to `shelf.json`.
pub fn normalize_personal_shelf_url(input: &str) -> Result<NormalizedPersonalShelfUrl, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Enter a GitHub repository or shelf.json URL".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL cannot contain whitespace or control characters".into());
    }

    // Bare `owner/repo` shorthand -> root `shelf.json`.
    if !trimmed.contains("://") {
        let slug = normalize_repo_slug(trimmed)?;
        return Ok(NormalizedPersonalShelfUrl {
            display_url: format!("https://github.com/{slug}/blob/HEAD/shelf.json"),
            raw_url: format!("https://raw.githubusercontent.com/{slug}/HEAD/shelf.json"),
            api_fallback_url: Some(format!(
                "https://api.github.com/repos/{slug}/contents/shelf.json"
            )),
            gist_api_url: None,
            fallback_repo: Some(slug),
        });
    }

    let uri = super::github::validate_https_url(trimmed)?;
    if !uri.port_u16().is_none_or(|p| p == 443) {
        return Err("Only standard HTTPS port 443 URLs are allowed".into());
    }
    let host = uri
        .host()
        .ok_or_else(|| "URL is missing a host".to_string())?
        .to_ascii_lowercase();
    let path = uri.path().trim_matches('/');

    match host.as_str() {
        "github.com" => {
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            if parts.len() < 2 {
                return Err("Use a GitHub repo or shelf.json blob URL".into());
            }
            let slug = normalize_repo_slug(&format!("{}/{}", parts[0], parts[1]))?;
            if parts.len() == 2 {
                return Ok(NormalizedPersonalShelfUrl {
                    display_url: format!("https://github.com/{slug}/blob/HEAD/shelf.json"),
                    raw_url: format!("https://raw.githubusercontent.com/{slug}/HEAD/shelf.json"),
                    api_fallback_url: Some(format!(
                        "https://api.github.com/repos/{slug}/contents/shelf.json"
                    )),
                    gist_api_url: None,
                    fallback_repo: Some(slug),
                });
            }
            if parts.len() >= 5 && (parts[2] == "blob" || parts[2] == "raw") {
                let git_ref = parts[3];
                let file_path = parts[4..].join("/");
                if !is_safe_git_ref_or_path(git_ref) || !is_safe_git_ref_or_path(&file_path) {
                    return Err("Invalid branch or file path in GitHub URL".into());
                }
                if !file_path.to_ascii_lowercase().ends_with(".json") {
                    return Err("Personal Shelf URL must point to a .json file".into());
                }
                return Ok(NormalizedPersonalShelfUrl {
                    display_url: trimmed.to_string(),
                    raw_url: format!(
                        "https://raw.githubusercontent.com/{slug}/{git_ref}/{file_path}"
                    ),
                    api_fallback_url: Some(format!(
                        "https://api.github.com/repos/{slug}/contents/{file_path}?ref={git_ref}"
                    )),
                    gist_api_url: None,
                    fallback_repo: Some(slug),
                });
            }
            Err("Use https://github.com/owner/repo or a .../blob/<branch>/shelf.json URL".into())
        }
        "raw.githubusercontent.com" => {
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            if parts.len() < 4 {
                return Err("Invalid raw.githubusercontent.com URL".into());
            }
            let slug = normalize_repo_slug(&format!("{}/{}", parts[0], parts[1]))?;
            let git_ref = parts[2];
            let file_path = parts[3..].join("/");
            if !is_safe_git_ref_or_path(git_ref) || !is_safe_git_ref_or_path(&file_path) {
                return Err("Invalid branch or file path in raw GitHub URL".into());
            }
            if !file_path.to_ascii_lowercase().ends_with(".json") {
                return Err("Personal Shelf URL must point to a .json file".into());
            }
            Ok(NormalizedPersonalShelfUrl {
                display_url: trimmed.to_string(),
                raw_url: trimmed.to_string(),
                api_fallback_url: Some(format!(
                    "https://api.github.com/repos/{slug}/contents/{file_path}?ref={git_ref}"
                )),
                gist_api_url: None,
                fallback_repo: Some(slug),
            })
        }
        "gist.githubusercontent.com" => {
            if !path.to_ascii_lowercase().ends_with(".json") {
                return Err("Gist raw URL must point to a .json file".into());
            }
            Ok(NormalizedPersonalShelfUrl {
                display_url: trimmed.to_string(),
                raw_url: trimmed.to_string(),
                api_fallback_url: None,
                gist_api_url: None,
                fallback_repo: None,
            })
        }
        "gist.github.com" => {
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            let gist_id = match parts.as_slice() {
                [_, id] | [id] => *id,
                _ => return Err("Invalid GitHub Gist URL".into()),
            };
            if gist_id.is_empty() || !gist_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err("Invalid GitHub Gist ID".into());
            }
            Ok(NormalizedPersonalShelfUrl {
                display_url: trimmed.to_string(),
                raw_url: format!("https://api.github.com/gists/{gist_id}"),
                api_fallback_url: None,
                gist_api_url: Some(format!("https://api.github.com/gists/{gist_id}")),
                fallback_repo: None,
            })
        }
        _ => Err(
            "Personal shelf.json must be hosted on GitHub (github.com, raw.githubusercontent.com, or gist.github.com)".into(),
        ),
    }
}

/// Checks recursively whether a parsed JSON document contains a non-empty `github_token` secret.
fn json_contains_secret_token(val: &serde_json::Value) -> bool {
    match val {
        serde_json::Value::Object(map) => {
            if let Some(tok) = map.get("github_token").and_then(|v| v.as_str())
                && !tok.trim().is_empty()
            {
                return true;
            }
            map.values().any(json_contains_secret_token)
        }
        serde_json::Value::Array(arr) => arr.iter().any(json_contains_secret_token),
        _ => false,
    }
}

/// Parses and validates a personal `shelf.json` document (multi-app bundle, catalog, array, or single manifest).
pub fn parse_and_validate_personal_shelf(
    raw: &str,
    fallback_repo: Option<&str>,
) -> Result<Vec<CatalogApp>, String> {
    if raw.len() > MAX_PERSONAL_SHELF_BYTES {
        return Err("Personal shelf.json exceeds the 2 MB size limit".into());
    }
    let parsed_val: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid personal shelf.json: {e}"))?;
    if json_contains_secret_token(&parsed_val) {
        return Err(
            "Rejected personal shelf.json: remove any embedded 'github_token' field before syncing"
                .into(),
        );
    }

    let mut apps: Vec<CatalogApp> =
        if let Ok(bundle) = serde_json::from_value::<ShelfExportBundle>(parsed_val.clone()) {
            bundle.apps
        } else if let Ok(list) = serde_json::from_value::<Vec<CatalogApp>>(parsed_val.clone()) {
            list
        } else if let Ok(manifest) = serde_json::from_value::<ShelfManifest>(parsed_val) {
            let slug = fallback_repo.ok_or_else(|| {
                "Single-app shelf.json manifest must be attached from a GitHub repo URL".to_string()
            })?;
            let owner = slug.split('/').next().unwrap_or(slug);
            vec![manifest.into_catalog_app(slug, owner)?]
        } else {
            return Err(
            "Unrecognized shelf.json format (expected { apps: [...] } or a valid ShelfManifest)"
                .into(),
        );
        };

    if apps.len() > MAX_PERSONAL_SHELF_APPS {
        return Err(format!(
            "Personal shelf.json exceeds the {MAX_PERSONAL_SHELF_APPS} app limit"
        ));
    }

    let mut seen_ids = HashSet::new();
    for app in &mut apps {
        validate_catalog_app(app)?;
        if !seen_ids.insert(app.id.clone()) {
            return Err(format!(
                "Duplicate app id in personal shelf.json: {}",
                app.id
            ));
        }
        app.user_added = true;
        app.from_personal_sync = true;
    }
    Ok(apps)
}

/// Fetches and validates a user's personal GitHub `shelf.json` with ETag caching and private-repo support.
pub fn fetch_personal_shelf(
    url_input: &str,
    etag: Option<&str>,
    token: Option<&str>,
) -> Result<PersonalShelfFetchOutcome, String> {
    let norm = normalize_personal_shelf_url(url_input)?;
    let agent = super::github::build_api_agent();
    let tok = token.map(str::trim).filter(|s| !s.is_empty());

    // GitHub Gist URL -> fetch JSON from Gist API.
    if let Some(gist_api) = norm.gist_api_url.as_deref() {
        let mut req = agent
            .get(gist_api)
            .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(t) = tok {
            req = req.header("Authorization", &format!("Bearer {t}"));
        }
        if let Some(tag) = etag {
            req = req.header("If-None-Match", tag);
        }
        let mut resp = req
            .call()
            .map_err(|e| format!("Failed fetching GitHub Gist: {e}"))?;
        let status = resp.status().as_u16();
        if status == 304 {
            return Ok(PersonalShelfFetchOutcome::NotModified);
        }
        if status != 200 {
            return Err(format!("GitHub Gist returned HTTP {status}"));
        }
        let resp_etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_PERSONAL_SHELF_BYTES as u64 + 65536)
            .read_to_string()
            .map_err(|e| format!("Failed reading GitHub Gist body: {e}"))?;
        let gist: serde_json::Value =
            serde_json::from_str(&body).map_err(|e| format!("Invalid Gist API JSON: {e}"))?;
        let files = gist
            .get("files")
            .and_then(|f| f.as_object())
            .ok_or_else(|| "Gist contains no files".to_string())?;
        let file_obj = files
            .get("shelf.json")
            .or_else(|| {
                files
                    .iter()
                    .find(|(k, _)| k.to_ascii_lowercase().ends_with(".json"))
                    .map(|(_, v)| v)
            })
            .ok_or_else(|| "Gist does not contain a shelf.json file".to_string())?;
        let content = file_obj
            .get("content")
            .and_then(|c| c.as_str())
            .ok_or_else(|| "Gist file content is empty or truncated".to_string())?;
        let apps = parse_and_validate_personal_shelf(content, None)?;
        return Ok(PersonalShelfFetchOutcome::Updated(PersonalShelfSyncData {
            apps,
            etag: resp_etag,
        }));
    }

    // Raw GitHub URL first (0 REST API quota).
    let mut raw_req = agent
        .get(&norm.raw_url)
        .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")));
    if let Some(tag) = etag {
        raw_req = raw_req.header("If-None-Match", tag);
    }
    let raw_res = raw_req.call();
    match raw_res {
        Ok(mut resp) => {
            let status = resp.status().as_u16();
            if status == 304 {
                return Ok(PersonalShelfFetchOutcome::NotModified);
            }
            if status == 200 {
                let resp_etag = resp
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                let body = resp
                    .body_mut()
                    .with_config()
                    .limit(MAX_PERSONAL_SHELF_BYTES as u64 + 1)
                    .read_to_string()
                    .map_err(|e| format!("Failed reading personal shelf.json: {e}"))?;
                let apps = parse_and_validate_personal_shelf(&body, norm.fallback_repo.as_deref())?;
                return Ok(PersonalShelfFetchOutcome::Updated(PersonalShelfSyncData {
                    apps,
                    etag: resp_etag,
                }));
            }
            if status != 404 {
                return Err(format!("Personal shelf.json returned HTTP {status}"));
            }
        }
        Err(err) => {
            if tok.is_none() || norm.api_fallback_url.is_none() {
                return Err(format!("Failed fetching personal shelf.json: {err}"));
            }
        }
    }

    // Fallback to GitHub Contents API for private repos when a token is configured.
    if let (Some(api_url), Some(t)) = (norm.api_fallback_url.as_deref(), tok) {
        let mut api_req = agent
            .get(api_url)
            .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")))
            .header("Accept", "application/vnd.github.raw+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("Authorization", &format!("Bearer {t}"));
        if let Some(tag) = etag {
            api_req = api_req.header("If-None-Match", tag);
        }
        let mut resp = api_req
            .call()
            .map_err(|e| format!("Failed fetching personal shelf.json via GitHub API: {e}"))?;
        let status = resp.status().as_u16();
        if status == 304 {
            return Ok(PersonalShelfFetchOutcome::NotModified);
        }
        if status == 200 {
            let resp_etag = resp
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let body = resp
                .body_mut()
                .with_config()
                .limit(MAX_PERSONAL_SHELF_BYTES as u64 + 1)
                .read_to_string()
                .map_err(|e| format!("Failed reading personal shelf.json: {e}"))?;
            let apps = parse_and_validate_personal_shelf(&body, norm.fallback_repo.as_deref())?;
            return Ok(PersonalShelfFetchOutcome::Updated(PersonalShelfSyncData {
                apps,
                etag: resp_etag,
            }));
        }
        return Err(format!("Personal shelf.json returned HTTP {status}"));
    }

    Err(
        "Could not find shelf.json at that GitHub URL (if private, add a GitHub token in Settings)"
            .into(),
    )
}

const EMBEDDED_DEFAULT_CATALOG: &str = include_str!("../../catalog/community.json");

/// Default public Community catalog URL hosted in the main Shelf repository.
pub const DEFAULT_COMMUNITY_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/devDocs404/Shelf/main/catalog/community.json";

/// Public repository URL used for Community catalog submission issue forms.
pub const COMMUNITY_REPO_URL: &str = "https://github.com/devDocs404/Shelf";

/// Kind of Community catalog request opened on GitHub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommunitySubmissionKind {
    NewApp,
    EditApp,
    RemoveApp,
    RequestApp,
}

/// Parses the starter catalog embedded in the Shelf executable.
pub fn load_embedded_catalog() -> Result<Catalog, String> {
    serde_json::from_str(EMBEDDED_DEFAULT_CATALOG)
        .map_err(|e| format!("Failed to parse embedded default catalog: {e}"))
}

/// Parses and validates a catalog JSON document.
pub fn parse_and_validate_catalog(raw: &str) -> Result<Catalog, String> {
    let cat: Catalog =
        serde_json::from_str(raw).map_err(|e| format!("Invalid remote catalog JSON: {e}"))?;
    validate_catalog(&cat)?;
    Ok(cat)
}

/// Fetches a remote `catalog.json` document over HTTPS.
pub fn fetch_remote_catalog(url: &str, token: Option<&str>) -> Result<Catalog, String> {
    let trimmed = url.trim();
    super::github::validate_https_url(trimmed)?;

    let agent = super::github::build_api_agent();
    let mut req = agent
        .get(trimmed)
        .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/json");
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty())
        && super::github::is_github_token_host(trimmed, true)
    {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }

    let mut resp = req
        .call()
        .map_err(|e| format!("Failed to fetch remote catalog: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("Remote catalog returned HTTP {status}"));
    }
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Failed to read remote catalog body: {e}"))?;
    parse_and_validate_catalog(&body)
}

/// Adds a user-supplied app to `config.custom_apps` and removes any matching hidden ID so
/// re-adding a previously removed community app becomes visible immediately.
pub fn register_custom_app(config: &mut ShelfConfig, mut app: CatalogApp) -> bool {
    config.hidden_app_ids.retain(|id| id != &app.id);
    app.user_added = true;
    if config
        .custom_apps
        .iter()
        .any(|existing| existing.id == app.id)
    {
        return false;
    }
    config.custom_apps.push(app);
    true
}

/// Replaces an existing personal app entry in place and clears any stale hidden ID for it.
pub fn update_custom_app(config: &mut ShelfConfig, mut app: CatalogApp) -> bool {
    let Some(existing) = config
        .custom_apps
        .iter_mut()
        .find(|existing| existing.id == app.id)
    else {
        return false;
    };
    app.user_added = true;
    *existing = app;
    config.hidden_app_ids.retain(|id| id != &existing.id);
    true
}

/// Removes a personal app from `config.custom_apps` without hiding any Community app.
pub fn remove_personal_app(config: &mut ShelfConfig, app_id: &str) -> bool {
    let before = config.custom_apps.len();
    config.custom_apps.retain(|a| a.id != app_id);
    config.custom_apps.len() != before
}

/// Hides a Community app locally without affecting personal apps.
pub fn hide_community_app(config: &mut ShelfConfig, app_id: &str) -> bool {
    if config.hidden_app_ids.iter().any(|id| id == app_id) {
        return false;
    }
    config.hidden_app_ids.push(app_id.to_string());
    true
}

/// Restores a previously hidden Community app.
pub fn restore_community_app(config: &mut ShelfConfig, app_id: &str) -> bool {
    let before = config.hidden_app_ids.len();
    config.hidden_app_ids.retain(|id| id != app_id);
    config.hidden_app_ids.len() != before
}

/// Restores all hidden Community apps and returns the count cleared.
pub fn restore_all_community_apps(config: &mut ShelfConfig) -> usize {
    let count = config.hidden_app_ids.len();
    config.hidden_app_ids.clear();
    count
}

/// Returns deduplicated `(id, display_name)` pairs for hidden Community apps not shadowed by `custom`.
pub fn hidden_community_apps(
    base: &Catalog,
    remote: Option<&Catalog>,
    custom: &[CatalogApp],
    hidden_app_ids: &[String],
) -> Vec<(String, String)> {
    let mut names = std::collections::HashMap::<&str, &str>::new();
    for app in &base.apps {
        names.insert(app.id.as_str(), app.name.as_str());
    }
    if let Some(rem) = remote {
        for app in &rem.apps {
            names.insert(app.id.as_str(), app.name.as_str());
        }
    }
    let custom_ids: HashSet<&str> = custom.iter().map(|a| a.id.as_str()).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in hidden_app_ids {
        let key = id.as_str();
        if custom_ids.contains(key) || !seen.insert(key) {
            continue;
        }
        let label = names.get(key).copied().unwrap_or(key).to_string();
        out.push((id.clone(), label));
    }
    out
}

/// Formats an app as a schema-valid `catalog/community.json` entry (never sets `user_added`).
/// Enforces the single unified Community standard (setup installer, non-empty `asset_patterns`,
/// `executable`, and HTTPS `icon_url`).
pub fn format_community_catalog_entry(app: &CatalogApp) -> Result<String, String> {
    let mut normalized = app.clone();
    if !is_schema_catalog_id(&normalized.id) {
        normalized.id = super::model::make_safe_app_id(&normalized.id);
    }
    normalized.name = normalized.name.trim().to_string();
    normalized.tagline = normalized.tagline.trim().to_string();
    normalized.author = normalized.author.trim().to_string();
    normalized.category = normalized.category.trim().to_string();
    if !is_valid_hex_accent(&normalized.accent) {
        normalized.accent = "#58A6FF".to_string();
    }
    validate_community_app(&normalized)?;

    let mut entry = serde_json::Map::new();
    entry.insert("id".into(), serde_json::Value::String(normalized.id));
    entry.insert("name".into(), serde_json::Value::String(normalized.name));
    entry.insert(
        "tagline".into(),
        serde_json::Value::String(normalized.tagline),
    );
    entry.insert(
        "author".into(),
        serde_json::Value::String(normalized.author),
    );
    entry.insert(
        "category".into(),
        serde_json::Value::String(normalized.category),
    );
    entry.insert(
        "accent".into(),
        serde_json::Value::String(normalized.accent),
    );

    if let Some(icon_url) = normalized
        .icon_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        entry.insert(
            "icon_url".into(),
            serde_json::Value::String(icon_url.to_string()),
        );
    }
    if let Some(homepage) = normalized
        .homepage
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        entry.insert(
            "homepage".into(),
            serde_json::Value::String(homepage.to_string()),
        );
    }

    let AppSource::GithubRelease {
        repo,
        asset_patterns,
        exclude_patterns,
        checksum_patterns,
        executable,
        install_kind,
        silent_args,
        platforms,
    } = &normalized.source;

    let mut source = serde_json::Map::new();
    source.insert(
        "type".into(),
        serde_json::Value::String("github_release".into()),
    );
    source.insert("repo".into(), serde_json::Value::String(repo.clone()));
    source.insert(
        "asset_patterns".into(),
        serde_json::to_value(asset_patterns)
            .map_err(|e| format!("Failed to serialize asset patterns: {e}"))?,
    );
    if !exclude_patterns.is_empty() {
        source.insert(
            "exclude_patterns".into(),
            serde_json::to_value(exclude_patterns)
                .map_err(|e| format!("Failed to serialize exclude patterns: {e}"))?,
        );
    }
    if !checksum_patterns.is_empty() {
        source.insert(
            "checksum_patterns".into(),
            serde_json::to_value(checksum_patterns)
                .map_err(|e| format!("Failed to serialize checksum patterns: {e}"))?,
        );
    }
    if let Some(exe) = executable
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        source.insert(
            "executable".into(),
            serde_json::Value::String(exe.to_string()),
        );
    }
    source.insert(
        "install_kind".into(),
        serde_json::to_value(install_kind)
            .map_err(|e| format!("Failed to serialize install kind: {e}"))?,
    );
    if let Some(args) = silent_args {
        source.insert(
            "silent_args".into(),
            serde_json::to_value(args)
                .map_err(|e| format!("Failed to serialize silent args: {e}"))?,
        );
    }
    if !platforms.is_empty() {
        source.insert(
            "platforms".into(),
            serde_json::to_value(platforms)
                .map_err(|e| format!("Failed to serialize platforms: {e}"))?,
        );
    }
    entry.insert("source".into(), serde_json::Value::Object(source));

    serde_json::to_string_pretty(&serde_json::Value::Object(entry))
        .map_err(|e| format!("Failed to format catalog entry JSON: {e}"))
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

/// Builds a pre-filled GitHub Issue Form URL for a maintainer-reviewed Community catalog change.
pub fn build_community_issue_url(
    app: &CatalogApp,
    kind: CommunitySubmissionKind,
) -> Result<String, String> {
    let name = app.name.trim();
    let repo = app.source.repo();
    let final_url = match kind {
        CommunitySubmissionKind::NewApp | CommunitySubmissionKind::EditApp => {
            let json = format_community_catalog_entry(app)?;
            let (request_type, title) = match kind {
                CommunitySubmissionKind::NewApp => {
                    ("Add new app", format!("[Catalog]: Add {name}"))
                }
                CommunitySubmissionKind::EditApp => {
                    ("Update existing app", format!("[Catalog]: Update {name}"))
                }
                _ => unreachable!(),
            };
            let base_url = format!(
                "{COMMUNITY_REPO_URL}/issues/new?template=community-submit.yml&title={}&request_type={}&repo={}",
                percent_encode_query(&title),
                percent_encode_query(request_type),
                percent_encode_query(repo),
            );
            let full_url = format!("{base_url}&catalog_json={}", percent_encode_query(&json));
            // Omit large JSON payloads so Windows ShellExecuteW does not reject oversized URLs.
            if full_url.len() <= 4000 {
                full_url
            } else {
                base_url
            }
        }
        CommunitySubmissionKind::RemoveApp => {
            validate_catalog_app(app)?;
            let title = format!("[Takedown]: Remove {name}");
            format!(
                "{COMMUNITY_REPO_URL}/issues/new?template=community-takedown.yml&title={}&app_id={}&repo={}",
                percent_encode_query(&title),
                percent_encode_query(&app.id),
                percent_encode_query(repo),
            )
        }
        CommunitySubmissionKind::RequestApp => {
            build_community_request_url(Some(repo), (!name.is_empty()).then_some(name))?
        }
    };
    super::github::validate_https_url(&final_url)?;
    Ok(final_url)
}

/// Builds a lightweight Community app request URL without requiring a full `CatalogApp` or JSON.
pub fn build_community_request_url(
    repo: Option<&str>,
    app_name: Option<&str>,
) -> Result<String, String> {
    let clean_name = app_name.map(str::trim).filter(|s| !s.is_empty());
    let clean_repo = repo.map(str::trim).filter(|s| !s.is_empty());
    if let Some(slug) = clean_repo {
        validate_repo_slug(slug)?;
    }
    let title = match clean_name {
        Some(name) => format!("[Request]: {name}"),
        None => "[Request]: ".to_string(),
    };
    let mut url = format!(
        "{COMMUNITY_REPO_URL}/issues/new?template=community-request.yml&title={}",
        percent_encode_query(&title),
    );
    if let Some(name) = clean_name {
        url.push_str("&app_name=");
        url.push_str(&percent_encode_query(name));
    }
    if let Some(slug) = clean_repo {
        url.push_str("&repo=");
        url.push_str(&percent_encode_query(slug));
    }
    super::github::validate_https_url(&url)?;
    Ok(url)
}

/// Returns the active Community catalog's tombstone list (`remote` when synced, else `base`).
pub fn active_removed_apps(base: &Catalog, remote: Option<&Catalog>) -> Vec<RemovedApp> {
    remote
        .map(|r| r.removed_apps.clone())
        .unwrap_or_else(|| base.removed_apps.clone())
}

/// Finds a tombstone entry by app ID in the active Community catalog.
pub fn find_removed_app(
    base: &Catalog,
    remote: Option<&Catalog>,
    app_id: &str,
) -> Option<RemovedApp> {
    let list = match remote {
        Some(r) => &r.removed_apps,
        None => &base.removed_apps,
    };
    list.iter().find(|r| r.id == app_id).cloned()
}

/// Returns true if `app_id` appears in `removed`.
pub fn is_app_tombstoned(removed: &[RemovedApp], app_id: &str) -> bool {
    removed.iter().any(|r| r.id == app_id)
}

/// Returns installed apps whose ID is absent from the active merged catalog, paired with any tombstone.
pub fn orphaned_installed_apps(
    merged: &[CatalogApp],
    installed: &BTreeMap<String, InstalledApp>,
    removed: &[RemovedApp],
) -> Vec<(InstalledApp, Option<RemovedApp>)> {
    let active_ids: HashSet<&str> = merged.iter().map(|a| a.id.as_str()).collect();
    let mut out = Vec::new();
    for (id, inst) in installed {
        if active_ids.contains(id.as_str()) {
            continue;
        }
        let tombstone = removed.iter().find(|r| r.id == *id).cloned();
        out.push((inst.clone(), tombstone));
    }
    out
}

/// Converts a delisted/orphaned installed app into a Personal App entry using its saved snapshot.
pub fn promote_installed_to_personal(
    config: &mut ShelfConfig,
    installed: &InstalledApp,
) -> Result<CatalogApp, String> {
    let repo_raw = installed
        .repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            format!(
                "Cannot convert '{}' to a personal app: repository metadata is unavailable",
                installed.id
            )
        })?;
    let repo = super::model::normalize_repo_slug(repo_raw)?;
    let (owner, repo_name) = repo.split_once('/').unwrap_or((&repo, &repo));
    let name = installed
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(repo_name)
        .to_string();
    let author = installed
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(owner)
        .to_string();
    let executable = installed
        .executable_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string);

    let app = CatalogApp {
        id: installed.id.clone(),
        name,
        tagline: "Previously installed from Community catalog".into(),
        author,
        category: "Utilities".into(),
        accent: "#58A6FF".into(),
        icon_url: None,
        homepage: Some(format!("https://github.com/{repo}")),
        source: AppSource::GithubRelease {
            repo,
            asset_patterns: Vec::new(),
            exclude_patterns: Vec::new(),
            checksum_patterns: vec!["*.sha256".into(), "*checksum*".into()],
            executable,
            install_kind: installed.install_kind,
            silent_args: None,
            platforms: BTreeMap::new(),
        },
        user_added: true,
        from_personal_sync: false,
    };
    validate_catalog_app(&app)?;
    register_custom_app(config, app.clone());
    Ok(app)
}

/// Merges Community catalog, personal synced `shelf.json` apps, and local custom apps.
#[allow(clippy::too_many_arguments)]
pub fn merge_catalogs_for_os(
    base: Catalog,
    remote: Option<Catalog>,
    personal_synced: &[CatalogApp],
    custom: &[CatalogApp],
    hidden_app_ids: &[String],
    include_community: bool,
    target_os: TargetOs,
    filter_community_by_os: bool,
) -> Vec<CatalogApp> {
    let hidden: HashSet<&str> = hidden_app_ids.iter().map(String::as_str).collect();
    let mut merged: Vec<CatalogApp> = Vec::new();

    let mut upsert = |mut app: CatalogApp, mark_user: bool, mark_synced: bool| {
        if validate_catalog_app(&app).is_err() {
            return;
        }
        if mark_user {
            app.user_added = true;
        }
        app.from_personal_sync = mark_synced;
        if let Some(pos) = merged.iter().position(|existing| existing.id == app.id) {
            if app.icon_url.as_deref().is_none_or(|u| u.trim().is_empty())
                && merged[pos]
                    .icon_url
                    .as_deref()
                    .is_some_and(|u| !u.trim().is_empty())
            {
                app.icon_url = merged[pos].icon_url.clone();
            }
            merged[pos] = app;
        } else {
            merged.push(app);
        }
    };

    if include_community {
        let active = remote.unwrap_or(base);
        let removed_ids: HashSet<String> = active.removed_apps.into_iter().map(|r| r.id).collect();
        for app in active.apps {
            if removed_ids.contains(&app.id) {
                continue;
            }
            if filter_community_by_os && !app.supports_os(target_os) {
                continue;
            }
            upsert(app, false, false);
        }
    }
    for app in personal_synced {
        upsert(app.clone(), true, true);
    }
    for app in custom {
        upsert(app.clone(), true, false);
    }

    merged
        .into_iter()
        .filter(|app| app.user_added || !hidden.contains(app.id.as_str()))
        .collect()
}

/// Merges the active Community catalog and user-added apps (backwards-compatible wrapper).
pub fn merge_catalogs(
    base: Catalog,
    remote: Option<Catalog>,
    custom: &[CatalogApp],
    hidden_app_ids: &[String],
    include_community: bool,
) -> Vec<CatalogApp> {
    merge_catalogs_for_os(
        base,
        remote,
        &[],
        custom,
        hidden_app_ids,
        include_community,
        TargetOs::Windows,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{AppSource, InstallKind, RemovalSeverity};
    use std::path::PathBuf;

    fn sample_app(id: &str, name: &str) -> CatalogApp {
        CatalogApp {
            id: id.into(),
            name: name.into(),
            tagline: "desc".into(),
            author: "me".into(),
            category: "Utilities".into(),
            accent: "#38BDF8".into(),
            icon_url: Some("https://example.com/icon.png".into()),
            homepage: None,
            source: AppSource::GithubRelease {
                repo: format!("me/{id}"),
                asset_patterns: vec!["*setup.exe".into()],
                exclude_patterns: vec![],
                checksum_patterns: vec![],
                executable: Some(format!("{id}.exe")),
                install_kind: InstallKind::NsisInstaller,
                silent_args: None,
                platforms: BTreeMap::new(),
            },
            user_added: false,
            from_personal_sync: false,
        }
    }

    #[test]
    fn embedded_catalog_parses_community_starter_apps() {
        let cat = load_embedded_catalog().unwrap();
        assert!(validate_catalog(&cat).is_ok());
        assert!(cat.removed_apps.is_empty());
        assert_eq!(cat.apps.len(), 4);
        let ids: Vec<&str> = cat.apps.iter().map(|a| a.id.as_str()).collect();
        assert!(ids.contains(&"clip"));
        assert!(ids.contains(&"notepad"));
        assert!(ids.contains(&"bench"));
        assert!(ids.contains(&"calculator"));
        for app in &cat.apps {
            assert!(!app.user_added);
            assert!(validate_community_app(app).is_ok());
        }
    }

    #[test]
    fn merge_respects_overrides_and_hidden_ids() {
        let base = load_embedded_catalog().unwrap();
        let remote = Catalog {
            version: 1,
            name: "Remote".into(),
            apps: vec![
                sample_app("bench", "Bench"),
                sample_app("newtool", "NewTool"),
            ],
            removed_apps: Vec::new(),
        };
        let custom = vec![sample_app("custom1", "CustomApp")];
        let hidden = vec!["bench".to_string()];

        let merged = merge_catalogs(base, Some(remote), &custom, &hidden, true);
        assert!(merged.iter().any(|a| a.id == "newtool"));
        assert!(merged.iter().any(|a| a.id == "custom1" && a.user_added));
        assert!(!merged.iter().any(|a| a.id == "bench"));
        // Remote catalog is authoritative: apps absent from `remote` do not resurface from `base`.
        assert!(!merged.iter().any(|a| a.id == "clip"));
        assert!(!merged.iter().any(|a| a.id == "notepad"));
        assert!(!merged.iter().any(|a| a.id == "calculator"));
    }

    #[test]
    fn merge_respects_removed_apps_tombstones_but_keeps_personal_apps() {
        let base = load_embedded_catalog().unwrap();
        let remote = Catalog {
            version: 1,
            name: "Remote".into(),
            apps: vec![sample_app("clip", "Clip"), sample_app("bench", "Bench")],
            removed_apps: vec![RemovedApp {
                id: "clip".into(),
                removed_at: "2026-12-25".into(),
                reason: "Withdrawn".into(),
                severity: RemovalSeverity::Delisted,
            }],
        };
        let merged = merge_catalogs(base.clone(), Some(remote.clone()), &[], &[], true);
        assert!(!merged.iter().any(|a| a.id == "clip"));
        assert!(merged.iter().any(|a| a.id == "bench"));

        // A user's Personal copy with the same ID stays visible.
        let personal_clip = sample_app("clip", "Clip Personal");
        let merged_with_personal = merge_catalogs(base, Some(remote), &[personal_clip], &[], true);
        assert!(
            merged_with_personal
                .iter()
                .any(|a| a.id == "clip" && a.user_added)
        );
    }

    #[test]
    fn orphaned_installed_apps_and_promote_to_personal_work() {
        let base = load_embedded_catalog().unwrap();
        let tombstone = RemovedApp {
            id: "old-tool".into(),
            removed_at: "2026-12-25".into(),
            reason: "Publisher withdrawal".into(),
            severity: RemovalSeverity::Delisted,
        };
        let remote = Catalog {
            version: 1,
            name: "Remote".into(),
            apps: vec![sample_app("clip", "Clip")],
            removed_apps: vec![tombstone.clone()],
        };
        let removed = active_removed_apps(&base, Some(&remote));
        assert_eq!(
            find_removed_app(&base, Some(&remote), "old-tool"),
            Some(tombstone.clone())
        );
        assert!(is_app_tombstoned(&removed, "old-tool"));

        let mut installed = BTreeMap::new();
        installed.insert(
            "clip".into(),
            InstalledApp {
                id: "clip".into(),
                version: "1.0.0".into(),
                install_kind: InstallKind::NsisInstaller,
                install_dir: PathBuf::from(r"C:\Apps\Clip"),
                executable_path: PathBuf::from(r"C:\Apps\Clip\clip.exe"),
                uninstall_command: None,
                sha256: None,
                shortcuts: vec![],
                installed_at_unix: 100,
                name: Some("Clip".into()),
                author: Some("devDocs404".into()),
                repo: Some("devDocs404/Clip".into()),
                was_community: true,
            },
        );
        let orphan = InstalledApp {
            id: "old-tool".into(),
            version: "2.1.0".into(),
            install_kind: InstallKind::NsisInstaller,
            install_dir: PathBuf::from(r"C:\Apps\OldTool"),
            executable_path: PathBuf::from(r"C:\Apps\OldTool\oldtool.exe"),
            uninstall_command: None,
            sha256: None,
            shortcuts: vec![],
            installed_at_unix: 200,
            name: Some("Old Tool".into()),
            author: Some("acme".into()),
            repo: Some("acme/old-tool".into()),
            was_community: true,
        };
        installed.insert("old-tool".into(), orphan.clone());

        let merged = merge_catalogs(base, Some(remote), &[], &[], true);
        let orphans = orphaned_installed_apps(&merged, &installed, &removed);
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].0.id, "old-tool");
        assert_eq!(orphans[0].1, Some(tombstone));

        let mut config = ShelfConfig::default();
        let promoted = promote_installed_to_personal(&mut config, &orphan).unwrap();
        assert!(promoted.user_added);
        assert_eq!(promoted.id, "old-tool");
        assert_eq!(promoted.source.repo(), "acme/old-tool");
        assert_eq!(config.custom_apps.len(), 1);

        let mut no_repo = orphan;
        no_repo.repo = None;
        assert!(promote_installed_to_personal(&mut config, &no_repo).is_err());
    }

    #[test]
    fn merge_excludes_community_when_disabled() {
        let base = load_embedded_catalog().unwrap();
        let custom = vec![sample_app("custom1", "CustomApp")];

        let merged = merge_catalogs(base, None, &custom, &[], false);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, "custom1");
        assert!(merged[0].user_added);
    }

    #[test]
    fn merge_preserves_icon_url_when_custom_override_omits_it() {
        let base = load_embedded_catalog().unwrap();
        let mut custom_without_icon = sample_app("bench", "Bench");
        custom_without_icon.icon_url = None;

        let merged = merge_catalogs(base.clone(), None, &[custom_without_icon], &[], true);
        let bench = merged.iter().find(|a| a.id == "bench").unwrap();
        assert!(bench.user_added);
        assert_eq!(
            bench.icon_url.as_deref(),
            Some(
                "https://raw.githubusercontent.com/devDocs404/Bench/main/src-tauri/icons/128x128.png"
            )
        );

        let mut custom_with_icon = sample_app("bench", "Bench");
        custom_with_icon.icon_url = Some("https://example.com/custom-bench.png".into());
        let merged_explicit = merge_catalogs(base, None, &[custom_with_icon], &[], true);
        let bench_explicit = merged_explicit.iter().find(|a| a.id == "bench").unwrap();
        assert_eq!(
            bench_explicit.icon_url.as_deref(),
            Some("https://example.com/custom-bench.png")
        );
    }

    #[test]
    fn rejects_invalid_remote_catalog_entries_and_http_url() {
        let make_valid = |id: &str| {
            let mut app = sample_app(id, "App");
            let AppSource::GithubRelease { repo, .. } = &mut app.source;
            *repo = "me/good".into();
            app
        };

        let check_err = |app: CatalogApp| {
            let json = serde_json::to_string(&Catalog {
                version: 1,
                name: "Bad".into(),
                apps: vec![app],
                removed_apps: Vec::new(),
            })
            .unwrap();
            assert!(parse_and_validate_catalog(&json).is_err());
        };

        check_err(make_valid("../escape"));
        check_err(make_valid(r"C:\escape"));

        let mut bad_exe_app = make_valid("safe-id");
        let AppSource::GithubRelease { executable, .. } = &mut bad_exe_app.source;
        *executable = Some("../evil.exe".into());
        check_err(bad_exe_app.clone());

        let mut bad_repo_app = make_valid("safe-id");
        let AppSource::GithubRelease { repo, .. } = &mut bad_repo_app.source;
        *repo = "../user#".into();
        check_err(bad_repo_app);

        let mut url_repo_app = make_valid("safe-id");
        let AppSource::GithubRelease { repo, .. } = &mut url_repo_app.source;
        *repo = "https://github.com/owner/repo/extra".into();
        check_err(url_repo_app);

        let mut bad_icon_app = make_valid("safe-id");
        bad_icon_app.icon_url = Some("http://127.0.0.1/x.png".into());
        check_err(bad_icon_app);

        let mut bad_args_app = make_valid("safe-id");
        let AppSource::GithubRelease { silent_args, .. } = &mut bad_args_app.source;
        *silent_args = Some(vec![r"TRANSFORMS=\\evil\a.mst".into()]);
        check_err(bad_args_app);

        let base = Catalog {
            version: 1,
            name: "Base".into(),
            apps: vec![make_valid("good"), make_valid("../bad"), bad_exe_app],
            removed_apps: Vec::new(),
        };
        let merged = merge_catalogs(base, None, &[], &[], true);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, "good");

        assert!(
            fetch_remote_catalog("http://example.com/catalog.json", Some("ghp_secret")).is_err()
        );
    }

    #[test]
    fn readding_hidden_community_app_unhides_and_survives_merge() {
        let base = load_embedded_catalog().unwrap();
        let mut config = ShelfConfig {
            hidden_app_ids: vec!["bench".to_string()],
            ..Default::default()
        };

        // Even if a legacy config has both hidden_app_ids and custom_apps, user_added wins.
        let custom_bench = sample_app("bench", "Bench");
        let legacy_merged = merge_catalogs(
            base.clone(),
            None,
            std::slice::from_ref(&custom_bench),
            &config.hidden_app_ids,
            true,
        );
        assert!(
            legacy_merged
                .iter()
                .any(|a| a.id == "bench" && a.user_added)
        );

        // register_custom_app removes the hidden ID, marks user_added, and avoids duplicates.
        assert!(register_custom_app(&mut config, custom_bench.clone()));
        assert!(!config.hidden_app_ids.contains(&"bench".to_string()));
        assert_eq!(config.custom_apps.len(), 1);
        assert!(config.custom_apps[0].user_added);
        assert!(!register_custom_app(&mut config, custom_bench));
        assert_eq!(config.custom_apps.len(), 1);

        let merged = merge_catalogs(
            base,
            None,
            &config.custom_apps,
            &config.hidden_app_ids,
            true,
        );
        assert!(merged.iter().any(|a| a.id == "bench" && a.user_added));
    }

    #[test]
    fn embedded_catalog_conforms_to_schema_json() {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../catalog/schema.json")).unwrap();
        let data: serde_json::Value = serde_json::from_str(EMBEDDED_DEFAULT_CATALOG).unwrap();

        assert_eq!(schema["additionalProperties"], false);
        assert_eq!(
            schema["properties"]["apps"]["items"]["additionalProperties"],
            false
        );
        assert_eq!(
            schema["properties"]["apps"]["items"]["properties"]["source"]["additionalProperties"],
            false
        );

        let root_obj = data.as_object().expect("catalog root must be object");
        let root_props = schema["properties"].as_object().unwrap();
        for req in schema["required"].as_array().unwrap() {
            assert!(root_obj.contains_key(req.as_str().unwrap()));
        }
        for key in root_obj.keys() {
            assert!(root_props.contains_key(key), "unexpected root key: {key}");
        }
        assert!(root_obj["version"].as_u64().unwrap() >= 1);
        assert!(!root_obj["name"].as_str().unwrap().trim().is_empty());

        let app_schema = &schema["properties"]["apps"]["items"];
        let app_props = app_schema["properties"].as_object().unwrap();
        let src_schema = &app_props["source"];
        let src_props = src_schema["properties"].as_object().unwrap();
        let valid_kinds: HashSet<&str> = src_props["install_kind"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();

        let apps = root_obj["apps"].as_array().unwrap();
        assert!(!apps.is_empty());
        let mut seen_ids = HashSet::new();
        for app_val in apps {
            let app = app_val.as_object().unwrap();
            for req in app_schema["required"].as_array().unwrap() {
                assert!(app.contains_key(req.as_str().unwrap()));
            }
            for key in app.keys() {
                assert!(app_props.contains_key(key), "unexpected app key: {key}");
            }
            let id = app["id"].as_str().unwrap();
            assert!(
                !id.is_empty()
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            );
            assert!(seen_ids.insert(id), "duplicate id: {id}");
            for field in ["name", "tagline", "author", "category"] {
                assert!(!app[field].as_str().unwrap().is_empty());
            }
            let accent = app["accent"].as_str().unwrap();
            assert!(
                accent.len() == 7
                    && accent.starts_with('#')
                    && accent[1..].bytes().all(|b| b.is_ascii_hexdigit())
            );
            assert!(
                !app.get("user_added")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
            );
            assert!(app["icon_url"].as_str().unwrap().starts_with("https://"));
            if let Some(val) = app.get("homepage") {
                assert!(val.is_null() || val.as_str().unwrap().starts_with("https://"));
            }

            let src = app["source"].as_object().unwrap();
            for req in src_schema["required"].as_array().unwrap() {
                assert!(src.contains_key(req.as_str().unwrap()));
            }
            for key in src.keys() {
                assert!(src_props.contains_key(key), "unexpected source key: {key}");
            }
            assert_eq!(src["type"].as_str(), Some("github_release"));
            let repo = src["repo"].as_str().unwrap();
            let mut parts = repo.split('/');
            assert!(parts.next().is_some_and(|s| !s.is_empty()));
            assert!(parts.next().is_some_and(|s| !s.is_empty()));
            assert!(parts.next().is_none());
            assert!(valid_kinds.contains(src["install_kind"].as_str().unwrap()));
            if let Some(args) = src.get("silent_args") {
                assert!(
                    args.is_null()
                        || args
                            .as_array()
                            .is_some_and(|arr| arr.iter().all(|v| v.is_string()))
                );
            }
            let asset_patterns = src["asset_patterns"].as_array().unwrap();
            assert!(!asset_patterns.is_empty());
            assert!(
                asset_patterns
                    .iter()
                    .all(|items| items.as_str().is_some_and(|s| !s.is_empty()))
            );
            for arr_field in ["exclude_patterns", "checksum_patterns"] {
                if let Some(arr) = src.get(arr_field) {
                    assert!(
                        arr.as_array()
                            .is_some_and(|items| items.iter().all(|v| v.is_string()))
                    );
                }
            }
            assert!(!src["executable"].as_str().unwrap().is_empty());
        }

        if let Some(removed_val) = root_obj.get("removed_apps") {
            let rem_schema = &schema["properties"]["removed_apps"]["items"];
            let rem_props = rem_schema["properties"].as_object().unwrap();
            let valid_sev: HashSet<&str> = rem_props["severity"]["enum"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            let mut seen_removed = HashSet::new();
            for item in removed_val.as_array().unwrap() {
                let obj = item.as_object().unwrap();
                for req in rem_schema["required"].as_array().unwrap() {
                    assert!(obj.contains_key(req.as_str().unwrap()));
                }
                for key in obj.keys() {
                    assert!(
                        rem_props.contains_key(key),
                        "unexpected removed_apps key: {key}"
                    );
                }
                let id = obj["id"].as_str().unwrap();
                assert!(seen_removed.insert(id), "duplicate removed id: {id}");
                assert!(
                    !seen_ids.contains(id),
                    "id in both apps and removed_apps: {id}"
                );
                assert!(!obj["removed_at"].as_str().unwrap().is_empty());
                assert!(!obj["reason"].as_str().unwrap().is_empty());
                assert!(valid_sev.contains(obj["severity"].as_str().unwrap()));
            }
        }

        let cat = load_embedded_catalog().unwrap();
        assert!(validate_catalog(&cat).is_ok());
    }

    #[test]
    fn personal_app_update_and_remove_do_not_hide_community_apps() {
        let mut config = ShelfConfig {
            hidden_app_ids: vec!["bench".to_string()],
            ..Default::default()
        };
        let mut app = sample_app("bench", "Bench Personal");
        assert!(register_custom_app(&mut config, app.clone()));
        assert!(!config.hidden_app_ids.contains(&"bench".to_string()));

        // Updating replaces in place, marks user_added, and clears stale hidden IDs.
        config.hidden_app_ids.push("bench".to_string());
        app.name = "Bench Edited".into();
        app.user_added = false;
        assert!(update_custom_app(&mut config, app));
        assert_eq!(config.custom_apps.len(), 1);
        assert_eq!(config.custom_apps[0].name, "Bench Edited");
        assert!(config.custom_apps[0].user_added);
        assert!(!config.hidden_app_ids.contains(&"bench".to_string()));
        assert!(!update_custom_app(
            &mut config,
            sample_app("missing", "Missing")
        ));

        // Removing a personal app must NOT add its ID to hidden_app_ids.
        assert!(remove_personal_app(&mut config, "bench"));
        assert!(config.custom_apps.is_empty());
        assert!(!config.hidden_app_ids.contains(&"bench".to_string()));
        assert!(!remove_personal_app(&mut config, "bench"));
    }

    #[test]
    fn hide_and_restore_community_apps_lifecycle() {
        let base = load_embedded_catalog().unwrap();
        let remote = Catalog {
            version: 1,
            name: "Remote".into(),
            apps: vec![
                sample_app("bench", "Bench Remote"),
                sample_app("rem-only", "Remote App"),
            ],
            removed_apps: Vec::new(),
        };
        let mut config = ShelfConfig::default();

        assert!(hide_community_app(&mut config, "bench"));
        assert!(!hide_community_app(&mut config, "bench"));
        assert!(hide_community_app(&mut config, "rem-only"));
        assert!(hide_community_app(&mut config, "shadowed"));

        let custom = vec![sample_app("shadowed", "Shadowed Personal")];
        let hidden = hidden_community_apps(&base, Some(&remote), &custom, &config.hidden_app_ids);
        assert_eq!(
            hidden,
            vec![
                ("bench".to_string(), "Bench Remote".to_string()),
                ("rem-only".to_string(), "Remote App".to_string()),
            ]
        );

        assert!(restore_community_app(&mut config, "bench"));
        assert!(!restore_community_app(&mut config, "bench"));
        assert_eq!(config.hidden_app_ids, vec!["rem-only", "shadowed"]);

        assert_eq!(restore_all_community_apps(&mut config), 2);
        assert!(config.hidden_app_ids.is_empty());
    }

    #[test]
    fn community_submission_json_conforms_to_schema_and_builds_safe_issue_url() {
        let mut app = sample_app("My_App", "My App");
        app.accent = "invalid".into();
        app.icon_url = Some("https://example.com/icon.png".into());
        app.homepage = Some("https://example.com".into());
        app.user_added = true;
        let AppSource::GithubRelease {
            asset_patterns,
            executable,
            install_kind,
            ..
        } = &mut app.source;
        *asset_patterns = vec!["*setup.exe".into()];
        *executable = Some("myapp.exe".into());
        *install_kind = InstallKind::NsisInstaller;

        let json_str = format_community_catalog_entry(&app).unwrap();
        let val: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(val["id"], "my-app");
        assert_eq!(val["accent"], "#58A6FF");
        assert!(val.get("user_added").is_none());
        assert!(val.get("accent_split").is_none());
        assert_eq!(val["source"]["type"], "github_release");
        assert_eq!(val["source"]["executable"], "myapp.exe");
        assert_eq!(val["source"]["asset_patterns"][0], "*setup.exe");
        assert_eq!(val["source"]["install_kind"], "nsis_installer");

        let new_url = build_community_issue_url(&app, CommunitySubmissionKind::NewApp).unwrap();
        assert!(new_url.starts_with(
            "https://github.com/devDocs404/Shelf/issues/new?template=community-submit.yml&"
        ));
        assert!(new_url.contains("request_type=Add%20new%20app"));
        assert!(new_url.contains("catalog_json="));
        assert!(crate::platform::validate_http_url(&new_url).is_ok());

        let edit_url = build_community_issue_url(&app, CommunitySubmissionKind::EditApp).unwrap();
        assert!(edit_url.contains("request_type=Update%20existing%20app"));
        assert!(crate::platform::validate_http_url(&edit_url).is_ok());

        let takedown_url =
            build_community_issue_url(&app, CommunitySubmissionKind::RemoveApp).unwrap();
        assert!(takedown_url.contains("template=community-takedown.yml"));
        assert!(takedown_url.contains("app_id=My_App"));
        assert!(crate::platform::validate_http_url(&takedown_url).is_ok());

        let req_url = build_community_issue_url(&app, CommunitySubmissionKind::RequestApp).unwrap();
        assert!(req_url.contains("template=community-request.yml"));
        assert!(crate::platform::validate_http_url(&req_url).is_ok());

        let light_req =
            build_community_request_url(Some("owner/cool-app"), Some("Cool App")).unwrap();
        assert!(light_req.contains("template=community-request.yml"));
        assert!(light_req.contains("repo=owner%2Fcool-app"));
        assert!(build_community_request_url(Some("not-a-repo"), None).is_err());

        // Unified standard rejects portable apps, missing icon_url, or empty asset_patterns.
        let mut portable = app.clone();
        let AppSource::GithubRelease { install_kind, .. } = &mut portable.source;
        *install_kind = InstallKind::PortableZip;
        assert!(format_community_catalog_entry(&portable).is_err());

        let mut no_icon = app.clone();
        no_icon.icon_url = None;
        assert!(format_community_catalog_entry(&no_icon).is_err());

        let mut no_patterns = app.clone();
        let AppSource::GithubRelease { asset_patterns, .. } = &mut no_patterns.source;
        asset_patterns.clear();
        assert!(format_community_catalog_entry(&no_patterns).is_err());

        // Rejects unsafe URLs and filenames.
        let mut bad_home = app.clone();
        bad_home.homepage = Some("http://insecure.example.com".into());
        assert!(format_community_catalog_entry(&bad_home).is_err());

        let mut bad_icon = app.clone();
        bad_icon.icon_url = Some("javascript:alert(1)".into());
        assert!(format_community_catalog_entry(&bad_icon).is_err());

        let mut bad_exe = app.clone();
        let AppSource::GithubRelease { executable, .. } = &mut bad_exe.source;
        *executable = Some("../evil.exe".into());
        assert!(format_community_catalog_entry(&bad_exe).is_err());

        // Drops catalog_json when the encoded URL would exceed 4000 bytes.
        let mut huge = app;
        huge.tagline = "a".repeat(3500);
        let huge_url = build_community_issue_url(&huge, CommunitySubmissionKind::NewApp).unwrap();
        assert!(!huge_url.contains("catalog_json="));
        assert!(huge_url.len() <= 4000);
        assert!(crate::platform::validate_http_url(&huge_url).is_ok());
    }

    #[test]
    fn normalizes_and_validates_personal_shelf_urls() {
        let bare = normalize_personal_shelf_url("alice/my-apps").unwrap();
        assert_eq!(
            bare.raw_url,
            "https://raw.githubusercontent.com/alice/my-apps/HEAD/shelf.json"
        );
        assert!(bare.api_fallback_url.is_some());

        let blob = normalize_personal_shelf_url(
            "https://github.com/alice/dotfiles/blob/main/apps/shelf.json",
        )
        .unwrap();
        assert_eq!(
            blob.raw_url,
            "https://raw.githubusercontent.com/alice/dotfiles/main/apps/shelf.json"
        );
        assert_eq!(
            blob.api_fallback_url.as_deref(),
            Some("https://api.github.com/repos/alice/dotfiles/contents/apps/shelf.json?ref=main")
        );

        let gist = normalize_personal_shelf_url("https://gist.github.com/alice/abc123def").unwrap();
        assert_eq!(
            gist.gist_api_url.as_deref(),
            Some("https://api.github.com/gists/abc123def")
        );

        for bad in [
            "http://github.com/alice/my-apps",
            "https://evil.example/shelf.json",
            "https://github.com/alice/repo/blob/main/../secret.json",
            "https://github.com/alice/repo/blob/main/README.md",
            "   ",
        ] {
            assert!(
                normalize_personal_shelf_url(bad).is_err(),
                "should reject: {bad:?}"
            );
        }
    }

    #[test]
    fn parses_personal_shelf_formats_rejects_secrets_and_filters_community_by_os() {
        let multi = r##"{
            "schema_version": 1,
            "apps": [{
                "id": "my-tool",
                "name": "MyTool",
                "tagline": "Cross-platform tool",
                "author": "alice",
                "category": "Utilities",
                "accent": "#3B82F6",
                "source": {
                    "type": "github_release",
                    "repo": "alice/my-tool",
                    "install_kind": "auto",
                    "platforms": {
                        "macos": { "install_kind": "macos_dmg", "asset_patterns": ["*.dmg"] },
                        "linux": { "install_kind": "linux_appimage", "asset_patterns": ["*.AppImage"] }
                    }
                }
            }]
        }"##;
        let apps = parse_and_validate_personal_shelf(multi, None).unwrap();
        assert_eq!(apps.len(), 1);
        assert!(apps[0].user_added);
        assert!(apps[0].from_personal_sync);
        assert!(apps[0].supports_os(TargetOs::Macos));
        assert!(apps[0].supports_os(TargetOs::Linux));

        // Embedded token rejected.
        let with_secret = r#"{"apps":[],"github_token":"ghp_should_reject"}"#;
        assert!(parse_and_validate_personal_shelf(with_secret, None).is_err());

        // Legacy Windows-only Community apps hidden on macOS/Linux by default.
        let base = load_embedded_catalog().unwrap();
        let win_list = merge_catalogs_for_os(
            base.clone(),
            None,
            &apps,
            &[],
            &[],
            true,
            TargetOs::Windows,
            true,
        );
        assert!(win_list.iter().any(|a| !a.user_added));
        assert!(
            win_list
                .iter()
                .any(|a| a.id == "my-tool" && a.from_personal_sync)
        );

        let mac_list =
            merge_catalogs_for_os(base, None, &apps, &[], &[], true, TargetOs::Macos, true);
        assert!(mac_list.iter().all(|a| a.user_added));
        assert!(
            mac_list
                .iter()
                .any(|a| a.id == "my-tool" && a.from_personal_sync)
        );
    }
}
