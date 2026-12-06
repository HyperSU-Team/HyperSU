//! Registry JSON parsing, a port of `data/repository/ModuleRepoRepositoryImpl.kt` and
//! `ui/util/module/ModuleRepoApi.kt`.
//!
//! Only the parsing moved: the OkHttp requests, `isNetworkAvailable` and the registry paths stay in
//! Kotlin, which hands the response body over. What is reproduced exactly is `org.json`'s
//! coercion, because the registry mixes strings and numbers for the same field and Kotlin's
//! `optString`/`optBoolean`/`optInt`/`optLong` silently coerce: a number becomes its text, the
//! strings `"true"`/`"false"` become booleans, and numbers truncate to the target width. A
//! straightforward serde struct would reject those documents instead.
//!
//! The Kotlin parsers return `null`/skip on every bad entry, so the functions here do too rather
//! than failing the whole document.

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};

/// One entry of a module's `authors` array, with the `, `-joined name list alongside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub name: String,
    pub link: String,
}

/// One module of the list document.
///
/// `latestAsset` is not here: the list document no longer carries a download URL, so the Kotlin
/// parser always sets it to `null` and the detail document fills it in later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoModule {
    pub module_id: String,
    pub module_name: String,
    pub authors: String,
    pub author_list: Vec<Author>,
    pub summary: String,
    pub metamodule: bool,
    pub zygisk: bool,
    pub stargazer_count: i32,
    pub updated_at: String,
    pub created_at: String,
    pub latest_release: String,
    pub latest_release_time: String,
    pub latest_version_code: i64,
}

/// The zip of one release, as the detail document's `zip` object describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size: i64,
    pub download_count: i32,
}

/// One release of the detail document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub name: String,
    pub tag_name: String,
    pub published_at: String,
    // The Kotlin model spells it `descriptionHTML`; plain camelCase would be `descriptionHtml`.
    #[serde(rename = "descriptionHTML")]
    pub description_html: String,
    pub assets: Vec<ReleaseAssetInfo>,
}

/// The module's detail document.
///
/// `readme` and `readmeHtml` stay in Kotlin: the document carries a *path* to the readme, which
/// [`parse_readme_path`] returns and the screen fetches separately.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleDetail {
    pub latest_tag: String,
    pub latest_time: String,
    pub latest_asset_name: Option<String>,
    pub latest_asset_url: Option<String>,
    pub releases: Vec<ReleaseInfo>,
    pub homepage_url: String,
    pub source_url: String,
    pub url: String,
}

/// Parse the list document: `{"modules": [ ... ]}`.
///
/// A missing `modules` array is the one failure the Kotlin code reports by name
/// (`Exception("Registry document has no modules")`), so it keeps that exact message; entries
/// without an id are skipped instead of failing the list.
pub fn parse_module_list(body: &str) -> Result<Vec<RepoModule>> {
    let document: Value = serde_json::from_str(body)?;
    let modules = document
        .get("modules")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Invalid {
            detail: "Registry document has no modules".to_owned(),
        })?;
    Ok(modules.iter().filter_map(parse_repo_module).collect())
}

/// The list document's path, as named by the index; the fallback when the index says nothing.
pub fn parse_index_path(body: &str, fallback: &str) -> String {
    let Ok(document) = serde_json::from_str::<Value>(body) else {
        return fallback.to_owned();
    };
    opt_string(&document, "modules")
        .filter(|path| !path.trim().is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

/// Parse the detail document. `url` is stored as given, like `ModuleDetail.url` did.
pub fn parse_module_detail(body: &str, url: &str) -> Option<ModuleDetail> {
    let document: Value = serde_json::from_str(body).ok()?;
    if !document.is_object() {
        return None;
    }

    let source_url = document
        .get("source")
        .filter(|value| value.is_object())
        .and_then(|source| opt_string(source, "url"))
        .unwrap_or_default();
    let homepage_url = opt_string(&document, "homepage").unwrap_or_default();

    let releases: Vec<ReleaseInfo> = document
        .get("releases")
        .and_then(Value::as_array)
        .map(|array| array.iter().filter_map(parse_release_info).collect())
        .unwrap_or_default();

    // The API lists the newest release first; a release with no tag cannot be the newest.
    let newest = releases.iter().find(|release| !release.tag_name.is_empty());
    let newest_asset = newest.and_then(|release| release.assets.first());

    Some(ModuleDetail {
        latest_tag: newest.map(|release| release.tag_name.clone()).unwrap_or_default(),
        latest_time: newest
            .map(|release| release.published_at.clone())
            .unwrap_or_default(),
        latest_asset_name: newest_asset.map(|asset| asset.name.clone()),
        latest_asset_url: newest_asset.map(|asset| asset.download_url.clone()),
        releases,
        homepage_url,
        source_url,
        url: url.to_owned(),
    })
}

/// The changelog HTML of `latest_tag`, or the first non-blank changelog as a fallback.
///
/// Both `changelogHtml` and the older `descriptionHTML` are read: this text is what the update
/// dialog shows, and a missing key used to silently drop it.
pub fn parse_release_description_html(body: &str, latest_tag: &str) -> Option<String> {
    let document: Value = serde_json::from_str(body).ok()?;
    let releases = document.get("releases").and_then(Value::as_array)?;

    let mut fallback: Option<String> = None;
    for release in releases {
        if !release.is_object() {
            continue;
        }
        let description = opt_string(release, "changelogHtml")
            .or_else(|| opt_string(release, "descriptionHTML"))
            .unwrap_or_default();
        if fallback.is_none() && !description.trim().is_empty() {
            fallback = Some(description.clone());
        }
        let tag = opt_string(release, "tag")
            .or_else(|| opt_string(release, "name"))
            .or_else(|| opt_string(release, "version"))
            .unwrap_or_default();
        let name = opt_string(release, "name").unwrap_or_else(|| tag.clone());
        if (tag == latest_tag || name == latest_tag) && !description.trim().is_empty() {
            return Some(description);
        }
    }
    fallback
}

/// The readme *path* the detail document names, or `None` when it names none.
pub fn parse_readme_path(body: &str) -> Option<String> {
    let document: Value = serde_json::from_str(body).ok()?;
    let path = opt_string(&document, "readme").unwrap_or_default();
    if path.trim().is_empty() {
        None
    } else {
        Some(path)
    }
}

/// `version.replace(Regex("[^a-zA-Z0-9.\\-_]"), "_")`.
pub fn sanitize_version_string(version: &str) -> String {
    version
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '.' || character == '-' || character == '_'
            {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn parse_repo_module(item: &Value) -> Option<RepoModule> {
    if !item.is_object() {
        return None;
    }

    let module_id = opt_string(item, "id")
        .filter(|value| !value.is_empty())
        .or_else(|| opt_string(item, "moduleId"))
        .unwrap_or_default();
    if module_id.is_empty() {
        return None;
    }

    let module_name = opt_string(item, "name")
        .filter(|value| !value.is_empty())
        .or_else(|| opt_string(item, "moduleName"))
        .unwrap_or_default();

    let author_list: Vec<Author> = item
        .get("authors")
        .and_then(Value::as_array)
        .map(|authors| {
            authors
                .iter()
                .filter_map(|author| {
                    let name = opt_string(author, "name").unwrap_or_default().trim().to_owned();
                    if name.is_empty() {
                        return None;
                    }
                    let link = opt_string(author, "url").unwrap_or_default().trim().to_owned();
                    Some(Author { name, link })
                })
                .collect()
        })
        .unwrap_or_default();
    let authors = author_list
        .iter()
        .map(|author| author.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    // The release fields moved into a `stable` object.
    let stable = item.get("stable").filter(|value| value.is_object());
    let latest_release = stable
        .and_then(|stable| opt_string(stable, "version"))
        .unwrap_or_default();
    let latest_release_time = stable
        .and_then(|stable| opt_string(stable, "publishedAt"))
        .unwrap_or_default();
    let latest_version_code = stable
        .and_then(|stable| opt_long(stable, "versionCode"))
        .unwrap_or(0);

    let tags: Vec<String> = item
        .get("tags")
        .and_then(Value::as_array)
        .map(|array| {
            array
                .iter()
                .filter_map(json_to_string)
                .filter(|tag| !tag.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();

    Some(RepoModule {
        // A nameless module shows its id, as before.
        module_name: if module_name.is_empty() {
            module_id.clone()
        } else {
            module_name
        },
        module_id,
        authors,
        author_list,
        summary: opt_string(item, "summary").unwrap_or_default(),
        metamodule: opt_bool(item, "metamodule").unwrap_or(false),
        // The old document had an explicit `zygisk` flag; the new one exposes it as a tag.
        zygisk: opt_bool(item, "zygisk").unwrap_or(false)
            || tags.iter().any(|tag| tag.eq_ignore_ascii_case("zygisk")),
        stargazer_count: opt_int(item, "stars")
            .or_else(|| opt_int(item, "stargazerCount"))
            .unwrap_or(0),
        updated_at: opt_string(item, "updatedAt").unwrap_or_default(),
        created_at: opt_string(item, "createdAt").unwrap_or_default(),
        latest_release,
        latest_release_time,
        latest_version_code,
    })
}

fn parse_release_info(release: &Value) -> Option<ReleaseInfo> {
    if !release.is_object() {
        return None;
    }

    // `optString("tag", optString("name", ""))`: the fallback only applies when the key is
    // missing, not when it is present and empty.
    let tag = opt_string(release, "tag")
        .unwrap_or_else(|| opt_string(release, "name").unwrap_or_default());
    let name = opt_string(release, "name").unwrap_or_else(|| tag.clone());

    let assets: Vec<ReleaseAssetInfo> = release
        .get("zip")
        .filter(|value| value.is_object())
        .map(|zip| {
            let zip_url = opt_string(zip, "url").unwrap_or_default();
            let zip_name = opt_string(zip, "name").unwrap_or_default();
            if zip_url.is_empty() {
                Vec::new()
            } else {
                vec![ReleaseAssetInfo {
                    name: if zip_name.is_empty() {
                        zip_url.rsplit('/').next().unwrap_or_default().to_owned()
                    } else {
                        zip_name
                    },
                    download_url: zip_url,
                    size: opt_long(zip, "size").unwrap_or(0),
                    download_count: 0,
                }]
            }
        })
        .unwrap_or_default();

    Some(ReleaseInfo {
        name,
        tag_name: tag,
        published_at: opt_string(release, "publishedAt").unwrap_or_default(),
        description_html: opt_string(release, "changelogHtml").unwrap_or_default(),
        assets,
    })
}

// ---- org.json coercion ----------------------------------------------------------------
//
// These mirror `JSONObject.optString`/`optBoolean`/`optInt`/`optLong`, which go through
// `org.json.JSON.toString`/`toBoolean`/`toInteger`/`toLong`.

/// `JSON.toString(value)`: strings as is, everything else via its text form, `null` absent.
fn json_to_string(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        other => Some(other.to_string()),
    }
}

fn opt_string(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(json_to_string)
}

fn opt_bool(value: &Value, key: &str) -> Option<bool> {
    match value.get(key) {
        Some(Value::Bool(flag)) => Some(*flag),
        Some(Value::String(text)) if text.eq_ignore_ascii_case("true") => Some(true),
        Some(Value::String(text)) if text.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn opt_int(value: &Value, key: &str) -> Option<i32> {
    match value.get(key) {
        Some(Value::Number(number)) => match number.as_i64() {
            Some(integer) => Some(integer as i32),
            None => number.as_f64().map(|float| float as i32),
        },
        // `JSON.toInteger` parses a string through `Double.parseDouble`.
        Some(Value::String(text)) => text.parse::<f64>().ok().map(|float| float as i32),
        _ => None,
    }
}

fn opt_long(value: &Value, key: &str) -> Option<i64> {
    match value.get(key) {
        Some(Value::Number(number)) => match number.as_i64() {
            Some(integer) => Some(integer),
            None => number.as_f64().map(|float| float as i64),
        },
        Some(Value::String(text)) => text.parse::<f64>().ok().map(|float| float as i64),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_list_keeps_every_documented_field() {
        let body = r#"{
            "modules": [
                {
                    "id": "zygisk-detach",
                    "name": "Zygisk Detach",
                    "authors": [
                        {"name": " j-hc ", "url": " https://github.com/j-hc "},
                        {"name": "", "url": "https://example.invalid"},
                        "not-an-object"
                    ],
                    "summary": "Detaches modules from Play Store",
                    "tags": ["zygisk", " ", "play"],
                    "stars": 1234,
                    "updatedAt": "2025-11-30T10:00:00Z",
                    "createdAt": "2023-01-01T00:00:00Z",
                    "stable": {"version": "v1.2.3", "publishedAt": "2025-11-30T10:00:00Z", "versionCode": 42}
                }
            ]
        }"#;
        let modules = parse_module_list(body).unwrap();
        assert_eq!(modules.len(), 1);
        let module = &modules[0];
        assert_eq!(module.module_id, "zygisk-detach");
        assert_eq!(module.module_name, "Zygisk Detach");
        assert_eq!(module.authors, "j-hc");
        assert_eq!(
            module.author_list,
            vec![Author {
                name: "j-hc".to_owned(),
                link: "https://github.com/j-hc".to_owned(),
            }]
        );
        assert_eq!(module.summary, "Detaches modules from Play Store");
        assert!(!module.metamodule);
        assert!(module.zygisk);
        assert_eq!(module.stargazer_count, 1234);
        assert_eq!(module.latest_release, "v1.2.3");
        assert_eq!(module.latest_release_time, "2025-11-30T10:00:00Z");
        assert_eq!(module.latest_version_code, 42);
    }

    #[test]
    fn the_old_flat_document_still_parses() {
        let body = r#"{"modules": [{
            "moduleId": "legacy",
            "moduleName": "Legacy Module",
            "stargazerCount": 7,
            "zygisk": true
        }]}"#;
        let modules = parse_module_list(body).unwrap();
        assert_eq!(modules.len(), 1);
        let module = &modules[0];
        assert_eq!(module.module_id, "legacy");
        assert_eq!(module.module_name, "Legacy Module");
        assert_eq!(module.stargazer_count, 7);
        assert!(module.zygisk);
        assert_eq!(module.latest_version_code, 0);
    }

    #[test]
    fn an_id_less_module_is_skipped_and_a_nameless_one_uses_its_id() {
        let body = r#"{"modules": [
            {"name": "no id"},
            {"id": "nameless"},
            {"id": "", "moduleId": "fallback-id", "name": "", "moduleName": "Fallback Name"}
        ]}"#;
        let modules = parse_module_list(body).unwrap();
        assert_eq!(modules.len(), 2);
        assert_eq!(modules[0].module_id, "nameless");
        assert_eq!(modules[0].module_name, "nameless");
        assert_eq!(modules[1].module_id, "fallback-id");
        assert_eq!(modules[1].module_name, "Fallback Name");
    }

    #[test]
    fn a_document_without_modules_reports_the_original_message() {
        let error = parse_module_list(r#"{"other": []}"#).unwrap_err();
        assert_eq!(error.user_message(), "Registry document has no modules");
        assert!(parse_module_list("[]").is_err());
        assert!(parse_module_list("not json").is_err());
    }

    #[test]
    fn org_json_coercions_are_kept() {
        let body = r#"{"modules": [{
            "id": 42,
            "name": true,
            "metamodule": "TRUE",
            "stars": "17.9",
            "summary": null
        }]}"#;
        let modules = parse_module_list(body).unwrap();
        let module = &modules[0];
        // A number id becomes its text, a boolean name becomes "true".
        assert_eq!(module.module_id, "42");
        assert_eq!(module.module_name, "true");
        assert_eq!(module.summary, "");
        assert!(module.metamodule);
        // `(int) Double.parseDouble("17.9")` truncates.
        assert_eq!(module.stargazer_count, 17);
    }

    #[test]
    fn the_index_path_falls_back_when_it_says_nothing() {
        assert_eq!(
            parse_index_path(r#"{"modules": "api/v1/modules.json"}"#, "fallback"),
            "api/v1/modules.json"
        );
        assert_eq!(parse_index_path(r#"{"modules": "  "}"#, "fallback"), "fallback");
        assert_eq!(parse_index_path(r#"{"modules": 3}"#, "fallback"), "3");
        assert_eq!(parse_index_path(r#"{}"#, "fallback"), "fallback");
        assert_eq!(parse_index_path("not json", "fallback"), "fallback");
    }

    #[test]
    fn a_detail_document_yields_the_newest_release_and_its_zip() {
        let body = r#"{
            "homepage": "https://example.invalid/module",
            "source": {"url": "https://github.com/example/module"},
            "releases": [
                {
                    "tag": "v2.0.0",
                    "name": "2.0.0",
                    "publishedAt": "2025-12-01T00:00:00Z",
                    "changelogHtml": "<p>new</p>",
                    "zip": {"url": "https://example.invalid/v2.zip", "size": 2048}
                },
                {
                    "tag": "v1.0.0",
                    "publishedAt": "2025-01-01T00:00:00Z",
                    "changelogHtml": "<p>old</p>",
                    "zip": {"url": "https://example.invalid/downloads/v1.zip", "name": "v1-module.zip"}
                }
            ]
        }"#;
        let detail = parse_module_detail(body, "https://registry/api/v1/modules/x.json").unwrap();
        assert_eq!(detail.latest_tag, "v2.0.0");
        assert_eq!(detail.latest_time, "2025-12-01T00:00:00Z");
        // The zip has no name, so the last path segment is used.
        assert_eq!(detail.latest_asset_name.as_deref(), Some("v2.zip"));
        assert_eq!(
            detail.latest_asset_url.as_deref(),
            Some("https://example.invalid/v2.zip")
        );
        assert_eq!(detail.homepage_url, "https://example.invalid/module");
        assert_eq!(detail.source_url, "https://github.com/example/module");
        assert_eq!(detail.url, "https://registry/api/v1/modules/x.json");
        assert_eq!(detail.releases.len(), 2);
        assert_eq!(detail.releases[1].assets[0].name, "v1-module.zip");
        assert_eq!(detail.releases[1].assets[0].size, 0);
        assert_eq!(detail.releases[1].assets[0].download_count, 0);
    }

    #[test]
    fn a_release_without_a_zip_has_no_assets() {
        let body = r#"{"releases": [
            {"tag": "v1", "zip": {"url": ""}},
            {"tag": "v0"}
        ]}"#;
        let detail = parse_module_detail(body, "url").unwrap();
        assert!(detail.releases[0].assets.is_empty());
        assert!(detail.releases[1].assets.is_empty());
        assert_eq!(detail.latest_asset_name, None);
        assert_eq!(detail.latest_asset_url, None);
    }

    #[test]
    fn a_release_name_is_the_fallback_tag() {
        let body = r#"{"releases": [
            {"name": "untagged", "zip": {"url": "https://x/untagged.zip"}},
            {"tag": "v3", "name": "3.0"}
        ]}"#;
        let detail = parse_module_detail(body, "url").unwrap();
        // `optString("tag", optString("name", ""))` falls back to the name, so the first entry is
        // the newest one and carries the latest asset.
        assert_eq!(detail.releases[0].tag_name, "untagged");
        assert_eq!(detail.latest_tag, "untagged");
        assert_eq!(detail.latest_asset_name.as_deref(), Some("untagged.zip"));
        assert_eq!(detail.releases[1].tag_name, "v3");
    }

    #[test]
    fn the_newest_release_skips_entries_with_no_tag_at_all() {
        let body = r#"{"releases": [
            {"publishedAt": "2025-01-01T00:00:00Z"},
            {"tag": "v3", "publishedAt": "2024-01-01T00:00:00Z"}
        ]}"#;
        let detail = parse_module_detail(body, "url").unwrap();
        assert_eq!(detail.releases[0].tag_name, "");
        assert_eq!(detail.releases[0].name, "");
        assert_eq!(detail.latest_tag, "v3");
        assert_eq!(detail.latest_time, "2024-01-01T00:00:00Z");
    }

    #[test]
    fn an_empty_tag_does_not_fall_back_to_the_name() {
        // `optString("tag", optString("name", ""))` only falls back when the key is absent.
        let body = r#"{"releases": [{"tag": "", "name": "1.0"}]}"#;
        let detail = parse_module_detail(body, "url").unwrap();
        assert_eq!(detail.releases[0].tag_name, "");
        assert_eq!(detail.releases[0].name, "1.0");
    }

    #[test]
    fn a_detail_document_that_is_not_an_object_is_rejected() {
        assert_eq!(parse_module_detail("[]", "url"), None);
        assert_eq!(parse_module_detail("not json", "url"), None);
        assert_eq!(parse_module_detail(r#"{"releases": 5}"#, "url").unwrap().releases.len(), 0);
    }

    #[test]
    fn the_changelog_prefers_the_requested_tag_then_the_first_entry() {
        let body = r#"{"releases": [
            {"tag": "v3", "changelogHtml": "<p>three</p>"},
            {"tag": "v2", "name": "2.0", "changelogHtml": "<p>two</p>"},
            {"tag": "v1", "descriptionHTML": "<p>one</p>"}
        ]}"#;
        assert_eq!(
            parse_release_description_html(body, "v2").as_deref(),
            Some("<p>two</p>")
        );
        // Matching on the release name works too.
        assert_eq!(
            parse_release_description_html(body, "2.0").as_deref(),
            Some("<p>two</p>")
        );
        // The older `descriptionHTML` key is read when `changelogHtml` is absent.
        assert_eq!(
            parse_release_description_html(body, "v1").as_deref(),
            Some("<p>one</p>")
        );
        // An unknown tag answers the first non-blank changelog.
        assert_eq!(
            parse_release_description_html(body, "v9").as_deref(),
            Some("<p>three</p>")
        );
    }

    #[test]
    fn a_blank_changelog_is_not_a_fallback() {
        let body = r#"{"releases": [
            {"tag": "v2", "changelogHtml": "   "},
            {"tag": "v1", "changelogHtml": "<p>one</p>"}
        ]}"#;
        assert_eq!(
            parse_release_description_html(body, "v2").as_deref(),
            Some("<p>one</p>")
        );
        assert_eq!(
            parse_release_description_html(r#"{"releases": []}"#, "v1"),
            None
        );
        assert_eq!(parse_release_description_html("not json", "v1"), None);
    }

    #[test]
    fn the_readme_path_is_returned_only_when_it_names_one() {
        assert_eq!(
            parse_readme_path(r#"{"readme": "api/v1/modules/x/README.md"}"#).as_deref(),
            Some("api/v1/modules/x/README.md")
        );
        assert_eq!(parse_readme_path(r#"{"readme": ""}"#), None);
        assert_eq!(parse_readme_path(r#"{"readme": "   "}"#), None);
        assert_eq!(parse_readme_path(r#"{}"#), None);
        assert_eq!(parse_readme_path("not json"), None);
    }

    #[test]
    fn version_strings_keep_only_the_safe_characters() {
        assert_eq!(sanitize_version_string("v1.2.3-beta_4"), "v1.2.3-beta_4");
        assert_eq!(sanitize_version_string("v1.2 (build 5)"), "v1.2__build_5_");
        assert_eq!(sanitize_version_string("1.0/2.0"), "1.0_2.0");
        assert_eq!(sanitize_version_string(""), "");
        assert_eq!(sanitize_version_string("版本1"), "__1");
    }

    #[test]
    fn the_list_serialises_with_the_names_kotlin_reads() {
        let modules = parse_module_list(
            r#"{"modules": [{"id": "a", "authors": [{"name": "n", "url": "u"}]}]}"#,
        )
        .unwrap();
        let json = serde_json::to_value(&modules[0]).unwrap();
        assert_eq!(json["moduleId"], "a");
        assert_eq!(json["moduleName"], "a");
        assert_eq!(json["authorList"][0]["name"], "n");
        assert_eq!(json["authorList"][0]["link"], "u");
        assert_eq!(json["stargazerCount"], 0);
        assert_eq!(json["latestVersionCode"], 0);
    }
}
