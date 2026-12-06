//! Pure parsers.
//!
//! Every function here is a direct translation of a parsing block in `KsuCli.kt`, kept free of
//! I/O so the exact behaviour can be covered by unit tests without a device. Where the Kotlin
//! code used `runCatching { … }.getOrNull()`, the failure is either an `Option` or an [`Error`],
//! but the *decision* (what counts as valid) is unchanged.

use serde_json::Value;

use crate::model::{BootConfig, DynamicManagerConfig, Module};
use crate::{Error, Result};

/// `ksud module list` output → modules.
///
/// Kotlin: `listModules()` joined stdout and substituted `"[]"` for blank output, then
/// `getModuleCount()` parsed it with `runCatching { JSONArray(...) }`. Blank output is an empty
/// list here as well; a genuinely malformed array is an error instead of silently becoming 0,
/// because showing "no modules" for a corrupted answer is worse than showing the failure.
pub fn parse_module_list(raw: &str) -> Result<Vec<Module>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let modules: Vec<Module> = serde_json::from_str(trimmed).map_err(|err| Error::Parse {
        what: "ksud module list",
        raw: format!("{err}: {trimmed}"),
    })?;
    Ok(modules)
}

/// Parse `ksud feature get --config <feature>`: the value is on the line starting with `Value:`.
///
/// Kotlin: `out.firstOrNull { it.trim().startsWith("Value:") }?.substringAfter("Value:").trim()
/// .toLongOrNull()`. A missing line and an unparsable number both yield `None`, which the caller
/// showed as "not set".
pub fn parse_feature_config(lines: &[String]) -> Option<i64> {
    let line = lines.iter().find(|line| line.trim().starts_with("Value:"))?;
    let value = line.split_once("Value:").map(|(_, rest)| rest.trim())?;
    value.parse::<i64>().ok()
}

/// Parse `ksud boot-info read-config`.
///
/// Kotlin walked the lines with `startsWith("allow_shell=")` etc. and used `parseQuotedValue`
/// for the two spoof values. Unknown lines are ignored, missing keys keep their defaults.
pub fn parse_boot_config(lines: &[String]) -> BootConfig {
    let mut config = BootConfig::default();
    for line in lines {
        if let Some(rest) = line.strip_prefix("allow_shell=") {
            config.allow_shell = rest.trim() == "1";
        } else if let Some(rest) = line.strip_prefix("spoof_release=") {
            config.spoof_release = parse_quoted_value(rest);
        } else if let Some(rest) = line.strip_prefix("spoof_version=") {
            config.spoof_version = parse_quoted_value(rest);
        }
    }
    config
}

/// Strip one pair of matching surrounding quotes, otherwise return the trimmed value.
///
/// Kotlin returned the value unchanged when it was shorter than two characters, which is what the
/// `len < 2` early return reproduces.
pub fn parse_quoted_value(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() < 2 {
        return trimmed.to_owned();
    }
    let bytes = trimmed.as_bytes();
    let first = bytes[0];
    let last = bytes[bytes.len() - 1];
    if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
        trimmed[1..trimmed.len() - 1].to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Parse `ksud kernel dynamic-manager get --internal true`.
///
/// Kotlin required a successful exit, then `size > 0` and a 64-character hash; anything else
/// (including invalid JSON) meant "no dynamic manager". Same rule here, `None` for all of them.
pub fn parse_dynamic_manager(raw: &str) -> Option<DynamicManagerConfig> {
    let value: Value = serde_json::from_str(raw.trim()).ok()?;
    let size = value.get("size").and_then(Value::as_i64).unwrap_or(0);
    let hash = value
        .get("hash")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if size > 0 && size <= i32::MAX as i64 && hash.len() == 64 {
        Some(DynamicManagerConfig {
            size: size as i32,
            hash,
        })
    } else {
        None
    }
}

/// Non-blank, trimmed entries of a line list (Kotlin: `filter { it.isNotBlank() }.map { it.trim() }`).
pub fn non_blank_trimmed(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_owned())
        .collect()
}

/// `String#toBoolean()` after `trim()`: only the exact text `true` is true.
pub fn parse_bool_trimmed(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("true")
}

/// Kotlin's `ANDROID_13_OR_NEWER = Regex("android1[3-9]-")`, applied to `uname -r`.
///
/// Implemented without the `regex` dependency but with identical semantics: the literal
/// `android1`, then one digit in `3..=9`, then `-`, anywhere in the string.
pub fn is_android_13_or_newer(release: &str) -> bool {
    release
        .as_bytes()
        .windows(10)
        .any(|window| window.starts_with(b"android1") && (b'3'..=b'9').contains(&window[8]) && window[9] == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_list_accepts_real_payload() {
        let raw = r#"[
            {"id":"zygisk_lsposed","name":"LSPosed","version":"1.9","author":"LSPosed",
             "description":"hook","enabled":true,"update":false,"remove":false,
             "action":false,"web":false,"future_field":42}
        ]"#;
        let modules = parse_module_list(raw).unwrap();
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].id, "zygisk_lsposed");
        assert_eq!(modules[0].state(), crate::model::ModuleState::Enabled);
        assert_eq!(modules[0].extra.get("future_field"), Some(&serde_json::json!(42)));
    }

    #[test]
    fn module_list_blank_is_empty_and_garbage_is_error() {
        assert!(parse_module_list("   \n").unwrap().is_empty());
        assert!(parse_module_list("not json").is_err());
    }

    #[test]
    fn module_state_precedence() {
        let m = |enabled, update, remove| Module {
            id: "x".into(),
            enabled,
            update,
            remove,
            ..Module::default()
        };
        assert_eq!(m(true, false, false).state(), crate::model::ModuleState::Enabled);
        assert_eq!(m(false, false, false).state(), crate::model::ModuleState::Disabled);
        assert_eq!(m(true, true, false).state(), crate::model::ModuleState::UpdatePending);
        assert_eq!(m(true, true, true).state(), crate::model::ModuleState::RemovePending);
    }

    #[test]
    fn feature_config_reads_value_line() {
        let lines = vec!["Name: su_compat".to_owned(), "Value: 3".to_owned()];
        assert_eq!(parse_feature_config(&lines), Some(3));
        assert_eq!(parse_feature_config(&["Value: nope".to_owned()]), None);
        assert_eq!(parse_feature_config(&[]), None);
    }

    #[test]
    fn boot_config_parses_quoted_and_plain() {
        let lines = vec![
            "allow_shell=1".to_owned(),
            "spoof_release=\"android14-6.1\"".to_owned(),
            "spoof_version='1234'".to_owned(),
            "irrelevant=1".to_owned(),
        ];
        let config = parse_boot_config(&lines);
        assert!(config.allow_shell);
        assert_eq!(config.spoof_release, "android14-6.1");
        assert_eq!(config.spoof_version, "1234");
    }

    #[test]
    fn quoted_value_edge_cases() {
        assert_eq!(parse_quoted_value("\"\""), "");
        assert_eq!(parse_quoted_value("\""), "\"");
        assert_eq!(parse_quoted_value("  ' x '  "), " x ");
        assert_eq!(parse_quoted_value("plain"), "plain");
    }

    #[test]
    fn dynamic_manager_requires_positive_size_and_64_char_hash() {
        let hash = "a".repeat(64);
        let ok = format!(r#"{{"size":1234,"hash":"{hash}"}}"#);
        assert_eq!(
            parse_dynamic_manager(&ok),
            Some(DynamicManagerConfig { size: 1234, hash })
        );
        assert!(parse_dynamic_manager(r#"{"size":0,"hash":"aaa"}"#).is_none());
        assert!(parse_dynamic_manager("not json").is_none());
    }

    #[test]
    fn android_version_detection_matches_kotlin_regex() {
        assert!(is_android_13_or_newer("5.10.198-android13-8-g1234"));
        assert!(is_android_13_or_newer("android13-5.10"));
        assert!(!is_android_13_or_newer("5.10.101-android12-9"));
        assert!(!is_android_13_or_newer("6.1.0-android1x-"));
        assert!(!is_android_13_or_newer(""));
    }

    #[test]
    fn non_blank_trimmed_filters_and_trims() {
        let lines = vec!["  a  ".to_owned(), "".to_owned(), "   ".to_owned(), "b".to_owned()];
        assert_eq!(non_blank_trimmed(&lines), vec!["a", "b"]);
    }
}
