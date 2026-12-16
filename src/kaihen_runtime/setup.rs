use super::fs_guard::{
    no_links, read_json, safe_rel, save_json, sha256_hex, strip_win_verbatim, validate_uuid_str,
    write_atomic,
};
use chrono::{Duration as ChronoDuration, Local};
use regex::Regex;
use semver::Version;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use uuid::Uuid;

pub const PACKAGE_NAME: &str = "com.kaihenfactory.avatar";
const PACKAGE_NAMESPACE: Uuid = Uuid::from_u128(0x57093f0a_11d4_4f99_b680_af85d243326e);
pub const DEFAULT_UNITY_VERSION: &str = "2022.3.22f1";
pub const BACKGROUND_SYNC_TASK_NAME: &str = "KaihenFactory-ZeroToken-Sync";

const EMBEDDED_UNITY_PACKAGE_JSON: &str = include_str!("../../unity/package.json");
const EMBEDDED_BATCH_CS: &str = include_str!("../../unity/Editor/Batch.cs");
const EMBEDDED_EDITOR_ASMDEF: &str = include_str!("../../unity/Editor/KaihenFactory.Editor.asmdef");

pub const CORE_VPM_REPOSITORIES: [&str; 5] = [
    "https://vpm.nadena.dev/vpm.json",
    "https://vpm.anatawa12.com/vpm.json",
    "https://vpm.limitex.dev/index.json",
    "https://azukimochi.github.io/vpm-repos/index.json",
    "https://vpm.narazaka.net/index.json",
];

pub const CONDITIONAL_VPM_REPOSITORIES: [(&str, &str); 3] = [
    ("com.vrcfury.vrcfury", "https://vcc.vrcfury.com/"),
    ("jp.suzuryg.face-emo", "https://suzuryg.github.io/vpm-repos/vpm.json"),
    ("com.github.kurotu.vrc-quest-tools", "https://kurotu.github.io/vpm-repos/vpm.json"),
];

pub const CONDITIONAL_VPM_CONDITIONS: [(&str, &str); 3] = [
    ("com.vrcfury.vrcfury", "VRCFuryコンポーネント/資産を含むアバター・衣装の改変時"),
    ("jp.suzuryg.face-emo", "FaceEmoコンポーネント/資産を含むアバター・衣装の改変時"),
    ("com.github.kurotu.vrc-quest-tools", "Quest / iOS 向けビルド対象を含む改変時"),
];

pub const EXCLUDED_DEV_VPM_PACKAGES: [&str; 1] = ["vrchat.blackstartx.gesture-manager"];

pub fn hidden_command(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn find_in_path(bin: &str) -> Option<PathBuf> {
    let p = Path::new(bin);
    if p.components().count() > 1 {
        return p.is_file().then(|| p.to_path_buf());
    }
    let paths = std::env::var_os("PATH")?;
    #[cfg(windows)]
    let exts: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_owned())
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    for dir in std::env::split_paths(&paths) {
        let cand = dir.join(bin);
        if cand.is_file() {
            return Some(cand);
        }
        #[cfg(windows)]
        if p.extension().is_none() {
            for ext in &exts {
                let c = dir.join(format!("{bin}{ext}"));
                if c.is_file() {
                    return Some(c);
                }
            }
        }
    }
    None
}

pub fn unity_package_json_bytes(root: &Path) -> Result<Vec<u8>, String> {
    let on_disk = root.join("unity/package.json");
    if on_disk.is_file() {
        return fs::read(&on_disk).map_err(|e| format!("Failed to read unity/package.json: {e}"));
    }
    Ok(EMBEDDED_UNITY_PACKAGE_JSON.as_bytes().to_vec())
}

pub fn vpm_package_specs(root: &Path) -> Result<(BTreeMap<String, String>, BTreeMap<String, String>), String> {
    let raw = unity_package_json_bytes(root)?;
    let pkg: Value = serde_json::from_slice(&raw)
        .map_err(|e| format!("Invalid unity/package.json: {e}"))?;
    let mut core = BTreeMap::new();
    let core_raw = pkg
        .get("vpmDependencies")
        .and_then(Value::as_object)
        .ok_or("unity/package.json missing vpmDependencies")?;
    if let Some(avatars_ver) = core_raw.get("com.vrchat.avatars").and_then(Value::as_str) {
        core.insert("com.vrchat.base".to_owned(), avatars_ver.to_owned());
    } else {
        return Err("unity/package.json missing com.vrchat.avatars".into());
    }
    for (k, v) in core_raw {
        if let Some(vs) = v.as_str() {
            core.insert(k.clone(), vs.to_owned());
        }
    }
    let mut conditional = BTreeMap::new();
    if let Some(cond_raw) = pkg
        .get("kaihenConditionalVpmDependencies")
        .and_then(Value::as_object)
    {
        for (k, v) in cond_raw {
            if let Some(vs) = v.as_str() {
                conditional.insert(k.clone(), vs.to_owned());
            }
        }
    }
    Ok((core, conditional))
}

pub fn meta_bytes(relative: &str, folder: bool) -> Vec<u8> {
    let guid = Uuid::new_v5(&PACKAGE_NAMESPACE, format!("{PACKAGE_NAME}/{relative}").as_bytes())
        .simple()
        .to_string();
    let mut head = format!("fileFormatVersion: 2\nguid: {guid}\n");
    if folder {
        head.push_str("folderAsset: yes\nDefaultImporter:\n  externalObjects: {}\n");
    } else if relative.ends_with(".cs") {
        head.push_str("MonoImporter:\n  externalObjects: {}\n  serializedVersion: 2\n  defaultReferences: []\n  executionOrder: 0\n  icon: {instanceID: 0}\n");
    } else if relative.ends_with(".asmdef") {
        head.push_str("AssemblyDefinitionImporter:\n  externalObjects: {}\n");
    } else {
        head.push_str("TextScriptImporter:\n  externalObjects: {}\n");
    }
    head.push_str("  userData: \n  assetBundleName: \n  assetBundleVariant: \n");
    head.into_bytes()
}

pub fn vpm_missing(
    unity: &Path,
    expected: &BTreeMap<String, String>,
    manifest: &Value,
) -> Result<Vec<String>, String> {
    let locked = manifest.get("locked").and_then(Value::as_object);
    let mut missing = Vec::new();
    for (name, version) in expected {
        let actual = locked
            .and_then(|m| m.get(name))
            .and_then(|entry| entry.get("version"))
            .and_then(Value::as_str);
        let present = safe_rel(unity, &format!("Packages/{name}/package.json"))?.is_file();
        if actual != Some(version.as_str()) || !present {
            missing.push(format!(
                "{name} (必要 {version}, locked {}, ファイル {})",
                actual.unwrap_or("なし"),
                if present { "あり" } else { "なし" }
            ));
        }
    }
    Ok(missing)
}

pub fn vrc_get(unity: &Path, args: &[&str], check: bool) -> Result<(i32, String), String> {
    let out = hidden_command("vrc-get")
        .args(args)
        .current_dir(unity)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "Install vrc-get (winget install anatawa12.vrc-get), then reopen the terminal"
                    .to_owned()
            } else {
                format!("Failed to launch vrc-get: {e}")
            }
        })?;
    let code = out.status.code().unwrap_or(-1);
    let mut combined = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.stderr.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&String::from_utf8_lossy(&out.stderr));
    }
    if check && code != 0 {
        let parts: Vec<&str> = combined
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let summary = parts.join(" / ");
        let tail = if summary.len() > 2000 {
            let mut idx = summary.len() - 2000;
            while !summary.is_char_boundary(idx) {
                idx += 1;
            }
            summary[idx..].to_owned()
        } else {
            summary
        };
        return Err(format!(
            "vrc-get {} 失敗（終了コード {code}）: {}",
            args.join(" "),
            if tail.is_empty() {
                "診断出力なし"
            } else {
                &tail
            }
        ));
    }
    Ok((code, combined))
}

pub fn resolve_vpm(root: &Path, unity: &Path, extra_packages: &[String]) -> Result<(), String> {
    let (core_expected, conditional_expected) = vpm_package_specs(root)?;
    let mut expected = core_expected.clone();
    let mut extra_list = Vec::new();
    for name in extra_packages {
        if expected.contains_key(name) {
            continue;
        }
        let ver = conditional_expected
            .get(name)
            .ok_or_else(|| format!("Unknown conditional VPM package: {name}"))?;
        expected.insert(name.clone(), ver.clone());
        extra_list.push(name.clone());
    }
    let manifest_path = safe_rel(unity, "Packages/vpm-manifest.json")?;
    let mut manifest = read_json(&manifest_path)?;
    let missing = vpm_missing(unity, &expected, &manifest)?;
    if missing.is_empty() {
        return Ok(());
    }
    if unity.join("Temp/UnityLockfile").exists() {
        return Err("Close Unity Editor first".into());
    }
    let marker = safe_rel(unity, ".kaihenfactory/project.json")?;
    let is_managed = marker.is_file()
        && read_json(&marker)
            .ok()
            .and_then(|v| v.get("template").cloned())
            .is_some_and(|t| match t {
                Value::Bool(b) => b,
                Value::String(s) => !s.is_empty(),
                _ => false,
            });
    if !is_managed {
        return Err(format!(
            "管理外のプロジェクトはVPMで依存を準備してください: {}",
            missing.join(", ")
        ));
    }
    println!("KAIHEN_PROGRESS: VPM依存を準備中: {}", missing.join(", "));
    let (reg_rc, registered) = vrc_get(unity, &["repo", "list"], false)?;
    if reg_rc != 0 && registered.trim().is_empty() {
        return Err("vrc-get repo list failed".into());
    }
    let mut repos_to_ensure: Vec<&str> = CORE_VPM_REPOSITORIES.to_vec();
    for name in &extra_list {
        if let Some((_, url)) = CONDITIONAL_VPM_REPOSITORIES.iter().find(|(k, _)| *k == name) {
            if !repos_to_ensure.contains(&url) {
                repos_to_ensure.push(url);
            }
        }
    }
    for url in repos_to_ensure {
        let norm = url.trim_end_matches('/');
        if !registered.contains(&format!("(from {norm})"))
            && !registered.contains(&format!("(from {norm}/)"))
        {
            let (rc, out) = vrc_get(unity, &["repo", "add", url], false)?;
            if rc != 0 && !out.contains("already repository added") {
                return Err(format!("vrc-get repo add {url} 失敗: {}", out.trim()));
            }
            if !out.trim().is_empty() {
                println!("{}", out.trim());
            }
        }
    }

    let locked_keys: BTreeSet<String> = manifest
        .get("locked")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let mut unlocked = Map::new();
    for (name, version) in &expected {
        if !locked_keys.contains(name) {
            unlocked.insert(name.clone(), json!({ "version": format!("={version}") }));
        }
    }
    if !unlocked.is_empty() {
        let deps = manifest
            .as_object_mut()
            .ok_or("Invalid vpm-manifest.json")?
            .entry("dependencies")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(deps_obj) = deps.as_object_mut() {
            for (k, v) in unlocked {
                deps_obj.insert(k, v);
            }
        }
        save_json(&manifest_path, &manifest)?;
    }

    let expected_vec: Vec<(String, String)> = expected.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (name, version) in expected_vec.iter().rev() {
        if !locked_keys.contains(name) {
            continue;
        }
        let current_manifest = read_json(&manifest_path)?;
        let actual = current_manifest
            .get("locked")
            .and_then(|l| l.get(name))
            .and_then(|e| e.get("version"))
            .and_then(Value::as_str);
        if actual == Some(version.as_str()) {
            continue;
        }
        let is_downgrade = match (
            actual.and_then(|a| Version::parse(a).ok()),
            Version::parse(version).ok(),
        ) {
            (Some(a), Some(v)) => a >= v,
            _ => false,
        };
        let cmd = if is_downgrade { "downgrade" } else { "install" };
        let (_, out) = vrc_get(unity, &[cmd, name, version, "--yes"], true)?;
        println!("{out}");
    }

    let refreshed_manifest = read_json(&manifest_path)?;
    if !vpm_missing(unity, &expected, &refreshed_manifest)?.is_empty() {
        let (rc, out) = vrc_get(unity, &["resolve"], false)?;
        if rc != 0 {
            let (_, out2) = vrc_get(unity, &["resolve", "--no-update"], true)?;
            println!("{out2}");
        } else if !out.trim().is_empty() {
            println!("{}", out.trim());
        }
        let final_manifest = read_json(&manifest_path)?;
        let still_missing = vpm_missing(unity, &expected, &final_manifest)?;
        if !still_missing.is_empty() {
            return Err(format!(
                "必要なVPMパッケージが揃っていません: {}",
                still_missing.join(", ")
            ));
        }
    }
    Ok(())
}

pub fn deploy(
    root: &Path,
    unity: &Path,
    data: &Path,
    extra_vpm: &[String],
) -> Result<(), String> {
    resolve_vpm(root, unity, extra_vpm)?;
    let dest = safe_rel(unity, &format!("Packages/{PACKAGE_NAME}"))?;
    let ledger = safe_rel(data, "embedded-package.json")?;
    let previous: Map<String, Value> = if ledger.is_file() {
        read_json(&ledger)?
            .as_object()
            .cloned()
            .unwrap_or_default()
    } else {
        Map::new()
    };

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert("package.json".into(), unity_package_json_bytes(root)?);
    files.insert("package.json.meta".into(), meta_bytes("package.json", false));
    files.insert("Editor.meta".into(), meta_bytes("Editor", true));

    let disk_editor = root.join("unity/Editor");
    if disk_editor.is_dir() {
        let mut entries = Vec::new();
        collect_editor_entries(&disk_editor, &root.join("unity"), &mut entries)?;
        entries.sort();
        for (rel, is_dir, disk_path) in entries {
            if is_dir {
                files.insert(format!("{rel}.meta"), meta_bytes(&rel, true));
            } else if rel.ends_with(".cs") || rel.ends_with(".asmdef") {
                let bytes = fs::read(&disk_path)
                    .map_err(|e| format!("Failed to read {}: {e}", disk_path.display()))?;
                files.insert(rel.clone(), bytes);
                files.insert(format!("{rel}.meta"), meta_bytes(&rel, false));
            }
        }
    } else {
        files.insert("Editor/Batch.cs".into(), EMBEDDED_BATCH_CS.as_bytes().to_vec());
        files.insert(
            "Editor/Batch.cs.meta".into(),
            meta_bytes("Editor/Batch.cs", false),
        );
        files.insert(
            "Editor/KaihenFactory.Editor.asmdef".into(),
            EMBEDDED_EDITOR_ASMDEF.as_bytes().to_vec(),
        );
        files.insert(
            "Editor/KaihenFactory.Editor.asmdef.meta".into(),
            meta_bytes("Editor/KaihenFactory.Editor.asmdef", false),
        );
    }

    if dest.exists() {
        check_unknown_embedded_files(&dest, &dest, &files)?;
    }

    let mut changes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (relative, payload) in &files {
        let target = safe_rel(&dest, relative)?;
        if target.exists() {
            let current = fs::read(&target)
                .map_err(|e| format!("Failed to read {}: {e}", target.display()))?;
            if current == *payload {
                continue;
            }
            let prev_hash = previous.get(relative).and_then(Value::as_str);
            if relative.ends_with(".meta") || prev_hash != Some(sha256_hex(&current).as_str()) {
                return Err(format!("Local package conflict: {relative}"));
            }
        }
        changes.insert(relative.clone(), payload.clone());
    }
    for (relative, payload) in changes {
        write_atomic(&safe_rel(&dest, &relative)?, &payload)?;
    }
    let mut new_ledger = Map::new();
    for (k, v) in &files {
        new_ledger.insert(k.clone(), Value::String(sha256_hex(v)));
    }
    save_json(&ledger, &Value::Object(new_ledger))?;
    Ok(())
}

fn collect_editor_entries(
    dir: &Path,
    unity_src_root: &Path,
    out: &mut Vec<(String, bool, PathBuf)>,
) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if !no_links(&path) {
            return Err("Link in public package".into());
        }
        let rel = path
            .strip_prefix(unity_src_root)
            .map_err(|e| e.to_string())?
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let is_dir = path.is_dir();
        out.push((rel, is_dir, path.clone()));
        if is_dir {
            collect_editor_entries(&path, unity_src_root, out)?;
        }
    }
    Ok(())
}

fn check_unknown_embedded_files(
    dir: &Path,
    dest_root: &Path,
    expected_files: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if !no_links(&path) {
            return Err("Unknown embedded package file; preserve it".into());
        }
        if path.is_file() {
            let rel = path
                .strip_prefix(dest_root)
                .map_err(|e| e.to_string())?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if !expected_files.contains_key(&rel) {
                return Err("Unknown embedded package file; preserve it".into());
            }
        } else if path.is_dir() {
            check_unknown_embedded_files(&path, dest_root, expected_files)?;
        }
    }
    Ok(())
}

pub fn find_unity_executable(root: &Path, version_str: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    let cfg_path = root.join("config.json");
    if cfg_path.is_file() {
        if let Ok(cfg) = read_json(&cfg_path) {
            if let Some(override_path) = cfg.get("unity_editor").and_then(Value::as_str) {
                if !override_path.trim().is_empty() {
                    candidates.push(PathBuf::from(override_path));
                }
            }
        }
    }
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:/Program Files".to_owned());
    candidates.push(
        PathBuf::from(pf)
            .join("Unity/Hub/Editor")
            .join(version_str)
            .join("Editor/Unity.exe"),
    );
    candidates.push(
        PathBuf::from("/Applications/Unity/Hub/Editor")
            .join(version_str)
            .join("Unity.app/Contents/MacOS/Unity"),
    );
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        candidates.push(
            PathBuf::from(home)
                .join("Unity/Hub/Editor")
                .join(version_str)
                .join("Editor/Unity"),
        );
    }
    candidates
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
}

pub fn editor(root: &Path, unity: &Path) -> Result<PathBuf, String> {
    static VER_RE: OnceLock<Regex> = OnceLock::new();
    let re = VER_RE.get_or_init(|| Regex::new(r"(?m)^m_EditorVersion:\s*(\S+)").unwrap());
    let text = fs::read_to_string(unity.join("ProjectSettings/ProjectVersion.txt"))
        .map_err(|_| "No Unity version".to_owned())?;
    let cap = re.captures(&text).ok_or("No Unity version")?;
    let ver = &cap[1];
    find_unity_executable(root, ver)
        .ok_or_else(|| "Matching Unity executable not found; set local config.json unity_editor".into())
}

pub fn check_platform_support(executable: &Path) -> Value {
    let mut dirs = Vec::new();
    if let Some(p) = executable.parent() {
        dirs.push(p.join("Data/PlaybackEngines"));
        if let Some(pp) = p.parent() {
            dirs.push(pp.join("PlaybackEngines"));
            if let Some(ppp) = pp.parent() {
                dirs.push(ppp.join("PlaybackEngines"));
            }
        }
    }
    let mut found = BTreeSet::new();
    for base in dirs {
        if base.is_dir() {
            if let Ok(entries) = fs::read_dir(&base) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                            found.insert(name.to_lowercase());
                        }
                    }
                }
            }
        }
    }
    json!({
        "windows": found.contains("windowsstandalonesupport"),
        "quest": found.contains("androidplayer") || found.contains("android"),
        "ios": found.contains("iossupport") || found.contains("ios"),
    })
}

pub fn check_platform_support_for_unity(root: &Path, unity: &Path) -> Value {
    match editor(root, unity) {
        Ok(ed) => check_platform_support(&ed),
        Err(_) => json!({ "windows": false, "quest": false, "ios": false }),
    }
}

pub fn inspect_cau_playmode_settings(unity: &Path) -> Result<Value, String> {
    let path = safe_rel(unity, "ProjectSettings/EditorSettings.asset")?;
    if !path.is_file() {
        return Ok(json!({
            "editor_settings_found": false,
            "enter_play_mode_options_enabled": null,
            "enter_play_mode_options": null,
            "reload_domain_disabled": false,
            "ok": false,
            "warning": "ProjectSettings/EditorSettings.asset が見つかりません。Unity でプロジェクトを開いた後、Enter Play Mode Settings で 'Reload Domain' を無効化してください。",
        }));
    }
    let raw = fs::read(&path).map_err(|e| e.to_string())?;
    if raw.contains(&0u8) {
        return Ok(json!({
            "editor_settings_found": true,
            "enter_play_mode_options_enabled": null,
            "enter_play_mode_options": null,
            "reload_domain_disabled": false,
            "ok": false,
            "warning": "ProjectSettings/EditorSettings.asset がテキストYAML形式ではないため自動検証できません。Unity の Project Settings > Editor > Enter Play Mode Settings で 'Reload Domain' を無効化してください。",
        }));
    }
    let text = String::from_utf8_lossy(&raw).replace("\r\n", "\n");
    static ENABLED_RE: OnceLock<Regex> = OnceLock::new();
    static OPTIONS_RE: OnceLock<Regex> = OnceLock::new();
    let en_re = ENABLED_RE
        .get_or_init(|| Regex::new(r"(?m)^[ \t]*m_EnterPlayModeOptionsEnabled:[ \t]*(-?\d+)[ \t]*$").unwrap());
    let opt_re = OPTIONS_RE
        .get_or_init(|| Regex::new(r"(?m)^[ \t]*m_EnterPlayModeOptions:[ \t]*(-?\d+)[ \t]*$").unwrap());
    let enabled_val: Option<i64> = en_re.captures(&text).and_then(|c| c[1].parse().ok());
    let options_val: Option<i64> = opt_re.captures(&text).and_then(|c| c[1].parse().ok());
    let reload_domain_disabled =
        enabled_val == Some(1) && options_val.is_some_and(|v| (v & 1) != 0);
    let warning = if reload_domain_disabled {
        Value::Null
    } else {
        let en_disp = enabled_val.map_or_else(|| "None".to_owned(), |v| v.to_string());
        let opt_disp = options_val.map_or_else(|| "None".to_owned(), |v| v.to_string());
        Value::String(format!(
            "CAU (Continuous Avatar Uploader) で PlayMode サムネイル撮影を行うには、Project Settings > Editor > Enter Play Mode Settings で 'Reload Domain' を無効化する必要があります (現在: m_EnterPlayModeOptionsEnabled={en_disp}, m_EnterPlayModeOptions={opt_disp})。check-setup --fix で安全に修復できます。"
        ))
    };
    Ok(json!({
        "editor_settings_found": true,
        "enter_play_mode_options_enabled": enabled_val,
        "enter_play_mode_options": options_val,
        "reload_domain_disabled": reload_domain_disabled,
        "ok": reload_domain_disabled,
        "warning": warning,
    }))
}

pub fn repair_cau_playmode_settings(unity: &Path) -> Result<bool, String> {
    let path = safe_rel(unity, "ProjectSettings/EditorSettings.asset")?;
    if !path.is_file() {
        return Ok(false);
    }
    let raw = fs::read(&path).map_err(|e| e.to_string())?;
    if raw.contains(&0u8) {
        return Ok(false);
    }
    let raw_text = String::from_utf8_lossy(&raw).into_owned();
    if !raw_text.contains("EditorSettings:") {
        return Ok(false);
    }
    let eol = if raw_text.contains("\r\n") { "\r\n" } else { "\n" };
    let norm = raw_text.replace("\r\n", "\n");
    let mut updated = norm.clone();

    let enabled_re =
        Regex::new(r"(?m)^([ \t]*m_EnterPlayModeOptionsEnabled:[ \t]*)(-?\d+)([ \t]*)$").unwrap();
    let options_re =
        Regex::new(r"(?m)^([ \t]*m_EnterPlayModeOptions:[ \t]*)(-?\d+)([ \t]*)$").unwrap();
    let header_re = Regex::new(r"(?m)^([ \t]*EditorSettings:[ \t]*)$").unwrap();

    if enabled_re.is_match(&updated) {
        updated = enabled_re.replace(&updated, "${1}1${3}").into_owned();
    } else if header_re.is_match(&updated) {
        updated = header_re
            .replace(&updated, "${1}\n  m_EnterPlayModeOptionsEnabled: 1")
            .into_owned();
    } else {
        return Ok(false);
    }

    if let Some(cap) = options_re.captures(&updated) {
        let cur: i64 = cap[2].parse().unwrap_or(0);
        let new_opts = cur | 1;
        updated = options_re
            .replace(&updated, format!("${{1}}{new_opts}${{3}}"))
            .into_owned();
    } else {
        updated = enabled_re
            .replace(&updated, "${0}\n  m_EnterPlayModeOptions: 1")
            .into_owned();
    }

    if updated == norm {
        return Ok(false);
    }
    let final_text = if eol == "\r\n" {
        updated.replace('\n', "\r\n")
    } else {
        updated
    };
    write_atomic(&path, final_text.as_bytes())?;
    Ok(true)
}

pub fn find_unipeek_bin() -> Option<String> {
    if let Ok(configured) = std::env::var("KAIHEN_UNIPEEK_BIN") {
        let p = Path::new(&configured);
        if p.is_file() {
            return Some(configured);
        }
    }
    find_in_path("unipeek").map(|p| p.to_string_lossy().into_owned())
}

pub fn unipeek_status() -> Value {
    let configured = std::env::var("KAIHEN_UNIPEEK_BIN").ok();
    if let Some(resolved) = find_unipeek_bin() {
        let source = if configured.as_deref().is_some_and(|c| Path::new(c).is_file()) {
            "KAIHEN_UNIPEEK_BIN"
        } else {
            "PATH"
        };
        json!({ "available": true, "source": source, "path": resolved, "optional": true })
    } else {
        json!({ "available": false, "source": null, "path": null, "optional": true })
    }
}

pub fn run_check_setup(root: &Path, unity: &Path, data: &Path, fix: bool) -> Result<bool, String> {
    let (expected, conditional_expected) = vpm_package_specs(root)?;
    let manifest_path = safe_rel(unity, "Packages/vpm-manifest.json")?;
    if fix {
        deploy(root, unity, data, &[])?;
    }
    let manifest = if manifest_path.is_file() {
        read_json(&manifest_path)?
    } else {
        json!({})
    };
    let missing = vpm_missing(unity, &expected, &manifest)?;
    let mut conditional_status = Map::new();
    for (pkg_id, ver) in &conditional_expected {
        let mut one = BTreeMap::new();
        one.insert(pkg_id.clone(), ver.clone());
        let installed = vpm_missing(unity, &one, &manifest)?.is_empty();
        let cond = CONDITIONAL_VPM_CONDITIONS
            .iter()
            .find(|(k, _)| *k == pkg_id.as_str())
            .map(|(_, c)| *c)
            .unwrap_or("");
        conditional_status.insert(
            pkg_id.clone(),
            json!({
                "version": ver,
                "installed": installed,
                "condition": cond,
            }),
        );
    }

    let mut cau_playmode = inspect_cau_playmode_settings(unity)?;
    let mut repaired_playmode = false;
    if fix
        && cau_playmode["editor_settings_found"].as_bool() == Some(true)
        && cau_playmode["reload_domain_disabled"].as_bool() == Some(false)
    {
        repaired_playmode = repair_cau_playmode_settings(unity)?;
        cau_playmode = inspect_cau_playmode_settings(unity)?;
    }
    cau_playmode["repaired"] = json!(repaired_playmode);

    let mut warnings = Vec::new();
    if cau_playmode["reload_domain_disabled"].as_bool() == Some(false) {
        if let Some(w) = cau_playmode.get("warning").and_then(Value::as_str) {
            warnings.push(Value::String(w.to_owned()));
        }
    }

    let (ed_path, ed_error, platform_support) = match editor(root, unity) {
        Ok(ed) => {
            let ps = check_platform_support(&ed);
            (Some(ed.to_string_lossy().into_owned()), None, ps)
        }
        Err(e) => (
            None,
            Some(e),
            json!({ "windows": false, "quest": false, "ios": false }),
        ),
    };

    let ors_ed = unity.join("Assets/OutfitRetargetingSystem/Editor");
    let mf_core = ors_ed.join("OutfitRetargetingSystem.dll").is_file()
        && ors_ed.join("Template.omochi").is_file()
        && (unity
            .join("Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/OutfitRetargetingSystem.exe")
            .is_file()
            || ors_ed.join("OutfitRetargetingSystem.exe").is_file());

    let ok = missing.is_empty() && ed_error.is_none();
    let status = json!({
        "unity_project": unity.to_string_lossy(),
        "unity_editor": ed_path,
        "unity_editor_error": ed_error,
        "platform_support": platform_support,
        "vpm_repositories": CORE_VPM_REPOSITORIES,
        "vpm_missing": missing,
        "vpm_ok": missing.is_empty(),
        "vpm_conditional": conditional_status,
        "vpm_excluded_dev": EXCLUDED_DEV_VPM_PACKAGES,
        "vrc_get_available": find_in_path("vrc-get").is_some(),
        "booth_root_configured": true,
        "workspace_initialized": true,
        "mochifitter_core_installed": mf_core,
        "cau_playmode_settings": cau_playmode,
        "warnings": warnings,
        "unipeek": unipeek_status(),
        "ok": ok,
    });
    println!("{}", serde_json::to_string_pretty(&status).unwrap());
    Ok(ok)
}

pub fn run_check_setup_preinit(root: &Path) -> Result<bool, String> {
    let cfg_path = root.join("config.json");
    let cfg = if cfg_path.is_file() {
        read_json(&cfg_path).unwrap_or_else(|_| json!({}))
    } else {
        json!({})
    };
    let booth_ok = cfg
        .pointer("/paths/BOOTH_ROOT")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some_and(|s| Path::new(s).is_dir());

    let (ed_path, ed_error, platform_support) = match find_unity_executable(root, DEFAULT_UNITY_VERSION) {
        Some(ed) => {
            let ps = check_platform_support(&ed);
            (Some(ed.to_string_lossy().into_owned()), None, ps)
        }
        None => (
            None,
            Some(format!("Unity {DEFAULT_UNITY_VERSION} が見つかりません")),
            json!({ "windows": false, "quest": false, "ios": false }),
        ),
    };
    let vrc_get_ok = find_in_path("vrc-get").is_some();
    let (_, conditional_expected) = vpm_package_specs(root)?;
    let mut cond_map = Map::new();
    for (pkg_id, ver) in conditional_expected {
        let cond = CONDITIONAL_VPM_CONDITIONS
            .iter()
            .find(|(k, _)| *k == pkg_id.as_str())
            .map(|(_, c)| *c)
            .unwrap_or("");
        cond_map.insert(
            pkg_id,
            json!({ "version": ver, "installed": false, "condition": cond }),
        );
    }
    let ok = ed_error.is_none() && vrc_get_ok && booth_ok;
    let status = json!({
        "unity_project": null,
        "unity_editor": ed_path,
        "unity_editor_error": ed_error,
        "platform_support": platform_support,
        "vpm_repositories": CORE_VPM_REPOSITORIES,
        "vpm_missing": [],
        "vpm_ok": false,
        "vpm_conditional": cond_map,
        "vpm_excluded_dev": EXCLUDED_DEV_VPM_PACKAGES,
        "vrc_get_available": vrc_get_ok,
        "booth_root_configured": booth_ok,
        "workspace_initialized": false,
        "mochifitter_core_installed": false,
        "warnings": [],
        "unipeek": unipeek_status(),
        "ok": ok,
    });
    println!("{}", serde_json::to_string_pretty(&status).unwrap());
    Ok(ok)
}

pub fn output_paths(id: &str) -> (String, String) {
    (
        format!("Assets/KaihenFactory/Prefabs/{id}.prefab"),
        format!("Assets/Uploader/KaihenFactory/{id}.asset"),
    )
}

pub fn current_cau_present(unity: &Path, row: &Value) -> bool {
    let Some(id) = row.get("selection_id").and_then(Value::as_str) else {
        return false;
    };
    if validate_uuid_str(id).is_err() {
        return false;
    }
    let (_, expected) = output_paths(id);
    if row.get("upload_setting_id").and_then(Value::as_str) != Some(expected.as_str()) {
        return false;
    }
    let Ok(setting) = safe_rel(unity, &expected) else {
        return false;
    };
    let Ok(meta) = safe_rel(unity, &format!("{expected}.meta")) else {
        return false;
    };
    setting.is_file() && meta.is_file()
}

pub fn has_complete_previews(unity: &Path, result: &Value) -> bool {
    if result.get("preview_status").and_then(Value::as_str) != Some("rendered") {
        return false;
    }
    let Some(id) = result.get("selection_id").and_then(Value::as_str) else {
        return false;
    };
    if validate_uuid_str(id).is_err() {
        return false;
    }
    let folder = format!(".kaihenfactory/previews/{id}");
    let expected: BTreeSet<String> = ["front", "diagonal", "back", "feet"]
        .into_iter()
        .map(|a| format!("{folder}/{a}.png"))
        .collect();
    let Some(paths) = result.get("preview_paths").and_then(Value::as_array) else {
        return false;
    };
    if paths.len() != expected.len() {
        return false;
    }
    let mut seen = BTreeSet::new();
    for p in paths {
        let Some(ps) = p.as_str() else {
            return false;
        };
        if !expected.contains(ps) {
            return false;
        }
        seen.insert(ps.to_owned());
    }
    if seen != expected {
        return false;
    }
    seen.into_iter()
        .all(|p| safe_rel(unity, &p).is_ok_and(|path| path.is_file()))
}

pub fn unity_project_is_open(unity: &Path) -> bool {
    if unity.join("Temp/UnityLockfile").exists() {
        return true;
    }
    #[cfg(windows)]
    {
        let Ok(probe) = hidden_command("tasklist")
            .args(["/FI", "IMAGENAME eq Unity.exe", "/FO", "CSV", "/NH"])
            .stdin(Stdio::null())
            .output()
        else {
            return false;
        };
        let stdout = String::from_utf8_lossy(&probe.stdout);
        if !stdout.contains("Unity.exe") {
            return false;
        }
        let norm_unity = fs::canonicalize(unity)
            .map(|p| strip_win_verbatim(&p))
            .unwrap_or_else(|_| unity.to_path_buf())
            .to_string_lossy()
            .to_lowercase();
        let Ok(ps) = hidden_command("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                "Get-CimInstance Win32_Process -Filter \"Name='Unity.exe'\" | Select-Object -ExpandProperty CommandLine",
            ])
            .stdin(Stdio::null())
            .output()
        else {
            return false;
        };
        for line in String::from_utf8_lossy(&ps.stdout).lines() {
            if line.to_lowercase().contains(&norm_unity) {
                return true;
            }
        }
    }
    false
}

pub fn open_review(
    root: &Path,
    unity: &Path,
    data: &Path,
    explicit: bool,
) -> Result<&'static str, String> {
    let catalog_path = safe_rel(data, "catalog.json")?;
    if !catalog_path.is_file() {
        if explicit {
            println!("KAIHEN_REVIEW_NOTICE: カタログがまだ同期されていません。先に「再同期」を実行してください。");
        }
        return Ok("no_pending");
    }
    let catalog = read_json(&catalog_path)?;
    let mut pending = BTreeSet::new();
    if let Some(uploads) = catalog.get("uploads").and_then(Value::as_array) {
        for row in uploads {
            if row.get("state").and_then(Value::as_str) == Some("cau_registered") {
                if let Some(id) = row.get("selection_id").and_then(Value::as_str) {
                    pending.insert(validate_uuid_str(id)?);
                }
            }
        }
    }
    if pending.is_empty() {
        if explicit {
            println!("KAIHEN_REVIEW_NOTICE: CAU準備完了のアバターがありません。先に「4アングル試着を作成」と「外観OK（CAU準備完了へ）」を完了してください。");
        }
        return Ok("no_pending");
    }
    for selection_id in &pending {
        let path = safe_rel(unity, &format!(".kaihenfactory/results/{selection_id}.json"))?;
        let result = if path.is_file() {
            read_json(&path)?
        } else {
            json!({})
        };
        if result.get("selection_id").and_then(Value::as_str) != Some(selection_id.as_str())
            || !has_complete_previews(unity, &result)
        {
            println!("KAIHEN_REVIEW_NOTICE: 試着画像がそろっていないアバターがあります。「再同期」でCAU準備完了一覧を更新してください。");
            return Ok("no_pending");
        }
    }
    if unity_project_is_open(unity) {
        println!("KAIHEN_REVIEW_NOTICE: Unity is already open. Select pending CAU settings in that Editor.");
        return Ok("already_open");
    }
    let ed = editor(root, unity)?;
    let mut cmd = Command::new(&ed);
    cmd.arg("-projectPath")
        .arg(unity)
        .arg("-executeMethod")
        .arg("KaihenFactory.Batch.OpenReview")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn()
        .map_err(|e| format!("Failed to launch Unity Editor: {e}"))?;
    println!("KAIHEN_REVIEW_NOTICE: Unity launched for review. Confirm appearance and settings before starting CAU.");
    Ok("launched")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn ps_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn current_windows_user_id() -> Result<String, String> {
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    let user = std::env::var("USERNAME").unwrap_or_default();
    if !domain.trim().is_empty() && !user.trim().is_empty() {
        return Ok(format!("{}\\{}", domain.trim(), user.trim()));
    }
    if !user.trim().is_empty() {
        return Ok(user.trim().to_owned());
    }
    let out = hidden_command("whoami")
        .output()
        .map_err(|e| format!("whoami failed: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

pub fn build_windows_task_xml(
    root: &Path,
    exe_path: &Path,
    interval_minutes: u32,
) -> Result<String, String> {
    if interval_minutes < 1 {
        return Err("interval_minutes must be >= 1".into());
    }
    let user_id = current_windows_user_id()?;
    let start_dt = Local::now() + ChronoDuration::minutes(interval_minutes as i64);
    let start_boundary = start_dt.format("%Y-%m-%dT%H:%M:%S").to_string();
    let ps_script = format!(
        "& {{ $ErrorActionPreference = 'Stop'; Set-Location -LiteralPath {}; & {} --task background-sync; exit $LASTEXITCODE }}",
        ps_single_quote(&root.to_string_lossy()),
        ps_single_quote(&exe_path.to_string_lossy()),
    );
    let arguments = format!(
        "-NoProfile -NonInteractive -WindowStyle Hidden -Command \"{ps_script}\""
    );
    let interval_iso = format!("PT{interval_minutes}M");
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
  <RegistrationInfo>\r\n\
    <Description>KaihenFactory zero-token periodic catalog and download queue sync</Description>\r\n\
  </RegistrationInfo>\r\n\
  <Triggers>\r\n\
    <LogonTrigger>\r\n\
      <Repetition>\r\n\
        <Interval>{}</Interval>\r\n\
        <StopAtDurationEnd>false</StopAtDurationEnd>\r\n\
      </Repetition>\r\n\
      <Enabled>true</Enabled>\r\n\
      <UserId>{}</UserId>\r\n\
      <Delay>PT2M</Delay>\r\n\
    </LogonTrigger>\r\n\
    <TimeTrigger>\r\n\
      <Repetition>\r\n\
        <Interval>{}</Interval>\r\n\
        <StopAtDurationEnd>false</StopAtDurationEnd>\r\n\
      </Repetition>\r\n\
      <StartBoundary>{}</StartBoundary>\r\n\
      <Enabled>true</Enabled>\r\n\
    </TimeTrigger>\r\n\
  </Triggers>\r\n\
  <Principals>\r\n\
    <Principal id=\"Author\">\r\n\
      <UserId>{}</UserId>\r\n\
      <LogonType>InteractiveToken</LogonType>\r\n\
      <RunLevel>LeastPrivilege</RunLevel>\r\n\
    </Principal>\r\n\
  </Principals>\r\n\
  <Settings>\r\n\
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n\
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n\
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
    <AllowHardTerminate>true</AllowHardTerminate>\r\n\
    <StartWhenAvailable>true</StartWhenAvailable>\r\n\
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>\r\n\
    <IdleSettings>\r\n\
      <StopOnIdleEnd>false</StopOnIdleEnd>\r\n\
      <RestartOnIdle>false</RestartOnIdle>\r\n\
    </IdleSettings>\r\n\
    <AllowStartOnDemand>true</AllowStartOnDemand>\r\n\
    <Enabled>true</Enabled>\r\n\
    <Hidden>true</Hidden>\r\n\
    <RunOnlyIfIdle>false</RunOnlyIfIdle>\r\n\
    <WakeToRun>false</WakeToRun>\r\n\
    <ExecutionTimeLimit>PT30M</ExecutionTimeLimit>\r\n\
    <Priority>7</Priority>\r\n\
  </Settings>\r\n\
  <Actions Context=\"Author\">\r\n\
    <Exec>\r\n\
      <Command>powershell.exe</Command>\r\n\
      <Arguments>{}</Arguments>\r\n\
      <WorkingDirectory>{}</WorkingDirectory>\r\n\
    </Exec>\r\n\
  </Actions>\r\n\
</Task>\r\n",
        xml_escape(&interval_iso),
        xml_escape(&user_id),
        xml_escape(&interval_iso),
        xml_escape(&start_boundary),
        xml_escape(&user_id),
        xml_escape(&arguments),
        xml_escape(&root.to_string_lossy()),
    ))
}

pub fn install_background_sync_task(root: &Path, interval_minutes: u32) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("background-sync-install is supported on Windows only".into());
    }
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Failed to locate kaihenfactory executable: {e}"))?;
    let xml_text = build_windows_task_xml(root, &exe_path, interval_minutes)?;
    let mut utf16_bytes = Vec::with_capacity(2 + xml_text.len() * 2);
    utf16_bytes.extend_from_slice(&[0xFF, 0xFE]); // UTF-16 LE BOM
    for unit in xml_text.encode_utf16() {
        utf16_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let tmp = tempfile::Builder::new()
        .prefix("kaihen-task-")
        .suffix(".xml")
        .tempfile()
        .map_err(|e| format!("Failed to create temp XML: {e}"))?;
    fs::write(tmp.path(), &utf16_bytes).map_err(|e| e.to_string())?;
    let out = hidden_command("schtasks.exe")
        .args([
            "/Create",
            "/TN",
            BACKGROUND_SYNC_TASK_NAME,
            "/XML",
            &tmp.path().to_string_lossy(),
            "/F",
        ])
        .output()
        .map_err(|e| format!("Failed to run schtasks.exe: {e}"))?;
    if !out.status.success() {
        let code = out.status.code().unwrap_or(-1);
        let err = String::from_utf8_lossy(&out.stderr);
        let std = String::from_utf8_lossy(&out.stdout);
        let detail = if !err.trim().is_empty() {
            err.trim()
        } else {
            std.trim()
        };
        return Err(format!("schtasks.exe /Create failed (exit {code}): {detail}"));
    }
    println!(
        "Registered Windows Task Scheduler task: {BACKGROUND_SYNC_TASK_NAME} (at logon + every {interval_minutes}m, Hidden)"
    );
    Ok(())
}
