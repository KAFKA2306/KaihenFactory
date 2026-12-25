use super::fs_guard::{
    hash_file_hex, no_links, read_json, safe_rel, save_json, sha1_hex, sha256_hex,
    validate_target_path, write_atomic,
};
use chrono::{DateTime, NaiveDate, Utc};
use regex::Regex;
use semver::Version;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use url::Url;
use xml::reader::{EventReader, XmlEvent};

pub const VRCATALOGUE_REV: &str = "11b210d032985195b43ada47d728df3c3d97a21c";
pub const VRCATALOGUE_FILES: [(&str, &str); 4] = [
    ("avatars.parquet", "29fe0ef356b337ce01d773a40a402b4a4cfca534066edb491c8f1af199911299"),
    ("categories.parquet", "4602f56bae0f8c22d218d9febd27c016d41c92001be5bf2417f7cf7f44743c11"),
    ("item_categories.parquet", "cec030f8073fcaaa59708e4f66b8b8d415572bb8139a7b8c56931f3060fa861e"),
    ("item_avatar_compatibility.parquet", "fff8b8855cae8f5d61891f3262f092db91af13b84f1e07c3b8b0f09ed8da041f"),
];

pub const MOCHIFITTER_REV: &str = "18a1a389398b122855059f692bd910cf55e652df";
pub const MOCHIFITTER_BLOB: &str = "22dc97c3af6918398e2f773687998b90a0a8a5e0";

const BOOTHITEMMANAGER_MANIFEST_URL: &str = "https://boothitemmanager.pages.dev/api/v1/manifest.json";
const BOOTHITEMMANAGER_HOST: &str = "boothitemmanager.pages.dev";
const BOOTHITEMMANAGER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) KaihenFactory/0.1";

#[derive(Clone, Debug)]
pub struct PublicInputs {
    pub dictionary: std::path::PathBuf,
    pub dictionary_error: Option<String>,
    pub compatibility_error: Option<String>,
    pub profile_error: Option<String>,
    pub free_catalog_error: Option<String>,
    pub knowledge_error: Option<String>,
    pub public_hashes: Vec<String>,
}

pub fn norm_char_key(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn fetch_bytes(url: &str, max_bytes: usize, timeout_secs: u64, headers: &[(&str, &str)]) -> Result<(Vec<u8>, Option<String>), String> {
    let mut req = ureq::get(url).timeout(Duration::from_secs(timeout_secs));
    for (k, v) in headers {
        req = req.set(k, v);
    }
    let resp = req.call().map_err(|e| format!("{e}"))?;
    let last_mod = resp.header("Last-Modified").map(str::to_owned);
    let mut buf = Vec::new();
    resp.into_reader()
        .take((max_bytes as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Read failed: {e}"))?;
    if buf.len() > max_bytes {
        return Err(format!("Payload exceeds {max_bytes} bytes: {url}"));
    }
    Ok((buf, last_mod))
}

pub fn public_dictionary(data: &Path) -> Result<(std::path::PathBuf, Option<String>, Option<String>), String> {
    let cache = safe_rel(data, "vrcatalogue")?;
    fs::create_dir_all(&cache).map_err(|e| e.to_string())?;

    let results: Vec<(&str, Option<String>)> = std::thread::scope(|s| {
        let handles: Vec<_> = VRCATALOGUE_FILES
            .iter()
            .map(|&(name, expected)| {
                let cache_ref = &cache;
                s.spawn(move || -> (&str, Option<String>) {
                    let res = (|| -> Result<(), String> {
                        let path = safe_rel(cache_ref, name)?;
                        if path.is_file() && hash_file_hex(&path).is_ok_and(|h| h == expected) {
                            return Ok(());
                        }
                        let url = format!(
                            "https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data/resolve/{VRCATALOGUE_REV}/data/{name}"
                        );
                        let (payload, _) = fetch_bytes(&url, 2_000_000, 4, &[("User-Agent", "KaihenFactory/0.1")])?;
                        if sha256_hex(&payload) != expected {
                            return Err(format!("Public dictionary checksum or size mismatch: {name}"));
                        }
                        write_atomic(&path, &payload)?;
                        Ok(())
                    })();
                    (name, res.err().map(|e| format!("{name}: {e}")))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or(("", Some("thread panicked".into())))).collect()
    });

    let err_map: HashMap<&str, Option<String>> = results.into_iter().collect();
    let error_for = |names: &[&str]| -> Option<String> {
        let msgs: Vec<String> = names
            .iter()
            .filter_map(|n| err_map.get(n).and_then(|o| o.clone()))
            .collect();
        if msgs.is_empty() {
            None
        } else {
            Some(msgs.join("; "))
        }
    };
    Ok((
        cache,
        error_for(&["avatars.parquet", "categories.parquet", "item_categories.parquet"]),
        error_for(&["avatars.parquet", "item_avatar_compatibility.parquet"]),
    ))
}

fn booth_id_from_url(value: &str) -> Option<String> {
    static PATH_RE: OnceLock<Regex> = OnceLock::new();
    let path_re = PATH_RE.get_or_init(|| Regex::new(r"^/(?:(?:ja|en)/)?items/([0-9]+)/?$").unwrap());
    let parsed = Url::parse(value.trim()).ok()?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?;
    if host != "booth.pm" && !host.ends_with(".booth.pm") {
        return None;
    }
    path_re.captures(parsed.path()).map(|c| c[1].to_owned())
}

fn external_https_url(value: &str) -> (Option<String>, Option<String>) {
    let cleaned = value.trim();
    if cleaned.is_empty() || cleaned.chars().any(char::is_whitespace) {
        return (None, None);
    }
    let Ok(parsed) = Url::parse(cleaned) else {
        return (None, None);
    };
    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return (None, None);
    };
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !host.contains('.')
    {
        return (None, None);
    }
    (Some(cleaned.to_owned()), Some(host))
}

pub fn mochifitter_rows(db_dir: &Path) -> Result<(Vec<Value>, Option<String>), String> {
    let path = safe_rel(db_dir, "mochifitter-profiles.json")?;
    let matches_blob = |raw: &[u8]| -> bool {
        let mut data = format!("blob {}\0", raw.len()).into_bytes();
        data.extend_from_slice(raw);
        sha1_hex(&data) == MOCHIFITTER_BLOB
    };
    let mut raw = if path.is_file() {
        fs::read(&path).unwrap_or_default()
    } else {
        Vec::new()
    };
    if !matches_blob(&raw) {
        let url = format!(
            "https://raw.githubusercontent.com/eringiriri/mochifitter_list/{MOCHIFITTER_REV}/data/profiles.json"
        );
        match fetch_bytes(&url, 8_000_000, 6, &[("User-Agent", "KaihenFactory/0.1")]) {
            Ok((fetched, _)) if matches_blob(&fetched) => {
                write_atomic(&path, &fetched)?;
                raw = fetched;
            }
            Ok(_) => {
                return Ok((
                    Vec::new(),
                    Some("Public MochiFitter directory content does not match its pinned revision".into()),
                ));
            }
            Err(e) => return Ok((Vec::new(), Some(e))),
        }
    }
    let doc: Value = serde_json::from_slice(&raw)
        .map_err(|e| format!("Invalid MochiFitter profiles JSON: {e}"))?;
    let profiles = doc
        .get("profiles")
        .and_then(Value::as_array)
        .ok_or("MochiFitter JSON missing profiles array")?;
    let mut rows = Vec::new();
    for profile in profiles {
        let Some(avatar_id) = profile.get("avatarNameUrl").and_then(Value::as_str).and_then(booth_id_from_url) else {
            continue;
        };
        let fwd = profile.get("forwardSupport").and_then(Value::as_bool) == Some(true);
        let rev = profile.get("reverseSupport").and_then(Value::as_bool) == Some(true);
        if !fwd && !rev {
            continue;
        }
        let raw_dl = profile.get("downloadLocation").and_then(Value::as_str).unwrap_or("");
        let (download_id, download_url, download_host, url_kind) =
            if let Some(dl_id) = booth_id_from_url(raw_dl) {
                (
                    Some(dl_id.clone()),
                    Some(format!("https://booth.pm/ja/items/{dl_id}")),
                    Some("booth.pm".to_owned()),
                    "booth",
                )
            } else {
                let (u, h) = external_https_url(raw_dl);
                let kind = if u.is_some() { "external" } else { "none" };
                (None, u, h, kind)
            };
        let avatar_name = profile.get("avatarName").and_then(Value::as_str).unwrap_or("");
        let pid = match &profile["id"] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => continue,
        };
        let price_zero = match &profile["price"] {
            Value::Number(n) => n.as_i64() == Some(0) || n.as_f64() == Some(0.0),
            Value::String(s) => s.trim() == "0",
            _ => false,
        };
        let pricing = profile.get("pricing").and_then(Value::as_str).unwrap_or("");
        let price = match &profile["price"] {
            Value::String(s) => s.trim().to_owned(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        rows.push(json!({
            "avatar_product_id": avatar_id,
            "avatar_name": avatar_name,
            "avatar_name_key": norm_char_key(avatar_name),
            "profile_id": pid,
            "profile_version": profile.get("profileVersion").and_then(Value::as_str).unwrap_or(""),
            "download_product_id": download_id,
            "download_url": download_url,
            "download_host": download_host,
            "url_kind": url_kind,
            "free": pricing == "無料" && price_zero,
            "pricing": pricing,
            "price": price,
            "official": profile.get("official").and_then(Value::as_bool) == Some(true),
            "forward": fwd,
            "reverse": rev,
            "source": format!("https://github.com/eringiriri/mochifitter_list/blob/{MOCHIFITTER_REV}/data/profiles.json"),
        }));
    }
    Ok((rows, None))
}

fn normalize_free_item(item: &Value) -> Option<Value> {
    let obj = item.as_object()?;
    if obj.get("price")?.as_i64() != Some(0) {
        return None;
    }
    let category = obj.get("category").and_then(Value::as_str)?.trim().to_ascii_uppercase();
    let role = match category.as_str() {
        "AVATAR" => "avatar",
        "OUTFIT" => "clothing",
        "HAIRSTYLE" => "hair",
        "ACCESSORY" => "accessory",
        "GIMMICK_TOOL" => "tool",
        _ => return None,
    };
    let pid = match obj.get("id") {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return None,
    };
    if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let title = obj.get("title").and_then(Value::as_str)?.trim().to_owned();
    if title.is_empty() {
        return None;
    }
    let avail = obj.get("availability").and_then(Value::as_str).unwrap_or("");
    if avail.ends_with("OutOfStock") || avail.ends_with("Discontinued") {
        return None;
    }
    let raw_url = obj.get("booth_url").and_then(Value::as_str).unwrap_or("").trim();
    let booth_url = if raw_url.starts_with("https://booth.pm/") || raw_url.starts_with("http://booth.pm/") {
        raw_url.to_owned()
    } else {
        format!("https://booth.pm/ja/items/{pid}")
    };
    let compat: Vec<String> = obj
        .get("compatible_avatars")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let tags: Vec<String> = obj
        .get("tags")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(10)
                .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let likes = obj.get("like_count").and_then(Value::as_i64).unwrap_or(0).max(0);
    Some(json!({
        "product_id": pid,
        "title": title,
        "category": category,
        "selection_role": role,
        "price": 0,
        "like_count": likes,
        "compatible_avatars": compat,
        "tags": tags,
        "quest_compatible": obj.get("quest_compatible").and_then(Value::as_bool).unwrap_or(false),
        "author": obj.get("author").and_then(Value::as_str).unwrap_or("").trim(),
        "thumbnail_url": obj.get("thumbnail").and_then(Value::as_str).unwrap_or("").trim(),
        "booth_url": booth_url,
    }))
}

pub fn boothitemmanager_free_rows(db_dir: &Path) -> Result<(Vec<Value>, Option<String>), String> {
    let cache_dir = safe_rel(db_dir, "boothitemmanager")?;
    let shards_dir = safe_rel(&cache_dir, "shards")?;
    let manifest_cache = safe_rel(&cache_dir, "manifest.json")?;
    if !no_links(&cache_dir) || !no_links(&shards_dir) {
        return Err("Unsafe boothitemmanager cache directory".into());
    }

    let fetch_bm_json = |url: &str, max_bytes: usize| -> Result<Vec<u8>, String> {
        let parsed = Url::parse(url).map_err(|e| e.to_string())?;
        if parsed.scheme() != "https" || parsed.host_str() != Some(BOOTHITEMMANAGER_HOST) {
            return Err(format!("Disallowed boothitemmanager URL: {url}"));
        }
        let (bytes, _) = fetch_bytes(
            url,
            max_bytes,
            8,
            &[
                ("User-Agent", BOOTHITEMMANAGER_USER_AGENT),
                ("Accept", "application/json"),
            ],
        )?;
        Ok(bytes)
    };

    let mut manifest_err: Option<String> = None;
    let manifest: Value = match fetch_bm_json(BOOTHITEMMANAGER_MANIFEST_URL, 1_000_000).and_then(|raw| {
        let parsed: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        if parsed.get("schema_version").and_then(Value::as_u64) != Some(1)
            || !parsed.get("source_shards").is_some_and(Value::is_array)
        {
            return Err("Unexpected boothitemmanager manifest schema".into());
        }
        fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;
        write_atomic(&manifest_cache, &raw)?;
        Ok(parsed)
    }) {
        Ok(m) => m,
        Err(e) => {
            manifest_err = Some(e.clone());
            let cached = if manifest_cache.is_file() {
                read_json(&manifest_cache)
                    .ok()
                    .filter(|c| c.get("source_shards").is_some_and(Value::is_array))
            } else {
                None
            };
            match cached {
                Some(m) => m,
                None => return Ok((Vec::new(), Some(e))),
            }
        }
    };

    fs::create_dir_all(&shards_dir).map_err(|e| e.to_string())?;
    let source_shards = manifest["source_shards"].as_array().cloned().unwrap_or_default();
    let valid_parts: HashSet<i64> = source_shards
        .iter()
        .filter_map(|s| s.get("part").and_then(Value::as_i64))
        .collect();

    static HEX64_RE: OnceLock<Regex> = OnceLock::new();
    let hex64_re = HEX64_RE.get_or_init(|| Regex::new(r"^[0-9a-f]{64}$").unwrap());
    let base_url = Url::parse(BOOTHITEMMANAGER_MANIFEST_URL).map_err(|e| e.to_string())?;

    let results: Vec<(Vec<Value>, Option<String>)> = std::thread::scope(|s| {
        let handles: Vec<_> = source_shards
            .iter()
            .map(|shard| {
                let shards_dir_ref = &shards_dir;
                let base_url_ref = &base_url;
                let manifest_err_ref = &manifest_err;
                s.spawn(move || -> (Vec<Value>, Option<String>) {
                    let Some(part) = shard.get("part").and_then(Value::as_i64).filter(|&p| p >= 1) else {
                        return (Vec::new(), Some("invalid shard descriptor".into()));
                    };
                    let sha = shard
                        .get("sha256")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !hex64_re.is_match(&sha) {
                        return (Vec::new(), Some("invalid shard descriptor".into()));
                    }
                    let rel = shard
                        .get("url")
                        .or_else(|| shard.get("path"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let Ok(shard_file) = safe_rel(shards_dir_ref, &format!("part{part}.free.json")) else {
                        return (Vec::new(), Some("unsafe shard path".into()));
                    };

                    let mut cached_items: Option<Vec<Value>> = None;
                    if shard_file.is_file() {
                        if let Ok(cached) = read_json(&shard_file) {
                            if let Some(items) = cached.get("items").and_then(Value::as_array) {
                                let cloned = items.clone();
                                if cached.get("sha256").and_then(Value::as_str) == Some(sha.as_str()) {
                                    return (cloned, None);
                                }
                                cached_items = Some(cloned);
                            }
                        }
                    }
                    if manifest_err_ref.is_some() {
                        if let Some(items) = cached_items {
                            return (items, None);
                        }
                        return (Vec::new(), Some(format!("part{part} uncached offline")));
                    }
                    let Ok(shard_url) = base_url_ref.join(rel) else {
                        return (Vec::new(), Some(format!("part{part}: invalid url")));
                    };
                    match fetch_bm_json(shard_url.as_str(), 20_000_000).and_then(|payload| {
                        if sha256_hex(&payload) != sha {
                            return Err(format!("sha256 mismatch for part{part}"));
                        }
                        let entries: Vec<Value> = serde_json::from_slice(&payload).map_err(|e| e.to_string())?;
                        let filtered: Vec<Value> = entries.iter().filter_map(normalize_free_item).collect();
                        save_json(&shard_file, &json!({ "sha256": sha, "items": filtered }))?;
                        Ok(filtered)
                    }) {
                        Ok(filtered) => (filtered, None),
                        Err(e) => {
                            if let Some(items) = cached_items {
                                (items, Some(format!("part{part} cache fallback: {e}")))
                            } else {
                                (Vec::new(), Some(format!("part{part}: {e}")))
                            }
                        }
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or((Vec::new(), Some("shard panic".into())))).collect()
    });

    let mut dedup: BTreeMap<String, Value> = BTreeMap::new();
    let mut shard_errors = Vec::new();
    for (items, err) in results {
        if let Some(e) = err {
            shard_errors.push(e);
        }
        for item in items {
            if let Some(pid) = item["product_id"].as_str() {
                dedup.entry(pid.to_owned()).or_insert(item);
            }
        }
    }

    static PART_FILE_RE: OnceLock<Regex> = OnceLock::new();
    let part_re = PART_FILE_RE.get_or_init(|| Regex::new(r"^part([0-9]+)\.free\.json$").unwrap());
    if let Ok(entries) = fs::read_dir(&shards_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if let Some(cap) = part_re.captures(&fname) {
                if let Ok(pnum) = cap[1].parse::<i64>() {
                    if !valid_parts.contains(&pnum) {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }
    }

    let rows: Vec<Value> = dedup.into_values().collect();
    let err_msg = match (manifest_err, shard_errors.is_empty()) {
        (Some(me), false) => Some(format!(
            "キャッシュを使用中（取得失敗: {me}; {}）",
            shard_errors.iter().take(2).cloned().collect::<Vec<_>>().join(", ")
        )),
        (Some(me), true) => Some(format!("キャッシュを使用中（取得失敗: {me}）")),
        (None, false) => Some(shard_errors.iter().take(3).cloned().collect::<Vec<_>>().join("; ")),
        (None, true) => None,
    };
    Ok((rows, err_msg))
}

struct ToolSourceSpec {
    tool_name: &'static str,
    display_name: &'static str,
    vpm_url: &'static str,
    release_repo: Option<&'static str>,
    source_url: &'static str,
}

const PUBLIC_KNOWLEDGE_TOOL_SOURCES: [ToolSourceSpec; 9] = [
    ToolSourceSpec {
        tool_name: "com.vrchat.avatars",
        display_name: "VRChat SDK - Avatars",
        vpm_url: "https://packages.vrchat.com/official?format=vpm",
        release_repo: None,
        source_url: "https://creators.vrchat.com/releases/",
    },
    ToolSourceSpec {
        tool_name: "nadena.dev.modular-avatar",
        display_name: "Modular Avatar",
        vpm_url: "https://vpm.nadena.dev/vpm.json",
        release_repo: Some("bdunderscore/modular-avatar"),
        source_url: "https://github.com/bdunderscore/modular-avatar/releases",
    },
    ToolSourceSpec {
        tool_name: "nadena.dev.ndmf",
        display_name: "Non-Destructive Modular Framework (NDMF)",
        vpm_url: "https://vpm.nadena.dev/vpm.json",
        release_repo: Some("bdunderscore/ndmf"),
        source_url: "https://github.com/bdunderscore/ndmf/releases",
    },
    ToolSourceSpec {
        tool_name: "com.anatawa12.avatar-optimizer",
        display_name: "AAO: Avatar Optimizer",
        vpm_url: "https://vpm.anatawa12.com/vpm.json",
        release_repo: Some("anatawa12/AvatarOptimizer"),
        source_url: "https://github.com/anatawa12/AvatarOptimizer/releases",
    },
    ToolSourceSpec {
        tool_name: "com.anatawa12.continuous-avatar-uploader",
        display_name: "Continuous Avatar Uploader",
        vpm_url: "https://vpm.anatawa12.com/vpm.json",
        release_repo: Some("anatawa12/ContinuousAvatarUploader"),
        source_url: "https://github.com/anatawa12/ContinuousAvatarUploader/releases",
    },
    ToolSourceSpec {
        tool_name: "jp.lilxyzw.liltoon",
        display_name: "lilToon",
        vpm_url: "https://lilxyzw.github.io/vpm-repos/vpm.json",
        release_repo: Some("lilxyzw/lilToon"),
        source_url: "https://github.com/lilxyzw/lilToon/releases",
    },
    ToolSourceSpec {
        tool_name: "com.github.kurotu.vrc-quest-tools",
        display_name: "VRCQuestTools",
        vpm_url: "https://kurotu.github.io/vpm-repos/vpm.json",
        release_repo: Some("kurotu/VRCQuestTools"),
        source_url: "https://github.com/kurotu/VRCQuestTools/releases",
    },
    ToolSourceSpec {
        tool_name: "jp.suzuryg.face-emo",
        display_name: "FaceEmo",
        vpm_url: "https://suzuryg.github.io/vpm-repos/vpm.json",
        release_repo: Some("suzuryg/face-emo"),
        source_url: "https://github.com/suzuryg/face-emo/releases",
    },
    ToolSourceSpec {
        tool_name: "net.narazaka.vrchat.floor-adjuster",
        display_name: "FloorAdjuster",
        vpm_url: "https://vpm.narazaka.net/index.json",
        release_repo: Some("narazaka/FloorAdjuster"),
        source_url: "https://github.com/narazaka/FloorAdjuster/releases",
    },
];

fn public_knowledge_doc_sources() -> Vec<Value> {
    vec![
        json!({
            "entry_id": "vrc_creator_docs_upload_gate",
            "source_url": "https://creators.vrchat.com/avatars/creating-your-first-avatar/",
            "source_title": "VRChat Creator Docs: Creating Your First Avatar",
            "tool_name": "com.vrchat.avatars",
            "tool_version": "3.x",
            "symptom": "VRChat SDKでのUpload制限・Not yet allowed・Unityライセンス未認証",
            "apply_condition": "VRChat Creator資格やUnityライセンス不足でSDK Build/Uploadが進まない場合",
            "remedy_candidates": [
                "VRChat公式アカウント側のTrust Rank/Avatar Upload権限（Creator Status）とSDKログイン状態を確認する。",
                "Unity Hubで有効なUnityライセンスが認証済みか確認する（代理認証・回避は不可）。"
            ],
            "error_codes": ["unity_license_inactive", "avatar_upload_permission", "upload_not_allowed"],
            "keywords": ["not yet allowed", "creator status", "license is not active", "no valid unity editor license", "avatar upload"],
            "stage": null,
            "evidence_type": "official_documentation"
        }),
        json!({
            "entry_id": "cau_v0_3_12_resume_and_errors",
            "source_url": "https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/README.ja.md",
            "source_title": "Continuous Avatar Uploader README (v0.3.12)",
            "tool_name": "com.anatawa12.continuous-avatar-uploader",
            "tool_version": "0.3.12",
            "symptom": "CAU連続アップロード前の検証失敗・Upload対象確認・Script欠損によるビルド失敗",
            "apply_condition": "CAU 0.3.12 を用いてPrefab生成後のBuild・Upload・再開判断を行う場合",
            "remedy_candidates": [
                "Missing Script / VPMパッケージ欠損時は依存解決または対象Component確認後に再生成する（空代替で続行しない）。",
                "既存アップロード済みBlueprint IDやプラットフォーム差分がある設定は自動一括選択に含めず、CAU Inspectorで本人が目視確認する。"
            ],
            "error_codes": ["missing_script_dependency_guids", "unity_batchmode_failed", "vpm_dependency_error", "upload_review_required"],
            "keywords": ["continuous avatar uploader", "cau", "uploadsetting", "blueprint id", "missing script"],
            "stage": "Unity Batchmode",
            "evidence_type": "official_documentation"
        }),
        json!({
            "entry_id": "unity_2022_prefab_dependency_and_meta",
            "source_url": "https://docs.unity3d.com/2022.3/Documentation/Manual/PrefabVariants.html",
            "source_title": "Unity 2022.3 Manual: Prefab Variants & AssetDependencies",
            "tool_name": "Unity",
            "tool_version": "2022.3",
            "symptom": "Prefab/Material/Texture等のGUID参照欠損・GUIDパス衝突・Importer不一致",
            "apply_condition": "分割されたunitypackage群の取り込み前後またはPrefab参照閉包検査で欠損・衝突を検知した場合",
            "remedy_candidates": [
                "同一商品の同梱Materialパッケージや別バージョンアーカイブ（Split package）が不足していないか確認して同一セットに揃える。",
                "GUIDパス衝突・既存アセット不一致時は上書きせず、既存アセット側との版差異・メタ情報一致を確認する。"
            ],
            "error_codes": ["missing_dependency_guids", "missing_non_script_dependency_guids", "guid_path_collision", "conflicting_dependency_candidates", "existing_importer_mismatch"],
            "keywords": ["missing dependency guid", "guid already exists at a different path", "importer mismatch", "conflicting dependency"],
            "stage": null,
            "evidence_type": "official_documentation"
        }),
        json!({
            "entry_id": "unity_2022_editor_lock_and_save",
            "source_url": "https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AssetDatabase.html",
            "source_title": "Unity 2022.3 ScriptReference: AssetDatabase & Batchmode Lock",
            "tool_name": "Unity",
            "tool_version": "2022.3",
            "symptom": "Unity Editor起動中ロック衝突・AssetDatabase未保存依存",
            "apply_condition": "Batchmode実行時にプロジェクトロックまたは保存直後の依存検査で停止・警告した場合",
            "remedy_candidates": [
                "対話型Unity Editorウィンドウを完全に閉じてTemp/UnityLockfile解放を確認してからBatchmodeを実行する。",
                "アセット変更後はAssetDatabase.SaveAssets()の完了を確認してから依存解決・参照収集を行う。"
            ],
            "error_codes": ["unity_editor_open", "unsaved_dependency"],
            "keywords": ["close unity editor", "unitylockfile", "unsaved dependency"],
            "stage": null,
            "evidence_type": "official_documentation"
        }),
        json!({
            "entry_id": "liltoon_material_migration_guard",
            "source_url": "https://github.com/lilxyzw/lilToon",
            "source_title": "lilToon Official Repository (Material Shader Version Migration)",
            "tool_name": "jp.lilxyzw.liltoon",
            "tool_version": "2.x",
            "symptom": "チェックポイント復元停止・既存Materialの内容差異（checkpoint_user_modified / existing_asset_content_conflict）",
            "apply_condition": "旧版lilToon仕様で配布された.matをUnity 2022.3 + 最新lilToonで読み込んだ直後に内容変化を検知した場合",
            "remedy_candidates": [
                "Unityによるシェーダー版マイグレーション（_lilToonVersion等）か人手編集かを配布元パッケージのハッシュ・変更差分で確認する。",
                "意図したローカル改変・確認前の自動マイグレーション済み資産は上書き復元せず保護停止のまま扱う。"
            ],
            "error_codes": ["checkpoint_user_modified", "existing_asset_content_conflict"],
            "keywords": ["checkpoint_user_modified", "existing asset content conflict", "liltoon", ".mat"],
            "stage": null,
            "evidence_type": "official_documentation"
        }),
        json!({
            "entry_id": "mochifitter_split_profile_requirements",
            "source_url": format!("https://github.com/eringiriri/mochifitter_list/blob/{MOCHIFITTER_REV}/data/profiles.json"),
            "source_title": "MochiFitter Public Profiles Directory",
            "tool_name": "MochiFitter",
            "tool_version": null,
            "symptom": "MochiFitter非対応衣装変換のプロファイル不足・変形データ（avatar_data / npz）欠落",
            "apply_condition": "ソースキャラ→Template→ターゲットキャラ変換で変換定義JSONまたは変形データパッケージが不足する場合",
            "remedy_candidates": [
                "選択したprofile_idに対応するconfig_*.jsonだけでなく、同梱または分割パッケージ（MainDate等）内のavatar_data_*.jsonとposediff/.npz一式を導入する。",
                "無料・有償・公式/有志の区別と所有状態を確認し、未所持プロファイルは自動購入・偽装しない。"
            ],
            "error_codes": ["mochifitter_profile_missing", "mochifitter_conversion_failed"],
            "keywords": ["mochifitter", "avatar_data", "posediff", "outfitretargetingsystem"],
            "stage": null,
            "evidence_type": "community_directory"
        }),
        json!({
            "entry_id": "vrcquesttools_mobile_build_prereqs",
            "source_url": "https://github.com/kurotu/VRCQuestTools",
            "source_title": "VRCQuestTools Official Repository (Android / iOS Platform Requirements)",
            "tool_name": "com.github.kurotu.vrc-quest-tools",
            "tool_version": "3.x",
            "symptom": "Quest (Android) / iOS プラットフォーム向けビルド・モジュール不足",
            "apply_condition": "Windows以外の対象プラットフォームを選択した際にUnity EditorにAndroid/iOS Build Supportが未導入の場合",
            "remedy_candidates": [
                "Unity Hub（管理者UAC確認を伴う通常操作）で該当UnityバージョンのAndroid Build Support / iOS Build Supportモジュールを導入する。",
                "Quest/iOS導入完了まではWindows対象のみで改変・Upload確認を進める。"
            ],
            "error_codes": ["missing_platform_support", "unsupported_platform"],
            "keywords": ["android", "quest", "ios", "build support", "vrcquesttools"],
            "stage": null,
            "evidence_type": "official_documentation"
        }),
    ]
}

fn http_dt_iso(value: Option<&str>) -> Option<String> {
    let text = value?.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(text) {
        return Some(dt.with_timezone(&Utc).format("%Y-%m-%dT%H:%M:%SZ").to_string());
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(text) {
        return Some(dt.with_timezone(&Utc).format("%Y-%m-%dT%H:%M:%SZ").to_string());
    }
    if text.len() >= 10 && NaiveDate::parse_from_str(&text[..10], "%Y-%m-%d").is_ok() {
        return Some(text.to_owned());
    }
    None
}

fn parse_semver(ver: Option<&str>) -> Option<Version> {
    let s = ver?.trim().trim_start_matches('=').trim_start_matches(['v', 'V']);
    Version::parse(s).ok()
}

fn parse_first_atom_entry(atom_bytes: &[u8]) -> Option<(Option<String>, Option<String>, Option<String>, String)> {
    let parser = EventReader::new(atom_bytes);
    let mut in_entry = false;
    let mut current_tag: Option<String> = None;
    let mut title = String::new();
    let mut updated = String::new();
    let mut link_href: Option<String> = None;
    let mut content = String::new();

    for ev in parser {
        match ev {
            Ok(XmlEvent::StartElement { name, attributes, .. }) => {
                let lname = name.local_name.as_str();
                if lname == "entry" && !in_entry {
                    in_entry = true;
                } else if in_entry {
                    if lname == "link" && link_href.is_none() {
                        if let Some(attr) = attributes.iter().find(|a| a.name.local_name == "href") {
                            let href = attr.value.trim();
                            if !href.is_empty() {
                                link_href = Some(href.to_owned());
                            }
                        }
                    }
                    current_tag = Some(lname.to_owned());
                }
            }
            Ok(XmlEvent::Characters(text)) | Ok(XmlEvent::CData(text)) => {
                if in_entry {
                    match current_tag.as_deref() {
                        Some("title") => title.push_str(&text),
                        Some("updated") => updated.push_str(&text),
                        Some("content") => content.push_str(&text),
                        _ => {}
                    }
                }
            }
            Ok(XmlEvent::EndElement { name }) => {
                if in_entry && name.local_name == "entry" {
                    let tag = title.trim().trim_start_matches(['v', 'V']);
                    let gh_tag = (!tag.is_empty()).then(|| tag.to_owned());
                    let gh_pub = http_dt_iso(Some(updated.trim()));
                    static TAG_STRIP_RE: OnceLock<Regex> = OnceLock::new();
                    let strip_re = TAG_STRIP_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
                    let cleaned = strip_re.replace_all(&content, " ");
                    let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
                    let snippet: String = collapsed.chars().take(220).collect();
                    return Some((gh_tag, gh_pub, link_href, snippet));
                }
                current_tag = None;
            }
            Err(_) => return None,
            _ => {}
        }
    }
    None
}

fn normalize_knowledge_entry(raw: &Value) -> Option<Value> {
    let obj = raw.as_object()?;
    let source_url = obj
        .get("source_url")
        .or_else(|| obj.get("url"))
        .and_then(Value::as_str)?
        .trim();
    if !(source_url.starts_with("https://") || source_url.starts_with("http://")) {
        return None;
    }
    let kind_raw = obj
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("remedy")
        .trim()
        .to_ascii_lowercase();
    let kind = match kind_raw.as_str() {
        "remedy" | "product_compatibility" | "tool_release" => kind_raw,
        _ => "remedy".to_owned(),
    };
    let published_at = http_dt_iso(obj.get("published_at").and_then(Value::as_str));
    let updated_at = http_dt_iso(obj.get("updated_at").and_then(Value::as_str)).or_else(|| published_at.clone());
    let tool_name = obj
        .get("tool_name")
        .or_else(|| obj.get("tool"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let tool_version = obj
        .get("tool_version")
        .or_else(|| obj.get("version"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let symptom = obj
        .get("symptom")
        .or_else(|| obj.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_owned();
    let apply_condition = obj
        .get("apply_condition")
        .or_else(|| obj.get("condition"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let remedies: Vec<String> = match obj.get("remedy_candidates") {
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() { Vec::new() } else { vec![t.to_owned()] }
        }
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned))
            .collect(),
        _ => {
            let single = obj
                .get("remedy")
                .or_else(|| obj.get("next_action"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            single.into_iter().map(str::to_owned).collect()
        }
    };
    let error_codes: Vec<String> = obj
        .get("error_codes")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)).collect())
        .unwrap_or_default();
    let keywords: Vec<String> = obj
        .get("keywords")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)).collect())
        .unwrap_or_default();
    let stage = obj
        .get("stage")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let evidence_type = obj
        .get("evidence_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("public_knowledge_note")
        .to_owned();
    let outfit_pid = obj
        .get("outfit_product_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let avatar_pid = obj
        .get("avatar_product_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let sig_obj = json!({
        "kind": kind,
        "tool_name": tool_name,
        "tool_version": tool_version,
        "symptom": symptom,
        "apply_condition": apply_condition,
        "remedy_candidates": remedies,
        "error_codes": error_codes,
        "outfit_product_id": outfit_pid,
        "avatar_product_id": avatar_pid,
        "evidence_type": evidence_type,
        "updated_at": updated_at,
    });
    let content_hash = sha256_hex(&serde_json::to_vec(&sig_obj).ok()?);
    let entry_id = obj
        .get("entry_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| sha256_hex(format!("{source_url}::{content_hash}").as_bytes())[..16].to_owned());

    Some(json!({
        "entry_id": entry_id,
        "kind": kind,
        "source_url": source_url,
        "source_title": obj.get("source_title").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(source_url),
        "published_at": published_at,
        "updated_at": updated_at,
        "tool_name": tool_name,
        "tool_version": tool_version,
        "installed_version": obj.get("installed_version").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()),
        "update_available": obj.get("update_available").and_then(Value::as_bool).unwrap_or(false),
        "symptom": symptom,
        "apply_condition": apply_condition,
        "remedy_candidates": remedies,
        "error_codes": error_codes,
        "keywords": keywords,
        "stage": stage,
        "evidence_type": evidence_type,
        "outfit_product_id": outfit_pid,
        "avatar_product_id": avatar_pid,
        "content_hash": content_hash,
    }))
}

pub fn public_knowledge_rows(unity: &Path, _db_dir: &Path) -> Result<(Vec<Value>, Option<String>), String> {
    let knowledge_dir = safe_rel(unity, ".kaihenfactory/knowledge")?;
    let cache_path = safe_rel(&knowledge_dir, "_public_fetch_cache.json")?;
    let manifest_path = safe_rel(unity, "Packages/vpm-manifest.json")?;

    let mut installed_versions: HashMap<String, String> = HashMap::new();
    if manifest_path.is_file() {
        if let Ok(vpm) = read_json(&manifest_path) {
            for section in ["locked", "dependencies"] {
                if let Some(sec) = vpm.get(section).and_then(Value::as_object) {
                    for (pkg_id, meta) in sec {
                        if !installed_versions.contains_key(pkg_id) {
                            if let Some(ver) = meta.get("version").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                                installed_versions.insert(pkg_id.clone(), ver.to_owned());
                            }
                        }
                    }
                }
            }
        }
    }

    let mut previous_cache: HashMap<String, Value> = HashMap::new();
    if cache_path.is_file() {
        if let Ok(loaded) = read_json(&cache_path) {
            if let Some(entries) = loaded.get("entries").and_then(Value::as_array) {
                for entry in entries {
                    if let Some(eid) = entry.get("entry_id").and_then(Value::as_str) {
                        previous_cache.insert(eid.to_owned(), entry.clone());
                    }
                }
            }
        }
    }

    let doc_sources = public_knowledge_doc_sources();
    let (tool_results, doc_results) = std::thread::scope(|s| {
        let tool_handles: Vec<_> = PUBLIC_KNOWLEDGE_TOOL_SOURCES
            .iter()
            .map(|spec| {
                s.spawn(move || -> (Option<Value>, Option<String>) {
                    let mut errs = Vec::new();
                    let mut vpm_latest: Option<String> = None;
                    let mut vpm_changelog: Option<String> = None;
                    let mut vpm_last_mod: Option<String> = None;
                    match fetch_bytes(
                        spec.vpm_url,
                        6_000_000,
                        8,
                        &[("User-Agent", "KaihenFactory/0.1"), ("Accept", "application/json")],
                    ) {
                        Ok((raw, lm)) => {
                            vpm_last_mod = lm;
                            let stripped = String::from_utf8_lossy(&raw);
                            let s_clean = stripped.strip_prefix('\u{feff}').unwrap_or(&stripped);
                            if let Ok(vpm_data) = serde_json::from_str::<Value>(s_clean) {
                                if let Some(versions) = vpm_data
                                    .pointer(&format!("/packages/{}/versions", spec.tool_name))
                                    .and_then(Value::as_object)
                                {
                                    let mut all_cands: Vec<(Version, &String)> = versions
                                        .keys()
                                        .filter_map(|k| parse_semver(Some(k)).map(|v| (v, k)))
                                        .collect();
                                    let stable: Vec<(Version, &String)> = all_cands
                                        .iter()
                                        .filter(|(v, _)| v.pre.is_empty())
                                        .cloned()
                                        .collect();
                                    let pool = if stable.is_empty() { &mut all_cands } else { &mut { stable } };
                                    if let Some((_, best_txt)) = pool.iter().max_by(|a, b| a.0.cmp(&b.0)) {
                                        vpm_latest = Some((*best_txt).clone());
                                        vpm_changelog = versions[*best_txt]
                                            .get("changelogUrl")
                                            .and_then(Value::as_str)
                                            .map(str::to_owned);
                                    }
                                }
                            } else {
                                errs.push(format!("{}: invalid json", spec.vpm_url));
                            }
                        }
                        Err(e) => errs.push(format!("{}: {e}", spec.vpm_url)),
                    }

                    let mut gh_tag: Option<String> = None;
                    let mut gh_published = http_dt_iso(vpm_last_mod.as_deref());
                    let mut gh_url = vpm_changelog
                        .clone()
                        .unwrap_or_else(|| spec.source_url.to_owned());
                    let mut gh_body = String::new();
                    if let Some(repo) = spec.release_repo {
                        let atom_url = format!("https://github.com/{repo}/releases.atom");
                        match fetch_bytes(
                            &atom_url,
                            1_000_000,
                            8,
                            &[("User-Agent", "KaihenFactory/0.1"), ("Accept", "application/atom+xml")],
                        ) {
                            Ok((atom_raw, _)) => {
                                if let Some((tag, pub_dt, link, snippet)) = parse_first_atom_entry(&atom_raw) {
                                    gh_tag = tag;
                                    if pub_dt.is_some() {
                                        gh_published = pub_dt;
                                    }
                                    if let Some(l) = link {
                                        gh_url = l;
                                    }
                                    gh_body = snippet;
                                }
                            }
                            Err(e) => errs.push(format!("{atom_url}: {e}")),
                        }
                    }

                    let Some(latest_ver) = vpm_latest.or(gh_tag) else {
                        let msg = if errs.is_empty() {
                            format!("{}: version unavailable", spec.tool_name)
                        } else {
                            errs.join("; ")
                        };
                        return (None, Some(msg));
                    };
                    let mut remedies = vec![format!(
                        "変更点を確認して手動でVPM更新を判断（自動更新しません）: {gh_url}"
                    )];
                    if let Some(cl) = vpm_changelog {
                        if cl != gh_url {
                            remedies.push(format!("Changelog: {cl}"));
                        }
                    }
                    if !gh_body.is_empty() {
                        remedies.push(format!("公式Release抜粋: {gh_body}"));
                    }
                    let item = json!({
                        "entry_id": format!("tool::{}::{latest_ver}", spec.tool_name),
                        "kind": "tool_release",
                        "source_url": gh_url,
                        "source_title": format!("{} {latest_ver}", spec.display_name),
                        "published_at": gh_published,
                        "updated_at": gh_published,
                        "tool_name": spec.tool_name,
                        "tool_version": latest_ver,
                        "symptom": format!("{} 公開版 {latest_ver}（手動依存確認用・自動更新なし）", spec.display_name),
                        "apply_condition": format!("Packages/vpm-manifest.json に {} が含まれる場合（依存更新は手動判断）", spec.tool_name),
                        "remedy_candidates": remedies,
                        "error_codes": [],
                        "keywords": [spec.tool_name, spec.display_name.to_lowercase()],
                        "stage": null,
                        "evidence_type": "official_release_note",
                    });
                    let partial_err = if errs.is_empty() { None } else { Some(errs.join("; ")) };
                    (Some(item), partial_err)
                })
            })
            .collect();

        let doc_handles: Vec<_> = doc_sources
            .iter()
            .map(|doc| {
                s.spawn(move || -> (Option<Value>, Option<String>) {
                    let url = doc["source_url"].as_str().unwrap_or("");
                    match fetch_bytes(url, 4096, 6, &[("User-Agent", "KaihenFactory/0.1")]) {
                        Ok((_, lm)) => {
                            let mut d = doc.clone();
                            let iso = http_dt_iso(lm.as_deref());
                            d["published_at"] = json!(iso);
                            d["updated_at"] = json!(iso);
                            (Some(d), None)
                        }
                        Err(e) => (None, Some(format!("{url}: {e}"))),
                    }
                })
            })
            .collect();

        let tr: Vec<_> = tool_handles
            .into_iter()
            .map(|h| h.join().unwrap_or((None, Some("tool fetch panic".into()))))
            .collect();
        let dr: Vec<_> = doc_handles
            .into_iter()
            .map(|h| h.join().unwrap_or((None, Some("doc fetch panic".into()))))
            .collect();
        (tr, dr)
    });

    let mut errors = Vec::new();
    let mut fetched_entries = Vec::new();
    for (spec, (item, err)) in PUBLIC_KNOWLEDGE_TOOL_SOURCES.iter().zip(tool_results) {
        if let Some(e) = err {
            errors.push(e);
        }
        if let Some(it) = item {
            fetched_entries.push(it);
        } else if let Some((_, cached)) = previous_cache
            .iter()
            .find(|(k, _)| k.starts_with(&format!("tool::{}::", spec.tool_name)))
        {
            fetched_entries.push(cached.clone());
        }
    }
    for (doc, (item, err)) in doc_sources.iter().zip(doc_results) {
        if let Some(e) = err {
            errors.push(e);
        }
        if let Some(it) = item {
            fetched_entries.push(it);
        } else if let Some(cached) = doc["entry_id"].as_str().and_then(|id| previous_cache.get(id)) {
            fetched_entries.push(cached.clone());
        } else {
            let mut d = doc.clone();
            d["published_at"] = Value::Null;
            d["updated_at"] = Value::Null;
            fetched_entries.push(d);
        }
    }

    if !fetched_entries.is_empty() && (errors.is_empty() || !cache_path.exists()) {
        fs::create_dir_all(&knowledge_dir).map_err(|e| e.to_string())?;
        let _ = save_json(
            &cache_path,
            &json!({ "schema_version": 1, "entries": fetched_entries }),
        );
    }

    let mut all_raw = fetched_entries;
    if knowledge_dir.is_dir() {
        let mut files: Vec<_> = fs::read_dir(&knowledge_dir)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().is_some_and(|e| e == "json")
                    && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n != "_public_fetch_cache.json" && !n.starts_with('.')
                    })
            })
            .collect();
        files.sort();
        for path in files {
            match read_json(&path) {
                Ok(payload) => {
                    let default_url = payload.get("source_url").and_then(Value::as_str).map(str::to_owned);
                    let items: Vec<Value> = if let Some(arr) = payload.get("items").and_then(Value::as_array) {
                        arr.clone()
                    } else if let Some(arr) = payload.get("entries").and_then(Value::as_array) {
                        arr.clone()
                    } else if let Some(arr) = payload.as_array() {
                        arr.clone()
                    } else {
                        vec![payload]
                    };
                    for mut it in items {
                        if let Some(obj) = it.as_object_mut() {
                            if !obj.contains_key("source_url") && !obj.contains_key("url") {
                                if let Some(ref du) = default_url {
                                    obj.insert("source_url".into(), Value::String(du.clone()));
                                }
                            }
                            all_raw.push(it);
                        }
                    }
                }
                Err(e) => errors.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
    }

    let mut dedup: BTreeMap<(String, String), Value> = BTreeMap::new();
    for raw in &all_raw {
        let Some(mut norm) = normalize_knowledge_entry(raw) else {
            continue;
        };
        if norm["kind"].as_str() == Some("tool_release") {
            if let Some(tname) = norm["tool_name"].as_str().map(str::to_owned) {
                if let Some(inst) = installed_versions.get(&tname) {
                    norm["installed_version"] = json!(inst);
                    if let Some(tool_ver) = norm["tool_version"].as_str().map(str::to_owned) {
                        let latest = parse_semver(Some(&tool_ver));
                        let current = parse_semver(Some(inst));
                        let upd = matches!((&latest, &current), (Some(l), Some(c)) if l > c);
                        norm["update_available"] = json!(upd);
                        let stitle = norm["source_title"].as_str().unwrap_or("").to_owned();
                        let symptom = if latest.is_none() || current.is_none() {
                            format!("{stitle}: バージョン比較不能 ({inst} / {tool_ver})")
                        } else if upd {
                            format!("{stitle}: 更新候補あり ({inst} → {tool_ver}, 手動確認用)")
                        } else {
                            format!("{stitle}: 導入済み {inst} は公開候補以上")
                        };
                        norm["symptom"] = json!(symptom);
                    }
                }
            }
        }
        let key = (
            norm["source_url"].as_str().unwrap_or("").to_owned(),
            norm["content_hash"].as_str().unwrap_or("").to_owned(),
        );
        dedup.insert(key, norm);
    }

    let rows: Vec<Value> = dedup.into_values().collect();
    let err_msg = if errors.is_empty() {
        None
    } else {
        Some(errors.into_iter().take(3).collect::<Vec<_>>().join("; "))
    };
    Ok((rows, err_msg))
}

pub fn local_mochifitter_configs(unity: &Path) -> Result<Vec<Value>, String> {
    let editor_dir = safe_rel(unity, "Assets/OutfitRetargetingSystem/Editor")?;
    if !editor_dir.is_dir() || !no_links(&editor_dir) {
        return Ok(Vec::new());
    }
    let mut files: Vec<PathBuf> = fs::read_dir(&editor_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")))
        .collect();
    files.sort();

    let mut rows = Vec::new();
    for p in files {
        if !no_links(&p) || !p.is_file() {
            continue;
        }
        let fname = p.file_name().unwrap().to_string_lossy().into_owned();
        let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
        let low = stem.to_lowercase();
        let is_temp = low.ends_with("_temp");
        let clean = if is_temp { &stem[..stem.len() - 5] } else { &stem };
        let low_clean = clean.to_lowercase();
        let mut config_kind: Option<&'static str> = None;
        let mut src_key: Option<String> = None;
        let mut dst_key: Option<String> = None;

        if low_clean.starts_with("config_") {
            let mut pair = clean["config_".len()..].to_owned();
            if pair.to_lowercase().starts_with("templatel2") {
                pair = format!("template2{}", &pair["templatel2".len()..]);
            }
            let pair_low = pair.to_lowercase();
            if let Some(idx) = pair_low.find("2template") {
                src_key = Some(norm_char_key(&pair[..idx]));
                dst_key = Some("template".into());
                config_kind = Some("to_template");
            } else if let Some(idx) = pair_low.find("template2") {
                src_key = Some("template".into());
                dst_key = Some(norm_char_key(&pair[idx + "template2".len()..]));
                config_kind = Some("from_template");
            } else if let Some((s, d)) = pair.split_once('2') {
                src_key = Some(norm_char_key(s));
                dst_key = Some(norm_char_key(d));
                config_kind = Some("pair");
            }
        } else if low_clean.starts_with("avatar_data_") {
            let ck = norm_char_key(&clean["avatar_data_".len()..]);
            src_key = Some(ck.clone());
            dst_key = Some(ck);
            config_kind = Some("avatar_data");
        } else if low_clean.starts_with("pose_basis_") {
            let ck = norm_char_key(&clean["pose_basis_".len()..]);
            src_key = Some(ck.clone());
            dst_key = Some(ck);
            config_kind = Some("pose_basis");
        }
        if let Some(kind) = config_kind {
            if src_key.as_ref().is_some_and(|s| !s.is_empty())
                || dst_key.as_ref().is_some_and(|s| !s.is_empty())
            {
                rows.push(json!({
                    "file_name": fname,
                    "config_kind": kind,
                    "source_char_key": src_key.unwrap_or_default(),
                    "target_char_key": dst_key.unwrap_or_default(),
                    "is_temp": is_temp,
                }));
            }
        }
    }
    Ok(rows)
}

pub fn load_mod_base_override_rows(unity: &Path) -> Result<Vec<Value>, String> {
    let path = safe_rel(unity, ".kaihenfactory/mod_bases.json")?;
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = read_json(&path)?;
    let Some(obj) = raw.as_object() else {
        return Ok(Vec::new());
    };
    static HEX32_RE: OnceLock<Regex> = OnceLock::new();
    let hex32 = HEX32_RE.get_or_init(|| Regex::new(r"^[0-9a-fA-F]{32}$").unwrap());
    let mut keys: Vec<&String> = obj.keys().collect();
    keys.sort();
    let mut rows = Vec::new();
    for k in keys {
        if !hex32.is_match(k) {
            continue;
        }
        let Some(entry) = obj.get(k).and_then(Value::as_object) else {
            continue;
        };
        let mut rem = BTreeSet::new();
        if let Some(arr) = entry.get("remove_objects").and_then(Value::as_array) {
            for v in arr {
                if let Some(s) = v.as_str().filter(|s| !s.trim().is_empty()) {
                    rem.insert(validate_target_path(Some(s), false)?);
                }
            }
        }
        let mut keep = BTreeSet::new();
        if let Some(arr) = entry.get("keep_objects").and_then(Value::as_array) {
            for v in arr {
                if let Some(s) = v.as_str().filter(|s| !s.trim().is_empty()) {
                    keep.insert(validate_target_path(Some(s), false)?);
                }
            }
        }
        rows.push(json!({
            "avatar_prefab_guid": k.to_ascii_lowercase(),
            "strip_base_clothing": entry.get("strip_base_clothing").and_then(Value::as_bool).unwrap_or(true),
            "remove_objects": rem.into_iter().collect::<Vec<_>>(),
            "keep_objects": keep.into_iter().collect::<Vec<_>>(),
            "updated_at": entry.get("updated_at").and_then(Value::as_str).unwrap_or(""),
        }));
    }
    Ok(rows)
}

pub fn combination_rule_id(
    av_pk: &str,
    av_guid: &str,
    it_pk: &str,
    it_guid: &str,
) -> String {
    let av = if !av_guid.trim().is_empty() {
        av_guid.trim().to_ascii_lowercase()
    } else {
        av_pk.trim().to_ascii_lowercase()
    };
    let it = if !it_guid.trim().is_empty() {
        it_guid.trim().to_ascii_lowercase()
    } else {
        it_pk.trim().to_ascii_lowercase()
    };
    format!("{av}__{it}")
}

fn validate_optional_target_paths(
    raw: Option<&Value>,
    field_name: &str,
) -> Result<Value, String> {
    let Some(val) = raw else {
        return Ok(Value::Null);
    };
    if val.is_null() {
        return Ok(Value::Null);
    }
    let arr = val
        .as_array()
        .ok_or_else(|| format!("{field_name} must be a list or null"))?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for v in arr {
        let cleaned = validate_target_path(v.as_str(), false)?;
        if seen.insert(cleaned.clone()) {
            out.push(Value::String(cleaned));
        }
    }
    Ok(Value::Array(out))
}

pub fn normalize_combination_rule_entry(
    entry: &Value,
    fallback_rule_id: &str,
) -> Result<Value, String> {
    let obj = entry
        .as_object()
        .ok_or("Combination rule entry must be a JSON object")?;
    let av_pk = obj.get("avatar_product_key").and_then(Value::as_str).unwrap_or("").trim();
    let av_guid = obj
        .get("avatar_prefab_guid")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let it_pk = obj.get("item_product_key").and_then(Value::as_str).unwrap_or("").trim();
    let it_guid = obj
        .get("item_prefab_guid")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    static HEX32_RE: OnceLock<Regex> = OnceLock::new();
    let hex32 = HEX32_RE.get_or_init(|| Regex::new(r"^[0-9a-f]{32}$").unwrap());
    if !av_guid.is_empty() && !hex32.is_match(&av_guid) {
        return Err(format!("Invalid avatar_prefab_guid in combination rule: {av_guid:?}"));
    }
    if !it_guid.is_empty() && !hex32.is_match(&it_guid) {
        return Err(format!("Invalid item_prefab_guid in combination rule: {it_guid:?}"));
    }
    if (av_pk.is_empty() && av_guid.is_empty()) || (it_pk.is_empty() && it_guid.is_empty()) {
        return Err("Combination rule requires avatar and item identifiers".into());
    }

    let raw_strip = match obj.get("strip_base_clothing") {
        None | Some(Value::Null) => Value::Null,
        Some(Value::Bool(b)) => Value::Bool(*b),
        _ => return Err("strip_base_clothing in combination rule must be a boolean or null".into()),
    };
    let floor_offset = match obj.get("floor_adjust_offset") {
        None | Some(Value::Null) => Value::Null,
        Some(v) => {
            let f = v
                .as_f64()
                .ok_or("floor_adjust_offset in combination rule must be finite in [-2.0, 2.0]")?;
            if !f.is_finite() || f.abs() > 2.0 {
                return Err("floor_adjust_offset in combination rule must be finite in [-2.0, 2.0]".into());
            }
            json!(f)
        }
    };
    let source_raw = obj
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or("user_saved")
        .trim()
        .to_ascii_lowercase();
    let source = if source_raw == "history_promoted" {
        "history_promoted"
    } else {
        "user_saved"
    };
    let rid = obj
        .get("rule_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let fb = fallback_rule_id.trim();
            (!fb.is_empty()).then(|| fb.to_owned())
        })
        .unwrap_or_else(|| combination_rule_id(av_pk, &av_guid, it_pk, &it_guid));

    Ok(json!({
        "rule_id": rid,
        "avatar_product_key": av_pk,
        "avatar_prefab_guid": av_guid,
        "item_product_key": it_pk,
        "item_prefab_guid": it_guid,
        "strip_base_clothing": raw_strip,
        "mod_base_remove_objects": validate_optional_target_paths(obj.get("mod_base_remove_objects"), "mod_base_remove_objects")?,
        "mod_base_keep_objects": validate_optional_target_paths(obj.get("mod_base_keep_objects"), "mod_base_keep_objects")?,
        "remove_objects": validate_optional_target_paths(obj.get("remove_objects"), "remove_objects")?,
        "item_remove_objects": validate_optional_target_paths(obj.get("item_remove_objects"), "item_remove_objects")?,
        "overrides": super::fs_guard::validate_overrides(obj.get("overrides"))?,
        "floor_adjust_offset": floor_offset,
        "note": obj.get("note").and_then(Value::as_str).unwrap_or(""),
        "source": source,
        "updated_at": obj.get("updated_at").and_then(Value::as_str).unwrap_or(""),
    }))
}

pub fn load_combination_rule_rows(unity: &Path) -> Result<Vec<Value>, String> {
    let path = safe_rel(unity, ".kaihenfactory/combination_rules.json")?;
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = read_json(&path)?;
    let mut entries: Vec<(String, Value)> = Vec::new();
    match raw {
        Value::Object(map) => {
            if let Some(Value::Array(arr)) = map.get("rules") {
                for e in arr {
                    entries.push((String::new(), e.clone()));
                }
            } else {
                let mut keys: Vec<_> = map.keys().cloned().collect();
                keys.sort();
                for k in keys {
                    entries.push((k.clone(), map[&k].clone()));
                }
            }
        }
        Value::Array(arr) => {
            for e in arr {
                entries.push((String::new(), e));
            }
        }
        _ => return Err("combination_rules.json must be a JSON object or list".into()),
    }
    let mut rows = Vec::new();
    let mut seen_ids = HashSet::new();
    for (fb_id, entry) in entries {
        let norm = normalize_combination_rule_entry(&entry, &fb_id)?;
        let rid = norm["rule_id"].as_str().unwrap_or("").to_owned();
        if seen_ids.insert(rid) {
            rows.push(norm);
        }
    }
    rows.sort_by(|a, b| {
        a["rule_id"]
            .as_str()
            .unwrap_or("")
            .cmp(b["rule_id"].as_str().unwrap_or(""))
    });
    Ok(rows)
}

pub fn merge_public_inputs(
    _sources: &Path,
    unity: &Path,
    db_dir: &Path,
    extract_fn: &dyn Fn(&str, &[Value]) -> Result<String, String>,
) -> Result<(PublicInputs, Vec<String>), String> {
    let (dict_res, mf_res, free_res, know_res) = std::thread::scope(|s| {
        let h1 = s.spawn(|| public_dictionary(db_dir));
        let h2 = s.spawn(|| mochifitter_rows(db_dir));
        let h3 = s.spawn(|| boothitemmanager_free_rows(db_dir));
        let h4 = s.spawn(|| public_knowledge_rows(unity, db_dir));
        (
            h1.join().unwrap_or_else(|_| Err("public_dictionary panic".into())),
            h2.join().unwrap_or_else(|_| Err("mochifitter_rows panic".into())),
            h3.join().unwrap_or_else(|_| Err("free_rows panic".into())),
            h4.join().unwrap_or_else(|_| Err("knowledge_rows panic".into())),
        )
    });

    let (dictionary, dictionary_error, compatibility_error) = dict_res?;
    let (mf_rows, profile_error) = mf_res?;
    let (free_rows, free_catalog_error) = free_res?;
    let (know_rows, knowledge_error) = know_res?;

    let profile_hash = extract_fn("mochifitter_profiles", &mf_rows)?;
    let free_hash = extract_fn("free_candidates", &free_rows)?;
    let knowledge_hash = extract_fn("public_knowledge", &know_rows)?;

    let public_hashes = vec![profile_hash, free_hash, knowledge_hash];
    Ok((
        PublicInputs {
            dictionary,
            dictionary_error,
            compatibility_error,
            profile_error,
            free_catalog_error,
            knowledge_error,
            public_hashes: public_hashes.clone(),
        },
        public_hashes,
    ))
}
