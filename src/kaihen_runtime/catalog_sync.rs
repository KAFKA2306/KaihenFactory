use super::compatibility_dictionary;
use super::fs_guard::{
    file_dev, file_inode, hash_file_hex, mtime_ns, ndjson_write_owned, no_links, posix_rel,
    read_json, request_hash, resolve_paths, safe_rel, save_json, sha256_hex, strip_win_verbatim,
    validate_uuid_str, write_atomic, WriterLock,
};
use super::public_sources::{
    load_combination_rule_rows, load_mod_base_override_rows, local_mochifitter_configs,
    merge_public_inputs, PublicInputs, MOCHIFITTER_REV, VRCATALOGUE_REV,
};
use super::setup::{
    check_platform_support_for_unity, deploy, editor, find_unipeek_bin,
    has_complete_previews, hidden_command, legacy_prefab_path,
};
use super::unity_lock::unity_project_is_open;
use super::unitypackage::{list_prefabs, scan_unity_assets, stage_inspect_closures, InspectProject};
use crate::dbt_pipeline;
use chrono::{SecondsFormat, Utc};
use duckdb::Connection;
use regex::Regex;
use rusqlite::{Connection as SqliteConnection, OpenFlags};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

const INSPECTOR_VERSION: i64 = 3;

pub const OUTFIT_SUGGESTION_CARDS_SQL: &str = r#"with ranked as (
    select *, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1
                                       when 'convertible' then 2 else 3 end as tier_rank,
        bool_or(used_before) over (partition by avatar_product_key, item_product_key) as ever_used
    from main.mart_combinations
    qualify dense_rank() over (
        partition by avatar_product_key, item_product_key order by tier_rank
    ) = 1
), cards as (
    select avatar_product_key, item_product_key, tier_rank, compatibility_tier,
        min(compatibility_label) as compatibility_label,
        bool_or(coalesce(mochifitter_profiles_owned, false)) as profiles_owned,
        bool_or(coalesce(mochifitter_profiles_owned, false)
                or (coalesce(source_profile_free, false) and coalesce(target_profile_free, false))) as profiles_free,
        list(distinct struct_pack(
            fit_mode := fit_mode, source_character := source_character,
            target_character := target_character, profile_id := profile_id,
            prefab := struct_pack(guid := item_prefab_guid, source := item_package_source,
                                  sha256 := item_package_sha256),
            profiles_owned := coalesce(mochifitter_profiles_owned, false),
            profiles_free := coalesce(source_profile_free, false) and coalesce(target_profile_free, false)
        )) as routes,
        first(struct_pack(
            fit_mode := fit_mode, source_character := source_character,
            target_character := target_character, profile_id := profile_id,
            prefab := struct_pack(guid := item_prefab_guid, source := item_package_source,
                                  sha256 := item_package_sha256),
            profiles_owned := coalesce(mochifitter_profiles_owned, false),
            profiles_free := coalesce(source_profile_free, false) and coalesce(target_profile_free, false)
        ) order by
            coalesce(mochifitter_profiles_owned, false) desc,
            (coalesce(source_profile_free, false) and coalesce(target_profile_free, false)) desc,
            fit_mode nulls last,
            source_character nulls last,
            target_character nulls last,
            profile_id nulls last,
            item_package_source nulls last,
            item_prefab_guid nulls last
        ) as default_route,
        coalesce(
            first(evidence order by
                coalesce(mochifitter_profiles_owned, false) desc,
                (coalesce(source_profile_free, false) and coalesce(target_profile_free, false)) desc,
                fit_mode nulls last,
                source_character nulls last,
                target_character nulls last,
                profile_id nulls last,
                item_package_source nulls last,
                item_prefab_guid nulls last
            ),
            min(evidence)
        ) as evidence
    from ranked where not ever_used
    group by all
)
select * exclude (routes),
    len(routes) as route_count,
    case when len(routes) = 1 then routes[1] end as route
from cards
order by avatar_product_key, tier_rank, item_product_key"#;

pub fn booth_metadata(root: &Path) -> Result<BTreeMap<String, Value>, String> {
    let cfg_path = root.join("config.json");
    let config = if cfg_path.is_file() {
        read_json(&cfg_path)?
    } else {
        json!({})
    };
    let explicit = config.get("booth_library_db");
    let path: PathBuf = if let Some(val) = explicit.filter(|v| !v.is_null()) {
        let Some(s) = val.as_str() else {
            return Err("booth_library_db must be an absolute data.db path".into());
        };
        let p = PathBuf::from(s);
        if !p.is_absolute() {
            return Err("booth_library_db must be an absolute data.db path".into());
        }
        if !p.is_file() {
            return Err("Configured BOOTH Library Manager data.db is missing".into());
        }
        p
    } else if let Some(appdata) = std::env::var_os("APPDATA") {
        let app_path = PathBuf::from(appdata);
        if !app_path.is_absolute() {
            return Ok(BTreeMap::new());
        }
        let p = app_path.join("pm.booth.library-manager/data.db");
        if !p.is_file() {
            return Ok(BTreeMap::new());
        }
        p
    } else {
        return Ok(BTreeMap::new());
    };

    if !no_links(&path) {
        return Err("Linked BOOTH Library Manager database".into());
    }
    let resolved = strip_win_verbatim(
        &fs::canonicalize(&path).map_err(|e| format!("Cannot resolve BOOTH database: {e}"))?,
    );
    let db = SqliteConnection::open_with_flags(
        &resolved,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| {
        format!(
            "Cannot read BOOTH Library Manager metadata; check database location or schema: {e}"
        )
    })?;
    db.execute_batch("PRAGMA query_only = ON;")
        .map_err(|e| format!("BOOTH Library Manager database pragma error: {e}"))?;
    let mut stmt = db
        .prepare(
            "select r.id, b.id, b.name, c.name, b.thumbnail_url \
             from registered_items r \
             join booth_items b on b.id = r.booth_item_id \
             left join sub_categories c on c.id = b.sub_category",
        )
        .map_err(|e| {
            format!(
                "Cannot read BOOTH Library Manager metadata; check database location or schema: {e}"
            )
        })?;
    let mut rows = stmt.query([]).map_err(|e| format!("SQLite query error: {e}"))?;

    static FOLDER_RE: OnceLock<Regex> = OnceLock::new();
    let folder_re = FOLDER_RE.get_or_init(|| Regex::new(r"^b[0-9]+$").unwrap());
    let mut result = BTreeMap::new();
    while let Some(row) = rows.next().map_err(|e| format!("SQLite row error: {e}"))? {
        let folder_opt: Option<String> = row.get(0).ok();
        let Some(folder) = folder_opt else {
            continue;
        };
        if !folder_re.is_match(&folder) {
            continue;
        }
        let pid_str = match row.get::<_, rusqlite::types::Value>(1) {
            Ok(rusqlite::types::Value::Integer(n)) => n.to_string(),
            Ok(rusqlite::types::Value::Text(s)) => s,
            _ => continue,
        };
        if pid_str.is_empty() || !pid_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let raw_name: Option<String> = row.get(2).ok();
        let category: Option<String> = row.get(3).ok();
        let thumbnail: Option<String> = row.get(4).ok();

        let cover_re = Regex::new(&format!(
            r"^https://booth\.pximg\.net/[A-Za-z0-9_/-]+/i/{}/[A-Za-z0-9_.-]+\.(?:jpg|jpeg|png|webp|gif)$",
            regex::escape(&pid_str)
        ))
        .unwrap();
        let cover = thumbnail.filter(|t| cover_re.is_match(t));
        let display_name = raw_name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| folder.clone());
        let record = json!({
            "product_id": pid_str,
            "name": display_name,
            "product_type": category,
            "image_uri": cover,
        });
        if let Some(prev) = result.get(&folder) {
            if prev != &record {
                return Err("Conflicting BOOTH Library Manager registration".into());
            }
        }
        result.insert(folder, record);
    }
    Ok(result)
}

fn cached_pkg_payload(sources: &Path, pkg: &Value, digest: &str) -> Option<(Vec<Value>, Vec<Value>)> {
    static HEX64_RE: OnceLock<Regex> = OnceLock::new();
    static HEX32_RE: OnceLock<Regex> = OnceLock::new();
    let hex64 = HEX64_RE.get_or_init(|| Regex::new(r"^[0-9a-f]{64}$").unwrap());
    let hex32 = HEX32_RE.get_or_init(|| Regex::new(r"^[0-9a-f]{32}$").unwrap());
    if !hex64.is_match(digest) || pkg.get("inspection_error").is_some_and(|v| !v.is_null()) {
        return None;
    }
    let prefabs = pkg.get("prefabs")?.as_array()?;
    let assets = pkg.get("assets")?.as_array()?;
    for p in prefabs {
        let g = p.get("guid")?.as_str()?;
        if !hex32.is_match(g) {
            return None;
        }
        let prev_png = p.get("preview_png")?.as_bool()?;
        if p.get("role_hint").is_none()
            || p.get("has_mesh_hint").is_none()
            || p.get("has_ma_or_vf_hint").is_none()
        {
            return None;
        }
        if prev_png {
            let pf = safe_rel(sources, &format!("previews/{digest}/{g}.png")).ok()?;
            if !pf.is_file() {
                return None;
            }
        }
    }
    Some((prefabs.clone(), assets.clone()))
}

pub fn product_rows(root: &Path, booth: &Path, sources: &Path) -> Result<Vec<Value>, String> {
    let metadata = booth_metadata(root)?;
    let previous = safe_rel(sources, "products.ndjson")?;

    let mut prior_by_key: HashMap<String, Value> = HashMap::new();
    let mut sha_payload_cache: HashMap<String, (Vec<Value>, Vec<Value>)> = HashMap::new();
    if previous.is_file() {
        if let Ok(file) = File::open(&previous) {
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                if let Ok(row) = serde_json::from_str::<Value>(&line) {
                    if let Some(pkgs) = row.get("packages").and_then(Value::as_array) {
                        for pkg in pkgs {
                            if let Some(sha) = pkg.get("sha256").and_then(Value::as_str) {
                                if let Some(payload) = cached_pkg_payload(sources, pkg, sha) {
                                    sha_payload_cache.insert(sha.to_owned(), payload);
                                }
                            }
                        }
                    }
                    if let Some(pk) = row.get("product_key").and_then(Value::as_str) {
                        prior_by_key.insert(pk.to_owned(), row);
                    }
                }
            }
        }
    }

    static FOLDER_RE: OnceLock<Regex> = OnceLock::new();
    let folder_re = FOLDER_RE.get_or_init(|| Regex::new(r"^b[0-9]+$").unwrap());
    let mut folders: Vec<PathBuf> = fs::read_dir(booth)
        .map_err(|e| format!("Cannot read BOOTH_ROOT: {e}"))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| folder_re.is_match(n))
                && no_links(p)
                && p.is_dir()
        })
        .collect();
    folders.sort();

    let mut rows = Vec::with_capacity(folders.len());
    for folder in folders {
        let fname = folder.file_name().unwrap().to_string_lossy().into_owned();
        let folder_added_at_ns = fs::metadata(&folder)
            .map(|st| mtime_ns(&st) as i64)
            .unwrap_or(0);
        let mut archives: Vec<PathBuf> = Vec::new();
        let mut saved = false;

        let mut dir_stack = vec![folder.clone()];
        while let Some(dir) = dir_stack.pop() {
            let mut subdirs = Vec::new();
            let mut files = Vec::new();
            for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let p = entry.path();
                if !no_links(&p) {
                    return Err(format!("Unsafe link in BOOTH folder: {}", p.display()));
                }
                if p.is_dir() {
                    subdirs.push(p);
                } else if p.is_file() {
                    files.push(p);
                }
            }
            subdirs.sort();
            files.sort();
            for f in files {
                let is_pkg = f
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("unitypackage"));
                if !saved || is_pkg {
                    saved = true;
                    if is_pkg {
                        archives.push(f);
                    }
                }
            }
            for sd in subdirs.into_iter().rev() {
                dir_stack.push(sd);
            }
        }
        archives.sort();

        let key = format!("local:{fname}");
        let old_pkgs: HashMap<String, Value> = prior_by_key
            .get(&key)
            .and_then(|r| r.get("packages"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        p.get("package_path")
                            .and_then(Value::as_str)
                            .map(|pp| (pp.to_owned(), p.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut packages = Vec::with_capacity(archives.len());
        for file in archives {
            let relative = posix_rel(&file, &folder)?;
            let st = fs::metadata(&file).map_err(|e| e.to_string())?;
            let identity = json!([st.len(), mtime_ns(&st) as i64, file_inode(&st)]);
            let old_pkg = old_pkgs.get(&relative);
            let mut digest = old_pkg
                .filter(|op| op.get("identity") == Some(&identity))
                .and_then(|op| op.get("sha256").and_then(Value::as_str))
                .map(str::to_owned);
            if digest.is_none() {
                let file_name = file.file_name().unwrap_or_default().to_string_lossy();
                println!("KAIHEN_PROGRESS: 新規・変更パッケージの解析: {file_name}");
                let d = hash_file_hex(&file)?;
                let after = fs::metadata(&file).map_err(|e| e.to_string())?;
                let after_id = json!([after.len(), mtime_ns(&after) as i64, file_inode(&after)]);
                if after_id != identity {
                    return Err("A package changed during extraction; retry".into());
                }
                digest = Some(d);
            }
            let digest_str = digest.unwrap();
            let (prefabs, assets, error) =
                if let Some((pf, as_)) = sha_payload_cache.get(&digest_str) {
                    (pf.clone(), as_.clone(), Value::Null)
                } else {
                    let prev_dir = safe_rel(sources, &format!("previews/{digest_str}"))?;
                    match list_prefabs(&file, Some(&prev_dir)) {
                        Ok((pf, as_)) => {
                            sha_payload_cache.insert(digest_str.clone(), (pf.clone(), as_.clone()));
                            (pf, as_, Value::Null)
                        }
                        Err(err) => (Vec::new(), Vec::new(), Value::String(err)),
                    }
                };
            let after = fs::metadata(&file).map_err(|e| e.to_string())?;
            let after_id = json!([after.len(), mtime_ns(&after) as i64, file_inode(&after)]);
            if after_id != identity {
                return Err("A package changed during inspection; retry".into());
            }
            packages.push(json!({
                "prefabs": prefabs,
                "assets": assets,
                "inspection_error": error,
                "package_path": relative,
                "sha256": digest_str,
                "source": posix_rel(&file, booth)?,
                "identity": identity,
            }));
        }

        let meta_rec = metadata.get(&fname);
        let mut prod = Map::new();
        prod.insert(
            "packages".into(),
            Value::Array(packages),
        );
        prod.insert("product_key".into(), Value::String(key));
        prod.insert("booth_folder".into(), Value::String(fname.clone()));
        prod.insert("added_at_ns".into(), json!(folder_added_at_ns));
        prod.insert(
            "product_id".into(),
            meta_rec.and_then(|m| m.get("product_id").cloned()).unwrap_or(Value::Null),
        );
        prod.insert(
            "name".into(),
            meta_rec
                .and_then(|m| m.get("name").cloned())
                .unwrap_or_else(|| Value::String(fname.clone())),
        );
        prod.insert(
            "product_type".into(),
            meta_rec.and_then(|m| m.get("product_type").cloned()).unwrap_or(Value::Null),
        );
        prod.insert(
            "image_uri".into(),
            meta_rec.and_then(|m| m.get("image_uri").cloned()).unwrap_or(Value::Null),
        );
        prod.insert("purchased".into(), Value::Null);
        prod.insert("saved".into(), Value::Bool(saved));
        prod.insert(
            "source".into(),
            Value::String(if meta_rec.is_some() {
                "BLM:registered_items/booth_items/sub_categories".into()
            } else {
                fname
            }),
        );
        rows.push(Value::Object(prod));
    }
    Ok(rows)
}

pub fn history_rows(directory: &Path, request_source: bool) -> Result<Vec<Value>, String> {
    if !directory.exists() {
        return Ok(Vec::new());
    }
    if !no_links(directory) || !directory.is_dir() {
        return Err("Unsafe history directory".into());
    }
    let mut files: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    let mut rows = Vec::with_capacity(files.len());
    for path in files {
        if !no_links(&path) || !path.is_file() {
            return Err("Unsafe history file".into());
        }
        let mut row = read_json(&path)?;
        if request_source {
            let rh = request_hash(&row)?;
            let st = fs::metadata(&path).map_err(|e| e.to_string())?;
            if let Some(obj) = row.as_object_mut() {
                obj.insert("request_hash".into(), Value::String(rh));
                obj.insert("saved_at_ns".into(), json!(mtime_ns(&st) as i64));
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

pub fn current_results(unity: &Path, directory: &Path) -> Result<Vec<Value>, String> {
    static GUID_RE: OnceLock<Regex> = OnceLock::new();
    let guid_re = GUID_RE.get_or_init(|| Regex::new(r"(?m)^guid:\s*([0-9a-fA-F]{32})\s*$").unwrap());
    let mut rows = history_rows(directory, false)?;
    for row in &mut rows {
        let Some(id) = row.get("selection_id").and_then(Value::as_str).map(str::to_owned) else {
            return Err("Result missing selection_id".into());
        };
        validate_uuid_str(&id)?;
        let legacy = legacy_prefab_path(&id);
        let relative = row
            .get("output_prefab_path")
            .and_then(Value::as_str)
            .filter(|p| super::naming::is_valid_prefab_path(p))
            .map(str::to_owned)
            .unwrap_or(legacy);
        let path = safe_rel(unity, &relative)?;
        let meta = safe_rel(unity, &format!("{relative}.meta"))?;
        let mut sha: Option<String> = None;
        if row.get("output_prefab_path").and_then(Value::as_str) == Some(relative.as_str())
            && path.is_file()
            && meta.is_file()
        {
            let meta_txt = fs::read_to_string(&meta).map_err(|e| e.to_string())?;
            if let Some(cap) = guid_re.captures(&meta_txt) {
                let expected_guid = row
                    .get("output_prefab_guid")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if cap[1].to_ascii_lowercase() == expected_guid {
                    sha = Some(hash_file_hex(&path)?);
                }
            }
        }
        let complete_previews = has_complete_previews(unity, row);
        if let Some(obj) = row.as_object_mut() {
            obj.insert(
                "current_prefab_sha256".into(),
                sha.map(Value::String).unwrap_or(Value::Null),
            );
            obj.insert("has_complete_previews".into(), Value::Bool(complete_previews));
        }
    }
    Ok(rows)
}

pub fn current_events(unity: &Path, directory: &Path) -> Result<Vec<Value>, String> {
    static HEX64_RE: OnceLock<Regex> = OnceLock::new();
    let hex64 = HEX64_RE.get_or_init(|| Regex::new(r"^[0-9a-f]{64}$").unwrap());
    let mut hashes: HashMap<String, String> = HashMap::new();
    let mut current_hash = |relative: &str| -> Result<String, String> {
        if relative.contains('\\')
            || relative.split('/').any(|p| p.is_empty() || p == "." || p == "..")
            || !(relative.starts_with("Assets/")
                || relative.starts_with("Packages/")
                || relative.starts_with("Library/PackageCache/")
                || relative == "ProjectSettings/ProjectVersion.txt")
        {
            return Err("Invalid dependency path".into());
        }
        if let Some(h) = hashes.get(relative) {
            return Ok(h.clone());
        }
        let path = safe_rel(unity, relative)?;
        let val = if !path.exists() {
            String::new()
        } else {
            let before = fs::metadata(&path).map_err(|e| e.to_string())?;
            let h = hash_file_hex(&path)?;
            let after = fs::metadata(&path).map_err(|e| e.to_string())?;
            if (before.len(), mtime_ns(&before), file_inode(&before))
                != (after.len(), mtime_ns(&after), file_inode(&after))
            {
                return Err("Dependency changed during refresh".into());
            }
            h
        };
        hashes.insert(relative.to_owned(), val.clone());
        Ok(val)
    };

    let raw_rows = history_rows(directory, false)?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut distinct: Vec<Value> = Vec::with_capacity(raw_rows.len());
    for row in raw_rows {
        let key = serde_json::to_string(&row).map_err(|e| e.to_string())?;
        if seen.insert(key) {
            distinct.push(row);
        }
    }
    let mut id_counts: HashMap<String, usize> = HashMap::new();
    for row in &distinct {
        if let Some(id) = row
            .get("event_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            *id_counts.entry(id.to_owned()).or_default() += 1;
        }
    }
    let mut rows: Vec<Value> = distinct
        .into_iter()
        .filter(|row| {
            row.get("event_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none_or(|id| id_counts.get(id).copied().unwrap_or(0) <= 1)
        })
        .collect();
    for row in &mut rows {
        let snapshot = row.as_object_mut().and_then(|o| o.remove("dependencies"));
        if row.get("event_type").and_then(Value::as_str) != Some("upload")
            || row.get("upload_result").and_then(Value::as_str) != Some("success")
        {
            continue;
        }
        let mut comparisons: Option<Vec<Value>> = None;
        if let Some(Value::Array(snap_arr)) = snapshot {
            if !snap_arr.is_empty() {
                let res: Result<Vec<Value>, String> = (|| {
                    let mut recorded: BTreeMap<String, String> = BTreeMap::new();
                    for entry in &snap_arr {
                        let p = entry
                            .get("path")
                            .and_then(Value::as_str)
                            .ok_or("Missing path")?;
                        let h = entry
                            .get("sha256")
                            .and_then(Value::as_str)
                            .ok_or("Missing sha256")?;
                        if !h.is_empty() && !hex64.is_match(h) {
                            return Err("Invalid snapshot hash".into());
                        }
                        recorded.insert(p.to_owned(), h.to_owned());
                    }
                    let sel_id = row
                        .get("selection_id")
                        .and_then(Value::as_str)
                        .ok_or("Missing selection_id")?;
                    let required = [
                        "Packages/manifest.json".to_owned(),
                        "Packages/packages-lock.json".to_owned(),
                        "Packages/vpm-manifest.json".to_owned(),
                        "ProjectSettings/ProjectVersion.txt".to_owned(),
                        format!(
                            "{}.meta",
                            super::actions::result_prefab_path(unity, sel_id, None)
                        ),
                    ];
                    if recorded.len() != snap_arr.len()
                        || !required.iter().all(|r| recorded.contains_key(r))
                    {
                        return Err("Incomplete dependency snapshot".into());
                    }
                    // Package-manager control manifests are rewritten when a workspace is
                    // moved, restored, or opened by VCC/Unity without changing the resolved
                    // package contents. Keep them required for snapshot validation but do not
                    // invalidate historical upload confirmations when only they change.
                    let mut cmp = Vec::with_capacity(recorded.len());
                    for (p, expected) in recorded {
                        if matches!(
                            p.as_str(),
                            "Packages/manifest.json"
                                | "Packages/packages-lock.json"
                                | "Packages/vpm-manifest.json"
                        ) {
                            continue;
                        }
                        let actual = current_hash(&p)?;
                        cmp.push(json!({ "expected": expected, "actual": actual }));
                    }
                    if cmp.is_empty() {
                        return Err("Incomplete dependency snapshot".into());
                    }
                    Ok(cmp)
                })();
                comparisons = res.ok();
            }
        }
        if let Some(obj) = row.as_object_mut() {
            obj.insert(
                "dependency_hashes".into(),
                comparisons.map(Value::Array).unwrap_or(Value::Null),
            );
        }
    }
    Ok(rows)
}

fn collect_product_inspections(
    row: &Value,
    sources: &Path,
    targets: &mut BTreeMap<String, Value>,
) -> Result<(), String> {
    static HEX32_RE: OnceLock<Regex> = OnceLock::new();
    let hex32 = HEX32_RE.get_or_init(|| Regex::new(r"^[0-9a-f]{32}$").unwrap());
    let ptype = row.get("product_type").and_then(Value::as_str).unwrap_or("");
    let high_prio = ptype == "3Dモデル（その他）" || ptype == "3D小道具";
    let Some(pkgs) = row.get("packages").and_then(Value::as_array) else {
        return Ok(());
    };
    for pkg in pkgs {
        if pkg.get("inspection_error").is_some_and(|v| !v.is_null()) {
            continue;
        }
        let Some(sha) = pkg.get("sha256").and_then(Value::as_str) else {
            continue;
        };
        let Some(src) = pkg.get("source").and_then(Value::as_str) else {
            continue;
        };
        let Some(prefabs) = pkg.get("prefabs").and_then(Value::as_array) else {
            continue;
        };
        for pf in prefabs {
            let guid = pf.get("guid").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            if !hex32.is_match(&guid) {
                continue;
            }
            let ck = format!("pkg:{sha}:{guid}");
            let prev_file = safe_rel(sources, &format!("previews/{sha}/{guid}.png"))?;
            let need_prev = !prev_file.is_file();
            if let Some(existing) = targets.get_mut(&ck) {
                if high_prio && existing["priority"].as_i64().unwrap_or(1) > 0 {
                    existing["priority"] = json!(0);
                }
            } else {
                targets.insert(
                    ck.clone(),
                    json!({
                        "cache_key": ck,
                        "source_kind": "package",
                        "source": src,
                        "sha256": sha,
                        "package_sha256": sha,
                        "prefab_guid": guid,
                        "prefab_path": pf.get("path").and_then(Value::as_str).unwrap_or(""),
                        "need_preview": need_prev,
                        "preview_output_path": prev_file.to_string_lossy(),
                        "priority": if need_prev || high_prio { 0 } else { 1 },
                    }),
                );
            }
        }
    }
    Ok(())
}

fn collect_asset_inspections(
    arow: &Value,
    sources: &Path,
    targets: &mut BTreeMap<String, Value>,
) -> Result<(), String> {
    static HEX32_RE: OnceLock<Regex> = OnceLock::new();
    let hex32 = HEX32_RE.get_or_init(|| Regex::new(r"^[0-9a-f]{32}$").unwrap());
    if arow.get("source_scope").and_then(Value::as_str) != Some("assets") {
        return Ok(());
    }
    let apath = arow.get("asset_path").and_then(Value::as_str).unwrap_or("");
    if !apath.to_ascii_lowercase().ends_with(".prefab")
        || apath.starts_with("Assets/__KaihenInspect__/")
    {
        return Ok(());
    }
    let guid = arow.get("guid").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    if !hex32.is_match(&guid) {
        return Ok(());
    }
    let asha = arow.get("asset_sha256").and_then(Value::as_str).unwrap_or("");
    let ck = format!("asset:{guid}:{asha}");
    let prev_file = safe_rel(sources, &format!("previews/assets/{guid}.png"))?;
    targets.insert(
        ck.clone(),
        json!({
            "cache_key": ck,
            "source_kind": "asset",
            "source": "assets",
            "sha256": "",
            "package_sha256": "",
            "prefab_guid": guid,
            "prefab_path": apath,
            "need_preview": !prev_file.is_file(),
            "preview_output_path": prev_file.to_string_lossy(),
            "priority": 0,
        }),
    );
    Ok(())
}

fn try_unipeek_thumbnail(
    unipeek_bin: &str,
    package_file: &Path,
    prefab_path: &str,
    output_path: &Path,
) -> bool {
    if unipeek_bin.is_empty() || prefab_path.is_empty() || !package_file.is_file() {
        return false;
    }
    let Some(parent) = output_path.parent() else {
        return false;
    };
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    let Ok(tmp) = tempfile::Builder::new().suffix(".png").tempfile_in(parent) else {
        return false;
    };
    let tmp_path = tmp.path().to_path_buf();
    drop(tmp);
    let target_spec = format!("{}#{prefab_path}", package_file.display());
    let out = hidden_command(unipeek_bin)
        .args(["thumb", &target_spec, "-o", &tmp_path.to_string_lossy(), "--size", "256"])
        .stdin(Stdio::null())
        .output();
    let ok = match out {
        Ok(o) if matches!(o.status.code(), Some(0 | 1)) && tmp_path.is_file() => {
            if let Ok(raw) = fs::read(&tmp_path) {
                let valid = raw.len() >= 24
                    && raw.len() <= 4 * 1024 * 1024
                    && &raw[..8] == b"\x89PNG\r\n\x1a\n"
                    && &raw[12..16] == b"IHDR"
                    && (1..=2048).contains(&u32::from_be_bytes([raw[16], raw[17], raw[18], raw[19]]))
                    && (1..=2048).contains(&u32::from_be_bytes([raw[20], raw[21], raw[22], raw[23]]));
                valid && fs::rename(&tmp_path, output_path).is_ok()
            } else {
                false
            }
        }
        _ => false,
    };
    let _ = fs::remove_file(&tmp_path);
    ok
}

pub fn sync_prefab_inspections(
    root: &Path,
    booth: &Path,
    unity: &Path,
    data: &Path,
    db_dir: &Path,
    sources: &Path,
    targets: &BTreeMap<String, Value>,
) -> Result<(String, String), String> {
    let cache_path = safe_rel(sources, "prefab_inspection_cache.json")?;
    let ndjson_path = safe_rel(sources, "prefab_inspections.ndjson")?;
    let mut cached_entries: Map<String, Value> = Map::new();
    let mut cached_version: i64 = 0;

    if cache_path.is_file() {
        if let Ok(obj) = read_json(&cache_path) {
            if let Some(ver) = obj.get("inspector_version").and_then(Value::as_i64) {
                if ver == INSPECTOR_VERSION || ver == 2 {
                    if let Some(entries) = obj.get("entries").and_then(Value::as_object) {
                        cached_entries = entries.clone();
                        cached_version = ver;
                    }
                }
            }
        }
    }

    let unipeek_bin = find_unipeek_bin();
    let mut unipeek_updated = false;
    let mut pending: Vec<Value> = Vec::new();

    for (ck, item) in targets {
        let Some(cached) = cached_entries.get_mut(ck).and_then(Value::as_object_mut) else {
            pending.push(item.clone());
            continue;
        };
        let err_str = cached.get("error").and_then(Value::as_str).unwrap_or("");
        if !err_str.is_empty() && !err_str.starts_with("Prefab not found") {
            pending.push(item.clone());
            continue;
        }
        if cached_version < INSPECTOR_VERSION
            && cached
                .get("blendshapes")
                .and_then(Value::as_array)
                .is_some_and(|a| a.len() >= 200)
        {
            pending.push(item.clone());
            continue;
        }
        let need_prev = item["need_preview"].as_bool().unwrap_or(false);
        let c_prev_png = cached.get("preview_png").and_then(Value::as_bool).unwrap_or(false);
        let c_prev_src = cached.get("preview_source").and_then(Value::as_str).unwrap_or("");
        let c_prev_reason = cached.get("preview_reason").and_then(Value::as_str).unwrap_or("");
        let prev_out = Path::new(item["preview_output_path"].as_str().unwrap_or(""));
        let preview_missing_only = (need_prev
            && !c_prev_png
            && c_prev_src == "none"
            && c_prev_reason.is_empty())
            || (c_prev_png && !prev_out.is_file());
        if preview_missing_only {
            if let Some(ref up) = unipeek_bin {
                if item["source_kind"].as_str() == Some("package") {
                    if let Ok(pkg_file) = safe_rel(booth, item["source"].as_str().unwrap_or("")) {
                        if try_unipeek_thumbnail(
                            up,
                            &pkg_file,
                            item["prefab_path"].as_str().unwrap_or(""),
                            prev_out,
                        ) {
                            cached.insert("preview_png".into(), json!(true));
                            cached.insert("preview_source".into(), json!("unipeek"));
                            cached.insert("preview_reason".into(), json!(""));
                            unipeek_updated = true;
                            continue;
                        }
                    }
                }
            }
            pending.push(item.clone());
        }
    }

    if (unipeek_updated || (!cached_entries.is_empty() && cached_version < INSPECTOR_VERSION))
        && pending.is_empty()
    {
        save_json(
            &cache_path,
            &json!({ "inspector_version": INSPECTOR_VERSION, "entries": cached_entries }),
        )?;
    }

    if !pending.is_empty() {
        if let Some(ref up) = unipeek_bin {
            for item in &mut pending {
                if item["source_kind"].as_str() == Some("package")
                    && item["need_preview"].as_bool() == Some(true)
                {
                    if let Ok(pkg_file) = safe_rel(booth, item["source"].as_str().unwrap_or("")) {
                        let out_p = Path::new(item["preview_output_path"].as_str().unwrap_or(""));
                        if try_unipeek_thumbnail(
                            up,
                            &pkg_file,
                            item["prefab_path"].as_str().unwrap_or(""),
                            out_p,
                        ) {
                            item["need_preview"] = json!(false);
                            item["unipeek_rendered"] = json!(true);
                        }
                    }
                }
            }
        }
        if unity_project_is_open(unity) {
            println!("KAIHEN_PROGRESS: Unity起動中のため未検査PrefabのUnity解析をスキップします");
        } else {
            deploy(root, unity, data, &[])?;
            let exe = editor(root, unity)?;
            let asset_pending: Vec<Value> = pending
                .iter()
                .filter(|t| t["source_kind"].as_str() == Some("asset"))
                .cloned()
                .collect();
            let mut by_pkg: BTreeMap<(i64, String, String), Vec<Value>> = BTreeMap::new();
            for t in pending
                .iter()
                .filter(|t| t["source_kind"].as_str() == Some("package"))
            {
                let key = (
                    t["priority"].as_i64().unwrap_or(1),
                    t["source"].as_str().unwrap_or("").to_owned(),
                    t["sha256"].as_str().unwrap_or("").to_owned(),
                );
                by_pkg.entry(key).or_default().push(t.clone());
            }

            let mut batches: Vec<(Vec<Value>, Vec<Value>)> = Vec::new();
            if !asset_pending.is_empty() {
                batches.push((asset_pending, Vec::new()));
            }
            let mut cur_pkgs: Vec<Value> = Vec::new();
            let mut cur_prefab_cnt = 0usize;
            let mut cur_pkg_cnt = 0usize;
            for (_, group) in by_pkg {
                if !cur_pkgs.is_empty() && (cur_pkg_cnt >= 15 || cur_prefab_cnt + group.len() > 100)
                {
                    batches.push((Vec::new(), cur_pkgs));
                    cur_pkgs = Vec::new();
                    cur_prefab_cnt = 0;
                    cur_pkg_cnt = 0;
                }
                cur_prefab_cnt += group.len();
                cur_pkg_cnt += 1;
                cur_pkgs.extend(group);
            }
            if !cur_pkgs.is_empty() {
                batches.push((Vec::new(), cur_pkgs));
            }

            let inspect_logs = safe_rel(db_dir, "logs")?;
            fs::create_dir_all(&inspect_logs).map_err(|e| e.to_string())?;
            let total = batches.len();
            let mut abort_batches = false;
            let mut all_batches_ok = true;

            for (b_idx, (b_assets, b_pkgs)) in batches.into_iter().enumerate() {
                if abort_batches {
                    all_batches_ok = false;
                    break;
                }
                println!(
                    "KAIHEN_PROGRESS: UnityでPrefab構造・サムネイルを検査中 ({}/{total}: Assets {}件 / BOOTH {}件)",
                    b_idx + 1,
                    b_assets.len(),
                    b_pkgs.len()
                );
                let batch_res: Result<(), String> = (|| {
                    let project = InspectProject::create(unity)?;
                    let clone = project.path();
                    let clone_data = safe_rel(clone, "Library/KaihenFactory")?;
                    let staged_paths = stage_inspect_closures(booth, clone, &b_pkgs, &clone_data)?;
                    let inspect_req_path = safe_rel(&clone_data, "inspect-request.json")?;
                    let inspect_res_path = safe_rel(&clone_data, "inspect-result.json")?;
                    let mut send_targets = Vec::new();
                    let mut missing_stage = Vec::new();
                    let mut unipeek_keys = HashSet::new();
                    for it in &b_pkgs {
                        if it.get("unipeek_rendered").and_then(Value::as_bool) == Some(true) {
                            if let Some(ck) = it["cache_key"].as_str() {
                                unipeek_keys.insert(ck.to_owned());
                            }
                        }
                    }
                    for it in &b_assets {
                        send_targets.push(json!({
                            "cache_key": it["cache_key"],
                            "source_kind": "asset",
                            "package_sha256": "",
                            "prefab_guid": it["prefab_guid"],
                            "prefab_path": it["prefab_path"],
                            "asset_path": it["prefab_path"],
                            "preview_output_path": it["preview_output_path"],
                            "need_preview": it["need_preview"],
                        }));
                    }
                    for it in &b_pkgs {
                        let ck = it["cache_key"].as_str().unwrap_or("");
                        let Some(staged_rel) = staged_paths.get(ck) else {
                            missing_stage.push(it.clone());
                            continue;
                        };
                        send_targets.push(json!({
                            "cache_key": ck,
                            "source_kind": "package",
                            "package_sha256": it["package_sha256"],
                            "prefab_guid": it["prefab_guid"],
                            "prefab_path": it["prefab_path"],
                            "asset_path": staged_rel,
                            "preview_output_path": it["preview_output_path"],
                            "need_preview": it["need_preview"],
                        }));
                    }
                    for it in &missing_stage {
                        let ck = it["cache_key"].as_str().unwrap_or("").to_owned();
                        let up_rendered =
                            it.get("unipeek_rendered").and_then(Value::as_bool) == Some(true);
                        cached_entries.insert(
                            ck.clone(),
                            json!({
                                "cache_key": ck,
                                "source_kind": "package",
                                "package_sha256": it["package_sha256"],
                                "prefab_guid": it["prefab_guid"],
                                "prefab_path": it["prefab_path"],
                                "prefab_asset_type": "",
                                "has_avatar_descriptor": false,
                                "has_pipeline_manager": false,
                                "has_animator": false,
                                "is_humanoid": false,
                                "has_skinned_mesh": false,
                                "has_mesh_renderer": false,
                                "has_modular_avatar": false,
                                "has_vrcfury": false,
                                "preview_png": up_rendered,
                                "missing_scripts": 0,
                                "preview_source": if up_rendered { "unipeek" } else { "none" },
                                "preview_reason": if up_rendered { "" } else { "検査用ステージング対象外のPrefabです" },
                                "error": "staging_skipped",
                                "source_prefab_chain": [],
                                "nested_prefabs": [],
                                "blendshapes": [],
                                "materials": [],
                                "attachable_paths": [],
                                "renderer_nodes": [],
                            }),
                        );
                    }
                    if !send_targets.is_empty() {
                        let need_gpu = send_targets
                            .iter()
                            .any(|t| t["need_preview"].as_bool() == Some(true));
                        save_json(&inspect_req_path, &json!({ "targets": send_targets }))?;
                        let inspect_log = safe_rel(&inspect_logs, &format!("unity-inspect-{}.log", b_idx + 1))?;
                        let mut cmd = Command::new(&exe);
                        cmd.arg("-batchmode");
                        if !need_gpu {
                            cmd.arg("-nographics");
                        }
                        cmd.arg("-projectPath")
                            .arg(clone)
                            .arg("-executeMethod")
                            .arg("KaihenFactory.Batch.InspectPrefabs")
                            .arg("-quit")
                            .arg("-logFile")
                            .arg(&inspect_log)
                            .stdin(Stdio::null());
                        let status = cmd
                            .status()
                            .map_err(|e| format!("Failed to run Unity inspect: {e}"))?;
                        if status.success() && inspect_res_path.is_file() {
                            let res_obj = read_json(&inspect_res_path)?;
                            if let Some(items) = res_obj.get("items").and_then(Value::as_array) {
                                for entry in items {
                                    let mut ent = entry.clone();
                                    if let Some(ck) = ent.get("cache_key").and_then(Value::as_str).map(str::to_owned) {
                                        if unipeek_keys.contains(&ck)
                                            && ent.get("preview_png").and_then(Value::as_bool) != Some(true)
                                        {
                                            ent["preview_png"] = json!(true);
                                            ent["preview_source"] = json!("unipeek");
                                            ent["preview_reason"] = json!("");
                                        }
                                        cached_entries.insert(ck, ent);
                                    }
                                }
                            }
                            let save_ver = if cached_version == 2 { 2 } else { INSPECTOR_VERSION };
                            save_json(
                                &cache_path,
                                &json!({ "inspector_version": save_ver, "entries": cached_entries }),
                            )?;
                            println!("Prefab詳細検査バッチ {}/{total} 完了", b_idx + 1);
                        } else {
                            all_batches_ok = false;
                            let log_txt = fs::read_to_string(&inspect_log).unwrap_or_default();
                            if log_txt.contains("Scripts have compiler errors.")
                                || log_txt.contains("No valid Unity Editor license")
                            {
                                abort_batches = true;
                            }
                            eprintln!(
                                "Prefab詳細検査バッチ {}/{total} が終了コード {:?} で停止しました（ログ: {}）",
                                b_idx + 1,
                                status.code(),
                                inspect_log.display()
                            );
                        }
                    }
                    Ok(())
                })();
                if let Err(e) = batch_res {
                    all_batches_ok = false;
                    eprintln!("Prefab詳細検査バッチ {}/{total} エラー: {e}", b_idx + 1);
                }
            }
            let final_ver = if all_batches_ok || cached_version == 0 {
                INSPECTOR_VERSION
            } else {
                cached_version
            };
            save_json(
                &cache_path,
                &json!({ "inspector_version": final_ver, "entries": cached_entries }),
            )?;
        }
    }

    let active_rows: Vec<Value> = targets
        .keys()
        .filter_map(|ck| cached_entries.get(ck).cloned())
        .collect();
    let hash = ndjson_write_owned(&ndjson_path, &active_rows)?;
    Ok((ndjson_path.to_string_lossy().into_owned(), hash))
}

fn database_stamp(path: &Path) -> Result<Value, String> {
    let st = fs::metadata(path).map_err(|e| e.to_string())?;
    Ok(json!([
        st.len(),
        mtime_ns(&st) as i64,
        file_inode(&st),
        file_dev(&st)
    ]))
}

fn sync_fingerprint(
    booth: &Path,
    unity: &Path,
    target: &Path,
    source_hashes: &[String],
    pub_inputs: &PublicInputs,
    platform_support: &Value,
) -> Result<String, String> {
    let dbt_sha = dbt_pipeline::dbt_source_sha256()?;
    let payload = json!({
        "roots": [booth.to_string_lossy(), unity.to_string_lossy(), target.to_string_lossy()],
        "engine": format!("rust-duckdb-rs-{}", env!("CARGO_PKG_VERSION")),
        "dbt_source_sha256": dbt_sha,
        "public": [
            VRCATALOGUE_REV,
            pub_inputs.dictionary_error,
            pub_inputs.compatibility_error,
            MOCHIFITTER_REV,
            pub_inputs.profile_error,
            pub_inputs.free_catalog_error,
            pub_inputs.knowledge_error,
        ],
        "platform_support": platform_support,
        "inputs": source_hashes,
    });
    let bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    Ok(sha256_hex(&bytes))
}

fn unchanged_publication(
    catalog_path: &Path,
    db_path: &Path,
    unity: &Path,
    target: &Path,
    fingerprint: &str,
) -> Option<(usize, usize)> {
    let wal_path = PathBuf::from(format!("{}.wal", db_path.display()));
    if !catalog_path.is_file() || !db_path.is_file() || wal_path.exists() {
        return None;
    }
    let catalog = read_json(catalog_path).ok()?;
    let db_stamp = database_stamp(db_path).ok()?;
    if catalog.get("sync_fingerprint").and_then(Value::as_str) != Some(fingerprint)
        || catalog.get("database_stamp") != Some(&db_stamp)
        || catalog.get("duckdb_path").and_then(Value::as_str) != Some(db_path.to_string_lossy().as_ref())
        || catalog.get("vault_path").and_then(Value::as_str) != Some(target.to_string_lossy().as_ref())
    {
        return None;
    }
    let owner = safe_rel(target, ".kaihenfactory-vault.json").ok()?;
    if !owner.is_file() {
        return None;
    }
    let manifest = read_json(&owner).ok()?;
    if manifest.get("unity_project_root").and_then(Value::as_str)
        != Some(unity.to_string_lossy().as_ref())
    {
        return None;
    }
    let files = manifest.get("files")?.as_object()?;
    if files.is_empty() || !files.contains_key("index.md") {
        return None;
    }
    for (relative, expected) in files {
        let exp_str = expected.as_str()?;
        let path = safe_rel(target, relative).ok()?;
        if !path.is_file() || hash_file_hex(&path).ok().as_deref() != Some(exp_str) {
            return None;
        }
    }
    let products_len = catalog.get("products")?.as_array()?.len();
    Some((products_len, files.len()))
}

pub fn vault(
    unity: &Path,
    target: &Path,
    documents: &BTreeMap<String, String>,
) -> Result<(), String> {
    let owner = safe_rel(target, ".kaihenfactory-vault.json")?;
    let previous = if owner.exists() {
        Some(read_json(&owner)?)
    } else {
        None
    };
    if previous.is_none() && (target.join("index.md").exists() || target.join("wiki").exists()) {
        return Err(format!("未管理のVaultを保護して停止しました: {}", target.display()));
    }
    if let Some(ref prev) = previous {
        if prev.get("unity_project_root").and_then(Value::as_str)
            != Some(unity.to_string_lossy().as_ref())
        {
            return Err(format!("Vaultが別のUnityプロジェクトに属します: {}", target.display()));
        }
    }
    let old: Map<String, Value> = previous
        .as_ref()
        .and_then(|p| p.get("files").and_then(Value::as_object))
        .cloned()
        .unwrap_or_default();

    let mut hashes: Map<String, Value> = Map::new();
    for (rel, text) in documents {
        hashes.insert(rel.clone(), Value::String(sha256_hex(text.as_bytes())));
    }

    let mut all_keys: BTreeSet<String> = old.keys().cloned().collect();
    all_keys.extend(documents.keys().cloned());
    let mut changes: Vec<String> = Vec::new();
    for rel in all_keys {
        let path = safe_rel(target, &rel)?;
        let current_hash = if path.exists() {
            let h = hash_file_hex(&path)?;
            if old.get(&rel).and_then(Value::as_str) != Some(h.as_str()) {
                return Err(format!(
                    "未管理または編集されたVaultファイルを保護して停止しました: {}",
                    path.display()
                ));
            }
            Some(h)
        } else {
            None
        };
        if documents.contains_key(&rel)
            && current_hash.as_deref() != hashes.get(&rel).and_then(Value::as_str)
        {
            changes.push(rel);
        }
    }
    for rel in changes {
        let path = safe_rel(target, &rel)?;
        write_atomic(&path, documents[&rel].as_bytes())?;
    }

    let resolved_target = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    for rel in old.keys() {
        if documents.contains_key(rel) {
            continue;
        }
        let removed = safe_rel(target, rel)?;
        let _ = fs::remove_file(&removed);
        let mut parent_opt = removed.parent().and_then(|p| fs::canonicalize(p).ok());
        while let Some(parent) = parent_opt {
            if parent == resolved_target || !parent.is_dir() {
                break;
            }
            if let Ok(rel_parent) = parent.strip_prefix(&resolved_target) {
                if rel_parent
                    .components()
                    .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
                {
                    break;
                }
            }
            if fs::remove_dir(&parent).is_err() {
                break;
            }
            parent_opt = parent.parent().map(Path::to_path_buf);
        }
    }
    save_json(
        &owner,
        &json!({
            "unity_project_root": unity.to_string_lossy(),
            "files": hashes,
        }),
    )?;
    Ok(())
}

fn is_3d_category(category: Option<&str>) -> bool {
    let Some(cat) = category.map(str::trim) else {
        return false;
    };
    cat.to_ascii_uppercase().starts_with("3D") && cat != "3D環境・ワールド"
}

fn is_outfit_category(category: Option<&str>) -> bool {
    let Some(cat) = category.map(str::trim) else {
        return false;
    };
    matches!(cat, "3D衣装" | "3D靴" | "3D衣装・装飾品")
}

fn folder_has_unitypackage(folder: &Path) -> Result<bool, String> {
    if !no_links(folder) || !folder.is_dir() {
        return Ok(false);
    }
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let p = entry.path();
            if !no_links(&p) {
                return Err("Unsafe link in BOOTH folder".into());
            }
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("unitypackage"))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub fn parse_booth_item_url(raw: &str) -> Result<(String, String), String> {
    let cleaned = raw.trim();
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    let re = URL_RE.get_or_init(|| {
        Regex::new(r"^https://booth\.pm/(?:ja|en)/items/([0-9]+)/?$").unwrap()
    });
    let Some(caps) = re.captures(cleaned) else {
        return Err(
            "BOOTHの商品URLではありません。https://booth.pm/ja/items/<数字> の形式で入力してください。 次の操作: ブラウザのBOOTH商品ページのURLをコピーして入力し直してください。"
                .into(),
        );
    };
    let product_id = caps.get(1).expect("product id capture").as_str().to_owned();
    Ok((product_id.clone(), format!("https://booth.pm/ja/items/{product_id}")))
}

fn reserved_download_progress(
    booth: &Path,
    meta: &BTreeMap<String, Value>,
    product_id: &str,
) -> (&'static str, &'static str, &'static str) {
    let mut has_folder = false;
    let mut has_package = false;
    for (folder_name, rec) in meta {
        if rec.get("product_id").and_then(Value::as_str) != Some(product_id) {
            continue;
        }
        let folder = booth.join(folder_name);
        if folder.is_dir() {
            has_folder = true;
            if no_links(&folder) && folder_has_unitypackage(&folder).unwrap_or(false) {
                has_package = true;
                break;
            }
        }
    }
    if has_package {
        (
            "downloaded",
            "BOOTH保存先にダウンロード済みです。",
            "「再同期」を押すと衣装として一覧へ反映されます。",
        )
    } else if has_folder {
        (
            "needs_repair",
            "フォルダはありますが .unitypackage が見つかりません。",
            "公式BOOTH Library Managerで再ダウンロードするか、.unitypackage を配置して「再同期」を押してください。",
        )
    } else {
        (
            "waiting_for_download",
            "BOOTH保存先にまだダウンロードされていません。",
            "公式BOOTH Library Managerで商品をダウンロードし、BOOTH保存先へ保存したあと「再同期」を押してください。",
        )
    }
}

fn normalize_reserved_downloads(
    booth: &Path,
    meta: &BTreeMap<String, Value>,
    raw_reserved: &[Value],
) -> Vec<Value> {
    let mut by_pid: BTreeMap<u64, Value> = BTreeMap::new();
    for row in raw_reserved {
        let Some(pid) = row.get("product_id").and_then(Value::as_str) else {
            continue;
        };
        if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok((parsed_pid, canonical)) = parse_booth_item_url(
            row.get("booth_url").and_then(Value::as_str).unwrap_or(""),
        ) else {
            continue;
        };
        if parsed_pid != pid {
            continue;
        }
        let (state, reason, next_action) = reserved_download_progress(booth, meta, pid);
        let title = row
            .get("title")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(pid);
        let reserved_at = row
            .get("reserved_at_utc")
            .and_then(Value::as_str)
            .unwrap_or("");
        by_pid.insert(
            pid.parse().unwrap_or(0),
            json!({
                "product_id": pid,
                "title": title,
                "booth_url": canonical,
                "reserved_at_utc": reserved_at,
                "state": state,
                "reason": reason,
                "next_action": next_action,
            }),
        );
    }
    by_pid.into_values().collect()
}

fn reserved_summary(reserved: &[Value]) -> (usize, usize, usize, usize) {
    let waiting = reserved
        .iter()
        .filter(|row| row.get("state").and_then(Value::as_str) == Some("waiting_for_download"))
        .count();
    let repair = reserved
        .iter()
        .filter(|row| row.get("state").and_then(Value::as_str) == Some("needs_repair"))
        .count();
    let downloaded = reserved
        .iter()
        .filter(|row| row.get("state").and_then(Value::as_str) == Some("downloaded"))
        .count();
    (reserved.len(), waiting, repair, downloaded)
}

pub fn build_download_queue(
    root: &Path,
    booth: &Path,
    catalog: &Value,
) -> Result<Value, String> {
    build_download_queue_inner(root, booth, catalog, &[])
}

fn build_download_queue_inner(
    root: &Path,
    booth: &Path,
    catalog: &Value,
    reserved_downloads: &[Value],
) -> Result<Value, String> {
    let meta = booth_metadata(root)?;
    let mut unfetched_registered: Vec<(bool, bool, bool, u64, Value)> = Vec::new();
    static FOLDER_RE: OnceLock<Regex> = OnceLock::new();
    let folder_re = FOLDER_RE.get_or_init(|| Regex::new(r"^b[0-9]+$").unwrap());

    for (folder_name, rec) in &meta {
        if !folder_re.is_match(folder_name) {
            continue;
        }
        let pid_str = rec.get("product_id").and_then(Value::as_str).unwrap_or("");
        if pid_str.is_empty() || !pid_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let folder = booth.join(folder_name.as_str());
        let reason = if !no_links(&folder) || !folder.is_dir() {
            "not_in_booth_dir"
        } else if !folder_has_unitypackage(&folder)? {
            "no_unitypackage"
        } else {
            continue;
        };
        let category = rec
            .get("product_type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let name = rec
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(folder_name.as_str())
            .to_owned();
        let is_outfit = is_outfit_category(category.as_deref());
        let is_3d = is_3d_category(category.as_deref());
        let pid_num: u64 = pid_str.parse().unwrap_or(0);
        unfetched_registered.push((
            !is_outfit,
            !is_3d,
            reason != "not_in_booth_dir",
            pid_num,
            json!({
                "product_id": pid_str,
                "name": name,
                "category": category,
                "booth_url": format!("https://booth.pm/ja/items/{pid_str}"),
                "reason": reason,
            }),
        ));
    }
    unfetched_registered.sort_by(|a, b| (a.0, a.1, a.2, a.3).cmp(&(b.0, b.1, b.2, b.3)));
    let unfetched_items: Vec<Value> = unfetched_registered.into_iter().map(|x| x.4).collect();

    let mut free_candidates = Vec::new();
    if let Some(arr) = catalog.get("free_booth_candidates").and_then(Value::as_array) {
        for row in arr {
            let dc = row.get("discovery_class").and_then(Value::as_str).unwrap_or("");
            let matched: Vec<String> = row
                .get("matched_avatar_names")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().filter(|s| !s.trim().is_empty()).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if !matches!(dc, "free_avatar" | "matched_owned_avatar") && matched.is_empty() {
                continue;
            }
            let pid = row.get("product_id").and_then(Value::as_str).unwrap_or("");
            let url = row.get("booth_url").and_then(Value::as_str).unwrap_or("");
            if pid.is_empty() || url.is_empty() {
                continue;
            }
            free_candidates.push(json!({
                "product_id": pid,
                "title": row.get("title").and_then(Value::as_str).unwrap_or(""),
                "booth_url": url,
                "discovery_class": dc,
                "matched_avatar_names": matched,
            }));
        }
    }

    let mut mochifitter_recommended = Vec::new();
    if let Some(arr) = catalog.get("mochifitter_free_targets").and_then(Value::as_array) {
        for row in arr {
            if row.get("owned_avatar").and_then(Value::as_bool) != Some(true)
                || row.get("missing_local").and_then(Value::as_bool) != Some(true)
            {
                continue;
            }
            mochifitter_recommended.push(json!({
                "profile_id": row.get("profile_id").and_then(Value::as_str).unwrap_or(""),
                "avatar_name": row.get("avatar_name").and_then(Value::as_str).unwrap_or(""),
                "download_url": row.get("download_url").and_then(Value::as_str),
                "priority_reason": row.get("priority_reason").and_then(Value::as_str).unwrap_or(""),
            }));
        }
    }

    let three_d_count = unfetched_items
        .iter()
        .filter(|i| is_3d_category(i["category"].as_str()))
        .count();
    let outfit_count = unfetched_items
        .iter()
        .filter(|i| is_outfit_category(i["category"].as_str()))
        .count();
    let reserved = normalize_reserved_downloads(booth, &meta, reserved_downloads);
    let (reserved_total, reserved_waiting, reserved_repair, reserved_downloaded) =
        reserved_summary(&reserved);

    Ok(json!({
        "schema_version": 1,
        "unfetched_registered": unfetched_items,
        "free_candidates": free_candidates,
        "mochifitter_recommended": mochifitter_recommended,
        "reserved_downloads": reserved,
        "summary": {
            "unfetched_registered_total": unfetched_items.len(),
            "unfetched_registered_3d": three_d_count,
            "unfetched_registered_outfit": outfit_count,
            "free_candidates_total": free_candidates.len(),
            "mochifitter_recommended_total": mochifitter_recommended.len(),
            "reserved_downloads_total": reserved_total,
            "reserved_downloads_waiting": reserved_waiting,
            "reserved_downloads_needs_repair": reserved_repair,
            "reserved_downloads_downloaded": reserved_downloaded,
            "generated_at_utc": Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true),
        },
    }))
}

pub fn write_download_queue(
    root: &Path,
    booth: &Path,
    data: &Path,
    catalog: &Value,
) -> Result<Value, String> {
    let queue_path = safe_rel(data, "download-queue.json")?;
    let reserved = if queue_path.is_file() {
        read_json(&queue_path)
            .ok()
            .and_then(|v| v.get("reserved_downloads").and_then(Value::as_array).cloned())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let queue = build_download_queue_inner(root, booth, catalog, &reserved)?;
    save_json(&queue_path, &queue)?;
    Ok(queue)
}

fn query_json_rows(conn: &Connection, sql: &str) -> Result<Vec<Value>, String> {
    let wrapped = format!("SELECT to_json(t)::varchar FROM ({sql}) t");
    let mut stmt = conn
        .prepare(&wrapped)
        .map_err(|e| format!("DuckDB prepare error: {e}"))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| format!("DuckDB query error: {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        let raw = r.map_err(|e| format!("DuckDB row error: {e}"))?;
        let val: Value = serde_json::from_str(&raw)
            .map_err(|e| format!("DuckDB row JSON parse error: {e}"))?;
        out.push(val);
    }
    Ok(out)
}

/// Same text as Unity's Batch writes for a public request.
pub const PUBLIC_VISIBILITY_NOTE: &str = "Public requested. VRChat saves a new upload as Private; change the visibility yourself on VRChat after upload.";

/// Rewrite receipts made for the retired third-party uploader, once.
pub fn migrate_result_receipts(unity: &Path) -> Result<(), String> {
    let directory = safe_rel(unity, ".kaihenfactory/results")?;
    if !directory.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(&directory).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path.extension().is_some_and(|e| e == "json") {
            continue;
        }
        if !no_links(&path) {
            return Err("Unsafe history file".into());
        }
        let mut row = read_json(&path)?;
        if row.get("state").and_then(Value::as_str) != Some("cau_registered") {
            continue;
        }
        let Some(object) = row.as_object_mut() else {
            continue;
        };
        for key in ["upload_setting_id", "setting_sha256", "setting_meta_sha256"] {
            object.remove(key);
        }
        object.insert("state".into(), Value::String("upload_ready".into()));
        if object
            .get("visibility_note")
            .and_then(Value::as_str)
            .is_some_and(|note| note.contains("CAU"))
        {
            object.insert("visibility_note".into(), Value::String(PUBLIC_VISIBILITY_NOTE.into()));
        }
        save_json(&path, &row)?;
    }
    Ok(())
}

pub fn refresh_locked(
    root: &Path,
    booth: &Path,
    unity: &Path,
    data: &Path,
    db_dir: &Path,
    target: &Path,
    cached_public: Option<PublicInputs>,
) -> Result<PublicInputs, String> {
    let platform_support = check_platform_support_for_unity(root, unity);
    println!("KAIHEN_PROGRESS: (1/5) 保存先の安全性を確認中...");
    let owner = safe_rel(db_dir, ".kaihenfactory-db.json")?;
    if owner.is_file() {
        if read_json(&owner)?
            .get("unity_project_root")
            .and_then(Value::as_str)
            != Some(unity.to_string_lossy().as_ref())
        {
            return Err(format!("DB保存先が別プロジェクトに属します: {}", db_dir.display()));
        }
    } else if db_dir.exists()
        && (!db_dir.is_dir()
            || fs::read_dir(db_dir)
                .map(|mut d| d.next().is_some())
                .unwrap_or(true))
    {
        return Err(format!("未管理のDB保存先を保護して停止しました: {}", db_dir.display()));
    } else {
        fs::create_dir_all(db_dir).map_err(|e| e.to_string())?;
        save_json(&owner, &json!({ "unity_project_root": unity.to_string_lossy() }))?;
    }

    let db_path = safe_rel(db_dir, "kaihen.duckdb")?;
    let sources = safe_rel(db_dir, "sources")?;
    for name in [
        "products",
        "assets",
        "requests",
        "results",
        "events",
        "prefab_inspections",
        "local_mochifitter_configs",
        "mod_base_overrides",
        "combination_rules",
    ] {
        safe_rel(&sources, &format!("{name}.ndjson"))?;
    }
    ensure_owned_avatar_source_placeholders(&sources)?;
    println!(
        "Unity: {}\nDuckDB: {}\nVault: {}",
        unity.display(),
        db_path.display(),
        target.display()
    );
    let local = unity.join(".kaihenfactory");
    if !no_links(&local) {
        return Err("Unsafe history root".into());
    }
    println!("KAIHEN_PROGRESS: (2/5) BOOTHの購入商品と対応情報を読み込み中...");

    let extract_ndjson = |name: &str, rows: &[Value]| -> Result<String, String> {
        let path = safe_rel(&sources, &format!("{name}.ndjson"))?;
        ndjson_write_owned(&path, rows)
    };

    let prev_assets = safe_rel(&sources, "assets.ndjson")?;

    let (
        public_res,
        history_res,
        asset_res,
        mf_local_res,
        products_res,
    ) = std::thread::scope(|s| {
        let pub_handle = cached_public.is_none().then(|| {
            s.spawn(|| merge_public_inputs(&sources, unity, db_dir, &extract_ndjson))
        });
        let hist_handle = s.spawn(|| -> Result<(Vec<String>, Vec<Value>), String> {
            let req_rows = history_rows(&local.join("requests"), true)?;
            let res_rows = current_results(unity, &local.join("results"))?;
            let ev_rows = current_events(unity, &local.join("events"))?;
            let mb_rows = load_mod_base_override_rows(unity)?;
            let cr_rows = load_combination_rule_rows(unity)?;
            let hashes = vec![
                extract_ndjson("requests", &req_rows)?,
                extract_ndjson("results", &res_rows)?,
                extract_ndjson("events", &ev_rows)?,
                extract_ndjson("mod_base_overrides", &mb_rows)?,
                extract_ndjson("combination_rules", &cr_rows)?,
            ];
            Ok((hashes, req_rows))
        });
        let asset_handle = s.spawn(|| -> Result<(String, BTreeMap<String, Value>), String> {
            let rows = scan_unity_assets(unity, Some(&prev_assets))?;
            let mut targets = BTreeMap::new();
            for row in &rows {
                collect_asset_inspections(row, &sources, &mut targets)?;
            }
            let h = extract_ndjson("assets", &rows)?;
            Ok((h, targets))
        });
        let mf_handle = s.spawn(|| -> Result<String, String> {
            let rows = local_mochifitter_configs(unity)?;
            extract_ndjson("local_mochifitter_configs", &rows)
        });
        let prod_res = (|| -> Result<(String, BTreeMap<String, Value>), String> {
            let rows = product_rows(root, booth, &sources)?;
            let mut targets = BTreeMap::new();
            for row in &rows {
                collect_product_inspections(row, &sources, &mut targets)?;
            }
            let h = extract_ndjson("products", &rows)?;
            Ok((h, targets))
        })();

        let pub_out = pub_handle.map(|h| h.join().unwrap_or_else(|_| Err("public thread panic".into())));
        let hist_out = hist_handle.join().unwrap_or_else(|_| Err("history thread panic".into()));
        let asset_out = asset_handle.join().unwrap_or_else(|_| Err("asset thread panic".into()));
        let mf_out = mf_handle.join().unwrap_or_else(|_| Err("mf_local thread panic".into()));
        (pub_out, hist_out, asset_out, mf_out, prod_res)
    });

    let (product_hash, mut targets) = products_res?;
    let (asset_hash, asset_targets) = asset_res?;
    for (k, v) in asset_targets {
        targets.insert(k, v);
    }
    let mf_local_hash = mf_local_res?;
    let (history_hashes, request_rows_list) = history_res?;
    let mut source_hashes = vec![product_hash, asset_hash, mf_local_hash];
    source_hashes.extend(history_hashes);

    let pub_inputs = match (cached_public, public_res) {
        (Some(p), _) => p,
        (None, Some(res)) => {
            println!("KAIHEN_PROGRESS: (3/5) 公開対応表と手持ち資産を照合中...");
            res?.0
        }
        (None, None) => unreachable!(),
    };
    let (_, inspection_hash) =
        sync_prefab_inspections(root, booth, unity, data, db_dir, &sources, &targets)?;
    targets.clear();
    source_hashes.push(inspection_hash);
    source_hashes.extend(pub_inputs.public_hashes.clone());

    if let Some(ref e) = pub_inputs.profile_error {
        eprintln!("MochiFitter公開一覧の取得失敗: {e}");
    }
    if let Some(ref e) = pub_inputs.free_catalog_error {
        eprintln!("無料BOOTH公開カタログの取得警告: {e}");
    }
    if let Some(ref e) = pub_inputs.knowledge_error {
        eprintln!("公開知見の取得警告: {e}");
    }
    if let Some(ref e) = pub_inputs.dictionary_error {
        eprintln!("Public dictionary unavailable; using local BOOTH categories: {e}");
    }
    if let Some(ref e) = pub_inputs.compatibility_error {
        eprintln!("Public compatibility unavailable: {e}");
    }

    let catalog_path = safe_rel(data, "catalog.json")?;
    let fingerprint = sync_fingerprint(
        booth,
        unity,
        target,
        &source_hashes,
        &pub_inputs,
        &platform_support,
    )?;
    if let Some((products, documents)) =
        unchanged_publication(&catalog_path, &db_path, unity, target, &fingerprint)
    {
        let cached_catalog = read_json(&catalog_path).unwrap_or_else(|_| json!({}));
        write_download_queue(root, booth, data, &cached_catalog)?;
        println!("DuckDB: {}\nObsidian Vault: {}", db_path.display(), target.display());
        println!(
            "KAIHEN_SYNC_RESULT: 変更なし：商品 {products}件・Vault {documents}ファイル（dbt再構築なし）"
        );
        return Ok(pub_inputs);
    }

    println!("KAIHEN_PROGRESS: (4/5) 商品一覧と記録ノートを作成中...");
    let cfg = dbt_pipeline::PipelineConfig {
        data_root: db_dir.to_path_buf(),
        vrcatalogue_root: pub_inputs.dictionary.clone(),
        vrcatalogue_ready: pub_inputs.dictionary_error.is_none(),
        compatibility_ready: pub_inputs.compatibility_error.is_none(),
        db_path: Some(db_path.clone()),
    };
    dbt_pipeline::run_pipeline(&cfg)?;

    let mut filtered_requests: Vec<Value> = request_rows_list
        .into_iter()
        .filter(|r| {
            matches!(
                r.get("decision").and_then(Value::as_str),
                Some("accepted" | "cancelled" | "dismissed")
            )
        })
        .collect();
    filtered_requests.sort_by(|a, b| {
        let sa = a.get("saved_at_ns").and_then(Value::as_i64).unwrap_or(0);
        let sb = b.get("saved_at_ns").and_then(Value::as_i64).unwrap_or(0);
        let ia = a.get("selection_id").and_then(Value::as_str).unwrap_or("");
        let ib = b.get("selection_id").and_then(Value::as_str).unwrap_or("");
        (sb, ib).cmp(&(sa, ia))
    });

    let mut catalog = Map::new();
    catalog.insert("schema_version".into(), json!(1));
    catalog.insert("dictionary_error".into(), json!(pub_inputs.dictionary_error));
    catalog.insert("compatibility_error".into(), json!(pub_inputs.compatibility_error));
    catalog.insert("profile_error".into(), json!(pub_inputs.profile_error));
    catalog.insert("free_catalog_error".into(), json!(pub_inputs.free_catalog_error));
    catalog.insert("knowledge_error".into(), json!(pub_inputs.knowledge_error));
    let fail_closed = compatibility_dictionary::source_fail_closed(
        pub_inputs.dictionary_error.as_deref(),
        pub_inputs.compatibility_error.as_deref(),
        pub_inputs.profile_error.as_deref(),
        pub_inputs.free_catalog_error.as_deref(),
    );
    catalog.insert(
        "compatibility_dictionary_fail_closed".into(),
        fail_closed.as_ref().map(|f| f.to_json()).unwrap_or(Value::Null),
    );
    catalog.insert("platform_support".into(), platform_support);
    catalog.insert("duckdb_path".into(), json!(db_path.to_string_lossy()));
    catalog.insert("vault_path".into(), json!(target.to_string_lossy()));
    catalog.insert("requests".into(), Value::Array(filtered_requests));

    let documents: BTreeMap<String, String> = {
        let db = Connection::open(&db_path)
            .map_err(|e| format!("Failed to open DuckDB {}: {e}", db_path.display()))?;
        let queries: [(&str, &str); 14] = [
            ("products", "select product_key, name, product_id, product_type, selection_role, selection_action, can_select_avatar, can_add_item, can_remove_item, is_selectable, selection_block_reason, selection_status, card_subtitle, selectable_prefab_count, listed_outfit_count, image_uri, package_count, [struct_pack(package_path := pkg.package_path, source := pkg.source, sha256 := pkg.sha256, prefabs := pkg.prefabs, inspection_error := pkg.inspection_error) for pkg in coalesce(packages, [])] as packages, previous_avatar, last_avatar, previous_item, single_prefab, default_avatar_prefab, default_item_prefab, triggers_base_clothing_strip, strip_trigger_prefab_guids, known_combinations, listed_avatar_product_ids from main.mart_products order by product_key"),
            ("combinations", "select avatar_product_key, item_product_key, compatibility_tier, compatibility_label, applicability, fit_mode, source_character, target_character, profile_id, source_avatar_product_id, source_profile_id, target_profile_id, source_profile_owned, target_profile_owned, source_profile_free, target_profile_free, mochifitter_profiles_owned, evidence, evidence_source, used_before, item_package_source, item_package_sha256, item_prefab_guid, item_prefab_path, avatar_prefab_guid from main.mart_combinations order by avatar_product_key, item_product_key, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end, item_prefab_guid"),
            ("overview", "select metric, category, count from main.mart_overview order by metric, category"),
            ("mochifitter_profiles", "select m.* exclude (avatar_name, avatar_name_key), coalesce(nullif(t.avatar_name, ''), m.avatar_name, '') as avatar_name, coalesce(nullif(t.avatar_name_key, ''), m.avatar_name_key, '') as avatar_name_key, (coalesce(t.product_saved, false) or exists (select 1 from main.mart_products p where p.product_id = m.download_product_id and p.saved is true and starts_with(p.product_key, 'local:'))) as product_saved, coalesce(t.installed_locally, false) as installed_locally from main.stg_mochifitter__profiles m left join (select profile_id, max(avatar_name) as avatar_name, max(avatar_name_key) as avatar_name_key, bool_or(coalesce(product_saved, false)) as product_saved, bool_or(coalesce(installed_locally, false)) as installed_locally from main.mart_mochifitter_free_targets group by profile_id) t on t.profile_id = m.profile_id order by m.avatar_product_id, m.free desc, m.official desc, m.profile_id"),
            ("mod_bases", "select avatar_product_key, avatar_product_id, avatar_name, prefab_guid, prefab_path, is_mod_base_variant, has_override, strip_base_clothing, char_key, recommended_remove_objects, recommended_keep_objects, nodes from main.mart_avatar_mod_bases order by avatar_product_key, is_mod_base_variant desc, prefab_path"),
            ("combination_rules", "select rule_id, avatar_product_key, avatar_prefab_guid, item_product_key, item_prefab_guid, strip_base_clothing, mod_base_remove_objects, mod_base_keep_objects, remove_objects, item_remove_objects, overrides, floor_adjust_offset, note, source, updated_at, specificity_rank from main.mart_combination_rules order by specificity_rank desc, (source = 'user_saved') desc, updated_at desc, rule_id asc"),
            ("mochifitter_free_targets", "select profile_id, avatar_product_id, avatar_product_key, avatar_name, avatar_name_key, profile_version, download_product_id, download_url, download_host, url_kind, free, official, forward, reverse, owned_avatar, product_saved, installed_locally, missing_local, convertible_item_count, priority_score, priority_reason from main.mart_mochifitter_free_targets order by priority_score desc, avatar_name, profile_id"),
            ("outfit_suggestion_cards", OUTFIT_SUGGESTION_CARDS_SQL),
            ("free_booth_candidates", "select product_id, title, category, selection_role, discovery_class, like_count, quest_compatible, compatible_avatars, author, thumbnail_url, booth_url, matched_avatar_keys, matched_avatar_names, matched_count from main.mart_free_candidates order by discovery_priority, matched_count desc, like_count desc, product_id asc limit 120"),
            ("update_targets", "select selection_id, avatar_product_key, avatar_name, platforms, blueprint_id, pending_updates from main.mart_update_targets order by saved_at_ns desc nulls last, selection_id"),
            ("uploads", "select * from main.mart_uploads order by selection_id, platform"),
            ("proposals", "select * from main.mart_proposals order by (decision = 'proposed') desc, proposal_score desc, selection_id"),
            ("issues", "select issue_id, event_type, state, selection_id, stage, stage_label, error_code, target_guid, symptom, symptom_summary, symptom_detail, occurrences, resolution, last_event_id, occurrence_source, missing_guids, referenced_by, missing_prerequisites, resume_condition, condition_hash, public_remedy_candidates from main.mart_issues order by (state = 'open') desc, occurrences desc, issue_id"),
            ("public_knowledge", "select entry_id, kind, source_url, source_title, published_at, updated_at, tool_name, tool_version, installed_version, update_available, symptom, apply_condition, remedy_candidates, error_codes, stage, evidence_type, outfit_product_id, avatar_product_id from main.stg_public__knowledge order by kind, update_available desc, published_at desc nulls last, entry_id"),
        ];
        for (name, sql) in queries {
            let rows = query_json_rows(&db, sql)?;
            catalog.insert(name.into(), Value::Array(rows));
        }
        catalog.insert(
            "compatibility_dictionary".into(),
            Value::Array(compatibility_dictionary::query_catalog_rows(&db)?),
        );
        // Keep the filesystem observation time for deterministic "recently added" ordering
        // without widening any dbt staging schema.
        let ndjson = safe_rel(&sources, "products.ndjson")?;
        if let Ok(file) = File::open(&ndjson) {
            let mut added: HashMap<String, i64> = HashMap::new();
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                if let Ok(row) = serde_json::from_str::<Value>(&line) {
                    if let (Some(key), Some(ns)) = (
                        row.get("product_key").and_then(Value::as_str),
                        row.get("added_at_ns").and_then(Value::as_i64),
                    ) {
                        added.insert(key.to_owned(), ns);
                    }
                }
            }
            if let Some(Value::Array(products)) = catalog.get_mut("products") {
                for product in products {
                    if let Some(key) = product.get("product_key").and_then(Value::as_str) {
                        if let Some(ns) = added.get(key) {
                            if let Some(obj) = product.as_object_mut() {
                                obj.insert("added_at_ns".into(), json!(ns));
                            }
                        }
                    }
                }
            }
        }
        let mut docs = BTreeMap::new();
        for (p, c) in dbt_pipeline::read_vault_files_from_conn(&db)? {
            docs.insert(p, c);
        }
        db.execute_batch("CHECKPOINT;")
            .map_err(|e| format!("DuckDB CHECKPOINT error: {e}"))?;
        docs
    };

    catalog.insert("sync_fingerprint".into(), Value::String(fingerprint));
    catalog.insert("database_stamp".into(), database_stamp(&db_path)?);
    let catalog_val = Value::Object(catalog);

    println!("KAIHEN_PROGRESS: (5/5) 記録ノートを保存中...");
    vault(unity, target, &documents)?;
    println!("KAIHEN_PROGRESS: (5/5) アプリの一覧を更新中...");
    let catalog_bytes = serde_json::to_vec(&catalog_val).map_err(|e| e.to_string())?;
    write_atomic(&catalog_path, &catalog_bytes)?;
    write_download_queue(root, booth, data, &catalog_val)?;

    let product_count = catalog_val["products"].as_array().map(|a| a.len()).unwrap_or(0);
    println!("DuckDB: {}", db_path.display());
    println!("Obsidian Vault: {}", target.display());
    println!("GUI catalog: {}", data.join("catalog.json").display());
    println!(
        "KAIHEN_SYNC_RESULT: 同期完了：商品 {product_count}件・Vault {}ファイル",
        documents.len()
    );
    Ok(pub_inputs)
}

/// Owned-avatar sources are refreshed by the Python sync (`src/kaihenfactory/owned_avatar_sources.py`).
/// This runtime only makes their dbt inputs resolvable: a missing file becomes an empty source whose
/// status row says it was not read here. Existing files are never overwritten, so data written by the
/// Python sync is kept.
fn ensure_owned_avatar_source_placeholders(sources: &Path) -> Result<(), String> {
    const OWNED: [&str; 4] = [
        "booth_library_items",
        "mochifitter_community_sheet",
        "booth_item_demand",
        "booth_profile_search",
    ];
    for name in OWNED {
        let path = safe_rel(sources, &format!("{name}.ndjson"))?;
        if !path.exists() {
            ndjson_write_owned(&path, &[])?;
        }
    }
    let status = safe_rel(sources, "owned_source_status.ndjson")?;
    if !status.exists() {
        let rows: Vec<Value> = OWNED
            .iter()
            .map(|name| {
                json!({
                    "source": name,
                    "ready": false,
                    "error": "not refreshed by the Rust runtime; run the owned-avatar sync",
                    "row_count": 0,
                    "checked_on": "",
                })
            })
            .collect();
        ndjson_write_owned(&status, &rows)?;
    }
    Ok(())
}

fn running_blocking_processes() -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let Ok(out) = hidden_command("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .stdin(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut found = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let trimmed = line.trim();
        if let Some(first) = trimmed.split(',').next() {
            let image = first.trim_matches('"').trim().to_ascii_lowercase();
            if image == "kaihenfactory.exe" || image == "unity.exe" {
                found.insert(image);
            }
        }
    }
    found.into_iter().collect()
}

fn background_busy_reason(unity: &Path) -> Option<String> {
    if unity_project_is_open(unity) {
        return Some(
            if unity.join("Temp/UnityLockfile").exists() {
                "Temp/UnityLockfile"
            } else {
                "Unity.exe"
            }
            .into(),
        );
    }
    let procs = running_blocking_processes();
    if !procs.is_empty() {
        return Some(procs.join(","));
    }
    None
}

pub fn run_background_sync(root: &Path) -> Result<i32, String> {
    let paths = resolve_paths(root, false)?;
    if let Some(busy) = background_busy_reason(&paths.unity) {
        println!("noop: busy ({busy})");
        return Ok(0);
    }
    let data = safe_rel(&paths.unity, "Library/KaihenFactory")?;
    fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    let _lock = match WriterLock::acquire(&safe_rel(&data, "writer.lock")?, "background-sync") {
        Ok(l) => l,
        Err(Ok(busy)) => {
            println!("noop: busy (writer.lock: {busy})");
            return Ok(0);
        }
        Err(Err(e)) => return Err(e),
    };
    if let Some(busy) = background_busy_reason(&paths.unity) {
        println!("noop: busy ({busy})");
        return Ok(0);
    }
    migrate_result_receipts(&paths.unity)?;
    refresh_locked(
        root,
        &paths.booth,
        &paths.unity,
        &data,
        &paths.db_dir,
        &paths.target,
        None,
    )?;
    println!("KAIHEN_SYNC_COMPLETE");
    Ok(0)
}

#[cfg(test)]
mod download_reservation_tests {
    use super::*;

    fn create_booth_db(path: &Path) -> SqliteConnection {
        let conn = SqliteConnection::open(path).unwrap();
        conn.execute_batch(
            "create table sub_categories (id integer primary key, name text);
             create table booth_items (id integer primary key, name text, sub_category integer, thumbnail_url text);
             create table registered_items (id text primary key, booth_item_id integer);",
        )
        .unwrap();
        conn.execute_batch(
            "insert into sub_categories (id, name) values (1, '3D衣装'), (2, '3D髪型');
             insert into booth_items (id, name, sub_category) values
                 (100, 'Fetched Outfit', 1),
                 (200, 'Pending Hair', 2),
                 (300, 'Missing Outfit', 1),
                 (400, 'Missing Outfit 2', 1);
             insert into registered_items (id, booth_item_id) values
                 ('b100', 100), ('b200', 200), ('b300', 300), ('b400', 400);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn parse_booth_item_url_accepts_only_item_urls_and_canonicalizes() {
        assert_eq!(
            parse_booth_item_url(" https://booth.pm/ja/items/12345/ ").unwrap(),
            ("12345".to_owned(), "https://booth.pm/ja/items/12345".to_owned())
        );
        assert_eq!(
            parse_booth_item_url("https://booth.pm/en/items/0099").unwrap(),
            ("0099".to_owned(), "https://booth.pm/ja/items/0099".to_owned())
        );
        for bad in [
            "",
            "12345",
            "http://booth.pm/ja/items/12345",
            "https://booth.pm/ja/items/",
            "https://booth.pm/ja/items/abc",
            "https://booth.pm/ja/items/123/extra",
            "https://booth.pm/ja/items/123?x=1",
            "https://booth.pm/fr/items/123",
            "https://evil.example/ja/items/123",
        ] {
            let err = parse_booth_item_url(bad).expect_err("invalid URL must fail");
            assert!(err.contains("BOOTHの商品URLではありません"), "{bad:?}: {err}");
        }
    }

    #[test]
    fn write_download_queue_preserves_and_reconciles_reserved_downloads_locally() {
        let root = tempfile::tempdir().unwrap();
        let booth = root.path().join("booth");
        let data = root.path().join("unity/Library/KaihenFactory");
        fs::create_dir_all(booth.join("b100")).unwrap();
        fs::create_dir_all(booth.join("b200")).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(booth.join("b100/outfit.unitypackage"), b"pkg").unwrap();
        fs::write(booth.join("b200/README.txt"), b"docs").unwrap();
        let db_path = root.path().join("booth.db");
        let _conn = create_booth_db(&db_path);
        fs::write(
            root.path().join("config.json"),
            json!({"booth_library_db": db_path.to_string_lossy()}).to_string(),
        )
        .unwrap();
        let catalog = json!({});
        let queue_path = data.join("download-queue.json");

        let first = write_download_queue(root.path(), &booth, &data, &catalog).unwrap();
        let unfetched_ids: Vec<&str> = first["unfetched_registered"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["product_id"].as_str())
            .collect();
        assert_eq!(unfetched_ids.len(), 3, "fetched b100 must be excluded: {unfetched_ids:?}");
        assert!(unfetched_ids.contains(&"200") && unfetched_ids.contains(&"300") && unfetched_ids.contains(&"400"));
        assert_eq!(first["reserved_downloads"].as_array().unwrap().len(), 0);
        assert_eq!(first["summary"]["reserved_downloads_total"], 0);

        let mut queued = read_json(&queue_path).unwrap();
        queued["reserved_downloads"] = json!([
            {"product_id": "400", "title": "Waiting Outfit", "booth_url": "https://booth.pm/ja/items/400", "reserved_at_utc": "t4"},
            {"product_id": "100", "title": "Fetched Outfit", "booth_url": "https://booth.pm/en/items/100/", "reserved_at_utc": "t1"},
            {"product_id": "200", "title": "   ", "booth_url": "https://booth.pm/ja/items/200", "reserved_at_utc": "t2"},
            {"product_id": "300", "title": "Pending Outfit", "booth_url": "https://booth.pm/ja/items/300", "reserved_at_utc": "t3"},
            {"product_id": "bad", "title": "Bad PID", "booth_url": "https://booth.pm/ja/items/1"},
            {"product_id": "555", "title": "Mismatch", "booth_url": "https://booth.pm/ja/items/999"}
        ]);
        save_json(&queue_path, &queued).unwrap();

        let second = write_download_queue(root.path(), &booth, &data, &catalog).unwrap();
        let saved = read_json(&queue_path).unwrap();
        assert_eq!(second, saved);
        let reserved = saved["reserved_downloads"].as_array().unwrap();
        let ids: Vec<&str> = reserved
            .iter()
            .filter_map(|row| row["product_id"].as_str())
            .collect();
        assert_eq!(ids, vec!["100", "200", "300", "400"], "reservations must be sorted and invalid rows ignored");
        assert_eq!(reserved[0]["state"], "downloaded");
        assert_eq!(reserved[0]["booth_url"], "https://booth.pm/ja/items/100");
        assert_eq!(reserved[0]["title"], "Fetched Outfit");
        assert_eq!(reserved[1]["state"], "needs_repair");
        assert_eq!(reserved[1]["title"], "200");
        assert!(reserved[1]["reason"].as_str().unwrap().contains(".unitypackage"));
        assert_eq!(reserved[2]["state"], "waiting_for_download");
        assert_eq!(reserved[3]["state"], "waiting_for_download");
        let summary = &saved["summary"];
        assert_eq!(summary["reserved_downloads_total"], 4);
        assert_eq!(summary["reserved_downloads_waiting"], 2);
        assert_eq!(summary["reserved_downloads_needs_repair"], 1);
        assert_eq!(summary["reserved_downloads_downloaded"], 1);
        let unfetched_after: Vec<&str> = saved["unfetched_registered"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["product_id"].as_str())
            .collect();
        assert_eq!(unfetched_after.len(), 3, "unfetched queue must be rebuilt alongside preserved reservations");

        // normalize_reserved_downloads directly ignores duplicate/invalid stored entries.
        let meta = booth_metadata(root.path()).unwrap();
        let normalized = normalize_reserved_downloads(
            &booth,
            &meta,
            &[
                json!({"product_id": "300", "title": "", "booth_url": "https://booth.pm/ja/items/300"}),
                json!({"product_id": "300", "title": "Last Title", "booth_url": "https://booth.pm/ja/items/300"}),
                json!({"product_id": "not-digits", "title": "x", "booth_url": "https://booth.pm/ja/items/1"}),
            ],
        );
        assert_eq!(normalized.len(), 1);
        assert_eq!(normalized[0]["product_id"], "300");
        assert_eq!(normalized[0]["title"], "Last Title");
        assert_eq!(normalized[0]["state"], "waiting_for_download");
    }
}
