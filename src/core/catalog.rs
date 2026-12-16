use super::model::{Catalog, CatalogApp};
use std::collections::HashSet;

const EMBEDDED_DEFAULT_CATALOG: &str = include_str!("../../catalog/community.json");

/// Default public Community catalog URL hosted in the main Shelf repository.
pub const DEFAULT_COMMUNITY_CATALOG_URL: &str =
    "https://raw.githubusercontent.com/devDocs404/Shelf/main/catalog/community.json";

/// Parses the starter catalog embedded in the Shelf executable.
pub fn load_embedded_catalog() -> Result<Catalog, String> {
    serde_json::from_str(EMBEDDED_DEFAULT_CATALOG)
        .map_err(|e| format!("Failed to parse embedded default catalog: {e}"))
}

/// Fetches a remote `catalog.json` document over HTTPS.
pub fn fetch_remote_catalog(url: &str, token: Option<&str>) -> Result<Catalog, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Catalog URL is empty".into());
    }

    let agent = super::github::build_api_agent();
    let mut req = agent
        .get(trimmed)
        .header("User-Agent", concat!("Shelf/", env!("CARGO_PKG_VERSION")))
        .header("Accept", "application/json");
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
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
    serde_json::from_str(&body).map_err(|e| format!("Invalid remote catalog JSON: {e}"))
}

/// Merges embedded default catalog, optional remote catalog, and user-added apps.
///
/// Order of precedence (highest wins on duplicate `id`):
/// `custom` -> `remote` -> `base`, minus any `hidden_app_ids`.
/// When `include_community` is false, base and remote community catalogs are omitted.
pub fn merge_catalogs(
    base: Catalog,
    remote: Option<Catalog>,
    custom: &[CatalogApp],
    hidden_app_ids: &[String],
    include_community: bool,
) -> Vec<CatalogApp> {
    let hidden: HashSet<&str> = hidden_app_ids.iter().map(String::as_str).collect();
    let mut merged: Vec<CatalogApp> = Vec::new();

    let mut upsert = |mut app: CatalogApp, mark_user: bool| {
        if mark_user {
            app.user_added = true;
        }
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
        for app in base.apps {
            upsert(app, false);
        }
        if let Some(rem) = remote {
            for app in rem.apps {
                upsert(app, false);
            }
        }
    }
    for app in custom {
        upsert(app.clone(), true);
    }

    merged
        .into_iter()
        .filter(|app| !hidden.contains(app.id.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{AppSource, InstallKind};

    fn sample_app(id: &str, name: &str) -> CatalogApp {
        CatalogApp {
            id: id.into(),
            name: name.into(),
            accent_split: None,
            tagline: "desc".into(),
            author: "me".into(),
            category: "Utilities".into(),
            accent: "#38BDF8".into(),
            icon_url: None,
            homepage: None,
            source: AppSource::GithubRelease {
                repo: format!("me/{id}"),
                asset_patterns: vec![],
                exclude_patterns: vec![],
                checksum_patterns: vec![],
                executable: None,
                install_kind: InstallKind::Auto,
                silent_args: None,
            },
            user_added: false,
        }
    }

    #[test]
    fn embedded_catalog_parses_community_starter_apps() {
        let cat = load_embedded_catalog().unwrap();
        assert_eq!(cat.apps.len(), 10);
        let ids: Vec<&str> = cat.apps.iter().map(|a| a.id.as_str()).collect();
        assert!(ids.contains(&"clip"));
        assert!(ids.contains(&"notepad"));
        assert!(ids.contains(&"bench"));
        assert!(ids.contains(&"calculator"));
        assert!(ids.contains(&"powertoys"));
        assert!(cat.apps.iter().all(|a| !a.user_added));
    }

    #[test]
    fn merge_respects_overrides_and_hidden_ids() {
        let base = load_embedded_catalog().unwrap();
        let remote = Catalog {
            version: 1,
            name: "Remote".into(),
            apps: vec![sample_app("newtool", "NewTool")],
        };
        let custom = vec![sample_app("custom1", "CustomApp")];
        let hidden = vec!["bench".to_string()];

        let merged = merge_catalogs(base, Some(remote), &custom, &hidden, true);
        assert!(merged.iter().any(|a| a.id == "newtool"));
        assert!(merged.iter().any(|a| a.id == "custom1" && a.user_added));
        assert!(!merged.iter().any(|a| a.id == "bench"));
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

        let merged = merge_catalogs(
            base.clone(),
            None,
            &[custom_without_icon],
            &[],
            true,
        );
        let bench = merged.iter().find(|a| a.id == "bench").unwrap();
        assert!(bench.user_added);
        assert_eq!(
            bench.icon_url.as_deref(),
            Some("https://raw.githubusercontent.com/devDocs404/Bench/main/src-tauri/icons/128x128.png")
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
}
