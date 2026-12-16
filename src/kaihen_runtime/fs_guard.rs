use chrono::{SecondsFormat, Utc};
use regex::Regex;
use serde_json::{json, Value};
use sha1::Sha1;
use sha2::Sha256;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use uuid::Uuid;

pub const KEYS: [&str; 2] = ["BOOTH_ROOT", "UNITY_PROJECT_ROOT"];
pub const TEMPLATE_ARCHIVE_URL: &str =
    "https://github.com/vrchat-community/template-avatar/archive/{rev}.zip";
pub const TEMPLATE_REV: &str = "c3a3010067148a2cbfe045688330e988c1f18c25";
const TEMPLATE_ROOT_DIRS: [&str; 3] = ["Assets", "Packages", "ProjectSettings"];

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub booth: PathBuf,
    pub unity: PathBuf,
    pub db_dir: PathBuf,
    pub target: PathBuf,
}

#[derive(Debug)]
pub struct WriterBusy {
    pub message: String,
}

impl std::fmt::Display for WriterBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    use sha2::Digest as _;
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize().into()
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(sha256_bytes(data))
}

pub fn sha1_hex(data: &[u8]) -> String {
    use sha1::Digest as _;
    let mut hasher = Sha1::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn hash_file(path: &Path) -> Result<[u8; 32], String> {
    let mut file = File::open(path)
        .map_err(|e| format!("Failed to open {} for hashing: {e}", path.display()))?;
    hash_reader(&mut file)
}

pub fn hash_file_hex(path: &Path) -> Result<String, String> {
    Ok(hex::encode(hash_file(path)?))
}

pub fn hash_reader<R: Read>(reader: &mut R) -> Result<[u8; 32], String> {
    use sha2::Digest as _;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Read error during hash: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().into())
}

pub fn no_links(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return false;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if (meta.file_attributes() & 0x400) != 0 {
                    return false;
                }
            }
            true
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

fn clean_lexical(path: &Path) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return Err("Path escapes root".into());
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    Ok(out)
}

fn path_starts_with_ci_aware(child: &Path, parent: &Path) -> bool {
    #[cfg(windows)]
    {
        let c: Vec<String> = child
            .components()
            .map(|x| x.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        let p: Vec<String> = parent
            .components()
            .map(|x| x.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        c.len() >= p.len() && c[..p.len()] == p[..]
    }
    #[cfg(not(windows))]
    {
        child.starts_with(parent)
    }
}

pub fn safe_join(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    let joined = if relative.is_absolute() {
        clean_lexical(relative)?
    } else {
        clean_lexical(&root.join(relative))?
    };
    let clean_root = clean_lexical(root)?;
    if !path_starts_with_ci_aware(&joined, &clean_root) {
        return Err("Path outside local root".into());
    }
    // Verify canonicalized deepest existing ancestor stays inside canonicalized root.
    if let Ok(canon_root) = fs::canonicalize(&clean_root) {
        for anc in joined.ancestors() {
            if anc.exists() {
                let canon_anc = fs::canonicalize(anc).map_err(|e| e.to_string())?;
                if !path_starts_with_ci_aware(&canon_anc, &canon_root) {
                    return Err("Path outside local root".into());
                }
                break;
            }
        }
    }
    for part in joined.ancestors() {
        if !no_links(part) {
            return Err("Link in managed path".into());
        }
        if part == clean_root {
            break;
        }
    }
    Ok(joined)
}

pub fn safe_rel(root: &Path, relative: &str) -> Result<PathBuf, String> {
    safe_join(root, Path::new(relative))
}

pub fn read_json(path: &Path) -> Result<Value, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read JSON {}: {e}", path.display()))?;
    let stripped = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    serde_json::from_str(stripped)
        .map_err(|e| format!("Invalid JSON in {}: {e}", path.display()))
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<String, String> {
    let digest = sha256_bytes(data);
    let hex_digest = hex::encode(digest);
    if path.is_file() {
        if let Ok(meta) = fs::metadata(path) {
            if meta.len() == data.len() as u64 {
                if let Ok(existing) = hash_file(path) {
                    if existing == digest {
                        return Ok(hex_digest);
                    }
                }
            }
        }
    }
    let parent = path.parent().ok_or("Target path has no parent")?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".kaihen-")
        .tempfile_in(parent)
        .map_err(|e| format!("Failed to create temp file in {}: {e}", parent.display()))?;
    tmp.write_all(data)
        .map_err(|e| format!("Failed to write temp file: {e}"))?;
    tmp.flush()
        .map_err(|e| format!("Failed to flush temp file: {e}"))?;
    tmp.as_file()
        .sync_all()
        .map_err(|e| format!("Failed to sync temp file: {e}"))?;
    tmp.persist(path)
        .map_err(|e| format!("Failed to persist {}: {}", path.display(), e.error))?;
    Ok(hex_digest)
}

pub fn save_json(path: &Path, value: &Value) -> Result<String, String> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| format!("JSON serialization error: {e}"))?;
    write_atomic(path, &bytes)
}

pub fn ndjson_write<'a, I>(path: &Path, rows: I) -> Result<String, String>
where
    I: IntoIterator<Item = &'a Value>,
{
    let mut buf = Vec::new();
    for row in rows {
        serde_json::to_writer(&mut buf, row).map_err(|e| format!("NDJSON error: {e}"))?;
        buf.push(b'\n');
    }
    write_atomic(path, &buf)
}

pub fn ndjson_write_owned(path: &Path, rows: &[Value]) -> Result<String, String> {
    ndjson_write(path, rows.iter())
}

pub fn request_hash(row: &Value) -> Result<String, String> {
    let bytes = serde_json::to_vec(row).map_err(|e| format!("request_hash JSON error: {e}"))?;
    Ok(sha256_hex(&bytes))
}

pub fn validate_uuid_str(id: &str) -> Result<String, String> {
    let parsed = Uuid::parse_str(id).map_err(|_| "Invalid selection ID".to_owned())?;
    let formatted = parsed.hyphenated().to_string();
    if formatted != id {
        return Err("Invalid selection ID".into());
    }
    Ok(formatted)
}

pub fn validate_target_path(raw: Option<&str>, allow_empty: bool) -> Result<String, String> {
    let Some(s) = raw else {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err("Modification target path must not be empty".into())
        };
    };
    if s.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err("Modification target path must not be empty".into())
        };
    }
    let normalized = s.trim().replace('\\', "/");
    let cleaned = normalized.trim_matches('/');
    if cleaned.is_empty() || cleaned.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return Err(format!("Invalid modification target path: {s:?}"));
    }
    Ok(cleaned.to_owned())
}

pub fn validate_overrides(raw: Option<&Value>) -> Result<Vec<Value>, String> {
    let Some(val) = raw else {
        return Ok(Vec::new());
    };
    if val.is_null() {
        return Ok(Vec::new());
    }
    let arr = val.as_array().ok_or("overrides must be a list")?;
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry.as_object().ok_or("Each override must be an object")?;
        let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
        match kind {
            "toggle" => {
                let target = validate_target_path(
                    obj.get("target_path").and_then(Value::as_str),
                    false,
                )?;
                let enabled = obj
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .ok_or("toggle override requires boolean enabled")?;
                out.push(json!({
                    "kind": "toggle",
                    "target_path": target,
                    "name": "",
                    "value": 0.0,
                    "enabled": enabled,
                    "rgba": [],
                }));
            }
            "blendshape" => {
                let target_raw = match obj.get("target_path") {
                    None | Some(Value::Null) => Some(""),
                    Some(Value::String(s)) => Some(s.as_str()),
                    Some(_) => return Err("Modification target path must be a string".into()),
                };
                let target = validate_target_path(target_raw, true)?;
                let name = obj
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("blendshape override requires non-empty name")?;
                let v = obj
                    .get("value")
                    .and_then(Value::as_f64)
                    .ok_or("blendshape override value must be finite in [0, 100]")?;
                if !v.is_finite() || !(0.0..=100.0).contains(&v) {
                    return Err("blendshape override value must be finite in [0, 100]".into());
                }
                out.push(json!({
                    "kind": "blendshape",
                    "target_path": target,
                    "name": name,
                    "value": v,
                    "enabled": false,
                    "rgba": [],
                }));
            }
            "material_color" => {
                let target = validate_target_path(
                    obj.get("target_path").and_then(Value::as_str),
                    false,
                )?;
                let prop = match obj.get("name") {
                    None | Some(Value::Null) => "",
                    Some(Value::String(s)) => s.trim(),
                    Some(_) => return Err("material_color name must be a string".into()),
                };
                let rgba_arr = obj
                    .get("rgba")
                    .and_then(Value::as_array)
                    .ok_or("material_color requires rgba array of 4 floats in [0, 1]")?;
                if rgba_arr.len() != 4 {
                    return Err("material_color requires rgba array of 4 floats in [0, 1]".into());
                }
                let mut rgba = Vec::with_capacity(4);
                for c in rgba_arr {
                    let f = c
                        .as_f64()
                        .ok_or("material_color requires rgba array of 4 floats in [0, 1]")?;
                    if !f.is_finite() || !(0.0..=1.0).contains(&f) {
                        return Err("material_color requires rgba array of 4 floats in [0, 1]".into());
                    }
                    rgba.push(f);
                }
                out.push(json!({
                    "kind": "material_color",
                    "target_path": target,
                    "name": prop,
                    "value": 0.0,
                    "enabled": false,
                    "rgba": rgba,
                }));
            }
            _ => return Err(format!("Unsupported override kind: {kind:?}")),
        }
    }
    Ok(out)
}

pub fn posix_rel(path: &Path, base: &Path) -> Result<String, String> {
    let rel = path
        .strip_prefix(base)
        .map_err(|_| format!("{} is not under {}", path.display(), base.display()))?;
    Ok(rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/"))
}

pub fn mtime_ns(meta: &fs::Metadata) -> i128 {
    use std::time::UNIX_EPOCH;
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i128)
        .unwrap_or(0)
}

pub fn file_inode(_meta: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        return _meta.ino();
    }
    #[cfg(not(unix))]
    {
        0
    }
}

pub fn file_dev(_meta: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        return _meta.dev();
    }
    #[cfg(not(unix))]
    {
        0
    }
}

pub struct WriterLock {
    file: File,
}

impl WriterLock {
    pub fn acquire(path: &Path, command: &str) -> Result<Self, Result<WriterBusy, String>> {
        if let Some(parent) = path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                return Err(Err(format!("Failed to create lock dir: {e}")));
            }
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|e| Err(format!("Failed to open lock file {}: {e}", path.display())))?;

        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        if len == 0 {
            if let Err(e) = file.write_all(b"\n") {
                return Err(Err(format!("Failed to initialize lock file: {e}")));
            }
            let _ = file.flush();
        }

        if let Err(busy) = try_lock_first_byte(&mut file) {
            return Err(busy);
        }

        let payload = json!({
            "pid": std::process::id(),
            "command": command,
            "started_at_utc": Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true),
        });
        if let Ok(mut bytes) = serde_json::to_vec(&payload) {
            bytes.push(b'\n');
            let _ = file.seek(SeekFrom::Start(1));
            let _ = file.set_len(1);
            let _ = file.write_all(&bytes);
            let _ = file.flush();
        }
        Ok(Self { file })
    }
}

impl Drop for WriterLock {
    fn drop(&mut self) {
        let _ = self.file.seek(SeekFrom::Start(1));
        let _ = self.file.set_len(1);
        let _ = self.file.flush();
        unlock_first_byte(&self.file);
    }
}

fn read_lock_owner(file: &mut File) -> Value {
    if file.seek(SeekFrom::Start(1)).is_err() {
        return json!({});
    }
    let mut buf = vec![0u8; 4096];
    let n = file.read(&mut buf).unwrap_or(0);
    let slice = &buf[..n];
    let text = String::from_utf8_lossy(slice);
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return json!({});
    }
    serde_json::from_str::<Value>(trimmed)
        .ok()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

fn format_writer_busy(owner: &Value, alive: Option<bool>) -> WriterBusy {
    let mut parts = Vec::new();
    if let Some(pid) = owner.get("pid").and_then(Value::as_u64) {
        let state = match alive {
            Some(true) => "running",
            Some(false) => "not running",
            None => "liveness unknown",
        };
        parts.push(format!("pid={pid} ({state})"));
    }
    if let Some(cmd) = owner.get("command").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(format!("command={cmd}"));
    }
    if let Some(started) = owner
        .get("started_at_utc")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("started_at_utc={started}"));
    }
    let message = if parts.is_empty() {
        "another local writer holds the lock".to_owned()
    } else {
        format!("another local writer holds the lock ({})", parts.join(", "))
    };
    WriterBusy { message }
}

#[cfg(windows)]
fn pid_alive(pid: u32) -> Option<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    const STILL_ACTIVE: u32 = 259;
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            let err = GetLastError();
            return Some(err == ERROR_ACCESS_DENIED);
        }
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut exit_code);
        CloseHandle(handle);
        if ok == 0 {
            Some(true)
        } else {
            Some(exit_code == STILL_ACTIVE)
        }
    }
}

#[cfg(not(windows))]
fn pid_alive(pid: u32) -> Option<bool> {
    if pid == 0 {
        return None;
    }
    let alive = Path::new("/proc").join(pid.to_string()).exists();
    if Path::new("/proc").is_dir() {
        Some(alive)
    } else {
        None
    }
}

#[cfg(windows)]
fn try_lock_first_byte(file: &mut File) -> Result<(), Result<WriterBusy, String>> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
    use windows_sys::Win32::Storage::FileSystem::{
        LockFileEx, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;

    let handle = file.as_raw_handle();
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        LockFileEx(
            handle,
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            1,
            0,
            &mut overlapped,
        )
    };
    if ok != 0 {
        return Ok(());
    }
    let err = unsafe { GetLastError() };
    if err == ERROR_LOCK_VIOLATION || err == ERROR_SHARING_VIOLATION {
        let owner = read_lock_owner(file);
        let alive = owner
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|p| u32::try_from(p).ok())
            .and_then(pid_alive);
        return Err(Ok(format_writer_busy(&owner, alive)));
    }
    Err(Err(format!("LockFileEx failed with Windows error {err}")))
}

#[cfg(windows)]
fn unlock_first_byte(file: &File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::UnlockFileEx;
    use windows_sys::Win32::System::IO::OVERLAPPED;

    let handle = file.as_raw_handle();
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    unsafe {
        let _ = UnlockFileEx(handle, 0, 1, 0, &mut overlapped);
    }
}

#[cfg(not(windows))]
fn try_lock_first_byte(file: &mut File) -> Result<(), Result<WriterBusy, String>> {
    match file.try_lock() {
        Ok(()) => Ok(()),
        Err(fs::TryLockError::WouldBlock) => {
            let owner = read_lock_owner(file);
            let alive = owner
                .get("pid")
                .and_then(Value::as_u64)
                .and_then(|p| u32::try_from(p).ok())
                .and_then(pid_alive);
            Err(Ok(format_writer_busy(&owner, alive)))
        }
        Err(fs::TryLockError::Error(e)) => Err(Err(format!("File lock error: {e}"))),
    }
}

#[cfg(not(windows))]
fn unlock_first_byte(file: &File) {
    let _ = file.unlock();
}

pub fn extract_template_zip(archive_path: &Path, project_dir: &Path) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open template archive: {e}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Invalid template zip archive: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed to read zip entry: {e}"))?;
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(format!("Template archive contains symlink: {}", entry.name()));
            }
        }
        let raw_name = entry.name().replace('\\', "/");
        let parts: Vec<&str> = raw_name.split('/').collect();
        if parts.len() < 2 {
            continue;
        }
        let rel_parts = &parts[1..];
        if rel_parts.is_empty() || !TEMPLATE_ROOT_DIRS.contains(&rel_parts[0]) {
            continue;
        }
        if entry.is_dir() {
            continue;
        }
        if rel_parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
            return Err(format!("Invalid template archive entry: {}", entry.name()));
        }
        let rel = rel_parts.join("/");
        let dest = safe_rel(project_dir, &rel)?;
        let mut buf = Vec::with_capacity(entry.size().min(32 * 1024 * 1024) as usize);
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("Failed to read template entry {}: {e}", entry.name()))?;
        write_atomic(&dest, &buf)?;
    }
    Ok(())
}

pub fn initialize_unity(unity: &Path) -> Result<(), String> {
    if unity.exists() {
        if !unity.is_dir() {
            return Err("Workspace project is not empty; preserve its contents".into());
        }
        let mut entries = fs::read_dir(unity).map_err(|e| e.to_string())?;
        if entries.next().is_some() {
            return Err("Workspace project is not empty; preserve its contents".into());
        }
    }
    let parent = unity.parent().ok_or("Unity workspace has no parent directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    println!("Creating Unity project from official Avatar template...");
    let url = TEMPLATE_ARCHIVE_URL.replace("{rev}", TEMPLATE_REV);
    let tmp = tempfile::Builder::new()
        .prefix(".kaihen-init-")
        .tempdir_in(parent)
        .map_err(|e| format!("Failed to create init temp dir: {e}"))?;
    let archive_path = tmp.path().join("template.zip");
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).map_err(|e| e.to_string())?;

    let resp = ureq::get(&url)
        .set("User-Agent", "KaihenFactory")
        .timeout(std::time::Duration::from_secs(60))
        .call()
        .map_err(|e| format!("Template download failed: {e}"))?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(256 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed to read template download: {e}"))?;
    write_atomic(&archive_path, &bytes)?;
    extract_template_zip(&archive_path, &project)?;

    if !project.join("ProjectSettings/ProjectVersion.txt").is_file()
        || !project.join("Packages/vpm-manifest.json").is_file()
    {
        return Err("Downloaded template archive is incomplete".into());
    }
    save_json(
        &project.join(".kaihenfactory/project.json"),
        &json!({ "template": TEMPLATE_REV }),
    )?;
    if unity.exists() {
        fs::remove_dir(unity).map_err(|e| e.to_string())?;
    }
    fs::rename(&project, unity)
        .map_err(|e| format!("Failed to finalize Unity workspace {}: {e}", unity.display()))?;
    println!("Created Unity workspace");
    Ok(())
}

fn workspace_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_-]+/[A-Za-z0-9_-]+$").unwrap())
}

pub fn resolve_paths(root: &Path, create: bool) -> Result<AppPaths, String> {
    let config = read_json(&root.join("config.json"))?;
    let paths_obj = config
        .get("paths")
        .and_then(Value::as_object)
        .ok_or("config.json missing paths")?;
    let mut resolved = Vec::with_capacity(2);
    for key in KEYS {
        let raw = paths_obj.get(key).and_then(Value::as_str);
        let Some(raw_str) = raw else {
            return Err(format!(
                "{key}: 絶対パスの保存先を指定してください。現在値: {:?}",
                paths_obj.get(key)
            ));
        };
        let p = Path::new(raw_str);
        if !p.is_absolute() {
            return Err(format!(
                "{key}: 絶対パスの保存先を指定してください。現在値: {raw_str:?}"
            ));
        }
        let canon = strip_win_verbatim(
            &fs::canonicalize(p)
                .map_err(|_| format!("{key}: directory not found: {raw_str}"))?,
        );
        if !canon.is_dir() {
            return Err(format!("{key}: not a directory"));
        }
        resolved.push(canon);
    }
    let root_canon = fs::canonicalize(root)
        .map(|p| strip_win_verbatim(&p))
        .unwrap_or_else(|_| root.to_path_buf());
    let all_three = [&root_canon, &resolved[0], &resolved[1]];
    for i in 0..all_three.len() {
        for j in (i + 1)..all_three.len() {
            let left = all_three[i];
            let right = all_three[j];
            if path_starts_with_ci_aware(left, right) || path_starts_with_ci_aware(right, left) {
                return Err(format!(
                    "保存先が重複しています。ソース・BOOTH・作業先は分離してください: {} / {}",
                    left.display(),
                    right.display()
                ));
            }
        }
    }
    let workspace = config
        .get("workspace")
        .and_then(Value::as_str)
        .filter(|w| workspace_re().is_match(w))
        .ok_or("workspace must be group/project (letters, numbers, _ or -)")?;
    let booth = resolved[0].clone();
    let unity_parent = resolved[1].clone();
    if unity_parent.join("ProjectSettings/ProjectVersion.txt").is_file() {
        return Err(format!(
            "Unityプロジェクト自体ではなく親フォルダを指定してください: {}",
            unity_parent.display()
        ));
    }
    let unity = safe_rel(&unity_parent, workspace)?;
    let unity_name = unity
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid workspace project name")?;
    let db_dir = safe_join(
        &unity_parent,
        &unity.with_file_name(format!("{unity_name}-db")),
    )?;
    let target = safe_join(
        &unity_parent,
        &unity.with_file_name(format!("{unity_name}-vault")),
    )?;
    let need_init = !unity.exists()
        || (unity.is_dir()
            && fs::read_dir(&unity)
                .map(|mut d| d.next().is_none())
                .unwrap_or(false));
    if create && need_init {
        initialize_unity(&unity)?;
    }
    if !unity.join("Assets").is_dir()
        || !unity.join("ProjectSettings/ProjectVersion.txt").is_file()
    {
        return Err(
            "Workspace has no Unity project; use Refresh catalog with an empty workspace".into(),
        );
    }
    if !unity.join("Packages/vpm-manifest.json").is_file() {
        return Err("Workspace has no VRChat VPM manifest".into());
    }
    Ok(AppPaths {
        booth,
        unity,
        db_dir,
        target,
    })
}

pub fn strip_win_verbatim(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}
