use super::model::{Catalog, CatalogApp, ShelfConfig, validate_catalog, validate_catalog_app};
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

/// Merges embedded default catalog, optional remote catalog, and user-added apps.
///
/// Order of precedence (highest wins on duplicate `id`):
/// `custom` -> `remote` -> `base`, minus any `hidden_app_ids` (unless re-added as custom).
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
        if validate_catalog_app(&app).is_err() {
            return;
        }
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
        .filter(|app| app.user_added || !hidden.contains(app.id.as_str()))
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
        assert!(validate_catalog(&cat).is_ok());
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
            if let Some(split) = app.get("accent_split") {
                assert!(split.is_null() || split.as_u64().is_some());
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
            for opt_url in ["icon_url", "homepage"] {
                if let Some(val) = app.get(opt_url) {
                    assert!(val.is_null() || val.as_str().is_some());
                }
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
            if let Some(kind) = src.get("install_kind") {
                assert!(valid_kinds.contains(kind.as_str().unwrap()));
            }
            if let Some(args) = src.get("silent_args") {
                assert!(
                    args.is_null()
                        || args
                            .as_array()
                            .is_some_and(|arr| arr.iter().all(|v| v.is_string()))
                );
            }
            for arr_field in ["asset_patterns", "exclude_patterns", "checksum_patterns"] {
                if let Some(arr) = src.get(arr_field) {
                    assert!(
                        arr.as_array()
                            .is_some_and(|items| items.iter().all(|v| v.is_string()))
                    );
                }
            }
            if let Some(exe) = src.get("executable") {
                assert!(exe.is_null() || exe.as_str().is_some());
            }
        }

        let cat = load_embedded_catalog().unwrap();
        assert!(validate_catalog(&cat).is_ok());
    }
}
