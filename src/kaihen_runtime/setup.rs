use super::fs_guard::{
    no_links, read_json, safe_rel, save_json, sha256_hex, validate_uuid_str,
    write_atomic,
};
use super::unity_lock::{ensure_unity_project_closed, unity_project_is_open};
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
include!(concat!(env!("OUT_DIR"), "/embedded_unity_editor.rs"));

pub const CORE_VPM_REPOSITORIES: [&str; 6] = [
    "https://vpm.nadena.dev/vpm.json",
    "https://vpm.anatawa12.com/vpm.json",
    "https://vpm.limitex.dev/index.json",
    "https://azukimochi.github.io/vpm-repos/index.json",
    "https://vpm.narazaka.net/index.json",
    "https://suzuryg.github.io/vpm-repos/vpm.json",
];

pub const CONDITIONAL_VPM_REPOSITORIES: [(&str, &str); 2] = [
    ("com.vrcfury.vrcfury", "https://vcc.vrcfury.com/"),
    ("com.github.kurotu.vrc-quest-tools", "https://kurotu.github.io/vpm-repos/vpm.json"),
];

pub const CONDITIONAL_VPM_CONDITIONS: [(&str, &str); 2] = [
    ("com.vrcfury.vrcfury", "VRCFuryコンポーネント/資産を含むアバター・衣装の改変時"),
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

pub fn find_vrc_get_executable() -> Option<PathBuf> {
    if let Some(p) = find_in_path("vrc-get") {
        return Some(p);
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(if cfg!(windows) { "vrc-get.exe" } else { "vrc-get" }));
        }
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            candidates.push(local.join("Microsoft/WinGet/Links/vrc-get.exe"));
            candidates.push(local.join("Programs/vrc-get/vrc-get.exe"));
            let pkgs_dir = local.join("Microsoft/WinGet/Packages");
            if let Ok(entries) = fs::read_dir(&pkgs_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    if name.to_string_lossy().starts_with("anatawa12.vrc-get") {
                        candidates.push(entry.path().join("vrc-get.exe"));
                    }
                }
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            candidates.push(home.join(".cargo/bin/vrc-get.exe"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn install_vrc_get_via_winget() -> Result<PathBuf, String> {
    if let Some(existing) = find_vrc_get_executable() {
        return Ok(existing);
    }
    #[cfg(not(windows))]
    {
        return Err("vrc-get の自動導入は Windows 11 (winget) のみ対応しています。公式配布ページから vrc-get を導入してください。".into());
    }
    #[cfg(windows)]
    {
        let winget = find_in_path("winget").or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(|l| PathBuf::from(l).join("Microsoft/WindowsApps/winget.exe"))
                .filter(|p| p.is_file())
        });
        let Some(winget_bin) = winget else {
            return Err("winget が見つかりません。公式ページ (https://github.com/vrc-get/vrc-get/releases) から vrc-get を導入してください。".into());
        };
        println!("KAIHEN_PROGRESS: (1/2) VPM管理ツール (vrc-get) を自動導入中...");
        let mut out_cmd = Command::new(&winget_bin);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            out_cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = out_cmd.args([
            "install",
            "--id",
            "anatawa12.vrc-get",
            "--exact",
            "--source",
            "winget",
            "--accept-source-agreements",
            "--accept-package-agreements",
            "--no-upgrade",
        ])
        .stdin(Stdio::null())
        .output()
            .map_err(|e| format!("winget の起動に失敗しました: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let std = String::from_utf8_lossy(&out.stdout);
            let detail = if !err.trim().is_empty() { err.trim() } else { std.trim() };
            return Err(format!("vrc-get の自動導入に失敗しました: {detail}"));
        }
        println!("KAIHEN_PROGRESS: (2/2) 導入された vrc-get を確認中...");
        find_vrc_get_executable().ok_or_else(|| {
            "vrc-get の導入は完了しましたが実行ファイルが見つかりません。アプリを再起動して「再診断」を押してください。".to_owned()
        })
    }
}

pub fn find_unity_hub_executable() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            let hub_info = appdata.join("UnityHub/hubInfo.json");
            if let Ok(v) = read_json(&hub_info) {
                if let Some(p) = v.get("executablePath").and_then(Value::as_str) {
                    if !p.trim().is_empty() {
                        candidates.push(PathBuf::from(p));
                    }
                }
            }
        }
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:/Program Files".to_owned());
        candidates.push(PathBuf::from(pf).join("Unity Hub/Unity Hub.exe"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            candidates.push(local.join("Programs/Unity Hub/Unity Hub.exe"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/Applications/Unity Hub.app/Contents/MacOS/Unity Hub"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn unity_license_likely_active() -> bool {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            let verify = appdata.join("UnityHub/licenseVerification.json");
            if let Ok(v) = read_json(&verify) {
                if v.get("lastVerifiedAt").is_some_and(|t| !t.is_null()) {
                    return true;
                }
            }
        }
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:/ProgramData".to_owned());
        if PathBuf::from(pd).join("Unity/Unity_lic.ulf").is_file() {
            return true;
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            if local.join("Unity/Unity_lic.ulf").is_file() {
                return true;
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        true
    }
}

fn looks_like_mochifitter_name(raw: &str) -> bool {
    let low = raw.to_lowercase();
    low.contains("もちふぃった")
        || low.contains("mochifitter")
        || low.contains("outfitretargetingsystem")
}

fn mochifitter_product_like(value: &Value) -> bool {
    let name_match = value
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(looks_like_mochifitter_name);
    if name_match {
        return true;
    }
    let asset_match = value
        .get("packages")
        .and_then(Value::as_array)
        .is_some_and(|packages| {
            packages.iter().any(|pkg| {
                pkg.get("assets")
                    .and_then(Value::as_array)
                    .is_some_and(|assets| {
                        assets.iter().any(|asset| {
                            asset
                                .get("path")
                                .and_then(Value::as_str)
                                .is_some_and(|p| {
                                    p.to_ascii_lowercase()
                                        .starts_with("assets/outfitretargetingsystem/")
                                })
                        })
                    })
            })
        });
    asset_match
}

fn booth_root_from_config(root: &Path) -> Option<PathBuf> {
    read_json(&root.join("config.json"))
        .ok()
        .and_then(|cfg| {
            cfg.pointer("/paths/BOOTH_ROOT")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        })
}

/// Item 175: distinguish a MochiFitter package that is already downloaded in
/// BLM/BOOTH from one installed into the Unity project. Detection is
/// intentionally read-only and based on local catalog/download metadata only.
pub fn mochifitter_package_downloaded(root: &Path, data: Option<&Path>) -> bool {
    let metadata_names: Vec<String> = super::catalog_sync::booth_metadata(root)
        .unwrap_or_default()
        .into_values()
        .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect();

    if let Some(booth) = booth_root_from_config(root) {
        if let Ok(entries) = fs::read_dir(&booth) {
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().into_owned();
                if looks_like_mochifitter_name(&fname) {
                    return true;
                }
                if metadata_names.iter().any(|n| n == &fname && looks_like_mochifitter_name(n)) {
                    return true;
                }
            }
        }
    }
    // Also recognise metadata names even when the folder map/layout differs.
    if metadata_names.iter().any(|n| looks_like_mochifitter_name(n)) {
        return true;
    }

    if let Some(data) = data {
        if let Ok(cat) = read_json(&data.join("catalog.json")) {
            if let Some(products) = cat.get("products").and_then(Value::as_array) {
                if products.iter().any(|p| {
                    let key = p.get("product_key").and_then(Value::as_str).unwrap_or("");
                    let saved = p.get("saved").and_then(Value::as_bool) != Some(false);
                    saved && (key.starts_with("local:") || p.get("saved").is_none())
                        && mochifitter_product_like(p)
                }) {
                    return true;
                }
            }
        }
        let ndjson = data.join("sources/products.ndjson");
        if let Ok(file) = fs::File::open(&ndjson) {
            use std::io::BufRead;
            for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
                let Ok(row) = serde_json::from_str::<Value>(&line) else { continue };
                let key = row.get("product_key").and_then(Value::as_str).unwrap_or("");
                let saved = row.get("saved").and_then(Value::as_bool) != Some(false);
                if saved && key.starts_with("local:") && mochifitter_product_like(&row) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn mochifitter_status_label(installed: bool, downloaded: bool) -> &'static str {
    if installed {
        "installed"
    } else if downloaded {
        "downloaded"
    } else {
        "missing"
    }
}

pub fn open_unity_hub() -> Result<(), String> {
    if let Some(exe) = find_unity_hub_executable() {
        Command::new(&exe)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Unity Hub を起動できません: {e}"))?;
        return Ok(());
    }
    #[cfg(windows)]
    {
        let status = hidden_command("cmd")
            .args(["/C", "start", "", "unityhub://"])
            .stdin(Stdio::null())
            .status()
            .map_err(|e| format!("Unity Hub を開けません: {e}"))?;
        if status.success() {
            return Ok(());
        }
    }
    Err("Unity Hub が見つかりません。「Unity Hub をダウンロード」から導入してください。".into())
}

pub fn find_booth_library_manager_executable() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            candidates.push(local.join("BOOTH Library Manager/booth_library_manager_client.exe"));
            candidates.push(local.join("Programs/BOOTH Library Manager/BOOTH Library Manager.exe"));
            candidates.push(local.join("Programs/booth-library-manager/BOOTH Library Manager.exe"));
        }
        return candidates.into_iter().find(|p| p.is_file());
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn open_booth_library_manager() -> Result<(), String> {
    let Some(exe) = find_booth_library_manager_executable() else {
        return Err("BOOTH Library Manager が見つかりません。公式サイトから導入してください。".into());
    };
    Command::new(&exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("BOOTH Library Manager を起動できません: {e}"))?;
    Ok(())
}

fn dir_looks_like_booth_root(dir: &Path) -> bool {
    if !dir.is_dir() || !no_links(dir) {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten().take(64) {
        let p = entry.path();
        if p.is_dir() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.starts_with('b') && s.len() > 1 && s[1..].bytes().all(|b| b.is_ascii_digit()) {
                return true;
            }
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("unitypackage")) {
            return true;
        }
    }
    false
}

pub fn detect_booth_folder_candidates() -> Vec<PathBuf> {
    let mut raw_candidates = Vec::new();
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            let db_path = appdata.join("pm.booth.library-manager/data.db");
            if db_path.is_file() && no_links(&db_path) {
                if let Ok(db) = rusqlite::Connection::open_with_flags(
                    &db_path,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
                ) {
                    if let Ok(val) = db.query_row(
                        "select item_directory_path from preferences limit 1",
                        [],
                        |row| row.get::<_, rusqlite::types::Value>(0),
                    ) {
                        match val {
                            rusqlite::types::Value::Text(s) => {
                                let p = PathBuf::from(s.trim());
                                if p.is_absolute() {
                                    raw_candidates.push(p);
                                }
                            }
                            rusqlite::types::Value::Blob(b) => {
                                if let Ok(s) = std::str::from_utf8(&b) {
                                    let p = PathBuf::from(s.trim_matches('\0').trim());
                                    if p.is_absolute() {
                                        raw_candidates.push(p);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            for rel in [
                "Documents/BOOTH",
                "Downloads/BOOTH",
                "Desktop/BOOTH",
                "BOOTH",
                "Documents/BOOTH Library",
                "Downloads/BOOTH Library",
                "BOOTH_Items",
            ] {
                raw_candidates.push(home.join(rel));
            }
        }
    }
    let mut out = Vec::new();
    for cand in raw_candidates {
        if dir_looks_like_booth_root(&cand) && !out.iter().any(|existing: &PathBuf| existing == &cand) {
            out.push(cand);
        }
    }
    out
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
        return fs::read(&on_disk).map_err(|e| format!("unity/package.json を読めませんでした: {e}"));
    }
    Ok(EMBEDDED_UNITY_PACKAGE_JSON.as_bytes().to_vec())
}

pub fn vpm_package_specs(root: &Path) -> Result<(BTreeMap<String, String>, BTreeMap<String, String>), String> {
    let raw = unity_package_json_bytes(root)?;
    let pkg: Value = serde_json::from_slice(&raw)
        .map_err(|e| format!("unity/package.json の形式が不正です: {e}"))?;
    let mut core = BTreeMap::new();
    let core_raw = pkg
        .get("vpmDependencies")
        .and_then(Value::as_object)
        .ok_or("unity/package.json に vpmDependencies がありません")?;
    if let Some(avatars_ver) = core_raw.get("com.vrchat.avatars").and_then(Value::as_str) {
        core.insert("com.vrchat.base".to_owned(), avatars_ver.to_owned());
    } else {
        return Err("unity/package.json に com.vrchat.avatars がありません".into());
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
    let bin = find_vrc_get_executable().ok_or_else(|| {
        "VPM管理ツール (vrc-get) が見つかりません。画面上部の「環境・詳細」にある「vrc-get を自動導入」または公式ページから導入してから「再診断」を押してください。".to_owned()
    })?;
    let mut cmd = Command::new(&bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd
        .args(args)
        .current_dir(unity)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Failed to launch vrc-get: {e}"))?;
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

fn resolve_vpm(
    root: &Path,
    unity: &Path,
    extra_packages: &[String],
    progress_prefix: Option<&str>,
) -> Result<(), String> {
    let progress_to_stderr = progress_prefix.is_some();
    let emit = |line: &str| {
        if progress_to_stderr {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    };
    let (core_expected, conditional_expected) = vpm_package_specs(root)?;
    let mut expected = core_expected.clone();
    let mut extra_list = Vec::new();
    for name in extra_packages {
        if expected.contains_key(name) {
            continue;
        }
        let ver = conditional_expected
            .get(name)
            .ok_or_else(|| format!("不明な条件付きVPMパッケージです: {name}"))?;
        expected.insert(name.clone(), ver.clone());
        extra_list.push(name.clone());
    }
    let manifest_path = safe_rel(unity, "Packages/vpm-manifest.json")?;
    let mut manifest = read_json(&manifest_path)?;
    let missing = vpm_missing(unity, &expected, &manifest)?;
    if missing.is_empty() {
        return Ok(());
    }
    ensure_unity_project_closed(unity)?;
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
    match progress_prefix {
        Some(prefix) => eprintln!(
            "KAIHEN_PROGRESS: {prefix} VPM依存を準備中: {}",
            missing.join(", ")
        ),
        None => println!("KAIHEN_PROGRESS: VPM依存を準備中: {}", missing.join(", ")),
    }
    let (reg_rc, registered) = vrc_get(unity, &["repo", "list"], false)?;
    if reg_rc != 0 && registered.trim().is_empty() {
        return Err("VPMの依存一覧 (vrc-get repo list) を取得できませんでした".into());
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
                return Err(format!("vrc-get repo add {url} に失敗しました: {}", out.trim()));
            }
            if !out.trim().is_empty() {
                emit(out.trim());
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
            .ok_or("vpm-manifest.json の形式が不正です")?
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
        emit(&out);
    }

    let refreshed_manifest = read_json(&manifest_path)?;
    if !vpm_missing(unity, &expected, &refreshed_manifest)?.is_empty() {
        let (rc, out) = vrc_get(unity, &["resolve"], false)?;
        if rc != 0 {
            let (_, out2) = vrc_get(unity, &["resolve", "--no-update"], true)?;
            emit(&out2);
        } else if !out.trim().is_empty() {
            emit(out.trim());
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
    deploy_with_progress(root, unity, data, extra_vpm, None)
}

fn deploy_with_progress(
    root: &Path,
    unity: &Path,
    data: &Path,
    extra_vpm: &[String],
    progress_prefix: Option<&str>,
) -> Result<(), String> {
    resolve_vpm(root, unity, extra_vpm, progress_prefix)?;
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
                    .map_err(|e| format!("設定ファイルを読み込めませんでした: {e}"))?;
                files.insert(rel.clone(), bytes);
                files.insert(format!("{rel}.meta"), meta_bytes(&rel, false));
            }
        }
    } else {
        for &(rel, bytes) in EMBEDDED_EDITOR_FILES {
            let mut parts: Vec<&str> = rel.split('/').collect();
            parts.pop();
            for depth in 2..=parts.len() {
                let dir = parts[..depth].join("/");
                files
                    .entry(format!("{dir}.meta"))
                    .or_insert_with(|| meta_bytes(&dir, true));
            }
            files.insert(rel.to_owned(), bytes.to_vec());
            files.insert(format!("{rel}.meta"), meta_bytes(rel, false));
        }
    }

    if dest.exists() {
        check_unknown_embedded_files(&dest, &dest, &files)?;
    }

    let mut changes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (relative, payload) in &files {
        let target = safe_rel(&dest, relative)?;
        if target.exists() {
            let current = fs::read(&target)
                .map_err(|e| format!("既存ファイルを読み込めませんでした: {e}"))?;
            if current == *payload {
                continue;
            }
            let prev_hash = previous.get(relative).and_then(Value::as_str);
            if relative.ends_with(".meta") || prev_hash != Some(sha256_hex(&current).as_str()) {
                return Err(format!("ローカルの埋め込みパッケージと競合しています: {relative}"));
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
            return Err("公開パッケージ内にリンクが含まれています".into());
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
            return Err("埋め込みパッケージに不明なファイルがあります。上書きせず保持してください".into());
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
                return Err("埋め込みパッケージに不明なファイルがあります。上書きせず保持してください".into());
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
            "アップロード準備 (CAU) でサムネイル撮影を行うには、Unity の Project Settings > Editor > Enter Play Mode Settings で 'Reload Domain' を無効化する必要があります (現在: m_EnterPlayModeOptionsEnabled={en_disp}, m_EnterPlayModeOptions={opt_disp})。画面上部の「環境・詳細」にある「足りない準備を自動修復」ボタンで安全に修復できます。"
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
    eprintln!("KAIHEN_PROGRESS: (1/5) 準備状況を確認中...");
    let (expected, conditional_expected) = vpm_package_specs(root)?;
    let manifest_path = safe_rel(unity, "Packages/vpm-manifest.json")?;
    if fix {
        eprintln!("KAIHEN_PROGRESS: (2/5) VPM依存とUnityパッケージを自動修復中...");
        deploy_with_progress(root, unity, data, &[], Some("(2/5)"))?;
    } else {
        eprintln!("KAIHEN_PROGRESS: (2/5) VPM依存の状態を確認中...");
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

    eprintln!("KAIHEN_PROGRESS: (3/5) CAU PlayMode設定を確認中...");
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

    eprintln!("KAIHEN_PROGRESS: (4/5) Unity Editorとプラットフォーム対応を確認中...");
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

    eprintln!("KAIHEN_PROGRESS: (5/5) MochiFitterと診断結果を確認中...");
    let ors_ed = unity.join("Assets/OutfitRetargetingSystem/Editor");
    let mf_core = ors_ed.join("OutfitRetargetingSystem.dll").is_file()
        && ors_ed.join("Template.omochi").is_file()
        && (unity
            .join("Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/OutfitRetargetingSystem.exe")
            .is_file()
            || ors_ed.join("OutfitRetargetingSystem.exe").is_file());
    let mf_downloaded = mochifitter_package_downloaded(root, Some(data));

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
        "vrc_get_available": find_vrc_get_executable().is_some(),
        "unity_hub_available": find_unity_hub_executable().is_some(),
        "unity_license_likely_active": unity_license_likely_active(),
        "booth_manager_available": find_booth_library_manager_executable().is_some(),
        "booth_root_configured": true,
        "workspace_initialized": true,
        "mochifitter_core_installed": mf_core,
        "mochifitter_core_downloaded": mf_downloaded,
        "mochifitter_status": mochifitter_status_label(mf_core, mf_downloaded),
        "cau_playmode_settings": cau_playmode,
        "warnings": warnings,
        "unipeek": unipeek_status(),
        "ok": ok,
    });
    println!("{}", serde_json::to_string_pretty(&status).unwrap());
    Ok(ok)
}

pub fn run_check_setup_preinit(root: &Path) -> Result<bool, String> {
    eprintln!("KAIHEN_PROGRESS: (1/2) 保存先設定とUnity Editorを確認中...");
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
    eprintln!("KAIHEN_PROGRESS: (2/2) VPM管理ツールとMochiFitterを確認中...");
    let vrc_get_ok = find_vrc_get_executable().is_some();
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
    let mf_downloaded = mochifitter_package_downloaded(root, None);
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
        "unity_hub_available": find_unity_hub_executable().is_some(),
        "unity_license_likely_active": unity_license_likely_active(),
        "booth_manager_available": find_booth_library_manager_executable().is_some(),
        "booth_root_configured": booth_ok,
        "workspace_initialized": false,
        "mochifitter_core_installed": false,
        "mochifitter_core_downloaded": mf_downloaded,
        "mochifitter_status": mochifitter_status_label(false, mf_downloaded),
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

pub const REVIEW_SELECTION_MANIFEST: &str = "review-selection.json";
const REVIEW_SETTING_DIRECTORY: &str = "Assets/Uploader/KaihenFactory";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewTarget {
    pub selection_id: String,
    pub upload_setting_id: String,
    pub output_prefab_guid: String,
    pub avatar_name: String,
    pub visibility: String,
    pub platforms: Vec<String>,
}

pub fn parse_open_review_selection_args(args: &[String]) -> Result<Vec<String>, String> {
    if args.first().map(String::as_str) != Some("open-review") {
        return Err("Usage: kaihenfactory --task open-review --selection-id <id> [--selection-id <id> ...]".into());
    }
    let mut selection_ids = Vec::new();
    let mut idx = 1;
    while idx < args.len() {
        let token = &args[idx];
        if token == "--selection-id" {
            if idx + 1 >= args.len() {
                return Err("Usage: kaihenfactory --task open-review --selection-id <id> [--selection-id <id> ...]".into());
            }
            selection_ids.push(validate_uuid_str(&args[idx + 1])?);
            idx += 2;
        } else if let Some(rest) = token.strip_prefix("--selection-id=") {
            selection_ids.push(validate_uuid_str(rest)?);
            idx += 1;
        } else {
            return Err("Usage: kaihenfactory --task open-review --selection-id <id> [--selection-id <id> ...]".into());
        }
    }
    Ok(selection_ids)
}

// Resolve an explicit review selection against the published catalog. This is
// deliberately fail-closed: an empty, duplicate, missing, or non-CAU-ready
// selection never falls back to "all pending uploads".
pub fn resolve_review_selection_from_uploads(
    uploads: &[Value],
    selection_ids: &[String],
) -> Result<Vec<ReviewTarget>, String> {
    if selection_ids.is_empty() {
        return Err(
            "送信対象が選択されていません。GUIで送信するコーデを1件以上選んでください。"
                .into(),
        );
    }
    let mut requested = Vec::with_capacity(selection_ids.len());
    let mut seen = BTreeSet::new();
    for raw in selection_ids {
        let id = validate_uuid_str(raw)?;
        if !seen.insert(id.clone()) {
            return Err(
                "送信対象に同じコーデが重複しています。GUIで選び直してください。".into(),
            );
        }
        requested.push(id);
    }
    let mut groups: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for row in uploads {
        let Some(id) = row
            .get("selection_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        groups.entry(id.to_owned()).or_default().push(row);
    }
    let mut targets = Vec::with_capacity(requested.len());
    for id in requested {
        let rows = groups.get(&id).ok_or_else(|| {
            "選択したコーデがカタログに見つかりません。再同期して選び直してください。"
                .to_owned()
        })?;
        if rows.is_empty() {
            return Err(
                "選択したコーデがカタログに見つかりません。再同期して選び直してください。"
                    .into(),
            );
        }
        if rows
            .iter()
            .any(|row| row.get("state").and_then(Value::as_str) != Some("cau_registered"))
        {
            return Err(
                "選択したコーデは送信対象ではなくなりました（取消・除外・上書き済み）。再同期して選び直してください。"
                    .into(),
            );
        }
        let setting_path = format!("{REVIEW_SETTING_DIRECTORY}/{id}.asset");
        let mut output_guid: Option<String> = None;
        let mut platforms = BTreeSet::new();
        let mut visibility: Option<String> = None;
        let mut avatar_name: Option<String> = None;
        for row in rows {
            if row.get("upload_setting_id").and_then(Value::as_str) != Some(setting_path.as_str()) {
                return Err(
                    "選択したコーデのCAU設定が一致しません。再同期して選び直してください。"
                        .into(),
                );
            }
            let guid = row
                .get("output_prefab_guid")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if guid.is_empty() {
                return Err(
                    "選択したコーデの出力Prefabがありません。再作成してから選び直してください。"
                        .into(),
                );
            }
            if let Some(previous) = &output_guid {
                if previous != guid {
                    return Err(
                        "選択したコーデの出力が複数あります。再同期して選び直してください。".into(),
                    );
                }
            } else {
                output_guid = Some(guid.to_owned());
            }
            let platform = row
                .get("platform")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if !matches!(platform, "windows" | "quest" | "ios") {
                return Err(format!(
                    "選択したコーデのプラットフォームが未確認または不正です（対応: windows / quest / ios）: {platform}"
                ));
            }
            platforms.insert(platform.to_owned());
            let vis = row
                .get("visibility")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if !matches!(vis, "private" | "public") {
                return Err(format!(
                    "選択したコーデの公開範囲が未確認または不正です（対応: private / public）: {vis}"
                ));
            }
            if let Some(previous) = &visibility {
                if previous != vis {
                    return Err(
                        "選択したコーデの公開範囲がプラットフォーム間で一致しません。再同期して選び直してください。"
                            .into(),
                    );
                }
            } else {
                visibility = Some(vis.to_owned());
            }
            let name = row
                .get("avatar_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if name.is_empty()
                || super::naming::is_uuid_like(name)
                || !super::naming::is_valid_display_segment(name)
            {
                return Err(
                    "選択したコーデのアバター名が未設定または内部IDのみです。GUIで確認してから再同期してください。"
                        .into(),
                );
            }
            if let Some(previous) = &avatar_name {
                if previous != name {
                    return Err(
                        "選択したコーデのアバター名がプラットフォーム間で一致しません。再同期して選び直してください。"
                            .into(),
                    );
                }
            } else {
                avatar_name = Some(name.to_owned());
            }
        }
        let output_guid = output_guid.ok_or_else(|| {
            "選択したコーデの出力Prefabがありません。再作成してから選び直してください。"
                .to_owned()
        })?;
        let visibility = visibility.ok_or_else(|| {
            "選択したコーデの公開範囲が未確認です。再同期して選び直してください。".to_owned()
        })?;
        let avatar_name = avatar_name.ok_or_else(|| {
            "選択したコーデのアバター名が未設定です。GUIで確認してから再同期してください。"
                .to_owned()
        })?;
        if platforms.is_empty() {
            return Err(
                "選択したコーデのプラットフォームが未確認です。再同期して選び直してください。"
                    .into(),
            );
        }
        targets.push(ReviewTarget {
            selection_id: id.clone(),
            upload_setting_id: setting_path,
            output_prefab_guid: output_guid,
            avatar_name,
            visibility,
            platforms: platforms.into_iter().collect(),
        });
    }
    Ok(targets)
}

pub fn resolve_review_selection(
    catalog: &Value,
    selection_ids: &[String],
) -> Result<Vec<ReviewTarget>, String> {
    let uploads = catalog
        .get("uploads")
        .and_then(Value::as_array)
        .ok_or_else(|| "カタログのアップロード情報を読み込めません。再同期してください。".to_owned())?;
    resolve_review_selection_from_uploads(uploads, selection_ids)
}

pub fn review_selection_manifest(
    catalog_bytes: &[u8],
    targets: &[ReviewTarget],
) -> Result<Vec<u8>, String> {
    if targets.is_empty() {
        return Err("送信対象が選択されていません。".into());
    }
    let selection_ids: Vec<&str> = targets.iter().map(|t| t.selection_id.as_str()).collect();
    let manifest_targets: Vec<Value> = targets
        .iter()
        .map(|target| {
            json!({
                "selection_id": target.selection_id,
                "upload_setting_id": target.upload_setting_id,
                "output_prefab_guid": target.output_prefab_guid,
                "avatar_name": target.avatar_name,
                "visibility": target.visibility,
                "platforms": target.platforms,
            })
        })
        .collect();
    let manifest = json!({
        "schema_version": 1,
        "catalog_sha256": sha256_hex(catalog_bytes),
        "selection_ids": selection_ids,
        "targets": manifest_targets,
    });
    serde_json::to_vec(&manifest).map_err(|e| format!("JSON serialization error: {e}"))
}

pub fn open_review(
    root: &Path,
    unity: &Path,
    data: &Path,
    explicit: bool,
    selection_ids: &[String],
) -> Result<&'static str, String> {
    let catalog_path = safe_rel(data, "catalog.json")?;
    if !catalog_path.is_file() {
        if explicit {
            println!("KAIHEN_REVIEW_NOTICE: カタログがまだ同期されていません。先に「再同期」を実行してください。");
        }
        return Ok("no_pending");
    }
    let catalog_bytes = fs::read(&catalog_path)
        .map_err(|e| format!("Failed to read catalog {}: {e}", catalog_path.display()))?;
    let catalog: Value = serde_json::from_slice(&catalog_bytes)
        .map_err(|e| format!("Invalid JSON in {}: {e}", catalog_path.display()))?;
    let targets = match resolve_review_selection(&catalog, selection_ids) {
        Ok(targets) => targets,
        Err(message) => {
            if explicit {
                println!("KAIHEN_REVIEW_NOTICE: {message}");
            }
            return Ok(if selection_ids.is_empty() {
                "no_selection"
            } else {
                "stale_selection"
            });
        }
    };
    for target in &targets {
        let selection_id = &target.selection_id;
        let path = safe_rel(unity, &format!(".kaihenfactory/results/{selection_id}.json"))?;
        let result = if path.is_file() {
            read_json(&path)?
        } else {
            json!({})
        };
        if result.get("selection_id").and_then(Value::as_str) != Some(selection_id.as_str())
            || result
                .get("state")
                .and_then(Value::as_str)
                .is_some_and(|state| state != "cau_registered")
            || result
                .get("output_prefab_guid")
                .and_then(Value::as_str)
                .filter(|guid| !guid.is_empty())
                .is_some_and(|guid| guid != target.output_prefab_guid)
            || result
                .get("upload_setting_id")
                .and_then(Value::as_str)
                .filter(|setting| !setting.is_empty())
                .is_some_and(|setting| setting != target.upload_setting_id)
            || !has_complete_previews(unity, &result)
        {
            println!("KAIHEN_REVIEW_NOTICE: 選択したアバターの結果または試着画像が変わりました。「再同期」でCAU準備完了一覧を更新してから選び直してください。");
            return Ok("stale_selection");
        }
    }
    if unity_project_is_open(unity) {
        println!("KAIHEN_REVIEW_NOTICE: Unity Editorが既に開いています。選択した衣装だけを確認するため、Unity Editorを閉じてからGUIで再試行してください。");
        return Ok("already_open");
    }
    let manifest_bytes = review_selection_manifest(&catalog_bytes, &targets)?;
    let manifest_path = safe_rel(data, REVIEW_SELECTION_MANIFEST)?;
    write_atomic(&manifest_path, &manifest_bytes)?;
    let ed = editor(root, unity)?;
    let mut cmd = Command::new(&ed);
    cmd.arg("-projectPath")
        .arg(unity)
        .arg("-executeMethod")
        .arg("KaihenFactory.Batch.OpenReview")
        .arg("-kaihenReviewSelection")
        .arg(&manifest_path)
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
    println!("KAIHEN_REVIEW_NOTICE: 確認用にUnityを起動しました。外観と設定を確認してからCAUを開始してください。");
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
        return Err("定期同期の間隔は1分以上にしてください".into());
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
        "--headless powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command \"{ps_script}\""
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
      <Command>conhost.exe</Command>\r\n\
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
        return Err("定期同期の自動登録はWindowsのみ対応しています".into());
    }
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("kaihenfactory 実行ファイルの場所を確認できませんでした: {e}"))?;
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
        .map_err(|e| format!("一時ファイルを作成できませんでした: {e}"))?;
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
        .map_err(|e| format!("Windowsのタスク登録を実行できませんでした: {e}"))?;
    if !out.status.success() {
        let code = out.status.code().unwrap_or(-1);
        let err = String::from_utf8_lossy(&out.stderr);
        let std = String::from_utf8_lossy(&out.stdout);
        let detail = if !err.trim().is_empty() {
            err.trim()
        } else {
            std.trim()
        };
        return Err(format!("定期同期の登録に失敗しました（終了コード {code}）: {detail}"));
    }
    println!(
        "Registered Windows Task Scheduler task: {BACKGROUND_SYNC_TASK_NAME} (at logon + every {interval_minutes}m, Hidden)"
    );
    Ok(())
}

#[cfg(test)]
mod faceemo_vpm_spec_tests {
    use super::*;

    #[test]
    fn faceemo_1_7_0_is_a_core_vpm_dependency_with_official_repository() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let (core, conditional) = vpm_package_specs(root).unwrap();
        assert_eq!(
            core.get("jp.suzuryg.face-emo").map(String::as_str),
            Some("1.7.0")
        );
        assert!(!conditional.contains_key("jp.suzuryg.face-emo"));
        assert_eq!(
            conditional
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["com.github.kurotu.vrc-quest-tools", "com.vrcfury.vrcfury"]
        );
        assert!(CORE_VPM_REPOSITORIES.contains(&"https://suzuryg.github.io/vpm-repos/vpm.json"));
        assert!(!CONDITIONAL_VPM_REPOSITORIES
            .iter()
            .any(|(name, _)| *name == "jp.suzuryg.face-emo"));
        assert!(!CONDITIONAL_VPM_CONDITIONS
            .iter()
            .any(|(name, _)| *name == "jp.suzuryg.face-emo"));
    }
}
