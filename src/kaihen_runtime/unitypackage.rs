use super::fs_guard::{
    hash_file, hash_reader, mtime_ns, no_links, posix_rel, read_json, safe_join, safe_rel,
    sha256_bytes, write_atomic,
};
use super::unity_lock::unity_project_is_open;
use flate2::read::GzDecoder;
use regex::bytes::Regex as BytesRegex;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use uuid::Uuid;

const BUILTIN_GUIDS: [&str; 3] = [
    "00000000000000000000000000000000",
    "0000000000000000e000000000000000",
    "0000000000000000f000000000000000",
];
const IMPLICIT_FOLDER_NAMESPACE: Uuid = Uuid::from_u128(0x55d9b0aa_63cb_5e41_8851_206187a8b26a);

pub const YAML_EXTS: [&str; 10] = [
    ".prefab",
    ".mat",
    ".asset",
    ".anim",
    ".controller",
    ".overridecontroller",
    ".mask",
    ".playable",
    ".physicmaterial",
    ".physicsmaterial2d",
];
pub const SAFE_RAW_EXTS: [&str; 16] = [
    ".png", ".jpg", ".jpeg", ".tga", ".psd", ".exr", ".hdr", ".bmp", ".tif", ".tiff", ".fbx",
    ".obj", ".wav", ".ogg", ".mp3", ".shader",
];
pub const MOCHIFITTER_ROOT: &str = "assets/outfitretargetingsystem/";
const MOCHIFITTER_RAW_EXTS: [&str; 12] = [
    ".cs", ".dll", ".exe", ".py", ".omochi", ".json", ".npz", ".blend", ".dylib", ".txt", ".md",
    ".pyc",
];
const MOCHIFITTER_EXACT_NOEXT: [&str; 2] = [
    "assets/outfitretargetingsystem/supermochifitter/editor/linux-x64/outfitretargetingsystem",
    "assets/outfitretargetingsystem/supermochifitter/editor/mac-arm64/outfitretargetingsystem",
];

#[derive(Debug, Clone)]
pub struct ImportErrorInfo {
    pub message: String,
    pub error_code: String,
    pub target_guid: Option<String>,
    pub missing_guids: Vec<String>,
    pub strict_guids: Vec<String>,
    pub warning_guids: Vec<String>,
    pub warning_referenced_by: BTreeMap<String, Vec<String>>,
    pub referenced_by: BTreeMap<String, Vec<String>>,
    pub missing_prerequisites: Vec<Value>,
    pub resume_condition: Option<String>,
    pub details: Value,
}

impl ImportErrorInfo {
    pub fn simple(error_code: &str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            error_code: error_code.to_owned(),
            target_guid: None,
            missing_guids: Vec::new(),
            strict_guids: Vec::new(),
            warning_guids: Vec::new(),
            warning_referenced_by: BTreeMap::new(),
            referenced_by: BTreeMap::new(),
            missing_prerequisites: Vec::new(),
            resume_condition: None,
            details: json!({}),
        }
    }
}

#[derive(Debug)]
pub enum PackageImportError {
    Import(ImportErrorInfo),
    Other(String),
}

impl From<String> for PackageImportError {
    fn from(s: String) -> Self {
        Self::Other(s)
    }
}

impl From<&str> for PackageImportError {
    fn from(s: &str) -> Self {
        Self::Other(s.to_owned())
    }
}

impl std::fmt::Display for PackageImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Import(info) => f.write_str(&info.message),
            Self::Other(s) => f.write_str(s),
        }
    }
}

fn sorted_candidate_rows(candidates: &mut Vec<Value>) {
    candidates.sort_by(|a, b| {
        (
            a.get("source").and_then(Value::as_str).unwrap_or(""),
            a.get("sha256").and_then(Value::as_str).unwrap_or(""),
            a.get("path").and_then(Value::as_str).unwrap_or(""),
        )
            .cmp(&(
                b.get("source").and_then(Value::as_str).unwrap_or(""),
                b.get("sha256").and_then(Value::as_str).unwrap_or(""),
                b.get("path").and_then(Value::as_str).unwrap_or(""),
            ))
    });
}

fn conflict_candidate_names(candidates: &[Value]) -> String {
    let names: BTreeSet<String> = candidates
        .iter()
        .filter_map(|c| c.get("source").and_then(Value::as_str).map(str::to_owned))
        .collect();
    names.into_iter().collect::<Vec<_>>().join("、")
}

fn conflicting_candidates_message(candidates_by_guid: &BTreeMap<String, Vec<Value>>) -> String {
    let candidates: Vec<Value> = candidates_by_guid.values().flatten().cloned().collect();
    let names = conflict_candidate_names(&candidates);
    let detail = if candidates_by_guid.len() > 1 {
        format!("対象GUID {}件、候補: {names}", candidates_by_guid.len())
    } else {
        format!("候補: {names}")
    };
    format!(
        "依存アセットの候補が複数あり、同じGUIDの内容が異なるため上書きせず停止しました（{detail}）。このままでは衣装の依存関係を確定できないため改変を開始できません。対象パッケージの版を整理するか、Unityへ目的の依存アセットを手動導入して再同期してください。"
    )
}

fn guid_re() -> &'static BytesRegex {
    static RE: OnceLock<BytesRegex> = OnceLock::new();
    RE.get_or_init(|| BytesRegex::new(r"\bguid:\s*([0-9a-fA-F]{32})\b").unwrap())
}

fn script_guid_re() -> &'static BytesRegex {
    static RE: OnceLock<BytesRegex> = OnceLock::new();
    RE.get_or_init(|| {
        BytesRegex::new(r"(?m)^[ \t]*m_Script:\s*\{[^}\r\n]*\bguid:\s*([0-9a-fA-F]{32})\b")
            .unwrap()
    })
}

fn meta_re() -> &'static BytesRegex {
    static RE: OnceLock<BytesRegex> = OnceLock::new();
    RE.get_or_init(|| BytesRegex::new(r"(?m)^guid:\s*([0-9a-fA-F]{32})\s*$").unwrap())
}

fn importer_re() -> &'static BytesRegex {
    static RE: OnceLock<BytesRegex> = OnceLock::new();
    RE.get_or_init(|| BytesRegex::new(r"(?m)^([A-Za-z][A-Za-z0-9]*Importer):\s*$").unwrap())
}

fn folder_asset_re() -> &'static BytesRegex {
    static RE: OnceLock<BytesRegex> = OnceLock::new();
    RE.get_or_init(|| BytesRegex::new(r"(?m)^folderAsset:\s*yes\s*$").unwrap())
}

fn mochifitter_marker_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^assets/outfitretargetingsystem/editor/(?:outfitretargetingsystem\.dll|outfitretargetingsettings\.cs|template\.omochi|(?:config|avatar_data|pose_basis|posediff)_[^/]+\.json|deformation_[^/]+\.npz)$",
        )
        .unwrap()
    })
}

pub fn is_yaml_ext(path: &str) -> bool {
    let low = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!(".{}", s.to_ascii_lowercase()))
        .unwrap_or_default();
    YAML_EXTS.contains(&low.as_str())
}

pub fn is_safe_raw_ext(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!(".{}", s.to_ascii_lowercase()))
        .unwrap_or_default();
    SAFE_RAW_EXTS.contains(&ext.as_str()) && !ext.is_empty()
}

pub fn is_mochifitter_package<'a, I>(archive_paths: I) -> bool
where
    I: IntoIterator<Item = &'a str> + Clone,
{
    let has_marker = archive_paths
        .clone()
        .into_iter()
        .any(|p| mochifitter_marker_re().is_match(p));
    if !has_marker {
        return false;
    }
    for p in archive_paths {
        let low = p.to_lowercase();
        if low.starts_with(MOCHIFITTER_ROOT) {
            continue;
        }
        if let Some(ext) = Path::new(&low).extension().and_then(|s| s.to_str()) {
            let dot_ext = format!(".{ext}");
            if !YAML_EXTS.contains(&dot_ext.as_str()) && !SAFE_RAW_EXTS.contains(&dot_ext.as_str())
            {
                return false;
            }
        }
    }
    true
}

fn is_allowed_mochifitter_asset(path: &str) -> bool {
    let folded = path.to_lowercase();
    if !folded.starts_with(MOCHIFITTER_ROOT) {
        return false;
    }
    if let Some(ext) = Path::new(&folded).extension().and_then(|s| s.to_str()) {
        let dot_ext = format!(".{ext}");
        if MOCHIFITTER_RAW_EXTS.contains(&dot_ext.as_str()) {
            return true;
        }
    }
    MOCHIFITTER_EXACT_NOEXT.contains(&folded.as_str())
}

pub fn script_references(data: &[u8]) -> BTreeSet<String> {
    script_guid_re()
        .captures_iter(data)
        .filter_map(|cap| std::str::from_utf8(&cap[1]).ok().map(|s| s.to_ascii_lowercase()))
        .collect()
}

pub fn references(data: &[u8]) -> BTreeSet<String> {
    guid_re()
        .captures_iter(data)
        .filter_map(|cap| std::str::from_utf8(&cap[1]).ok().map(|s| s.to_ascii_lowercase()))
        .filter(|g| !BUILTIN_GUIDS.contains(&g.as_str()))
        .collect()
}

pub fn meta_guid(data: &[u8]) -> Result<String, String> {
    let cap = meta_re().captures(data).ok_or("Missing meta GUID")?;
    let s = std::str::from_utf8(&cap[1]).map_err(|_| "Invalid meta GUID")?;
    Ok(s.to_ascii_lowercase())
}

pub fn importer_name(data: &[u8]) -> Result<String, String> {
    let cap = importer_re().captures(data).ok_or("Unknown importer")?;
    let s = std::str::from_utf8(&cap[1]).map_err(|_| "Invalid importer name")?;
    Ok(s.to_owned())
}

pub fn pathname(raw: &[u8]) -> Result<String, String> {
    let s = std::str::from_utf8(raw).map_err(|_| "Invalid UTF-8 in pathname")?;
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let value = s.trim_end_matches(['\r', '\n']);
    let parts: Vec<&str> = value.split('/').collect();
    if parts.len() < 2 || parts[0] != "Assets" {
        return Err("パッケージ内のパスが Assets 配下にありません".into());
    }
    static RESERVED_RE: OnceLock<Regex> = OnceLock::new();
    let reserved = RESERVED_RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\..*)?$").unwrap()
    });
    for p in parts {
        if p.is_empty()
            || p == "."
            || p == ".."
            || p.ends_with('.')
            || p.ends_with(' ')
            || p.chars()
                .any(|c| (c as u32) < 32 || "\\/:*?\"<>|".contains(c))
            || reserved.is_match(p)
        {
            return Err("安全でないパッケージ内パスです".into());
        }
    }
    if value.to_ascii_lowercase().ends_with(".meta") {
        return Err(".meta という名前のアセットは取り込めません".into());
    }
    Ok(value.to_owned())
}

pub fn package_path(booth: &Path, filename: &str) -> Result<PathBuf, String> {
    let p = Path::new(filename);
    let joined = if p.is_absolute() {
        safe_join(booth, p)?
    } else {
        safe_join(booth, p)?
    };
    let rel = joined
        .strip_prefix(booth)
        .map_err(|_| "BOOTH_ROOT/b<番号> 配下の保存済み .unitypackage を選んでください")?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    static BOOTH_FOLDER_RE: OnceLock<Regex> = OnceLock::new();
    let bf_re = BOOTH_FOLDER_RE.get_or_init(|| Regex::new(r"^b[0-9]+$").unwrap());
    let is_upkg = joined
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("unitypackage"));
    if parts.len() < 2 || !bf_re.is_match(&parts[0]) || !is_upkg || !joined.is_file() {
        return Err("BOOTH_ROOT/b<番号> 配下の保存済み .unitypackage を選んでください".into());
    }
    Ok(joined)
}

fn valid_png_bytes(raw: &[u8]) -> bool {
    if raw.len() < 24 || &raw[..8] != b"\x89PNG\r\n\x1a\n" || &raw[12..16] != b"IHDR" {
        return false;
    }
    let w = u32::from_be_bytes([raw[16], raw[17], raw[18], raw[19]]);
    let h = u32::from_be_bytes([raw[20], raw[21], raw[22], raw[23]]);
    (1..=2048).contains(&w) && (1..=2048).contains(&h)
}

fn prefab_yaml_hints(payload: &[u8]) -> (bool, bool, Option<&'static str>) {
    static MESH_RE: OnceLock<BytesRegex> = OnceLock::new();
    static EDITOR_CLASS_RE: OnceLock<BytesRegex> = OnceLock::new();
    static VIEW_POS_RE: OnceLock<BytesRegex> = OnceLock::new();
    static BASE_LAYERS_RE: OnceLock<BytesRegex> = OnceLock::new();
    static SPECIAL_LAYERS_RE: OnceLock<BytesRegex> = OnceLock::new();
    static SPLIT_RE: OnceLock<BytesRegex> = OnceLock::new();

    let mesh_re = MESH_RE.get_or_init(|| BytesRegex::new(r"(?m)^--- !u!(?:137|23)\b").unwrap());
    let ec_re = EDITOR_CLASS_RE
        .get_or_init(|| BytesRegex::new(r"(?m)^  m_EditorClassIdentifier: .*VRCAvatarDescriptor\s*$").unwrap());
    let vp_re = VIEW_POS_RE.get_or_init(|| BytesRegex::new(r"(?m)^  ViewPosition:").unwrap());
    let bl_re = BASE_LAYERS_RE.get_or_init(|| BytesRegex::new(r"(?m)^  baseAnimationLayers:").unwrap());
    let sl_re = SPECIAL_LAYERS_RE.get_or_init(|| BytesRegex::new(r"(?m)^  specialAnimationLayers:").unwrap());
    let split_re = SPLIT_RE.get_or_init(|| BytesRegex::new(r"(?m)^--- !u!").unwrap());

    let has_mesh = mesh_re.is_match(payload);
    let has_ma = payload.windows(13).any(|w| w == b"ModularAvatar")
        || payload.windows(7).any(|w| w == b"VRCFury");
    let mut role_hint = None;
    for block in split_re.split(payload) {
        if !block.starts_with(b"114 ") {
            continue;
        }
        if ec_re.is_match(block)
            || (vp_re.is_match(block) && bl_re.is_match(block) && sl_re.is_match(block))
        {
            role_hint = Some("descriptor_candidate");
            break;
        }
    }
    (has_mesh, has_ma, role_hint)
}

fn read_limited<R: Read>(reader: &mut R, size: u64, limit: usize) -> Result<Vec<u8>, String> {
    if size as usize > limit {
        return Err("メタ情報またはテキストアセットのサイズが未対応です".into());
    }
    let mut buf = Vec::with_capacity(size as usize);
    reader
        .take((limit as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Archive read error: {e}"))?;
    if buf.len() > limit {
        return Err("メタ情報またはテキストアセットのサイズが未対応です".into());
    }
    Ok(buf)
}

pub fn list_prefabs(
    package: &Path,
    preview_dir: Option<&Path>,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    static DIR_RE: OnceLock<Regex> = OnceLock::new();
    static FILE_RE: OnceLock<Regex> = OnceLock::new();
    let dir_re = DIR_RE.get_or_init(|| Regex::new(r"^[0-9a-fA-F]{32}$").unwrap());
    let file_re = FILE_RE.get_or_init(|| {
        Regex::new(r"^[0-9a-fA-F]{32}/(?:asset|asset\.meta|pathname|preview\.png)$").unwrap()
    });

    let file = File::open(package).map_err(|e| format!("Cannot open {}: {e}", package.display()))?;
    let gz = GzDecoder::new(BufReader::new(file));
    let mut tf = tar::Archive::new(gz);

    let mut members: HashSet<String> = HashSet::new();
    let mut paths: HashMap<String, String> = HashMap::new();
    let mut metas: HashMap<String, bool> = HashMap::new(); // key -> is_folder
    let mut has_asset: HashSet<String> = HashSet::new();
    let mut hints: HashMap<String, &'static str> = HashMap::new();
    let mut mesh_hints: HashSet<String> = HashSet::new();
    let mut ma_hints: HashSet<String> = HashSet::new();
    let mut preview_buffers: HashMap<String, Vec<u8>> = HashMap::new();
    let mut preview_buffered_bytes: usize = 0;
    let mut overflow_preview_guids: HashSet<String> = HashSet::new();
    const PREVIEW_BUDGET: usize = 32 * 1024 * 1024;

    let entries = tf
        .entries()
        .map_err(|e| format!("Invalid tar archive {}: {e}", package.display()))?;
    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("Tar entry error: {e}"))?;
        let raw_name = entry
            .path()
            .map_err(|e| format!("Invalid tar entry path: {e}"))?
            .to_string_lossy()
            .replace('\\', "/");
        let name_trimmed = raw_name.trim_end_matches('/');
        let etype = entry.header().entry_type();
        if etype.is_dir() && dir_re.is_match(name_trimmed) {
            continue;
        }
        if !etype.is_file() || !file_re.is_match(name_trimmed) {
            return Err("安全でないか未対応のアーカイブ項目です".into());
        }
        let name = name_trimmed.to_ascii_lowercase();
        if !members.insert(name.clone()) {
            return Err("アーカイブ内の項目が重複しています".into());
        }
        let size = entry.header().size().map_err(|e| format!("Tar size error: {e}"))?;
        let (guid, leaf) = name.split_once('/').unwrap();
        match leaf {
            "pathname" => {
                let bytes = read_limited(&mut entry, size, 65536)?;
                paths.insert(name, pathname(&bytes)?);
            }
            "asset.meta" => {
                let bytes = read_limited(&mut entry, size, 16 * 1024 * 1024)?;
                if meta_guid(&bytes)? != guid {
                    return Err("アーカイブ内のGUIDが一致しません".into());
                }
                let is_folder = folder_asset_re().is_match(&bytes);
                metas.insert(name, is_folder);
            }
            "asset" => {
                has_asset.insert(guid.to_owned());
                if size <= 16 * 1024 * 1024 {
                    let known_prefab = paths
                        .get(&format!("{guid}/pathname"))
                        .is_none_or(|p| p.to_ascii_lowercase().ends_with(".prefab"));
                    if known_prefab {
                        let mut head = [0u8; 5];
                        if entry.read_exact(&mut head).is_ok() && &head == b"%YAML" {
                            let mut payload = head.to_vec();
                            entry
                                .take(16 * 1024 * 1024)
                                .read_to_end(&mut payload)
                                .map_err(|e| format!("Failed reading prefab payload: {e}"))?;
                            let (has_mesh, has_ma, role_hint) = prefab_yaml_hints(&payload);
                            if has_mesh {
                                mesh_hints.insert(guid.to_owned());
                            }
                            if has_ma {
                                ma_hints.insert(guid.to_owned());
                            }
                            if let Some(rh) = role_hint {
                                hints.insert(guid.to_owned(), rh);
                            }
                        }
                    }
                }
            }
            "preview.png" => {
                if preview_dir.is_some() && size <= 4 * 1024 * 1024 {
                    let known_prefab = paths
                        .get(&format!("{guid}/pathname"))
                        .is_none_or(|p| p.to_ascii_lowercase().ends_with(".prefab"));
                    if known_prefab {
                        if preview_buffered_bytes + (size as usize) <= PREVIEW_BUDGET {
                            let raw = read_limited(&mut entry, size, 4 * 1024 * 1024)?;
                            if valid_png_bytes(&raw) {
                                preview_buffered_bytes += raw.len();
                                preview_buffers.insert(guid.to_owned(), raw);
                            }
                        } else {
                            overflow_preview_guids.insert(guid.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut entry_paths: BTreeMap<String, String> = BTreeMap::new();
    let mut archive_paths_seen: HashSet<String> = HashSet::new();
    for (name, path) in &paths {
        let guid = name.split('/').next().unwrap();
        let lower_path = path.to_lowercase();
        if !archive_paths_seen.insert(lower_path) {
            return Err("パッケージ内のパスが重複しています".into());
        }
        let Some(&is_folder) = metas.get(&format!("{guid}/asset.meta")) else {
            return Err("アーカイブに対応するメタ情報がありません".into());
        };
        if !has_asset.contains(guid) && !is_folder {
            return Err("アーカイブに対応するアセットがありません".into());
        }
        entry_paths.insert(guid.to_owned(), path.clone());
    }
    for m in &members {
        let guid = m.split('/').next().unwrap();
        if !entry_paths.contains_key(guid) {
            return Err("パス情報のないアーカイブ項目があります".into());
        }
    }

    let prefabs_map: BTreeMap<String, String> = entry_paths
        .iter()
        .filter(|(g, p)| has_asset.contains(*g) && p.to_ascii_lowercase().ends_with(".prefab"))
        .map(|(g, p)| (g.clone(), p.clone()))
        .collect();

    let mut previews_written: HashSet<String> = HashSet::new();
    if let Some(pdir) = preview_dir {
        for guid in prefabs_map.keys() {
            if let Some(raw) = preview_buffers.remove(guid) {
                fs::create_dir_all(pdir).map_err(|e| e.to_string())?;
                let target = safe_rel(pdir, &format!("{guid}.png"))?;
                write_atomic(&target, &raw)?;
                previews_written.insert(guid.clone());
            }
        }
        preview_buffers.clear();
        let need_overflow: HashSet<String> = overflow_preview_guids
            .into_iter()
            .filter(|g| prefabs_map.contains_key(g) && !previews_written.contains(g))
            .collect();
        if !need_overflow.is_empty() {
            let file2 = File::open(package).map_err(|e| e.to_string())?;
            let gz2 = GzDecoder::new(BufReader::new(file2));
            let mut tf2 = tar::Archive::new(gz2);
            for entry_res in tf2.entries().map_err(|e| e.to_string())? {
                let mut entry = entry_res.map_err(|e| e.to_string())?;
                let raw_name = entry
                    .path()
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .replace('\\', "/");
                let name = raw_name.trim_end_matches('/').to_ascii_lowercase();
                if let Some((guid, "preview.png")) = name.split_once('/') {
                    if need_overflow.contains(guid) {
                        let size = entry.header().size().unwrap_or(0);
                        if size <= 4 * 1024 * 1024 {
                            let raw = read_limited(&mut entry, size, 4 * 1024 * 1024)?;
                            if valid_png_bytes(&raw) {
                                fs::create_dir_all(pdir).map_err(|e| e.to_string())?;
                                let target = safe_rel(pdir, &format!("{guid}.png"))?;
                                write_atomic(&target, &raw)?;
                                previews_written.insert(guid.to_owned());
                            }
                        }
                    }
                }
            }
        }
    }

    let assets_out: Vec<Value> = entry_paths
        .iter()
        .map(|(guid, path)| json!({ "guid": guid, "path": path }))
        .collect();
    let mut prefab_items: Vec<(String, String)> = prefabs_map
        .into_iter()
        .map(|(g, p)| (p, g))
        .collect();
    prefab_items.sort();
    let prefabs_out: Vec<Value> = prefab_items
        .into_iter()
        .map(|(path, guid)| {
            json!({
                "guid": guid,
                "path": path,
                "preview_png": previews_written.contains(&guid),
                "role_hint": hints.get(&guid).copied().unwrap_or("unknown"),
                "has_mesh_hint": mesh_hints.contains(&guid),
                "has_ma_or_vf_hint": ma_hints.contains(&guid),
            })
        })
        .collect();
    Ok((prefabs_out, assets_out))
}

pub fn registry_package_roots(unity: &Path) -> Result<Vec<PathBuf>, String> {
    let cache = safe_rel(unity, "Library/PackageCache")?;
    let lock = safe_rel(unity, "Packages/packages-lock.json")?;
    if !cache.is_dir() || !lock.is_file() {
        return Ok(Vec::new());
    }
    let lock_json = read_json(&lock)?;
    let Some(deps) = lock_json.get("dependencies").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    static NAME_RE: OnceLock<Regex> = OnceLock::new();
    let name_re = NAME_RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9_.-]+$").unwrap());
    let mut roots = Vec::new();
    let mut names: Vec<&String> = deps.keys().collect();
    names.sort();
    for name in names {
        let Some(spec) = deps.get(name).and_then(Value::as_object) else {
            continue;
        };
        let Some(ver) = spec.get("version").and_then(Value::as_str) else {
            continue;
        };
        if spec.get("source").and_then(Value::as_str) != Some("registry")
            || !name_re.is_match(name)
            || unity.join("Packages").join(name).exists()
        {
            continue;
        }
        let prefix = format!("{name}@");
        let mut candidates = Vec::new();
        for entry in fs::read_dir(&cache).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let folder = entry.path();
            let fname = entry.file_name();
            if !fname.to_string_lossy().starts_with(&prefix)
                || !folder.is_dir()
                || !no_links(&folder)
            {
                continue;
            }
            let manifest = safe_join(&cache, &folder.join("package.json"))?;
            if !manifest.is_file() {
                continue;
            }
            let meta = read_json(&manifest)?;
            if meta.get("name").and_then(Value::as_str) == Some(name.as_str())
                && meta.get("version").and_then(Value::as_str) == Some(ver)
            {
                candidates.push(folder);
            }
        }
        if candidates.len() == 1 {
            roots.push(candidates.pop().unwrap());
        }
    }
    Ok(roots)
}

fn package_asset(unity: &Path, path: &Path) -> bool {
    path.starts_with(unity.join("Packages")) || path.starts_with(unity.join("Library/PackageCache"))
}

struct ScannedPair {
    scope: &'static str,
    meta_path: PathBuf,
    meta_len: u64,
    meta_mtime_ns: i128,
    asset_path: PathBuf,
    asset_is_dir: bool,
    asset_len: u64,
    asset_mtime_ns: i128,
}

fn walk_asset_pairs(
    unity: &Path,
    mut by_path: Option<&mut HashMap<String, PathBuf>>,
) -> Result<Vec<ScannedPair>, String> {
    let mut scoped_roots: Vec<(&'static str, PathBuf)> = vec![
        ("assets", unity.join("Assets")),
        ("packages", unity.join("Packages")),
    ];
    for r in registry_package_roots(unity)? {
        scoped_roots.push(("package_cache", r));
    }
    scoped_roots.sort_by(|a, b| {
        let ka = format!("{}/", a.1.to_string_lossy().replace('\\', "/").to_lowercase());
        let kb = format!("{}/", b.1.to_string_lossy().replace('\\', "/").to_lowercase());
        ka.cmp(&kb)
    });

    let mut seen_rel_paths: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for (scope, root) in scoped_roots {
        if !root.is_dir() || !no_links(&root) {
            return Err("アセットの保存先が欠落しているかリンクになっています".into());
        }
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let mut entries_map: HashMap<String, (PathBuf, fs::Metadata, bool)> = HashMap::new();
            let mut names_lower: HashSet<String> = HashSet::new();
            for item in fs::read_dir(&dir).map_err(|e| e.to_string())? {
                let item = item.map_err(|e| e.to_string())?;
                let path = item.path();
                let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
                let is_link = meta.file_type().is_symlink() || {
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        (meta.file_attributes() & 0x400) != 0
                    }
                    #[cfg(not(windows))]
                    {
                        false
                    }
                };
                if is_link {
                    return Err("アセットのパスにリンクが含まれています".into());
                }
                let fname = item.file_name().to_string_lossy().into_owned();
                let key = fname.to_lowercase();
                if !names_lower.insert(key) {
                    return Err("大文字・小文字だけが異なるパスの衝突があります".into());
                }
                let rel = posix_rel(&path, unity)?.to_lowercase();
                if let Some(ref mut map) = by_path {
                    if map.contains_key(&rel) {
                        return Err("大文字・小文字だけが異なるパスの衝突があります".into());
                    }
                    map.insert(rel, path.clone());
                } else if !seen_rel_paths.insert(rel) {
                    return Err("大文字・小文字だけが異なるパスの衝突があります".into());
                }
                let is_dir = meta.is_dir();
                entries_map.insert(fname, (path, meta, is_dir));
            }
            let mut ordered: Vec<(String, bool, Option<PathBuf>, Option<ScannedPair>)> = Vec::new();
            for (name, (path, meta, is_dir)) in &entries_map {
                if *is_dir {
                    ordered.push((format!("{}/", name.to_lowercase()), true, Some(path.clone()), None));
                } else if let Some(asset_name) = name.strip_suffix(".meta") {
                    let Some((asset_path, asset_meta, asset_is_dir)) = entries_map.get(asset_name)
                    else {
                        if scope == "packages" || scope == "package_cache" {
                            continue;
                        }
                        let orphan_rel = posix_rel(&dir.join(asset_name), unity)?;
                        let orphan_meta_rel = format!("{orphan_rel}.meta");
                        let message = format!(
                            "対応するアセットがないメタ情報があります: {orphan_meta_rel}"
                        );
                        let marker = serde_json::json!({
                            "code": "orphan_meta",
                            "path": orphan_meta_rel,
                            "message": message,
                        });
                        return Err(format!("{message} KAIHEN_BLOCKER:{marker}"));
                    };
                    ordered.push((
                        asset_name.to_lowercase(),
                        false,
                        None,
                        Some(ScannedPair {
                            scope,
                            meta_path: path.clone(),
                            meta_len: meta.len(),
                            meta_mtime_ns: mtime_ns(meta),
                            asset_path: asset_path.clone(),
                            asset_is_dir: *asset_is_dir,
                            asset_len: asset_meta.len(),
                            asset_mtime_ns: mtime_ns(asset_meta),
                        }),
                    ));
                }
            }
            ordered.sort_by(|a, b| a.0.cmp(&b.0));
            // Push subdirs in reverse so stack pop visits them in ascending order.
            let mut subdirs = Vec::new();
            for (_, is_dir, subdir, pair) in ordered {
                if is_dir {
                    if let Some(sd) = subdir {
                        subdirs.push(sd);
                    }
                } else if let Some(p) = pair {
                    out.push(p);
                }
            }
            for sd in subdirs.into_iter().rev() {
                stack.push(sd);
            }
        }
    }
    // Sort globally by casefolded asset path so overlapping roots match merge order.
    out.sort_by(|a, b| {
        let pa = posix_rel(&a.asset_path, unity).unwrap_or_default().to_lowercase();
        let pb = posix_rel(&b.asset_path, unity).unwrap_or_default().to_lowercase();
        pa.cmp(&pb)
    });
    Ok(out)
}

pub fn installed(unity: &Path) -> Result<(HashMap<String, PathBuf>, HashMap<String, PathBuf>), String> {
    let mut by_guid = HashMap::new();
    let mut by_path = HashMap::new();
    let pairs = walk_asset_pairs(unity, Some(&mut by_path))?;
    for pair in pairs {
        let meta_bytes = fs::read(&pair.meta_path).map_err(|e| e.to_string())?;
        let guid = meta_guid(&meta_bytes)?;
        if by_guid.contains_key(&guid) {
            return Err(format!("同じGUIDのアセットが重複しています: {guid}"));
        }
        by_guid.insert(guid, pair.asset_path);
    }
    Ok((by_guid, by_path))
}

pub fn installed_package_controller_scripts(unity: &Path) -> Result<HashSet<String>, String> {
    let mut scripts = HashSet::new();
    let mut roots = vec![unity.join("Packages")];
    roots.extend(registry_package_roots(unity)?);
    for root in roots {
        if !root.is_dir() || !no_links(&root) {
            continue;
        }
        for entry in walkdir::WalkDir::new(&root) {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if !no_links(path) {
                return Err("アセットのパスにリンクが含まれています".into());
            }
            if entry.file_type().is_file()
                && path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("controller"))
            {
                let data = fs::read(path).map_err(|e| e.to_string())?;
                if data.starts_with(b"%YAML") {
                    scripts.extend(script_references(&data));
                }
            }
        }
    }
    Ok(scripts)
}

pub fn classify_asset_type(relative_path: &str, is_dir: bool, importer: &str) -> String {
    if is_dir {
        return "Folder".into();
    }
    let ext = Path::new(relative_path)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!(".{}", s.to_ascii_lowercase()))
        .unwrap_or_default();
    let mapped = match ext.as_str() {
        ".prefab" => Some("Prefab"),
        ".mat" => Some("Material"),
        ".controller" => Some("AnimatorController"),
        ".overridecontroller" => Some("AnimatorOverrideController"),
        ".anim" => Some("AnimationClip"),
        ".fbx" | ".obj" => Some("Model"),
        ".shader" => Some("Shader"),
        ".cginc" | ".hlsl" => Some("ShaderInclude"),
        ".shadergraph" | ".shadersubgraph" => Some("ShaderGraph"),
        ".compute" => Some("ComputeShader"),
        ".png" | ".jpg" | ".jpeg" | ".tga" | ".psd" | ".exr" | ".hdr" | ".bmp" | ".tif"
        | ".tiff" => Some("Texture"),
        ".wav" | ".ogg" | ".mp3" => Some("AudioClip"),
        ".cs" => Some("Script"),
        ".dll" => Some("Plugin"),
        ".asmdef" => Some("AssemblyDefinition"),
        ".asmref" => Some("AssemblyDefinitionReference"),
        ".mask" => Some("AvatarMask"),
        ".playable" => Some("TimelineAsset"),
        ".physicmaterial" => Some("PhysicMaterial"),
        ".physicsmaterial2d" => Some("PhysicsMaterial2D"),
        ".unity" => Some("SceneAsset"),
        _ => None,
    };
    if let Some(m) = mapped {
        return m.to_owned();
    }
    if ext == ".asset" {
        if relative_path.starts_with("Assets/Uploader/") {
            return "AvatarUploadSetting".into();
        }
        return "ScriptableObject".into();
    }
    if let Some(stripped) = ext.strip_prefix('.') {
        if !stripped.is_empty() {
            return stripped.to_uppercase();
        }
    }
    if importer.is_empty() {
        "Unknown".into()
    } else {
        importer.to_owned()
    }
}

pub fn scan_unity_assets(
    unity: &Path,
    previous_assets_path: Option<&Path>,
) -> Result<Vec<Value>, String> {
    let mut prior_by_path: HashMap<String, Value> = HashMap::new();
    if let Some(prev_path) = previous_assets_path {
        if prev_path.is_file() {
            if let Ok(file) = File::open(prev_path) {
                let reader = BufReader::new(file);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(val) = serde_json::from_str::<Value>(&line) {
                        if let Some(ap) = val.get("asset_path").and_then(Value::as_str) {
                            prior_by_path.insert(ap.to_owned(), val);
                        }
                    }
                }
            }
        }
    }

    let mut pkg_cache: HashMap<(String, String), (Option<String>, Option<String>)> = HashMap::new();
    let mut lookup_pkg = |scope: &str, rel: &str| -> (Option<String>, Option<String>) {
        if scope == "assets" {
            return (None, None);
        }
        let parts: Vec<&str> = rel.split('/').collect();
        let (key, manifest) = if scope == "packages" && parts.len() >= 2 {
            (
                ("packages".to_owned(), parts[1].to_owned()),
                unity.join("Packages").join(parts[1]).join("package.json"),
            )
        } else if scope == "package_cache" && parts.len() >= 3 {
            (
                ("package_cache".to_owned(), parts[2].to_owned()),
                unity.join("Library/PackageCache").join(parts[2]).join("package.json"),
            )
        } else {
            return (None, None);
        };
        if let Some(cached) = pkg_cache.get(&key) {
            return cached.clone();
        }
        let info = if manifest.is_file() && no_links(&manifest) {
            read_json(&manifest)
                .ok()
                .map(|d| {
                    (
                        d.get("name").and_then(Value::as_str).map(str::to_owned),
                        d.get("version").and_then(Value::as_str).map(str::to_owned),
                    )
                })
                .unwrap_or((None, None))
        } else {
            (None, None)
        };
        pkg_cache.insert(key, info.clone());
        info
    };

    static HEX32_RE: OnceLock<Regex> = OnceLock::new();
    let hex32_re = HEX32_RE.get_or_init(|| Regex::new(r"^[0-9a-f]{32}$").unwrap());

    let pairs = walk_asset_pairs(unity, None)?;
    let mut seen_guids = HashSet::new();
    let mut rows = Vec::with_capacity(pairs.len());

    for pair in pairs {
        let rel_asset = posix_rel(&pair.asset_path, unity)?;
        let (package_name, package_version) = lookup_pkg(pair.scope, &rel_asset);
        let identity = json!([
            pair.asset_is_dir,
            if pair.asset_is_dir { 0 } else { pair.asset_len },
            if pair.asset_is_dir { 0 } else { pair.asset_mtime_ns as i64 },
            pair.meta_len,
            pair.meta_mtime_ns as i64,
        ]);

        let cached_hit = prior_by_path.get(&rel_asset).filter(|prev| {
            prev.get("identity") == Some(&identity)
                && prev.get("source_scope").and_then(Value::as_str) == Some(pair.scope)
                && prev.get("package_name").and_then(Value::as_str) == package_name.as_deref()
                && prev.get("package_version").and_then(Value::as_str) == package_version.as_deref()
                && prev
                    .get("guid")
                    .and_then(Value::as_str)
                    .is_some_and(|g| hex32_re.is_match(g))
        });

        let row = if let Some(prev) = cached_hit {
            prev.clone()
        } else {
            let meta_bytes = fs::read(&pair.meta_path).map_err(|e| e.to_string())?;
            let guid = meta_guid(&meta_bytes)?;
            let imp = importer_name(&meta_bytes).unwrap_or_else(|_| "Unknown".into());
            let mut deps = references(&meta_bytes);
            deps.remove(&guid);
            let mut scripts = BTreeSet::new();
            let asset_sha256: Option<String> = if pair.asset_is_dir {
                None
            } else if is_yaml_ext(&rel_asset) && pair.asset_len <= 128 * 1024 * 1024 {
                let payload = fs::read(&pair.asset_path).map_err(|e| e.to_string())?;
                let digest = hex::encode(sha256_bytes(&payload));
                if payload.starts_with(b"%YAML") {
                    for d in references(&payload) {
                        if d != guid {
                            deps.insert(d);
                        }
                    }
                    scripts.extend(script_references(&payload));
                }
                Some(digest)
            } else {
                Some(hex::encode(hash_file(&pair.asset_path)?))
            };
            json!({
                "guid": guid,
                "asset_path": rel_asset,
                "asset_type": classify_asset_type(&rel_asset, pair.asset_is_dir, &imp),
                "importer": imp,
                "source_scope": pair.scope,
                "package_name": package_name,
                "package_version": package_version,
                "asset_sha256": asset_sha256,
                "dependency_guids": deps.into_iter().collect::<Vec<_>>(),
                "script_guids": scripts.into_iter().collect::<Vec<_>>(),
                "identity": identity,
            })
        };
        let guid = row["guid"].as_str().unwrap_or_default().to_owned();
        if !seen_guids.insert(guid.clone()) {
            return Err(format!("同じGUIDのアセットが重複しています: {guid}"));
        }
        rows.push(row);
    }
    Ok(rows)
}

#[derive(Clone)]
struct TarAssetLoc {
    pos: u64,
    size: u64,
}

struct ArchiveEntry {
    path: String,
    meta: Vec<u8>,
    asset: Option<TarAssetLoc>,
    archive_idx: usize,
}

struct OpenedArchive {
    tar_file: tempfile::NamedTempFile,
    stream: File,
    before_len: u64,
    before_mtime: i128,
    expected_sha: String,
    prefabs: HashMap<String, String>,
    entries: HashMap<String, ArchiveEntry>,
    archive_paths: HashMap<String, String>,
}

fn read_tar_loc(tar_file: &File, loc: &TarAssetLoc, limit: usize) -> Result<Vec<u8>, String> {
    if loc.size as usize > limit {
        return Err("メタ情報またはテキストアセットのサイズが未対応です".into());
    }
    let mut f = tar_file.try_clone().map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(loc.pos)).map_err(|e| e.to_string())?;
    let mut buf = Vec::with_capacity(loc.size as usize);
    f.take(loc.size)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

fn hash_tar_loc(tar_file: &File, loc: &TarAssetLoc) -> Result<[u8; 32], String> {
    let mut f = tar_file.try_clone().map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(loc.pos)).map_err(|e| e.to_string())?;
    let mut limited = f.take(loc.size);
    hash_reader(&mut limited)
}

fn copy_tar_loc_to_file(tar_file: &File, loc: &TarAssetLoc, dest: &Path) -> Result<(), String> {
    let mut src = tar_file.try_clone().map_err(|e| e.to_string())?;
    src.seek(SeekFrom::Start(loc.pos)).map_err(|e| e.to_string())?;
    let mut limited = src.take(loc.size);
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| e.to_string())?;
    std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
    Ok(())
}

fn open_verified_archive(
    package: &Path,
    expected: &str,
    scratch_dir: &Path,
    archive_idx: usize,
) -> Result<Option<OpenedArchive>, String> {
    let mut stream = File::open(package).map_err(|e| e.to_string())?;
    let before = stream.metadata().map_err(|e| e.to_string())?;
    let before_len = before.len();
    let before_mtime = mtime_ns(&before);
    let digest = hex::encode(hash_reader(&mut stream)?);
    if digest != expected {
        return Ok(None);
    }
    stream.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut raw_tar = tempfile::Builder::new()
        .prefix(".kaihen-tar-")
        .tempfile_in(scratch_dir)
        .map_err(|e| e.to_string())?;
    {
        let mut gz = GzDecoder::new(BufReader::new(&stream));
        std::io::copy(&mut gz, raw_tar.as_file_mut())
            .map_err(|e| format!("Decompression error: {e}"))?;
        raw_tar.as_file_mut().flush().map_err(|e| e.to_string())?;
    }
    let after = stream.metadata().map_err(|e| e.to_string())?;
    if (after.len(), mtime_ns(&after)) != (before_len, before_mtime) {
        return Err("展開中にパッケージの内容が変更されました".into());
    }
    raw_tar
        .as_file_mut()
        .seek(SeekFrom::Start(0))
        .map_err(|e| e.to_string())?;

    static DIR_RE: OnceLock<Regex> = OnceLock::new();
    static FILE_RE: OnceLock<Regex> = OnceLock::new();
    let dir_re = DIR_RE.get_or_init(|| Regex::new(r"^[0-9a-fA-F]{32}$").unwrap());
    let file_re = FILE_RE.get_or_init(|| {
        Regex::new(r"^[0-9a-fA-F]{32}/(?:asset|asset\.meta|pathname|preview\.png)$").unwrap()
    });

    let mut members: HashSet<String> = HashSet::new();
    let mut paths: HashMap<String, String> = HashMap::new();
    let mut metas: HashMap<String, (Vec<u8>, bool)> = HashMap::new();
    let mut assets: HashMap<String, TarAssetLoc> = HashMap::new();

    {
        let reader = raw_tar.as_file().try_clone().map_err(|e| e.to_string())?;
        let mut tf = tar::Archive::new(reader);
        for entry_res in tf.entries().map_err(|e| e.to_string())? {
            let mut entry = entry_res.map_err(|e| e.to_string())?;
            let raw_name = entry
                .path()
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            let name_trimmed = raw_name.trim_end_matches('/');
            let etype = entry.header().entry_type();
            if etype.is_dir() && dir_re.is_match(name_trimmed) {
                continue;
            }
            if !etype.is_file() || !file_re.is_match(name_trimmed) {
                return Err("安全でないか未対応のアーカイブ項目です".into());
            }
            let name = name_trimmed.to_ascii_lowercase();
            if !members.insert(name.clone()) {
                return Err("アーカイブ内の項目が重複しています".into());
            }
            let size = entry.header().size().map_err(|e| e.to_string())?;
            let pos = entry.raw_file_position();
            let (guid, leaf) = name.split_once('/').unwrap();
            match leaf {
                "pathname" => {
                    let bytes = read_limited(&mut entry, size, 65536)?;
                    paths.insert(name, pathname(&bytes)?);
                }
                "asset.meta" => {
                    let bytes = read_limited(&mut entry, size, 16 * 1024 * 1024)?;
                    if meta_guid(&bytes)? != guid {
                        return Err("アーカイブ内のGUIDが一致しません".into());
                    }
                    let is_folder = folder_asset_re().is_match(&bytes);
                    metas.insert(name, (bytes, is_folder));
                }
                "asset" => {
                    assets.insert(guid.to_owned(), TarAssetLoc { pos, size });
                }
                _ => {}
            }
        }
    }

    let mut entries = HashMap::new();
    let mut archive_paths = HashMap::new();
    let mut prefabs = HashMap::new();
    for (name, path) in paths {
        let guid = name.split('/').next().unwrap().to_owned();
        let lower_path = path.to_lowercase();
        if archive_paths.contains_key(&lower_path) {
            return Err("パッケージ内のパスが重複しています".into());
        }
        let Some((meta, is_folder)) = metas.remove(&format!("{guid}/asset.meta")) else {
            return Err("アーカイブに対応するメタ情報がありません".into());
        };
        let asset = assets.remove(&guid);
        if asset.is_none() && !is_folder {
            return Err("アーカイブに対応するアセットがありません".into());
        }
        if asset.is_some() && path.to_ascii_lowercase().ends_with(".prefab") {
            prefabs.insert(guid.clone(), path.clone());
        }
        archive_paths.insert(lower_path, guid.clone());
        entries.insert(
            guid,
            ArchiveEntry {
                path,
                meta,
                asset,
                archive_idx,
            },
        );
    }
    for m in &members {
        let guid = m.split('/').next().unwrap();
        if !entries.contains_key(guid) {
            return Err("パス情報のないアーカイブ項目があります".into());
        }
    }
    Ok(Some(OpenedArchive {
        tar_file: raw_tar,
        stream,
        before_len,
        before_mtime,
        expected_sha: expected.to_owned(),
        prefabs,
        entries,
        archive_paths,
    }))
}

pub struct PlannedWrite {
    pub dest: PathBuf,
    pub dest_meta: PathBuf,
    pub source: Option<PathBuf>,
    pub meta_bytes: Vec<u8>,
}

fn open_selected_packages(
    booth: &Path,
    package_specs: &[(String, String)],
    scratch_dir: &Path,
) -> Result<
    (
        Vec<OpenedArchive>,
        HashMap<PathBuf, usize>,
        HashMap<String, ArchiveEntry>,
        HashMap<String, String>,
        HashMap<String, (String, String)>,
        HashSet<String>,
    ),
    PackageImportError,
> {
    let mut archives: Vec<OpenedArchive> = Vec::new();
    let mut pkg_to_idx: HashMap<PathBuf, usize> = HashMap::new();
    let mut entries: HashMap<String, ArchiveEntry> = HashMap::new();
    let mut archive_paths: HashMap<String, String> = HashMap::new();
    let mut entry_sources: HashMap<String, (String, String)> = HashMap::new();
    let mut mochifitter_sources: HashSet<String> = HashSet::new();

    for (filename, expected) in package_specs {
        let package = package_path(booth, filename)?;
        let pkg_source = posix_rel(&package, booth)?;
        if let Some(&idx) = pkg_to_idx.get(&package) {
            if archives[idx].expected_sha != *expected {
                return Err(PackageImportError::Other(
                    "異なるバージョンのパッケージが同時に選ばれています".into(),
                ));
            }
            continue;
        }
        let idx = archives.len();
        let Some(mut opened) = open_verified_archive(&package, expected, scratch_dir, idx)? else {
            return Err(PackageImportError::Other(
                "選択したBOOTHパッケージが変更されました。再同期して選び直してください".into(),
            ));
        };
        if is_mochifitter_package(opened.archive_paths.keys().map(String::as_str)) {
            mochifitter_sources.insert(pkg_source.clone());
        }
        let local_entries = std::mem::take(&mut opened.entries);
        archives.push(opened);
        pkg_to_idx.insert(package, idx);

        for (key, item) in local_entries {
            if let Some(existing) = entries.get(&key) {
                let same_asset = match (&existing.asset, &item.asset) {
                    (None, None) => true,
                    (Some(a1), Some(a2)) => {
                        hash_tar_loc(archives[existing.archive_idx].tar_file.as_file(), a1)?
                            == hash_tar_loc(archives[idx].tar_file.as_file(), a2)?
                    }
                    _ => false,
                };
                if existing.path != item.path || existing.meta != item.meta || !same_asset {
                    return Err(PackageImportError::Import(ImportErrorInfo {
                        message: format!("選択したパッケージ間でGUIDが衝突しています: {}", item.path),
                        error_code: "conflicting_selected_guid".into(),
                        target_guid: Some(key.clone()),
                        missing_guids: vec![key.clone()],
                        resume_condition: Some(format!(
                            "選択した複数パッケージ間でGUID {key} ({}) の内容が衝突しています。パッケージの組み合わせを確認してください。",
                            item.path
                        )),
                        ..ImportErrorInfo::simple("conflicting_selected_guid", "")
                    }));
                }
            } else {
                let lower_path = item.path.to_lowercase();
                if archive_paths.contains_key(&lower_path) {
                    return Err(PackageImportError::Import(ImportErrorInfo {
                        message: format!("選択したパッケージ間で出力先パスが衝突しています: {}", item.path),
                        error_code: "conflicting_selected_path".into(),
                        target_guid: Some(key.clone()),
                        resume_condition: Some(format!(
                            "選択した複数パッケージ間で出力先パス '{}' が衝突しています。パッケージの組み合わせを確認してください。",
                            item.path
                        )),
                        ..ImportErrorInfo::simple("conflicting_selected_path", "")
                    }));
                }
                archive_paths.insert(lower_path, key.clone());
                entries.insert(key.clone(), item);
                entry_sources.insert(key, (pkg_source.clone(), expected.clone()));
            }
        }
    }
    Ok((
        archives,
        pkg_to_idx,
        entries,
        archive_paths,
        entry_sources,
        mochifitter_sources,
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn import_prefabs(
    booth: &Path,
    unity: &Path,
    data: &Path,
    selections: &[(String, String, String)], // (source, guid, expected_sha256)
    lookup_dependencies: &dyn Fn(&str) -> Result<Vec<(String, String)>, String>,
    before_write: &mut dyn FnMut(&[PlannedWrite]) -> Result<(), String>,
    lookup_existing_provenance: &dyn Fn(&str, &str) -> Result<Option<String>, String>,
    resolved_paths: Option<&mut Vec<String>>,
) -> Result<Vec<Value>, PackageImportError> {
    if selections.is_empty() {
        return Ok(Vec::new());
    }
    if unity_project_is_open(unity) {
        return Err(PackageImportError::Import(ImportErrorInfo {
            resume_condition: Some("Unity Editor を閉じてから再実行してください。".into()),
            ..ImportErrorInfo::simple("unity_editor_open", "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。")
        }));
    }
    let scratch = tempfile::Builder::new()
        .prefix("open-")
        .tempdir_in(data)
        .map_err(|e| e.to_string())?;
    let specs: Vec<(String, String)> = selections
        .iter()
        .map(|(f, _, exp)| (f.clone(), exp.clone()))
        .collect();
    let (
        mut archives,
        mut pkg_to_idx,
        mut entries,
        mut archive_paths,
        mut entry_sources,
        mut mochifitter_sources,
    ) = open_selected_packages(booth, &specs, scratch.path())?;

    let mut selected = BTreeSet::new();
    for (filename, guid, _) in selections {
        let pkg = package_path(booth, filename)?;
        let idx = pkg_to_idx[&pkg];
        let g = guid.to_ascii_lowercase();
        if !archives[idx].prefabs.contains_key(&g) {
            return Err(PackageImportError::Other(
                "選択したGUIDはパッケージ内のPrefabではありません".into(),
            ));
        }
        selected.insert(g);
    }

    import_archives(
        booth,
        unity,
        data,
        scratch.path(),
        &mut archives,
        &mut pkg_to_idx,
        &mut entries,
        &mut archive_paths,
        &mut entry_sources,
        &mut mochifitter_sources,
        &selected,
        Some(lookup_dependencies),
        before_write,
        Some(lookup_existing_provenance),
        resolved_paths,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn import_mochifitter_packages(
    booth: &Path,
    unity: &Path,
    data: &Path,
    package_specs: &[(String, String)],
    lookup_dependencies: &dyn Fn(&str) -> Result<Vec<(String, String)>, String>,
    before_write: &mut dyn FnMut(&[PlannedWrite]) -> Result<(), String>,
    lookup_existing_provenance: &dyn Fn(&str, &str) -> Result<Option<String>, String>,
    resolved_paths: Option<&mut Vec<String>>,
) -> Result<Vec<Value>, PackageImportError> {
    if package_specs.is_empty() {
        return Ok(Vec::new());
    }
    if unity_project_is_open(unity) {
        return Err(PackageImportError::Import(ImportErrorInfo {
            resume_condition: Some("Unity Editor を閉じてから再実行してください。".into()),
            ..ImportErrorInfo::simple("unity_editor_open", "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。")
        }));
    }
    let scratch = tempfile::Builder::new()
        .prefix("open-mf-")
        .tempdir_in(data)
        .map_err(|e| e.to_string())?;
    let (
        mut archives,
        mut pkg_to_idx,
        mut entries,
        mut archive_paths,
        mut entry_sources,
        mut mochifitter_sources,
    ) = open_selected_packages(booth, package_specs, scratch.path())?;

    for (filename, _) in package_specs {
        let pkg_source = posix_rel(&package_path(booth, filename)?, booth)?;
        if !mochifitter_sources.contains(&pkg_source) {
            return Err(PackageImportError::Import(ImportErrorInfo {
                resume_condition: Some(
                    "選択されたMochiFitterプロファイル・本体パッケージの構成を確認してください。"
                        .into(),
                ),
                ..ImportErrorInfo::simple(
                    "invalid_mochifitter_package",
                    format!("MochiFitter用のパッケージとして認識できません: {pkg_source}"),
                )
            }));
        }
    }

    let (_, existing_paths) = installed(unity)?;
    let selected: BTreeSet<String> = entries
        .iter()
        .filter(|(_, entry)| {
            let low = entry.path.to_lowercase();
            low.starts_with(MOCHIFITTER_ROOT)
                && !existing_paths
                    .get(&low)
                    .is_some_and(|existing| existing.is_file())
        })
        .map(|(g, _)| g.clone())
        .collect();
    if selected.is_empty() {
        return Ok(Vec::new());
    }

    import_archives(
        booth,
        unity,
        data,
        scratch.path(),
        &mut archives,
        &mut pkg_to_idx,
        &mut entries,
        &mut archive_paths,
        &mut entry_sources,
        &mut mochifitter_sources,
        &selected,
        Some(lookup_dependencies),
        before_write,
        Some(lookup_existing_provenance),
        resolved_paths,
    )
}

#[allow(clippy::too_many_arguments)]
fn import_archives(
    booth: &Path,
    unity: &Path,
    data: &Path,
    scratch_dir: &Path,
    archives: &mut Vec<OpenedArchive>,
    pkg_to_idx: &mut HashMap<PathBuf, usize>,
    entries: &mut HashMap<String, ArchiveEntry>,
    archive_paths: &mut HashMap<String, String>,
    entry_sources: &mut HashMap<String, (String, String)>,
    mochifitter_sources: &mut HashSet<String>,
    selected: &BTreeSet<String>,
    lookup_dependencies: Option<&dyn Fn(&str) -> Result<Vec<(String, String)>, String>>,
    before_write: &mut dyn FnMut(&[PlannedWrite]) -> Result<(), String>,
    lookup_existing_provenance: Option<&dyn Fn(&str, &str) -> Result<Option<String>, String>>,
    mut resolved_paths: Option<&mut Vec<String>>,
) -> Result<Vec<Value>, PackageImportError> {
    let mut resolved_out: BTreeSet<String> = BTreeSet::new();
    let (guids, paths) = installed(unity)?;
    let product_roots: HashSet<String> = pkg_to_idx
        .keys()
        .filter_map(|p| {
            posix_rel(p, booth)
                .ok()
                .and_then(|rel| rel.split('/').next().map(str::to_owned))
        })
        .collect();

    let staged_dir = tempfile::Builder::new()
        .prefix("import-")
        .tempdir_in(data)
        .map_err(|e| e.to_string())?;

    let mut yaml_hashes: HashMap<String, [u8; 32]> = HashMap::new();
    let mut implicit_folders: BTreeSet<String> = BTreeSet::new();
    let mut reused_yaml: Vec<Value> = Vec::new();
    let mut closure: BTreeSet<String> = BTreeSet::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut queue: Vec<String> = selected.iter().cloned().collect();
    let mut missing: BTreeSet<String> = BTreeSet::new();
    let mut referenced_by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut script_referenced: BTreeSet<String> = BTreeSet::new();
    let mut conflict_errors: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut unsupported_assets: Vec<Value> = Vec::new();

    let mut supplemental_entries: HashMap<PathBuf, (usize, HashMap<String, ArchiveEntry>, HashMap<String, String>)> =
        HashMap::new();

    while let Some(guid) = queue.pop() {
        if !visited.insert(guid.clone()) {
            continue;
        }
        if !entries.contains_key(&guid) {
            if guids.contains_key(&guid) {
                continue;
            }
            let Some(lookup) = lookup_dependencies else {
                missing.insert(guid);
                continue;
            };
            let mut rows = lookup(&guid)?;
            rows.sort();
            rows.dedup();
            let preferred: Vec<(String, String)> = rows
                .iter()
                .filter(|(src, _)| {
                    src.split('/')
                        .next()
                        .is_some_and(|r| product_roots.contains(r))
                })
                .cloned()
                .collect();
            let chosen_rows = if preferred.is_empty() { rows } else { preferred };

            struct DepMatch {
                source: String,
                expected: String,
                pkg_path: PathBuf,
                path: String,
            }
            let mut matches: Vec<DepMatch> = Vec::new();
            for (source, expected) in chosen_rows {
                let pkg = package_path(booth, &source)?;
                if pkg_to_idx.contains_key(&pkg) && !supplemental_entries.contains_key(&pkg) {
                    continue;
                }
                if !supplemental_entries.contains_key(&pkg) {
                    let idx = archives.len();
                    let Some(mut opened) =
                        open_verified_archive(&pkg, &expected, scratch_dir, idx)?
                    else {
                        return Err(PackageImportError::Other(format!("依存するBOOTHパッケージが変更されました。再同期してください: {source}")));
                    };
                    if is_mochifitter_package(opened.archive_paths.keys().map(String::as_str)) {
                        mochifitter_sources.insert(source.clone());
                    }
                    let loc_entries = std::mem::take(&mut opened.entries);
                    let loc_paths = std::mem::take(&mut opened.archive_paths);
                    archives.push(opened);
                    pkg_to_idx.insert(pkg.clone(), idx);
                    supplemental_entries.insert(pkg.clone(), (idx, loc_entries, loc_paths));
                }
                let (idx, loc_entries, _) = &supplemental_entries[&pkg];
                if archives[*idx].expected_sha != expected || !loc_entries.contains_key(&guid) {
                    return Err(PackageImportError::Other(format!("依存関係の対応情報がパッケージと一致しません。再同期してください: {source}")));
                }
                matches.push(DepMatch {
                    source,
                    expected,
                    pkg_path: pkg,
                    path: loc_entries[&guid].path.clone(),
                });
            }

            if matches.is_empty() {
                missing.insert(guid);
                continue;
            }
            let first = &matches[0];
            let (first_idx, first_loc_entries, _) = &supplemental_entries[&first.pkg_path];
            let first_entry = &first_loc_entries[&guid];
            let mut conflict = false;
            for other in &matches[1..] {
                let (other_idx, other_loc_entries, _) = &supplemental_entries[&other.pkg_path];
                let other_entry = &other_loc_entries[&guid];
                let same_asset = match (&first_entry.asset, &other_entry.asset) {
                    (None, None) => true,
                    (Some(a1), Some(a2)) => {
                        hash_tar_loc(archives[*first_idx].tar_file.as_file(), a1)?
                            == hash_tar_loc(archives[*other_idx].tar_file.as_file(), a2)?
                    }
                    _ => false,
                };
                if other_entry.path != first_entry.path
                    || other_entry.meta != first_entry.meta
                    || !same_asset
                {
                    conflict = true;
                    break;
                }
            }
            if conflict {
                let mut cands: Vec<Value> = matches
                    .iter()
                    .map(|m| {
                        json!({
                            "source": m.source,
                            "sha256": m.expected,
                            "path": m.path,
                        })
                    })
                    .collect();
                sorted_candidate_rows(&mut cands);
                conflict_errors.insert(guid.clone(), cands);
                continue;
            }

            // Include target guid + ancestor folder entries from supplemental package.
            let mut include_keys = vec![guid.clone()];
            let mut p = Path::new(&first_entry.path).parent();
            while let Some(parent) = p {
                let parent_posix = parent.to_string_lossy().replace('\\', "/").to_lowercase();
                if let Some(k) = supplemental_entries[&first.pkg_path].2.get(&parent_posix) {
                    include_keys.push(k.clone());
                }
                p = parent.parent();
            }
            let (sup_idx, sup_entries, _) = &supplemental_entries[&first.pkg_path];
            for key in include_keys {
                let src_entry = &sup_entries[&key];
                if let Some(existing) = entries.get(&key) {
                    let same_asset = match (&existing.asset, &src_entry.asset) {
                        (None, None) => true,
                        (Some(a1), Some(a2)) => {
                            hash_tar_loc(archives[existing.archive_idx].tar_file.as_file(), a1)?
                                == hash_tar_loc(archives[*sup_idx].tar_file.as_file(), a2)?
                        }
                        _ => false,
                    };
                    if existing.path != src_entry.path
                        || existing.meta != src_entry.meta
                        || !same_asset
                    {
                        return Err(PackageImportError::Import(ImportErrorInfo {
                            message: format!("依存先GUIDが衝突しています: {key}"),
                            error_code: "conflicting_dependency_guid".into(),
                            target_guid: Some(key.clone()),
                            missing_guids: vec![key.clone()],
                            resume_condition: Some(format!(
                                "補完パッケージのGUID {key} ({}) が選択済みパッケージと衝突しています。",
                                src_entry.path
                            )),
                            ..ImportErrorInfo::simple("conflicting_dependency_guid", "")
                        }));
                    }
                    continue;
                }
                let lower_path = src_entry.path.to_lowercase();
                if let Some(prev_key) = archive_paths.get(&lower_path) {
                    if prev_key != &key {
                        return Err(PackageImportError::Import(ImportErrorInfo {
                            message: format!("依存先のパスが衝突しています: {}", src_entry.path),
                            error_code: "conflicting_dependency_path".into(),
                            target_guid: Some(key.clone()),
                            resume_condition: Some(format!(
                                "補完パッケージのパス '{}' が選択済みパッケージと衝突しています。",
                                src_entry.path
                            )),
                            ..ImportErrorInfo::simple("conflicting_dependency_path", "")
                        }));
                    }
                }
                archive_paths.insert(lower_path, key.clone());
                entries.insert(
                    key.clone(),
                    ArchiveEntry {
                        path: src_entry.path.clone(),
                        meta: src_entry.meta.clone(),
                        asset: src_entry.asset.clone(),
                        archive_idx: *sup_idx,
                    },
                );
                entry_sources.insert(
                    key,
                    (first.source.clone(), first.expected.clone()),
                );
            }
            println!(
                "BOOTH dependency: {guid} <- {} sha256: {}",
                first.source, first.expected
            );
        }

        closure.insert(guid.clone());
        let (path, meta, asset_loc, arch_idx) = {
            let e = &entries[&guid];
            (
                e.path.clone(),
                e.meta.clone(),
                e.asset.clone(),
                e.archive_idx,
            )
        };
        if let Some(existing_dest) = guids.get(&guid) {
            if package_asset(unity, existing_dest) {
                if selected.contains(&guid) {
                    return Err(PackageImportError::Other(
                        "選択したPrefabはAssets配下のPrefabではありません".into(),
                    ));
                }
                continue;
            }
        }
        let meta_refs = references(&meta);
        for dep in meta_refs {
            if dep != guid {
                referenced_by
                    .entry(dep.clone())
                    .or_default()
                    .insert(format!("{path}.meta"));
                queue.push(dep);
            }
        }
        if let Some(loc) = asset_loc {
            if is_yaml_ext(&path) {
                let payload = read_tar_loc(
                    archives[arch_idx].tar_file.as_file(),
                    &loc,
                    128 * 1024 * 1024,
                )?;
                if !payload.starts_with(b"%YAML") {
                    return Err(PackageImportError::Other(format!("未対応の非テキストUnityアセットです: {path}")));
                }
                let scripts = script_references(&payload);
                for dep in references(&payload) {
                    if dep != guid {
                        referenced_by
                            .entry(dep.clone())
                            .or_default()
                            .insert(path.clone());
                        if scripts.contains(&dep) {
                            script_referenced.insert(dep.clone());
                        }
                        queue.push(dep);
                    }
                }
                if guids.contains_key(&guid) {
                    yaml_hashes.insert(guid.clone(), sha256_bytes(&payload));
                } else {
                    fs::write(staged_dir.path().join(&guid), &payload)
                        .map_err(|e| e.to_string())?;
                }
            } else if !is_safe_raw_ext(&path) {
                let pkg_src = entry_sources.get(&guid);
                let allowed_mf = pkg_src
                    .is_some_and(|(s, _)| mochifitter_sources.contains(s))
                    && is_allowed_mochifitter_asset(&path);
                if !allowed_mf {
                    let suffix = Path::new(&path)
                        .extension()
                        .and_then(|s| s.to_str())
                        .map(|s| format!(".{}", s.to_ascii_lowercase()))
                        .unwrap_or_else(|| "(no extension)".into());
                    let pkg_json = pkg_src
                        .map(|(s, sha)| json!({ "source": s, "sha256": sha }))
                        .unwrap_or(Value::Null);
                    unsupported_assets.push(json!({
                        "guid": guid,
                        "path": path,
                        "suffix": suffix,
                        "package": pkg_json,
                    }));
                }
            }
        }
        let mut p = Path::new(&path).parent();
        while let Some(parent) = p {
            let parent_posix = parent.to_string_lossy().replace('\\', "/");
            let key = parent_posix.to_lowercase();
            if let Some(folder_guid) = archive_paths.get(&key) {
                queue.push(folder_guid.clone());
            } else if !parent_posix.is_empty()
                && parent_posix != "Assets"
                && parent_posix != "."
                && !paths.contains_key(&key)
            {
                implicit_folders.insert(parent_posix);
            }
            p = parent.parent();
        }
    }

    if !conflict_errors.is_empty() {
        let conflict_guids: Vec<String> = conflict_errors.keys().cloned().collect();
        let mut conflict_refs = BTreeMap::new();
        let mut prerequisites = Vec::new();
        for g in &conflict_guids {
            let cands = &conflict_errors[g];
            let refs: Vec<String> = referenced_by
                .get(g)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default();
            let candidate_names = conflict_candidate_names(cands);
            prerequisites.push(json!({
                "kind": "conflicting_dependency_candidates",
                "target": g,
                "summary": format!("GUID {g} の依存候補が内容不一致: {candidate_names}"),
                "referrers": refs,
            }));
            conflict_refs.insert(g.clone(), refs);
        }
        return Err(PackageImportError::Import(ImportErrorInfo {
            message: conflicting_candidates_message(&conflict_errors),
            error_code: "conflicting_dependency_candidates".into(),
            target_guid: (conflict_guids.len() == 1).then(|| conflict_guids[0].clone()),
            missing_guids: conflict_guids,
            referenced_by: conflict_refs,
            missing_prerequisites: prerequisites,
            resume_condition: Some("依存GUIDの候補パッケージが複数あり内容が一致しません。対象パッケージの版を整理するか、Unityへ目的の依存アセットを手動導入して再同期してください。".into()),
            details: json!({ "candidates_by_guid": conflict_errors }),
            ..ImportErrorInfo::simple("conflicting_dependency_candidates", "")
        }));
    }

    let mut warning_guids: BTreeSet<String> = BTreeSet::new();
    if !missing.is_empty() {
        let mut strict: BTreeSet<String> = missing
            .intersection(&script_referenced)
            .cloned()
            .collect();
        if !strict.is_empty() {
            let pkg_ctrl_scripts = installed_package_controller_scripts(unity)?;
            let legacy: Vec<String> = strict
                .iter()
                .filter(|g| {
                    pkg_ctrl_scripts.contains(*g)
                        && referenced_by.get(*g).is_some_and(|refs| {
                            !refs.is_empty()
                                && refs.iter().all(|r| r.to_ascii_lowercase().ends_with(".controller"))
                        })
                })
                .cloned()
                .collect();
            for g in legacy {
                strict.remove(&g);
            }
        }
        warning_guids = missing.difference(&strict).cloned().collect();
        if !strict.is_empty() {
            let all_guids: BTreeSet<String> = strict.union(&warning_guids).cloned().collect();
            let mut all_refs = BTreeMap::new();
            for g in &all_guids {
                all_refs.insert(
                    g.clone(),
                    referenced_by
                        .get(g)
                        .map(|s| s.iter().cloned().collect::<Vec<_>>())
                        .unwrap_or_default(),
                );
            }
            let mut prereqs = Vec::new();
            for g in &strict {
                prereqs.push(json!({
                    "kind": "missing_script_dependency",
                    "target": g,
                    "summary": format!("不足スクリプトGUID {g}（参照元 {}件）", all_refs[g].len()),
                    "referrers": all_refs[g],
                }));
            }
            for g in &warning_guids {
                prereqs.push(json!({
                    "kind": "missing_dependency",
                    "target": g,
                    "summary": format!("不足非スクリプトGUID {g}（参照元 {}件）", all_refs[g].len()),
                    "referrers": all_refs[g],
                }));
            }
            let details_str = all_guids
                .iter()
                .map(|g| format!("{g} <- {}", all_refs[g].join(", ")))
                .collect::<Vec<_>>()
                .join("; ");
            let strict_vec: Vec<String> = strict.into_iter().collect();
            let warn_vec: Vec<String> = warning_guids.into_iter().collect();
            let missing_vec: Vec<String> = all_guids.into_iter().collect();
            return Err(PackageImportError::Import(ImportErrorInfo {
                message: format!(
                    "不足しているスクリプト依存のGUID ({}件): {details_str}",
                    missing_vec.len()
                ),
                error_code: "missing_script_dependency_guids".into(),
                target_guid: (strict_vec.len() == 1).then(|| strict_vec[0].clone()),
                missing_guids: missing_vec,
                strict_guids: strict_vec.clone(),
                warning_guids: warn_vec.clone(),
                referenced_by: all_refs,
                missing_prerequisites: prereqs,
                resume_condition: Some("不足しているスクリプト・アセット依存GUIDをBOOTH商品またはVPMパッケージから導入・再同期してください。".into()),
                details: json!({ "strict_guids": strict_vec, "warning_guids": warn_vec }),
                ..ImportErrorInfo::simple("missing_script_dependency_guids", "")
            }));
        }
    }

    if !unsupported_assets.is_empty() {
        unsupported_assets.sort_by(|a, b| {
            let pa = a["path"].as_str().unwrap_or("").to_lowercase();
            let pb = b["path"].as_str().unwrap_or("").to_lowercase();
            pa.cmp(&pb).then_with(|| a["guid"].as_str().cmp(&b["guid"].as_str()))
        });
        let mut refs_map = BTreeMap::new();
        let mut prereqs = Vec::new();
        let mut suffixes = BTreeSet::new();
        for item in &mut unsupported_assets {
            let guid = item["guid"].as_str().unwrap_or("").to_owned();
            let path = item["path"].as_str().unwrap_or("").to_owned();
            let suffix = item["suffix"].as_str().unwrap_or("").to_owned();
            suffixes.insert(suffix.clone());
            let refs: Vec<String> = referenced_by
                .get(&guid)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default();
            item["referrers"] = json!(refs);
            let pkg_label = item["package"]["source"]
                .as_str()
                .map(|s| format!(" [{s}]"))
                .unwrap_or_default();
            prereqs.push(json!({
                "kind": "unsupported_asset_type",
                "target": guid,
                "summary": format!("手動インポートが必要な形式 {suffix}: {path}{pkg_label}"),
                "referrers": refs,
            }));
            refs_map.insert(guid, refs);
        }
        let suffix_list = suffixes.into_iter().collect::<Vec<_>>().join(", ");
        let paths_joined = unsupported_assets
            .iter()
            .filter_map(|x| x["path"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let missing_guids: Vec<String> = unsupported_assets
            .iter()
            .filter_map(|x| x["guid"].as_str().map(str::to_owned))
            .collect();
        return Err(PackageImportError::Import(ImportErrorInfo {
            message: format!("手動インポートが必要なアセット形式です: {paths_joined}"),
            error_code: "unsupported_asset_type".into(),
            target_guid: missing_guids.first().filter(|_| missing_guids.len() == 1).cloned(),
            missing_guids,
            referenced_by: refs_map,
            missing_prerequisites: prereqs,
            resume_condition: Some(format!(
                "未対応形式のアセット（{suffix_list}）を該当BOOTHパッケージからUnityへ手動インポートして保存した後、再同期・再実行してください。"
            )),
            details: json!({ "unsupported_assets": unsupported_assets }),
            ..ImportErrorInfo::simple("unsupported_asset_type", "")
        }));
    }

    let implicit_folders: Vec<String> = {
        let mut v: Vec<String> = implicit_folders
            .into_iter()
            .filter(|p| !archive_paths.contains_key(&p.to_lowercase()))
            .collect();
        v.sort_by(|a, b| {
            a.matches('/')
                .count()
                .cmp(&b.matches('/').count())
                .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
        });
        v
    };

    let mut plan: Vec<PlannedWrite> = Vec::new();
    for relative in implicit_folders {
        let dest = safe_rel(unity, &relative)?;
        let dest_meta = safe_rel(unity, &format!("{relative}.meta"))?;
        if dest.exists() || dest_meta.exists() {
            return Err(PackageImportError::Other(format!(
                "管理外の親フォルダと競合しています: {relative}"
            )));
        }
        let guid = Uuid::new_v5(
            &IMPLICIT_FOLDER_NAMESPACE,
            relative.to_lowercase().as_bytes(),
        )
        .simple()
        .to_string();
        if guids.contains_key(&guid) || entries.contains_key(&guid) {
            return Err(PackageImportError::Other(format!(
                "生成した親フォルダのGUIDが競合しています: {relative}"
            )));
        }
        let folder_meta = format!(
            "fileFormatVersion: 2\nguid: {guid}\nfolderAsset: yes\n\
DefaultImporter:\n  externalObjects: {{}}\n  userData: \n\
  assetBundleName: \n  assetBundleVariant: \n"
        )
        .into_bytes();
        plan.push(PlannedWrite {
            dest,
            dest_meta,
            source: None,
            meta_bytes: folder_meta,
        });
    }

    let mut ordered_closure: Vec<String> = closure.into_iter().collect();
    ordered_closure.sort_by_key(|g| {
        let e = &entries[g];
        (e.archive_idx, e.asset.as_ref().map(|a| a.pos as i64).unwrap_or(-1))
    });

    let mut guid_path_collisions: Vec<Value> = Vec::new();
    for guid in ordered_closure {
        let entry = &entries[&guid];
        let path = &entry.path;
        let dest = safe_rel(unity, path)?;
        if let Some(ex) = guids.get(&guid) {
            if package_asset(unity, ex) {
                continue;
            }
        }
        let dest_meta = safe_rel(unity, &format!("{path}.meta"))?;
        if let Some(existing) = guids.get(&guid) {
            if existing != &dest {
                let existing_rel = posix_rel(existing, unity)?;
                let req_prov = entry_sources
                    .get(&guid)
                    .map(|(s, sha)| json!({ "source": s, "sha256": sha }))
                    .unwrap_or(Value::Null);
                let existing_prov = match lookup_existing_provenance {
                    Some(f) => f(&guid, &existing_rel)?,
                    None => None,
                };
                let referrers: Vec<String> = referenced_by
                    .get(&guid)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.iter().cloned().collect())
                    .unwrap_or_else(|| vec![path.clone()]);
                guid_path_collisions.push(json!({
                    "guid": guid,
                    "requested_path": path,
                    "existing_path": existing_rel,
                    "requested_package": req_prov,
                    "existing_provenance": existing_prov,
                    "referrers": referrers,
                }));
                continue;
            }
        }
        if !guid_path_collisions.is_empty() {
            continue;
        }
        let lp = path.to_lowercase();
        let lm = format!("{lp}.meta");
        if paths.get(&lp).is_some_and(|p| p != &dest)
            || paths.get(&lm).is_some_and(|p| p != &dest_meta)
        {
            let mut refs_map = BTreeMap::new();
            let refs: Vec<String> = referenced_by
                .get(&guid)
                .filter(|s| !s.is_empty())
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_else(|| vec![path.clone()]);
            refs_map.insert(guid.clone(), refs);
            return Err(PackageImportError::Import(ImportErrorInfo {
                message: format!("大文字・小文字だけが異なる保存先と衝突しています: {path}"),
                error_code: "case_insensitive_destination_collision".into(),
                target_guid: Some(guid),
                referenced_by: refs_map,
                resume_condition: Some(format!(
                    "大文字・小文字違いの同名パスが既に存在するため '{path}' を配置できません。Unityで既存資産のパスを確認してください。"
                )),
                ..ImportErrorInfo::simple("case_insensitive_destination_collision", "")
            }));
        }
        if guids.contains_key(&guid) {
            let dest_meta_bytes = fs::read(&dest_meta).ok();
            let same_importer = dest_meta.is_file()
                && dest_meta_bytes
                    .as_deref()
                    .and_then(|b| importer_name(b).ok())
                    == importer_name(&entry.meta).ok();
            if !same_importer {
                let refs: Vec<String> = referenced_by
                    .get(&guid)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.iter().cloned().collect())
                    .unwrap_or_else(|| vec![path.clone()]);
                let mut refs_map = BTreeMap::new();
                refs_map.insert(guid.clone(), refs.clone());
                return Err(PackageImportError::Import(ImportErrorInfo {
                    message: format!("既存アセットのImporter種別が一致しません: {path}"),
                    error_code: "existing_importer_mismatch".into(),
                    target_guid: Some(guid.clone()),
                    referenced_by: refs_map,
                    missing_prerequisites: vec![json!({
                        "kind": "existing_importer_mismatch",
                        "target": guid,
                        "summary": format!("既存アセット '{path}' (GUID: {guid}) のImporter種別が一致しません"),
                        "referrers": refs,
                    })],
                    resume_condition: Some(format!(
                        "既存アセット '{path}' (GUID: {guid}) のImporter構成を確認して整理してください。"
                    )),
                    ..ImportErrorInfo::simple("existing_importer_mismatch", "")
                }));
            }
            let matches = if let Some(loc) = &entry.asset {
                let expected_hash = if let Some(h) = yaml_hashes.get(&guid) {
                    *h
                } else {
                    hash_tar_loc(archives[entry.archive_idx].tar_file.as_file(), loc)?
                };
                let mut ok = dest.is_file() && hash_file(&dest)? == expected_hash;
                if !ok && dest.is_file() && is_yaml_ext(path) && yaml_hashes.contains_key(&guid) {
                    let mut head = [0u8; 5];
                    if File::open(&dest).and_then(|mut f| f.read_exact(&mut head)).is_ok()
                        && &head == b"%YAML"
                    {
                        ok = true;
                        reused_yaml.push(json!({
                            "guid": guid,
                            "path": path,
                            "importer": importer_name(&entry.meta).unwrap_or_else(|_| "Unknown".into()),
                        }));
                    }
                }
                ok
            } else {
                dest.is_dir()
            };
            if !matches {
                let pkg_label = entry_sources
                    .get(&guid)
                    .map(|(s, _)| format!(" [{s}]"))
                    .unwrap_or_default();
                let refs: Vec<String> = referenced_by
                    .get(&guid)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.iter().cloned().collect())
                    .unwrap_or_else(|| vec![path.clone()]);
                let mut refs_map = BTreeMap::new();
                refs_map.insert(guid.clone(), refs.clone());
                return Err(PackageImportError::Import(ImportErrorInfo {
                    message: format!("既存アセットと内容が一致しません: {path}"),
                    error_code: "existing_asset_content_conflict".into(),
                    target_guid: Some(guid.clone()),
                    referenced_by: refs_map,
                    missing_prerequisites: vec![json!({
                        "kind": "existing_asset_content_conflict",
                        "target": guid,
                        "summary": format!("既存アセット '{path}' (GUID: {guid}) と内容が一致しません{pkg_label}"),
                        "referrers": refs,
                    })],
                    resume_condition: Some(format!(
                        "既存アセット '{path}' とパッケージ内の同一GUID資産の内容が異なります。上書きしないため既存資産またはパッケージ版を確認してください。"
                    )),
                    ..ImportErrorInfo::simple("existing_asset_content_conflict", "")
                }));
            }
            resolved_out.insert(posix_rel(&dest, unity)?);
            resolved_out.insert(posix_rel(&dest_meta, unity)?);
            continue;
        }
        if dest.exists() || dest_meta.exists() {
            return Err(PackageImportError::Other(format!(
                "管理外の保存先と競合しています: {path}"
            )));
        }
        let source = if let Some(loc) = &entry.asset {
            let staged_path = staged_dir.path().join(&guid);
            if !is_yaml_ext(path) {
                copy_tar_loc_to_file(
                    archives[entry.archive_idx].tar_file.as_file(),
                    loc,
                    &staged_path,
                )?;
            }
            Some(staged_path)
        } else {
            None
        };
        plan.push(PlannedWrite {
            dest,
            dest_meta,
            source,
            meta_bytes: entry.meta.clone(),
        });
    }

    if !guid_path_collisions.is_empty() {
        let mut refs_map = BTreeMap::new();
        let mut prereqs = Vec::new();
        let mut parts = Vec::new();
        let mut missing_guids = Vec::new();
        for c in &guid_path_collisions {
            let g = c["guid"].as_str().unwrap_or("").to_owned();
            let req_path = c["requested_path"].as_str().unwrap_or("");
            let ex_path = c["existing_path"].as_str().unwrap_or("");
            let req_label = c["requested_package"]["source"]
                .as_str()
                .unwrap_or("selected package");
            let ex_label = c["existing_provenance"]
                .as_str()
                .map(|s| format!(" / existing: {s}"))
                .unwrap_or_default();
            let ex_summary = c["existing_provenance"]
                .as_str()
                .map(|s| format!(" ({s})"))
                .unwrap_or_default();
            let refs: Vec<String> = c["referrers"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            parts.push(format!(
                "{req_path} (guid={g}, existing={ex_path}, package={req_label}{ex_label})"
            ));
            prereqs.push(json!({
                "kind": "guid_path_collision",
                "target": g,
                "summary": format!(
                    "GUID {g} は既に '{ex_path}'{ex_summary} として存在するため '{req_path}' ({req_label}) へ配置できません"
                ),
                "referrers": refs,
            }));
            missing_guids.push(g.clone());
            refs_map.insert(g, refs);
        }
        return Err(PackageImportError::Import(ImportErrorInfo {
            message: format!("同じGUIDが別のパスに既に存在します: {}", parts.join("; ")),
            error_code: "guid_path_collision".into(),
            target_guid: missing_guids.first().filter(|_| missing_guids.len() == 1).cloned(),
            missing_guids,
            referenced_by: refs_map,
            missing_prerequisites: prereqs,
            resume_condition: Some("既存アセットと取り込み対象のGUID配置パスが衝突しています。重複するアセット・パッケージの整理後に再実行してください。".into()),
            details: json!({ "collisions": guid_path_collisions }),
            ..ImportErrorInfo::simple("guid_path_collision", "")
        }));
    }

    if unity_project_is_open(unity) {
        return Err(PackageImportError::Import(ImportErrorInfo {
            resume_condition: Some("Unity Editor を閉じてから再実行してください。".into()),
            ..ImportErrorInfo::simple("unity_editor_open", "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。")
        }));
    }
    for arch in archives.iter() {
        let after = arch.stream.metadata().map_err(|e| e.to_string())?;
        if (after.len(), mtime_ns(&after)) != (arch.before_len, arch.before_mtime) {
            return Err(PackageImportError::Other("取り込み中にパッケージの内容が変更されました".into()));
        }
    }

    plan.sort_by(|a, b| {
        let ac = a.dest.components().count();
        let bc = b.dest.components().count();
        ac.cmp(&bc).then_with(|| {
            a.dest
                .to_string_lossy()
                .replace('\\', "/")
                .cmp(&b.dest.to_string_lossy().replace('\\', "/"))
        })
    });
    for item in &plan {
        resolved_out.insert(posix_rel(&item.dest, unity)?);
        resolved_out.insert(posix_rel(&item.dest_meta, unity)?);
    }
    before_write(&plan)?;
    for item in &plan {
        if let Some(src) = &item.source {
            let mut s = File::open(src).map_err(|e| e.to_string())?;
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&item.dest)
                .map_err(|e| e.to_string())?;
            std::io::copy(&mut s, &mut out).map_err(|e| e.to_string())?;
        } else {
            fs::create_dir(&item.dest).map_err(|e| e.to_string())?;
        }
        let mut meta_out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&item.dest_meta)
            .map_err(|e| e.to_string())?;
        meta_out
            .write_all(&item.meta_bytes)
            .map_err(|e| e.to_string())?;
    }
    println!(
        "{} selected prefabs {} new assets {}",
        if plan.is_empty() { "noop" } else { "done" },
        selected.len(),
        plan.len()
    );

    let mut warnings = Vec::new();
    if !reused_yaml.is_empty() {
        reused_yaml.sort_by(|a, b| {
            let pa = a["path"].as_str().unwrap_or("").to_lowercase();
            let pb = b["path"].as_str().unwrap_or("").to_lowercase();
            pa.cmp(&pb).then_with(|| a["guid"].as_str().cmp(&b["guid"].as_str()))
        });
        warnings.push(json!({
            "error_code": "existing_yaml_asset_reused",
            "reused_assets": reused_yaml,
        }));
    }
    if !warning_guids.is_empty() {
        let mut w_refs = serde_json::Map::new();
        for g in &warning_guids {
            let refs: Vec<String> = referenced_by
                .get(g)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default();
            w_refs.insert(g.clone(), json!(refs));
        }
        let w_vec: Vec<String> = warning_guids.into_iter().collect();
        warnings.push(json!({
            "error_code": "missing_non_script_dependency_guids",
            "guids": w_vec,
            "referenced_by": w_refs,
        }));
    }
    if let Some(out) = resolved_paths.as_deref_mut() {
        out.extend(resolved_out);
    }
    Ok(warnings)
}

const INSPECT_ROOT_REL: &str = "Assets/__KaihenInspect__";
const INSPECT_ROOT_META_REL: &str = "Assets/__KaihenInspect__.meta";
const INSPECT_MARKER_NAME: &str = "inspect-staging-owner.json";

fn inspect_retry_remove(path: &Path, directory: bool) -> bool {
    for attempt in 0..6u64 {
        let result = if directory {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        };
        match result {
            Ok(()) => return true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
            Err(e)
                if matches!(e.raw_os_error(), Some(5 | 13 | 32 | 33)) && attempt < 5 =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50 * (attempt + 1)));
            }
            Err(_) => return false,
        }
    }
    false
}

fn inspect_unity_key(unity: &Path) -> String {
    let resolved = fs::canonicalize(unity).unwrap_or_else(|_| unity.to_path_buf());
    let mut text = resolved.to_string_lossy().into_owned();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        text = rest.to_owned();
    }
    #[cfg(windows)]
    {
        text = text.replace('/', "\\").to_lowercase();
    }
    text
}

fn write_inspect_marker(
    marker_path: &Path,
    unity: &Path,
    created_root: bool,
    created_root_meta: bool,
    created_files: &[PathBuf],
    created_dirs: &[PathBuf],
) -> Result<(), String> {
    let parent = marker_path
        .parent()
        .ok_or_else(|| "検査管理情報の保存先が不正です".to_owned())?;
    if !no_links(parent) || !no_links(marker_path) {
        return Err(format!(
            "検査管理情報の保存先にリンクが含まれています: {}",
            parent.display()
        ));
    }
    let mut files = BTreeSet::new();
    for path in created_files {
        files.insert(posix_rel(path, unity)?);
    }
    let mut dirs = BTreeSet::new();
    for path in created_dirs {
        dirs.insert(posix_rel(path, unity)?);
    }
    let payload = json!({
        "schema_version": 1,
        "unity_project": inspect_unity_key(unity),
        "root": INSPECT_ROOT_REL,
        "root_meta": INSPECT_ROOT_META_REL,
        "created_root": created_root,
        "created_root_meta": created_root_meta,
        "files": files.into_iter().collect::<Vec<_>>(),
        "dirs": dirs.into_iter().collect::<Vec<_>>(),
    });
    let bytes = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    write_atomic(marker_path, &bytes)?;
    Ok(())
}

fn cleanup_previous_inspect_staging(unity: &Path, marker_path: &Path) -> Result<(), String> {
    if !marker_path.exists() {
        return Ok(());
    }
    if !no_links(marker_path) || !marker_path.is_file() {
        return Err(
            "Assets/__KaihenInspect__ の管理情報が安全でないため保持してください".into(),
        );
    }
    let marker = read_json(marker_path).map_err(|e| {
        format!("Assets/__KaihenInspect__ の管理情報を読めないため保持してください: {e}")
    })?;
    let invalid = || "Assets/__KaihenInspect__ の管理情報が一致しないため保持してください".to_owned();
    if marker.get("schema_version").and_then(Value::as_i64) != Some(1)
        || marker.get("root").and_then(Value::as_str) != Some(INSPECT_ROOT_REL)
        || marker.get("root_meta").and_then(Value::as_str) != Some(INSPECT_ROOT_META_REL)
        || marker.get("unity_project").and_then(Value::as_str)
            != Some(inspect_unity_key(unity).as_str())
    {
        return Err(invalid());
    }
    let inspect_root = safe_rel(unity, INSPECT_ROOT_REL)?;
    let inspect_meta = safe_rel(unity, INSPECT_ROOT_META_REL)?;
    let prefix = format!("{INSPECT_ROOT_REL}/");
    let mut owned_files = BTreeSet::new();
    let mut owned_dirs = BTreeSet::new();
    for (key, bucket) in [("files", &mut owned_files), ("dirs", &mut owned_dirs)] {
        let Some(values) = marker.get(key).and_then(Value::as_array) else {
            return Err(invalid());
        };
        for value in values {
            let Some(rel) = value.as_str() else {
                return Err(invalid());
            };
            if !rel.starts_with(&prefix)
                || rel.contains('\\')
                || rel.split('/').any(|part| part.is_empty() || part == "." || part == "..")
            {
                return Err(invalid());
            }
            let candidate = safe_rel(unity, rel).map_err(|_| invalid())?;
            if !candidate.starts_with(&inspect_root)
                || rel == INSPECT_ROOT_REL
                || rel == INSPECT_ROOT_META_REL
            {
                return Err(invalid());
            }
            bucket.insert(rel.to_owned());
        }
    }

    let mut failed_owned = false;
    for rel in &owned_files {
        let path = safe_rel(unity, rel)?;
        if !no_links(&path) {
            failed_owned = true;
            continue;
        }
        if path.is_file() && !inspect_retry_remove(&path, false) {
            failed_owned = true;
        }
    }
    let mut dirs: Vec<String> = owned_dirs.into_iter().collect();
    dirs.sort_by_key(|rel| std::cmp::Reverse((rel.matches('/').count(), rel.len())));
    for rel in dirs {
        let path = safe_rel(unity, &rel)?;
        if !path.exists() {
            continue;
        }
        if !no_links(&path) || !path.is_dir() {
            failed_owned = true;
            continue;
        }
        let empty = fs::read_dir(&path)
            .map(|mut d| d.next().is_none())
            .unwrap_or(false);
        if empty && !inspect_retry_remove(&path, true) {
            failed_owned = true;
        }
    }
    if inspect_root.exists() {
        if !no_links(&inspect_root) || !inspect_root.is_dir() {
            failed_owned = true;
        } else {
            let empty = fs::read_dir(&inspect_root)
                .map(|mut d| d.next().is_none())
                .unwrap_or(false);
            if empty
                && marker.get("created_root").and_then(Value::as_bool) == Some(true)
                && !inspect_retry_remove(&inspect_root, true)
            {
                failed_owned = true;
            }
        }
    }
    if !failed_owned
        && marker.get("created_root_meta").and_then(Value::as_bool) == Some(true)
        && inspect_meta.is_file()
        && no_links(&inspect_meta)
        && !inspect_root.exists()
        && !inspect_retry_remove(&inspect_meta, false)
    {
        failed_owned = true;
    }
    if !failed_owned && marker_path.is_file() && no_links(marker_path) {
        let _ = inspect_retry_remove(marker_path, false);
    }
    if failed_owned {
        return Err(
            "Assets/__KaihenInspect__ の管理対象を完全に削除できないため保持しました".into(),
        );
    }
    Ok(())
}

pub struct InspectStagingGuard {
    unity: PathBuf,
    inspect_root: PathBuf,
    inspect_meta: PathBuf,
    marker_path: PathBuf,
    created_root: bool,
    created_root_meta: bool,
    baseline_root_entries: HashSet<PathBuf>,
    created_dirs: Vec<PathBuf>,
    created_files: Vec<PathBuf>,
    pub staged_paths: HashMap<String, String>,
}

impl InspectStagingGuard {
    pub fn stage(
        booth: &Path,
        unity: &Path,
        items: &[Value],
        scratch_dir: &Path,
    ) -> Result<Self, String> {
        let inspect_root = safe_rel(unity, INSPECT_ROOT_REL)?;
        let inspect_meta = safe_rel(unity, INSPECT_ROOT_META_REL)?;
        let marker_path = scratch_dir.join(INSPECT_MARKER_NAME);
        for p in [&unity.join("Assets"), &inspect_root, &inspect_meta] {
            if !no_links(p) {
                return Err(format!("一時保存先のパスにリンクが含まれています: {}", p.display()));
            }
        }
        if !no_links(scratch_dir) || !no_links(&marker_path) {
            return Err(format!(
                "検査管理情報の保存先にリンクが含まれています: {}",
                scratch_dir.display()
            ));
        }
        cleanup_previous_inspect_staging(unity, &marker_path)?;
        if inspect_root.exists() && !inspect_root.is_dir() {
            return Err("Assets/__KaihenInspect__ がディレクトリではないため保持してください".into());
        }
        let baseline_root_entries: HashSet<PathBuf> = if inspect_root.exists() {
            fs::read_dir(&inspect_root)
                .map_err(|e| e.to_string())?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?
        } else {
            HashSet::new()
        };

        let (guids, _) = installed(unity)?;
        let mut staged_paths = HashMap::new();
        let mut by_pkg: BTreeMap<(String, String), Vec<&Value>> = BTreeMap::new();
        let assets_prefix = unity.join("Assets");
        for it in items {
            let pg = it["prefab_guid"].as_str().unwrap_or("").to_lowercase();
            if let Some(ex) = guids.get(&pg) {
                if ex.starts_with(&assets_prefix) {
                    if let Some(ck) = it["cache_key"].as_str() {
                        staged_paths.insert(ck.to_owned(), posix_rel(ex, unity)?);
                    }
                    continue;
                }
            }
            let src = it["source"].as_str().unwrap_or("").to_owned();
            let sha = it["sha256"].as_str().unwrap_or("").to_owned();
            by_pkg.entry((src, sha)).or_default().push(it);
        }

        let mut guard = Self {
            unity: unity.to_path_buf(),
            inspect_root: inspect_root.clone(),
            inspect_meta: inspect_meta.clone(),
            marker_path,
            created_root: !inspect_root.exists(),
            created_root_meta: !inspect_meta.exists(),
            baseline_root_entries,
            created_dirs: Vec::new(),
            created_files: Vec::new(),
            staged_paths,
        };
        if by_pkg.is_empty() {
            return Ok(guard);
        }

        if guard.created_root {
            fs::create_dir(&guard.inspect_root).map_err(|e| e.to_string())?;
        }
        if guard.created_root_meta {
            let root_guid = Uuid::new_v5(
                &IMPLICIT_FOLDER_NAMESPACE,
                b"assets/__kaiheninspect__",
            )
            .simple()
            .to_string();
            let meta_txt = format!(
                "fileFormatVersion: 2\nguid: {root_guid}\nfolderAsset: yes\n\
DefaultImporter:\n  externalObjects: {{}}\n  userData: \n\
  assetBundleName: \n  assetBundleVariant: \n"
            );
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&guard.inspect_meta)
                .and_then(|mut f| f.write_all(meta_txt.as_bytes()))
                .map_err(|e| e.to_string())?;
        }

        let run_tag = &Uuid::new_v4().simple().to_string()[..8];
        let mut staged_guids: HashMap<String, String> = HashMap::new();
        let scratch = tempfile::Builder::new()
            .prefix("inspect-stage-")
            .tempdir_in(scratch_dir)
            .map_err(|e| e.to_string())?;

        for ((pkg_source, expected), pkg_items) in by_pkg {
            let pkg_file = package_path(booth, &pkg_source)?;
            let Some(opened) = open_verified_archive(&pkg_file, &expected, scratch.path(), 0)? else {
                continue;
            };
            let scope_tag = format!("{run_tag}_{}", &expected[..expected.len().min(12)]);
            for it in pkg_items {
                let pg = it["prefab_guid"].as_str().unwrap_or("").to_lowercase();
                if !opened.prefabs.contains_key(&pg) {
                    continue;
                }
                let mut visited = HashSet::new();
                let mut queue = vec![pg.clone()];
                while let Some(g) = queue.pop() {
                    if !visited.insert(g.clone()) || guids.contains_key(&g) {
                        continue;
                    }
                    let Some(entry) = opened.entries.get(&g) else {
                        continue;
                    };
                    if let Some(staged_rel) = staged_guids.get(&g) {
                        if g == pg {
                            if let Some(ck) = it["cache_key"].as_str() {
                                guard.staged_paths.insert(ck.to_owned(), staged_rel.clone());
                            }
                        }
                        continue;
                    }
                    let Some(loc) = &entry.asset else {
                        continue;
                    };
                    let yaml_payload = if is_yaml_ext(&entry.path) {
                        if loc.size <= 64 * 1024 * 1024 {
                            let bytes = read_tar_loc(
                                opened.tar_file.as_file(),
                                loc,
                                64 * 1024 * 1024,
                            )?;
                            if bytes.starts_with(b"%YAML") {
                                for dep in references(&bytes) {
                                    if dep != g {
                                        queue.push(dep);
                                    }
                                }
                                Some(bytes)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else if is_safe_raw_ext(&entry.path) {
                        None
                    } else {
                        continue;
                    };

                    let rel_inside = entry.path.strip_prefix("Assets/").unwrap_or(&entry.path);
                    let dest = safe_rel(&guard.inspect_root, &format!("{scope_tag}/{rel_inside}"))?;
                    if let Some(parent) = dest.parent() {
                        guard.ensure_dir_chain(parent)?;
                    }
                    let dest_meta =
                        safe_rel(&guard.inspect_root, &format!("{scope_tag}/{rel_inside}.meta"))?;
                    if dest.exists() || dest_meta.exists() {
                        return Err(format!(
                            "Preexisting file or meta in staging path; preserve it: {}",
                            dest.display()
                        ));
                    }
                    if let Some(payload) = yaml_payload {
                        let mut out = OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&dest)
                            .map_err(|e| e.to_string())?;
                        guard.created_files.push(dest.clone());
                        out.write_all(&payload).map_err(|e| e.to_string())?;
                    } else {
                        copy_tar_loc_to_file(opened.tar_file.as_file(), loc, &dest)?;
                        guard.created_files.push(dest.clone());
                    }
                    let mut mout = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&dest_meta)
                        .map_err(|e| e.to_string())?;
                    guard.created_files.push(dest_meta);
                    mout.write_all(&entry.meta).map_err(|e| e.to_string())?;

                    let rel_asset = posix_rel(&dest, &guard.unity)?;
                    staged_guids.insert(g.clone(), rel_asset.clone());
                    if g == pg {
                        if let Some(ck) = it["cache_key"].as_str() {
                            guard.staged_paths.insert(ck.to_owned(), rel_asset);
                        }
                    }
                }
            }
        }
        write_inspect_marker(
            &guard.marker_path,
            unity,
            guard.created_root,
            guard.created_root_meta,
            &guard.created_files,
            &guard.created_dirs,
        )?;
        Ok(guard)
    }

    fn ensure_dir_chain(&mut self, target_dir: &Path) -> Result<(), String> {
        let rel = target_dir
            .strip_prefix(&self.inspect_root)
            .map_err(|e| e.to_string())?;
        let mut current = self.inspect_root.clone();
        for comp in rel.components() {
            current = current.join(comp.as_os_str());
            if !no_links(&current) {
                return Err(format!(
                    "Unsafe link in staging subdirectory: {}",
                    current.display()
                ));
            }
            if !current.exists() {
                fs::create_dir(&current).map_err(|e| e.to_string())?;
                self.created_dirs.push(current.clone());
                let mpath = PathBuf::from(format!("{}.meta", current.display()));
                if !no_links(&mpath) {
                    return Err(format!(
                        "Unsafe link in staging folder meta: {}",
                        mpath.display()
                    ));
                }
                if mpath.exists() {
                    return Err(format!(
                        "Preexisting folder meta in staging path: {}",
                        mpath.display()
                    ));
                }
                let fguid = Uuid::new_v5(
                    &IMPLICIT_FOLDER_NAMESPACE,
                    posix_rel(&current, &self.unity)?.to_lowercase().as_bytes(),
                )
                .simple()
                .to_string();
                let txt = format!(
                    "fileFormatVersion: 2\nguid: {fguid}\nfolderAsset: yes\n\
DefaultImporter:\n  externalObjects: {{}}\n  userData: \n\
  assetBundleName: \n  assetBundleVariant: \n"
                );
                let mut out = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&mpath)
                    .map_err(|e| e.to_string())?;
                self.created_files.push(mpath);
                out.write_all(txt.as_bytes()).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn cleanup(mut self) -> Result<(), String> {
        self.cleanup_inner()
    }

    fn cleanup_inner(&mut self) -> Result<(), String> {
        let mut unknown = Vec::new();
        let mut failed_owned = Vec::new();
        let root_resolved = fs::canonicalize(&self.inspect_root)
            .unwrap_or_else(|_| self.inspect_root.clone());
        for fpath in self.created_files.drain(..).rev() {
            if !no_links(&fpath) {
                unknown.push(fpath.to_string_lossy().into_owned());
                continue;
            }
            if fpath.is_file() {
                if let Ok(cf) = fs::canonicalize(&fpath) {
                    if cf.starts_with(&root_resolved) && !inspect_retry_remove(&fpath, false) {
                        failed_owned.push(
                            posix_rel(&fpath, &self.unity)
                                .unwrap_or_else(|_| fpath.to_string_lossy().into_owned()),
                        );
                    }
                }
            }
        }
        self.created_dirs
            .sort_by_key(|p| std::cmp::Reverse(p.components().count()));
        for dpath in self.created_dirs.drain(..) {
            if !dpath.exists() {
                continue;
            }
            if !no_links(&dpath) || !dpath.is_dir() {
                unknown.push(dpath.to_string_lossy().into_owned());
                continue;
            }
            let leftovers: Vec<PathBuf> = fs::read_dir(&dpath)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect();
            if !leftovers.is_empty() {
                for l in leftovers {
                    unknown.push(posix_rel(&l, &self.unity).unwrap_or_else(|_| l.to_string_lossy().into_owned()));
                }
                continue;
            }
            if !inspect_retry_remove(&dpath, true) {
                failed_owned.push(
                    posix_rel(&dpath, &self.unity)
                        .unwrap_or_else(|_| dpath.to_string_lossy().into_owned()),
                );
            }
        }
        if self.inspect_root.exists() {
            if !no_links(&self.inspect_root) || !self.inspect_root.is_dir() {
                unknown.push("Assets/__KaihenInspect__".into());
            } else {
                let leftovers: Vec<PathBuf> = fs::read_dir(&self.inspect_root)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .collect();
                let new_leftovers: Vec<PathBuf> = leftovers
                    .into_iter()
                    .filter(|path| !self.baseline_root_entries.contains(path))
                    .collect();
                if !new_leftovers.is_empty() {
                    for l in new_leftovers {
                        unknown.push(posix_rel(&l, &self.unity).unwrap_or_else(|_| l.to_string_lossy().into_owned()));
                    }
                } else if self.created_root && !inspect_retry_remove(&self.inspect_root, true) {
                    failed_owned.push(INSPECT_ROOT_REL.to_owned());
                }
            }
        }
        if unknown.is_empty()
            && failed_owned.is_empty()
            && self.created_root_meta
            && self.inspect_meta.is_file()
            && no_links(&self.inspect_meta)
            && !self.inspect_root.exists()
            && !inspect_retry_remove(&self.inspect_meta, false)
        {
            failed_owned.push(INSPECT_ROOT_META_REL.to_owned());
        }
        if unknown.is_empty()
            && failed_owned.is_empty()
            && self.marker_path.is_file()
            && no_links(&self.marker_path)
        {
            let _ = inspect_retry_remove(&self.marker_path, false);
        }
        if !unknown.is_empty() || !failed_owned.is_empty() {
            unknown.extend(failed_owned);
            unknown.sort();
            unknown.dedup();
            unknown.truncate(10);
            return Err(format!(
                "Unrecognized content remained in Assets/__KaihenInspect__ and was preserved: {}",
                unknown.join(", ")
            ));
        }
        Ok(())
    }
}

impl Drop for InspectStagingGuard {
    fn drop(&mut self) {
        let _ = self.cleanup_inner();
    }
}

#[cfg(test)]
mod inspect_staging_guard_tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf, Vec<Value>) {
        let temp = tempfile::tempdir().unwrap();
        let booth = temp.path().join("booth");
        let unity = temp.path().join("unity");
        let scratch = unity.join("Library/KaihenFactory");
        fs::create_dir_all(&booth).unwrap();
        fs::create_dir_all(&scratch).unwrap();
        fs::create_dir_all(unity.join("Assets")).unwrap();
        fs::create_dir_all(unity.join("Packages")).unwrap();
        fs::write(unity.join("Assets/Existing.prefab"), b"prefab").unwrap();
        fs::write(
            unity.join("Assets/Existing.prefab.meta"),
            b"fileFormatVersion: 2\nguid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        )
        .unwrap();
        let items = vec![json!({
            "prefab_guid": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "cache_key": "existing",
            "source": "unused",
            "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
        })];
        (temp, unity, scratch, booth, items)
    }

    fn create_marker_fixture(unity: &Path, scratch: &Path) -> (PathBuf, Vec<PathBuf>, PathBuf) {
        let inspect_root = unity.join(INSPECT_ROOT_REL);
        let tag = inspect_root.join("run_tag");
        fs::create_dir_all(&tag).unwrap();
        let files = vec![
            inspect_root.join("run_tag.meta"),
            tag.join("Avatar.prefab"),
            tag.join("Avatar.prefab.meta"),
        ];
        for path in &files {
            fs::write(path, b"owned").unwrap();
        }
        let meta = unity.join(INSPECT_ROOT_META_REL);
        fs::write(
            &meta,
            b"fileFormatVersion: 2\nguid: 11111111111111111111111111111111\nfolderAsset: yes\n",
        )
        .unwrap();
        let dirs = vec![tag];
        let marker = scratch.join(INSPECT_MARKER_NAME);
        write_inspect_marker(&marker, unity, true, true, &files, &dirs).unwrap();
        (inspect_root, files, marker)
    }

    #[test]
    fn marked_ownership_is_recovered_and_unmanaged_content_is_preserved() {
        let (_temp, unity, scratch, booth, items) = fixture();
        let (inspect_root, files, marker) = create_marker_fixture(&unity, &scratch);
        {
            let guard = InspectStagingGuard::stage(&booth, &unity, &items, &scratch).unwrap();
            assert_eq!(
                guard.staged_paths.get("existing").map(String::as_str),
                Some("Assets/Existing.prefab")
            );
        }
        assert!(!inspect_root.exists());
        assert!(!unity.join(INSPECT_ROOT_META_REL).exists());
        assert!(!marker.exists());
        for path in &files {
            assert!(!path.exists());
        }

        // Unmarked root content is preserved while run-scoped staging coexists.
        let (_temp2, unity2, scratch2, booth2, items2) = fixture();
        let inspect_root2 = unity2.join(INSPECT_ROOT_REL);
        fs::create_dir_all(&inspect_root2).unwrap();
        let user_file = inspect_root2.join("User.prefab");
        fs::write(&user_file, b"user").unwrap();
        let guard2 = InspectStagingGuard::stage(&booth2, &unity2, &items2, &scratch2).unwrap();
        assert_eq!(guard2.staged_paths.get("existing").map(String::as_str), Some("Assets/Existing.prefab"));
        assert!(user_file.is_file());
        guard2.cleanup().expect("existing user assets must coexist with cleanup");
        assert!(user_file.is_file());

        let (_temp_late, unity_late, scratch_late, booth_late, items_late) = fixture();
        let inspect_root_late = unity_late.join(INSPECT_ROOT_REL);
        fs::create_dir_all(&inspect_root_late).unwrap();
        let guard_late = InspectStagingGuard::stage(
            &booth_late,
            &unity_late,
            &items_late,
            &scratch_late,
        )
        .unwrap();
        let concurrent_file = inspect_root_late.join("Concurrent.prefab");
        fs::write(&concurrent_file, b"concurrent user file").unwrap();
        assert!(guard_late.cleanup().is_err());
        assert!(concurrent_file.is_file());

        // Marker recovery removes owned paths but never deletes unknown files.
        let (_temp3, unity3, scratch3, booth3, items3) = fixture();
        let (inspect_root3, files3, _marker3) = create_marker_fixture(&unity3, &scratch3);
        let extra = inspect_root3.join("User.prefab");
        fs::write(&extra, b"user").unwrap();
        let guard3 = InspectStagingGuard::stage(&booth3, &unity3, &items3, &scratch3).unwrap();
        guard3
            .cleanup()
            .expect("marker recovery must preserve unknown user files without blocking cleanup");
        assert!(extra.is_file());
        for path in &files3 {
            assert!(!path.exists());
        }
    }

    #[test]
    fn invalid_ownership_marker_fails_closed_without_deleting_assets() {
        let (_temp, unity, scratch, booth, items) = fixture();
        let inspect_root = unity.join(INSPECT_ROOT_REL);
        fs::create_dir_all(&inspect_root).unwrap();
        let owned = inspect_root.join("partial.prefab");
        fs::write(&owned, b"owned").unwrap();
        let marker = scratch.join(INSPECT_MARKER_NAME);
        fs::write(
            &marker,
            serde_json::to_vec(&json!({
                "schema_version": 99,
                "unity_project": inspect_unity_key(&unity),
                "root": INSPECT_ROOT_REL,
                "root_meta": INSPECT_ROOT_META_REL,
                "files": [format!("{INSPECT_ROOT_REL}/partial.prefab")],
                "dirs": [],
            }))
            .unwrap(),
        )
        .unwrap();
        let err = InspectStagingGuard::stage(&booth, &unity, &items, &scratch)
            .err()
            .expect("invalid marker must fail closed");
        assert!(err.contains("管理情報"), "{err}");
        assert!(marker.is_file());
        assert!(owned.is_file());
    }
}

#[cfg(test)]
mod orphan_meta_blocker_tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn orphan_meta_error_carries_structured_blocker_marker_with_meta_path() {
        let root = tempdir().unwrap();
        let unity = root.path().join("unity");
        fs::create_dir_all(unity.join("Assets/Outfit")).unwrap();
        fs::create_dir_all(unity.join("Packages")).unwrap();
        fs::write(unity.join("Assets/Outfit/old.prefab.meta"), b"fileFormatVersion: 2\nguid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n").unwrap();
        let err = scan_unity_assets(&unity, None).expect_err("orphan meta must fail closed");
        assert!(err.contains("対応するアセットがないメタ情報があります: Assets/Outfit/old.prefab.meta"), "{err}");
        let prefix = "KAIHEN_BLOCKER:";
        let idx = err.find(prefix).expect("structured blocker marker");
        let payload = err[idx + prefix.len()..].trim();
        let marker: Value = serde_json::from_str(payload).expect("valid marker JSON");
        assert_eq!(marker["code"], "orphan_meta");
        assert_eq!(marker["path"], "Assets/Outfit/old.prefab.meta");
        assert_eq!(
            marker["message"],
            "対応するアセットがないメタ情報があります: Assets/Outfit/old.prefab.meta"
        );

        // A normal asset+meta pair still scans cleanly (no false positive).
        let root2 = tempdir().unwrap();
        let unity2 = root2.path().join("unity");
        fs::create_dir_all(unity2.join("Assets")).unwrap();
        fs::create_dir_all(unity2.join("Packages")).unwrap();
        fs::write(unity2.join("Assets/Ok.prefab"), b"prefab").unwrap();
        fs::write(unity2.join("Assets/Ok.prefab.meta"), b"fileFormatVersion: 2\nguid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n").unwrap();
        let assets = scan_unity_assets(&unity2, None).expect("valid asset pair");
        assert!(assets.iter().any(|row| row["asset_path"] == "Assets/Ok.prefab"), "{assets:?}");
    }
}
