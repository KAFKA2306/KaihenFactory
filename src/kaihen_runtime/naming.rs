use super::fs_guard::sha256_hex;
use regex::Regex;
use std::sync::OnceLock;

pub const MAX_NAME_CHARS: usize = 80;
pub const HASH_CHARS: usize = 8;
const AVATAR_FALLBACK: &str = "Avatar";
const OUTFIT_FALLBACK: &str = "Outfit";
const RESERVED_WINDOWS_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn is_forbidden_char(ch: char) -> bool {
    matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control()
}

fn is_space_like(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\t' | '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{00A0}' | '\u{3000}'
    )
}

fn is_reserved_windows_name(value: &str) -> bool {
    RESERVED_WINDOWS_NAMES
        .iter()
        .any(|reserved| value.eq_ignore_ascii_case(reserved))
}

fn uuid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
        )
        .expect("uuid regex")
    })
}

pub fn sanitize_segment(raw: &str, fallback: &str) -> String {
    // Item 203: never leak internal random UUIDs into user-facing names.
    let text = uuid_re().replace_all(raw, "_");
    let mut out = String::new();
    for ch in text.chars() {
        let mapped = if is_forbidden_char(ch) || is_space_like(ch) {
            '_'
        } else {
            ch
        };
        if mapped == '_' {
            if !out.ends_with('_') {
                out.push('_');
            }
        } else {
            out.push(mapped);
        }
    }
    let cleaned = out.trim_matches(|c| c == '_' || c == '.').to_string();
    if cleaned.is_empty() {
        fallback.to_string()
    } else if is_reserved_windows_name(&cleaned) {
        format!("{cleaned}_")
    } else {
        cleaned
    }
}

pub fn char_count(value: &str) -> usize {
    value.chars().count()
}

pub fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn trim_trailing_separators(value: &str) -> String {
    value
        .trim_end_matches(|c| c == '_' || c == '.')
        .to_string()
}

pub fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())
        .chars()
        .take(HASH_CHARS)
        .collect()
}

pub fn systematic_name(avatar_name: &str, item_names: &[String]) -> String {
    let mut segments = Vec::with_capacity(item_names.len() + 1);
    segments.push(sanitize_segment(avatar_name, AVATAR_FALLBACK));
    for item in item_names {
        segments.push(sanitize_segment(item, OUTFIT_FALLBACK));
    }
    let joined = segments.join("_");
    if char_count(&joined) <= MAX_NAME_CHARS {
        return joined;
    }
    let prefix_len = MAX_NAME_CHARS - 1 - HASH_CHARS;
    let prefix = trim_trailing_separators(&truncate_chars(&joined, prefix_len));
    let prefix = if prefix.is_empty() {
        AVATAR_FALLBACK.to_string()
    } else {
        prefix
    };
    format!("{prefix}_{}", short_hash(&joined))
}

fn append_collision_suffix(base: &str, index: u64) -> String {
    let suffix = format!("_{index}");
    let suffix_len = char_count(&suffix);
    if char_count(base) + suffix_len <= MAX_NAME_CHARS {
        return format!("{base}{suffix}");
    }
    let keep = MAX_NAME_CHARS.saturating_sub(suffix_len);
    let prefix = trim_trailing_separators(&truncate_chars(base, keep));
    let prefix = if prefix.is_empty() {
        AVATAR_FALLBACK.to_string()
    } else {
        prefix
    };
    format!("{prefix}{suffix}")
}

pub fn disambiguate(base_name: &str, existing_names: &[String]) -> String {
    let existing: std::collections::BTreeSet<String> = existing_names
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    if !existing.contains(&base_name.to_lowercase()) {
        return base_name.to_string();
    }
    for index in 2u64.. {
        let candidate = append_collision_suffix(base_name, index);
        if !existing.contains(&candidate.to_lowercase()) {
            return candidate;
        }
    }
    unreachable!()
}

#[allow(dead_code)]
pub fn resolve_name(avatar_name: &str, item_names: &[String], existing_names: &[String]) -> String {
    let base = systematic_name(avatar_name, item_names);
    disambiguate(&base, existing_names)
}

#[allow(dead_code)]
pub fn is_valid_resolved_name(candidate: &str, base_name: &str) -> bool {
    if candidate == base_name {
        return true;
    }
    for index in 2u64..10_000 {
        if candidate == append_collision_suffix(base_name, index) {
            return true;
        }
    }
    false
}

pub fn prefab_path_for_output_name(output_name: &str) -> String {
    format!("Assets/KaihenFactory/Prefabs/{output_name}.prefab")
}

pub fn is_valid_prefab_path(path: &str) -> bool {
    let prefix = "Assets/KaihenFactory/Prefabs/";
    if !path.starts_with(prefix) || !path.ends_with(".prefab") || path.contains('\\') {
        return false;
    }
    let rest = &path[prefix.len()..];
    if rest.is_empty() || rest == ".prefab" {
        return false;
    }
    !rest
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
}

pub fn is_uuid_like(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if *b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// New-generation requests (display_name_schema >= 2) must carry explicit,
/// meaningful display names. Never accept a name that would silently become
/// the legacy "Avatar"/"Outfit" fallback (empty, whitespace-only, forbidden
/// punctuation only, or an internal UUID).
pub fn is_valid_display_segment(value: &str) -> bool {
    !value.trim().is_empty() && !sanitize_segment(value, "").is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn naming_is_deterministic_and_keeps_item_order() {
        let a = resolve_name("Aster", &items(&["Dress A", "Ribbon"]), &[]);
        let b = resolve_name("Aster", &items(&["Dress A", "Ribbon"]), &[]);
        assert_eq!(a, "Aster_Dress_A_Ribbon");
        assert_eq!(a, b);
        assert_ne!(
            resolve_name("Aster", &items(&["Dress A", "Ribbon"]), &[]),
            resolve_name("Aster", &items(&["Ribbon", "Dress A"]), &[])
        );
    }

    #[test]
    fn naming_sanitizes_forbidden_chars_and_preserves_japanese_and_emoji() {
        assert_eq!(
            sanitize_segment("A/B:C*D?E\"F<G>H|I\\J", "Avatar"),
            "A_B_C_D_E_F_G_H_I_J"
        );
        assert_eq!(sanitize_segment("  ", "Avatar"), "Avatar");
        assert_eq!(sanitize_segment("", "Outfit"), "Outfit");
        assert_eq!(sanitize_segment("星宮_ドレス🌸", "Avatar"), "星宮_ドレス🌸");
        assert_eq!(sanitize_segment("CON", "Avatar"), "CON_");
        assert_eq!(sanitize_segment(".._..", "Avatar"), "Avatar");
        assert_eq!(
            systematic_name("", &items(&["", "ドレス"])),
            "Avatar_Outfit_ドレス"
        );
    }

    #[test]
    fn naming_truncates_long_names_deterministically_and_readably() {
        let long_item = "とても長い衣装名".repeat(30);
        let name = resolve_name("アバター", &items(&[long_item.as_str()]), &[]);
        assert_eq!(char_count(&name), MAX_NAME_CHARS);
        assert!(name.starts_with("アバター_とても長い衣装名"));
        assert_eq!(name, resolve_name("アバター", &items(&[long_item.as_str()]), &[]));
        let changed = resolve_name("アバター", &items(&["別の長い衣装名"]), &[]);
        assert_ne!(name, changed);
        assert!(char_count(&changed) <= MAX_NAME_CHARS);
    }

    #[test]
    fn naming_disambiguates_deterministically_with_sequential_suffixes() {
        let existing = items(&["Aster_Dress", "Aster_Dress_2"]);
        assert_eq!(
            resolve_name("Aster", &items(&["Dress"]), &existing),
            "Aster_Dress_3"
        );
        // Case-insensitive collision check matches Windows/Unity path behavior.
        let existing = items(&["aster_dress"]);
        assert_eq!(
            resolve_name("Aster", &items(&["Dress"]), &existing),
            "Aster_Dress_2"
        );
        // A collision suffix still respects the maximum length.
        let long_item = "長".repeat(90);
        let base = systematic_name("アバター", &items(&[long_item.as_str()]));
        let resolved = disambiguate(&base, &items(&[base.as_str()]));
        assert_eq!(char_count(&resolved), MAX_NAME_CHARS);
        assert!(resolved.ends_with("_2"));
    }

    #[test]
    fn naming_output_never_exposes_uuid_and_validates_prefab_paths() {
        let uuid = "11111111-1111-4111-8111-111111111111";
        let name = resolve_name("Aster", &items(&["Dress A"]), &[]);
        assert!(!name.contains(uuid));
        assert_eq!(
            systematic_name(uuid, &items(&[uuid])),
            "Avatar_Outfit"
        );
        let dress = format!("Dress A {uuid}");
        assert_eq!(
            systematic_name(&format!("Aster {uuid}"), &items(&[dress.as_str()])),
            "Aster_Dress_A"
        );
        assert_eq!(
            prefab_path_for_output_name(&name),
            "Assets/KaihenFactory/Prefabs/Aster_Dress_A.prefab"
        );
        assert!(is_valid_prefab_path(&prefab_path_for_output_name(&name)));
        assert!(is_valid_prefab_path(
            "Assets/KaihenFactory/Prefabs/11111111-1111-4111-8111-111111111111.prefab"
        ));
        assert!(!is_valid_prefab_path("Assets/Other/Aster.prefab"));
        assert!(!is_valid_prefab_path("Assets/KaihenFactory/Prefabs/../Aster.prefab"));
        assert!(is_uuid_like(uuid));
        assert!(!is_uuid_like(&name));
    }

    #[test]
    fn resolved_name_validation_accepts_base_and_collision_suffixes() {
        let base = "Aster_Dress_A";
        assert!(is_valid_resolved_name(base, base));
        assert!(is_valid_resolved_name("Aster_Dress_A_2", base));
        assert!(is_valid_resolved_name("Aster_Dress_A_17", base));
        assert!(!is_valid_resolved_name("Aster_Dress_B", base));
        assert!(!is_valid_resolved_name("Aster_Dress_A_1", base));
        assert!(!is_valid_resolved_name("Aster_Dress_A_x", base));
    }
}
