use eframe::egui;
use serde::Deserialize;
use serde_json::{json, Value};
use notify::{EventKind, RecursiveMode, Watcher};
use std::sync::{Arc, Mutex};
use std::{fs, io::{Read, Seek, SeekFrom, Write}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, time::{Duration, Instant}};

const KEYS: [&str; 2] = ["BOOTH_ROOT", "UNITY_PROJECT_ROOT"];
const DEFAULT_WORKSPACE: &str = "KaihenFactory/default";

fn workspace(config: &Value) -> Option<&str> {
    let value = config.get("workspace")?.as_str()?;
    let mut parts = value.split('/');
    let valid = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if parts.next().is_some_and(valid) && parts.next().is_some_and(valid) && parts.next().is_none() {
        Some(value)
    } else { None }
}

fn uri_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

// Read registration only. Obsidian owns its registry and the initial registration UI.
fn obsidian_vault_id(target: &Path) -> Option<String> {
    #[cfg(target_os = "windows")]
    let registry = PathBuf::from(std::env::var_os("APPDATA")?).join("obsidian").join("obsidian.json");
    #[cfg(target_os = "macos")]
    let registry = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/obsidian/obsidian.json");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let registry = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))?
        .join("obsidian/obsidian.json");
    let expected = fs::canonicalize(target).ok()?;
    let config: Value = serde_json::from_slice(&fs::read(registry).ok()?).ok()?;
    config.get("vaults")?.as_object()?.iter().find_map(|(id, entry)| {
        let path = Path::new(entry.get("path")?.as_str()?);
        (fs::canonicalize(path).ok()? == expected).then(|| id.clone())
    })
}

fn open_obsidian(target: &Path) -> Result<bool, String> {
    if !target.join("index.md").is_file() {
        return Err(format!("Vaultの目次がありません: {}", target.display()));
    }
    let id = obsidian_vault_id(target);
    let uri = match &id {
        Some(id) => format!("obsidian://open?vault={}&file=index.md", uri_component(id)),
        None => "obsidian://choose-vault".to_owned(),
    };
    #[cfg(target_os = "windows")]
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command",
            "$ErrorActionPreference = 'Stop'; Start-Process -FilePath $env:KAIHEN_OBSIDIAN_URI"])
        .env("KAIHEN_OBSIDIAN_URI", &uri).status();
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg(&uri).status();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let status = Command::new("xdg-open").arg(&uri).status();
    let status = status.map_err(|e| format!("Obsidianを起動できません: {e}"))?;
    if !status.success() {
        return Err(format!("Obsidianの起動に失敗しました ({status})。インストール後に一度Obsidianを起動してください。"));
    }
    Ok(id.is_some())
}

#[derive(Clone, Deserialize)]
struct PreviousPrefab { guid: String, source: String, sha256: String }

struct SelectedPrefab {
    guid: String,
    package: Option<Value>,
}

impl From<&PreviousPrefab> for SelectedPrefab {
    fn from(prefab: &PreviousPrefab) -> Self {
        Self { guid: prefab.guid.clone(),
            package: Some(json!({"source": prefab.source, "sha256": prefab.sha256})) }
    }
}

#[derive(Clone, Deserialize)]
struct Product {
    product_key: String,
    name: String,
    product_id: Option<String>,
    product_type: Option<String>,
    selection_role: Option<String>,
    image_uri: Option<String>,
    package_count: u64,
    #[serde(default)] packages: Vec<PackageCandidate>,
    #[serde(default)] previous_avatar: Option<PreviousPrefab>,
    #[serde(default)] last_avatar: Option<PreviousPrefab>,
    #[serde(default)] previous_item: Option<PreviousPrefab>,
    #[serde(default)] single_prefab: Option<PreviousPrefab>,
    #[serde(default)] known_combinations: Option<Vec<Value>>,
    #[serde(default)] listed_avatar_product_ids: Vec<String>,
}

impl Product {
    fn role(&self) -> &str { self.selection_role.as_deref().unwrap_or("unknown") }
    fn can_avatar(&self) -> bool { matches!(self.role(), "avatar" | "unknown") }
    fn can_item(&self) -> bool { matches!(self.role(), "clothing" | "hair" | "accessory" | "item" | "unknown") }
    fn in_filter(&self, filter: &str) -> bool {
        if filter == "candidates" { self.role() != "unknown" && (self.can_avatar() || self.can_item()) }
        else { self.role() == filter }
    }
}

#[derive(Clone, Deserialize)]
struct PrefabCandidate {
    guid: String,
    path: String,
    #[serde(default)] preview_png: Option<bool>,
    #[serde(default)] role_hint: Option<String>,
}

#[derive(Clone, Deserialize)]
struct PackageCandidate {
    source: String,
    sha256: String,
    #[serde(default)] prefabs: Vec<PrefabCandidate>,
    inspection_error: Option<String>,
}

#[derive(Default, Deserialize)]
struct Catalog {
    products: Vec<Product>,
    #[serde(default)] uploads: Vec<Value>,
    #[serde(default)] issues: Vec<Value>,
    #[serde(default)] dictionary_error: Option<String>,
    #[serde(default)] compatibility_error: Option<String>,
    #[serde(default)] profile_error: Option<String>,
    #[serde(default)] mochifitter_profiles: Vec<Value>,
    #[serde(default)] outfit_suggestions: Vec<Value>,
    #[serde(default)] update_targets: Vec<Value>,
    #[serde(default)] duckdb_path: Option<PathBuf>,
    #[serde(default)] vault_path: Option<PathBuf>,
}

fn atomic_json(path: &Path, value: &Value, replace: bool) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing parent")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(file.as_file_mut(), value).map_err(|e| e.to_string())?;
    file.as_file_mut().flush().map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    if replace { file.persist(path).map_err(|e| e.to_string())?; }
    else { file.persist_noclobber(path).map_err(|e| e.to_string())?; }
    Ok(())
}

#[derive(Default)]
struct InputChanges {
    changed_at: Option<Instant>,
    error: Option<String>,
}

struct InputWatch {
    _watcher: notify::RecommendedWatcher,
    changes: Arc<Mutex<InputChanges>>,
}

impl InputWatch {
    fn new(booth: &Path, project: &Path, config: &Value) -> Result<Self, String> {
        let booth = fs::canonicalize(booth).map_err(|e| e.to_string())?;
        let project_parent = project.parent().ok_or("Missing project parent")?;
        let parent = project_parent.ancestors().find(|p| p.is_dir()).ok_or("Missing workspace root")?;
        let project = fs::canonicalize(parent).map_err(|e| e.to_string())?
            .join(project.strip_prefix(parent).map_err(|e| e.to_string())?);
        let mut tracked: Vec<PathBuf> = [".kaihenfactory/requests", ".kaihenfactory/results",
            ".kaihenfactory/events", "Assets/KaihenFactory/Prefabs", "Assets/Uploader/KaihenFactory"]
            .iter().map(|p| project.join(p)).collect();
        let mut roots = vec![booth.clone(), fs::canonicalize(parent).map_err(|e| e.to_string())?];
        let db = match config.get("booth_library_db") {
            Some(value) if !value.is_null() => {
                let path = PathBuf::from(value.as_str().ok_or("Invalid booth_library_db")?);
                if !path.is_absolute() { return Err("booth_library_db must be absolute".into()); }
                Some(path)
            }
            _ => std::env::var_os("APPDATA").map(PathBuf::from).filter(|p| p.is_absolute())
                .map(|p| p.join("pm.booth.library-manager/data.db")),
        };
        if let Some(db) = db {
            let parent = db.parent().and_then(|p| p.ancestors().find(|p| p.is_dir()))
                .ok_or("Missing BOOTH database parent")?;
            let root = fs::canonicalize(parent).map_err(|e| e.to_string())?;
            let db = root.join(db.strip_prefix(parent).map_err(|e| e.to_string())?);
            let mut wal = db.as_os_str().to_os_string();
            wal.push("-wal");
            tracked.extend([db, PathBuf::from(wal)]);
            roots.push(root);
        }
        let changes = Arc::new(Mutex::new(InputChanges::default()));
        let shared = Arc::clone(&changes);
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(mut state) = shared.lock() {
                match event {
                    Ok(event) if !matches!(event.kind, EventKind::Access(_)) => {
                        let structure = matches!(event.kind, EventKind::Create(_) | EventKind::Remove(_)
                            | EventKind::Modify(notify::event::ModifyKind::Name(_)));
                        if event.need_rescan() || event.paths.iter().any(|path|
                            path.starts_with(&booth) || tracked.iter().any(|p|
                                path.starts_with(p) || (structure && p.starts_with(path)))) {
                            state.changed_at = Some(Instant::now());
                        }
                    }
                    Ok(_) => {}
                    Err(error) => state.error = Some(error.to_string()),
                }
            }
        }).map_err(|e| e.to_string())?;
        roots.sort_by_key(|p| p.components().count());
        let mut watched: Vec<PathBuf> = Vec::new();
        for root in roots {
            if watched.iter().any(|p| root.starts_with(p)) { continue; }
            watcher.watch(&root, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
            watched.push(root);
        }
        Ok(Self { _watcher: watcher, changes })
    }
}

struct App {
    root: PathBuf,
    config: Value,
    config_error: bool,
    paths: [String; 2],
    catalog: Catalog,
    selections: std::collections::BTreeMap<String, SelectedPrefab>,
    issue_note: String,
    issue_target: Option<(String, String)>,
    issue_cause: String,
    issue_fix: String,
    issue_evidence: String,
    child: Option<(Child, tempfile::NamedTempFile, &'static str, Vec<String>)>,
    ready: bool,
    retry_at: Option<(Instant, &'static str, Vec<String>)>,
    input_watch: Option<InputWatch>,
    watch_error: Option<String>,
    status: String,
    search: String,
    product_filter: &'static str,
    listed_only: bool,
    avatar: Option<String>,
    restore_avatar: bool,
    items: Vec<String>,
    name: String,
    compatible: bool,
    platforms: [bool; 3],
    update_target: Option<String>,
}

fn upload_state_label(state: Option<&str>) -> &str {
    match state.unwrap_or_default() {
        "pending" => "改変待ち",
        "stopped" => "改変停止",
        "compatibility_unconfirmed" => "対応未確認・取消が必要",
        "output_missing" => "出力を要確認",
        "cau_registered" => "アップロード待ち",
        "upload_review_required" => "Unityで確認",
        "upload_confirmed_cau" | "upload_confirmed_manual" => "アップロード済み",
        "proposed" => "提案",
        "rejected" => "却下済み",
        "cancelled" => "取消済み",
        "" => "状態不明",
        other => other,
    }
}

impl App {
    fn new(root: PathBuf) -> Self {
        let config_path = root.join("config.json");
        let (config, config_error, status) = match fs::read_to_string(&config_path) {
            Ok(raw) => match serde_json::from_str::<Value>(&raw) {
                Ok(v) if v.is_object() => (v, false, String::new()),
                _ => (Value::Null, true, "Invalid config.json; repair it before proceeding".into()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut config = json!({"paths": {}, "workspace": DEFAULT_WORKSPACE});
                let mut status = String::new();
                // First launch only. Existing config and BOOTH ownership are never inferred.
                #[cfg(target_os = "windows")]
                if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_absolute()) {
                    let data = home.join("KaihenFactoryData");
                    if let Err(e) = fs::create_dir_all(&data) {
                        status = format!("既定の保存先を作成できません。保存先を指定してください: {e}");
                    } else if let Some(path) = data.to_str() {
                        config["paths"][KEYS[1]] = json!(path);
                    }
                }
                (config, false, status)
            },
            Err(e) => (Value::Null, true, e.to_string()),
        };
        let (config_error, status) = if !config_error && workspace(&config).is_none() {
            (true, "Invalid workspace: use group/project in config.json".into())
        } else { (config_error, status) };
        let paths = std::array::from_fn(|i| config["paths"][KEYS[i]].as_str().unwrap_or("").to_owned());
        let mut app = Self { root, config, config_error, paths, catalog: Catalog::default(), selections: Default::default(), issue_note: String::new(), issue_target: None,
            issue_cause: String::new(), issue_fix: String::new(), issue_evidence: String::new(), child: None,
            ready: false, retry_at: None, input_watch: None, watch_error: None, status, search: String::new(), product_filter: "candidates", listed_only: false, avatar: None, restore_avatar: true, items: vec![], name: String::new(), compatible: false, platforms: [true, false, false], update_target: None };
        if !app.config_error && app.paths.iter().all(|p| !p.is_empty()) {
            // Display the last successful catalog while refreshing, but do not write a request until refresh succeeds.
            let _ = app.load_catalog();
            if let Err(e) = app.refresh() { app.status = e; }
        }
        app
    }

    fn workspace_path(&self, index: usize) -> PathBuf {
        let mut path = PathBuf::from(&self.paths[index]);
        for part in workspace(&self.config).unwrap_or(DEFAULT_WORKSPACE).split('/') {
            path.push(part);
        }
        path
    }

    fn project_root(&self) -> String {
        self.workspace_path(1).to_string_lossy().into_owned()
    }

    fn load_catalog(&mut self) -> Result<(), String> {
        let p = Path::new(&self.project_root()).join("Library/KaihenFactory/catalog.json");
        let c: Catalog = serde_json::from_slice(&fs::read(p).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        self.catalog = c;
        if self.product_filter != "candidates" && !self.catalog.products.iter().any(|p| p.in_filter(self.product_filter)) {
            self.product_filter = "candidates";
        }
        if self.avatar.as_ref().is_some_and(|k| !self.catalog.products.iter().any(|p| &p.product_key == k && p.can_avatar())) {
            self.avatar = None; self.compatible = false;
        }
        self.items.retain(|k| self.catalog.products.iter().any(|p| &p.product_key == k && p.can_item()));
        let before = self.selections.len();
        let products = &self.catalog.products;
        let avatar = &self.avatar;
        let items = &self.items;
        self.selections.retain(|key, selection| {
            if avatar.as_ref() != Some(key) && !items.contains(key) { return false; }
            let Some(value) = &selection.package else { return true; };
            products.iter().find(|p| &p.product_key == key)
                .is_some_and(|product| product.packages.iter().any(|p|
                    value["source"].as_str() == Some(p.source.as_str())
                    && value["sha256"].as_str() == Some(p.sha256.as_str())
                    && p.inspection_error.is_none()
                    && p.prefabs.iter().any(|f| f.guid == selection.guid)))
        });
        if self.selections.len() != before { self.compatible = false; }
        Ok(())
    }

    fn restore_last_avatar(&mut self) {
        if !self.restore_avatar { return; }
        self.restore_avatar = false;
        if self.avatar.is_some() || !self.items.is_empty() { return; }
        if let Some((key, prefab)) = self.catalog.products.iter()
            .filter(|p| p.can_avatar())
            .find_map(|p| p.last_avatar.as_ref().map(|f| (p.product_key.clone(), SelectedPrefab::from(f)))) {
            self.listed_only = self.catalog.compatibility_error.is_none() && self.catalog.products.iter()
                .any(|p| p.product_key == key && p.product_id.is_some());
            self.selections.insert(key.clone(), prefab);
            self.avatar = Some(key);
        }
    }

    fn mise(&self, task: &str) -> Command {
        let mut command = Command::new(std::env::var_os("KAIHEN_MISE_BIN")
            .unwrap_or_else(|| "mise".into()));
        command.args(["run", task]).current_dir(&self.root);
        command
    }

    fn start_task(&mut self, task: &'static str, args: &[&str]) -> Result<(), String> {
        // Changes after task start are retained for the next sync.
        if let Some(watch) = &self.input_watch {
            watch.changes.lock().map_err(|e| e.to_string())?.changed_at = None;
        }
        let log_dir = self.root.join("logs");
        fs::create_dir_all(&log_dir).map_err(|e| format!("ログ保存先を作成できません: {e}"))?;
        let mut log = tempfile::NamedTempFile::new_in(&log_dir).map_err(|e| e.to_string())?;
        writeln!(log, "KaihenFactory {} | task: {task}", env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?;
        log.as_file_mut().flush().map_err(|e| e.to_string())?;
        let mut stderr = log.reopen().map_err(|e| e.to_string())?;
        stderr.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        let stdout = stderr.try_clone().map_err(|e| e.to_string())?;
        let child = self.mise(task).args(args).stdout(Stdio::from(stdout)).stderr(Stdio::from(stderr))
            .spawn().map_err(|e| format!("Cannot start mise: {e}. Install mise (https://mise.jdx.dev/installing-mise.html), reopen the terminal and run mise run open-app."))?;
        self.child = Some((child, log, task, args.iter().map(|s| (*s).to_owned()).collect()));
        self.ready = false;
        Ok(())
    }

    fn task_output(log: &tempfile::NamedTempFile) -> String {
        let mut file = match log.reopen() {
            Ok(file) => file,
            Err(_) => return String::new(),
        };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        if file.seek(SeekFrom::Start(len.saturating_sub(8192))).is_err() {
            return String::new();
        }
        let mut bytes = Vec::new();
        if file.take(8192).read_to_end(&mut bytes).is_err() { return String::new(); }
        // A bounded log tail may start inside a UTF-8 code point.
        let start = if len > 8192 {
            bytes.iter().position(|b| b & 0b1100_0000 != 0b1000_0000).unwrap_or(bytes.len())
        } else { 0 };
        String::from_utf8_lossy(&bytes[start..]).trim().to_owned()
    }

    fn refresh(&mut self) -> Result<(), String> {
        if self.config_error || self.child.is_some() || self.retry_at.is_some() { return Err("Cannot refresh now".into()); }
        self.ready = false;
        self.retry_at = None;
        let paths = json!({
            "BOOTH_ROOT": self.paths[0], "UNITY_PROJECT_ROOT": self.paths[1]
        });
        if self.config.get("paths") != Some(&paths) || !self.root.join("config.json").exists() {
            let mut config = self.config.clone();
            config["paths"] = paths;
            atomic_json(&self.root.join("config.json"), &config, true)?;
            self.config = config;
        }
        if self.input_watch.is_none() || self.watch_error.is_some() {
            self.input_watch = None;
            match InputWatch::new(Path::new(&self.paths[0]), Path::new(&self.project_root()), &self.config) {
                Ok(watch) => { self.input_watch = Some(watch); self.watch_error = None; }
                Err(e) => self.watch_error = Some(e),
            }
        }
        self.start_task("refresh-catalog", &[])?;
        self.status = "Refreshing local catalog...".into();
        Ok(())
    }

    fn choose_package_prefab(&mut self, ui: &mut egui::Ui, key: &str, avatar: bool) {
        let mut selected = None;
        let Some(product) = self.catalog.products.iter().find(|p| p.product_key == key) else { return; };
        let name = &product.name;
        egui::CollapsingHeader::new(format!("{name}：Prefab候補"))
            .id_salt((key, avatar)).default_open(!self.selections.contains_key(key)).show(ui, |ui| {
            let mut packages: Vec<_> = product.packages.iter().collect();
            packages.sort_by_key(|p| p.prefabs.iter().any(|f| f.role_hint.as_deref() == Some("descriptor_candidate")) != avatar);
            for package in packages {
                ui.label(package.source.rsplit('/').next().unwrap_or(&package.source))
                    .on_hover_text(&package.source);
                if let Some(error) = &package.inspection_error {
                    ui.label(format!("パッケージ解析停止: {error}"));
                }
                let mut candidates: Vec<_> = package.prefabs.iter().collect();
                candidates.sort_by_key(|f| (f.role_hint.as_deref() == Some("descriptor_candidate")) != avatar);
                for prefab in candidates {
                    let active = self.selections.get(key).is_some_and(|s| s.guid == prefab.guid
                        && s.package.as_ref().and_then(|v| v["source"].as_str()) == Some(package.source.as_str()));
                    let preview = (|| -> Option<String> {
                        if prefab.preview_png != Some(true) || package.sha256.len() != 64 || prefab.guid.len() != 32
                            || !package.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                            || !prefab.guid.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
                        let uri = format!("bytes://prefab-{}/{}.png", package.sha256, prefab.guid);
                        if ui.ctx().try_load_bytes(&uri).is_err() {
                            let root = self.catalog.duckdb_path.as_deref()?.parent()?.join("sources/previews");
                            let root = root.canonicalize().ok()?;
                            let path = root.join(&package.sha256).join(format!("{}.png", prefab.guid)).canonicalize().ok()?;
                            if !path.starts_with(&root) || path.metadata().ok()?.len() > 4 * 1024 * 1024 { return None; }
                            let raw = fs::read(path).ok()?;
                            ui.ctx().include_bytes(uri.clone(), raw);
                        }
                        Some(uri)
                    })();
                    let clicked = ui.horizontal(|ui| {
                        let image_clicked = if let Some(uri) = preview {
                            ui.add(egui::Image::new(uri).fit_to_exact_size(egui::vec2(72.0, 72.0))
                                .sense(egui::Sense::click())).on_hover_text("配布元のPrefabプレビュー").clicked()
                        } else {
                            ui.label("画像なし");
                            false
                        };
                        let label = Path::new(&prefab.path).file_stem().and_then(|s| s.to_str()).unwrap_or(&prefab.path);
                        let response = ui.vertical(|ui| {
                            let clicked = ui.selectable_label(active, label).on_hover_text(&prefab.path).clicked();
                            ui.label(if prefab.role_hint.as_deref() == Some("descriptor_candidate") {
                                "アバター本体候補（Unity未確認）"
                            } else { "用途未確定" });
                            clicked
                        }).inner;
                        response || image_clicked
                    }).inner;
                    if clicked {
                        selected = Some((prefab.guid.clone(), json!({"source": package.source, "sha256": package.sha256})));
                    }
                }
            }
        });
        if let Some((guid, package)) = selected {
            self.selections.insert(key.to_owned(), SelectedPrefab { guid, package: Some(package) });
            self.compatible = false;
        }
    }

    fn save_issue_event(&self, mut event: Value) -> Result<(), String> {
        if !self.ready { return Err("Refresh first".into()); }
        let id = uuid::Uuid::new_v4().to_string();
        let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?.as_millis() as u64;
        event["schema_version"] = json!(1);
        event["event_id"] = json!(&id);
        event["occurred_at_epoch_ms"] = json!(millis);
        event["source"] = json!("manual");
        let path = Path::new(&self.project_root()).join(".kaihenfactory/events").join(format!("{id}.json"));
        atomic_json(&path, &event, false)
    }

    // A previously uploaded combination is evidence for exactly these ordered
    // product/Prefab/package identities, not for a new combination of familiar items.
    fn matching_product_history(&self) -> impl Iterator<Item = &Value> + '_ {
        self.avatar.as_ref()
            .and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key))
            .and_then(|p| p.known_combinations.as_ref())
            .into_iter().flatten()
            .filter(move |row| row["items"].as_array().is_some_and(|items|
                !items.is_empty() && items.len() == self.items.len() &&
                items.iter().zip(&self.items).all(|(item, key)| item["product_key"].as_str() == Some(key.as_str()))))
    }

    fn matching_history(&self) -> bool {
        let Some(selection) = self.avatar.as_ref().and_then(|key| self.selections.get(key)) else { return false; };
        self.matching_product_history().any(|row| {
            row["avatar_prefab_guid"].as_str() == Some(selection.guid.as_str())
                && selection.package.as_ref() == Some(&row["avatar_package"])
                && row["items"].as_array().is_some_and(|items| items.iter().zip(&self.items).all(|(item, key)| {
                    self.selections.get(key).is_some_and(|selection|
                        item["prefab_guid"].as_str() == Some(selection.guid.as_str())
                        && selection.package.as_ref() == Some(&item["package"]))
                }))
        })
    }

    fn apply_known_combination(&mut self, row: &Value) -> Result<(), String> {
        if !self.ready { return Err("Refresh first".into()); }
        let avatar = self.avatar.clone().filter(|key| self.catalog.products.iter()
            .any(|p| &p.product_key == key && p.can_avatar())).ok_or("アバターを選択してください")?;
        let binding = |guid: &Value, package: &Value| -> Result<SelectedPrefab, String> {
            let guid = guid.as_str().ok_or("Missing prefab GUID")?;
            if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit())
                || package["source"].as_str().is_none() || package["sha256"].as_str().is_none() {
                return Err("Invalid saved prefab binding".into());
            }
            Ok(SelectedPrefab { guid: guid.to_owned(), package: Some(package.clone()) })
        };
        let mut selections = std::collections::BTreeMap::new();
        selections.insert(avatar, binding(&row["avatar_prefab_guid"], &row["avatar_package"])?);
        let mut items = Vec::new();
        for item in row["items"].as_array().ok_or("Missing outfit list")? {
            let key = item["product_key"].as_str().ok_or("Missing product key")?.to_owned();
            if !self.catalog.products.iter().any(|p| p.product_key == key && p.can_item())
                || selections.contains_key(&key) {
                return Err("過去のコーデに現在選択できない商品があります。".into());
            }
            selections.insert(key.clone(), binding(&item["prefab_guid"], &item["package"])?);
            items.push(key);
        }
        if items.is_empty() { return Err("Missing outfit list".into()); }
        self.items = items;
        self.selections = selections;
        self.compatible = false;
        Ok(())
    }

    fn reuse_known_combination(&mut self) {
        let row = {
            let mut matches = self.matching_product_history();
            let Some(row) = matches.next().cloned() else { return; };
            if matches.next().is_some() { return; }
            row
        };
        if let Err(e) = self.apply_known_combination(&row) { self.status = e; }
    }

    fn choose_known_combination(&mut self, ui: &mut egui::Ui) {
        // Only offer a whole-outfit replacement when no outfit is being edited.
        if !self.ready || !self.items.is_empty() { return; }
        let Some(product) = self.avatar.as_ref()
            .and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key && p.can_avatar())) else { return; };
        let Some(rows) = product.known_combinations.as_ref() else { return; };
        if rows.is_empty() { return; }
        let mut selected = None;
        egui::CollapsingHeader::new("以前のコーデ")
            .id_salt("known-combinations").default_open(true).show(ui, |ui| {
                for (index, row) in rows.iter().enumerate() {
                    let Some(items) = row["items"].as_array() else { continue; };
                    let names: Option<Vec<&str>> = items.iter().map(|item| {
                        let key = item["product_key"].as_str()?;
                        self.catalog.products.iter().find(|p| p.product_key == key && p.can_item())
                            .map(|p| p.name.as_str())
                    }).collect();
                    let Some(names) = names else { continue; };
                    if names.is_empty() { continue; }
                    ui.push_id(index, |ui| {
                        if ui.button(names.join(" + "))
                            .on_hover_text("過去にアップロードした組み合わせを選択します。改変やアップロードはまだ開始しません。")
                            .clicked() { selected = Some(row.clone()); }
                    });
                }
            });
        if let Some(row) = selected {
            if let Err(e) = self.apply_known_combination(&row) { self.status = e; }
        }
    }

    fn selection_source(&self) -> Option<&'static str> {
        self.selections.get(self.avatar.as_ref()?)?;
        if !self.ready || !self.platforms.iter().any(|p| *p) || self.items.iter().any(|key| !self.selections.contains_key(key))
            || self.update_target.as_ref().is_some_and(|id| !self.catalog.update_targets.iter().any(|r|
                r["selection_id"].as_str() == Some(id.as_str()) && r["avatar_product_key"].as_str() == self.avatar.as_deref())) {
            return None;
        }
        if self.items.is_empty() { Some("avatar_only") }
        else if self.matching_history() { Some("previous_upload") }
        else if self.compatible { Some("manual") }
        else { None }
    }

    fn save_selection(&mut self) -> Result<String, String> {
        if !self.ready { return Err("Refresh first".into()); }
        let avatar = self.avatar.as_ref().ok_or("Choose an avatar")?;
        let name = if self.name.trim().is_empty() {
            std::iter::once(avatar).chain(self.items.iter()).map(|key|
                self.catalog.products.iter().find(|p| &p.product_key == key).map(|p| p.name.as_str()).unwrap_or(key.as_str()))
                .collect::<Vec<_>>().join(" + ")
        } else { self.name.trim().to_owned() };
        let source = self.selection_source().ok_or("衣装と選択したPrefabの対応を確認してください")?;
        let id = uuid::Uuid::new_v4().to_string();
        let items: Vec<Value> = self.items.iter().map(|key|
            json!({"product_key": key, "prefab_guid": self.selections.get(key).map(|s| &s.guid),
                "package": self.selections.get(key).and_then(|s| s.package.as_ref()), "remove_objects": []})).collect();
        let platforms: Vec<_> = ["windows", "quest", "ios"].into_iter().zip(self.platforms)
            .filter_map(|(platform, selected)| selected.then_some(platform)).collect();
        let request = json!({
            "selection_id": id, "origin": "manual", "avatar_product_key": avatar,
            "avatar_prefab_guid": self.selections.get(avatar).map(|s| &s.guid), "avatar_package": self.selections.get(avatar).and_then(|s| s.package.as_ref()), "items": items, "avatar_name": name,
            "platforms": platforms, "visibility": if self.update_target.is_some() { "preserve" } else { "private" },
            "upload_mode": if self.update_target.is_some() { "update" } else { "new" },
            "update_from_selection_id": self.update_target,
            "upload_setting_id": null, "blueprint_id": null, "overrides": [],
            "decision": "accepted", "supersedes_selection_id": null,
            "compatibility_confirmed": matches!(source, "previous_upload" | "manual"),
            "compatibility_source": source
        });
        let path = Path::new(&self.project_root()).join(".kaihenfactory/requests").join(format!("{id}.json"));
        atomic_json(&path, &request, false)?;
        // Keep the avatar for the next outfit; clear only the successfully queued draft.
        self.name.clear();
        self.update_target = None;
        self.items.clear();
        self.selections.retain(|key, _| key == avatar);
        self.compatible = false;
        Ok(format!("改変予約を保存しました: {id}"))
    }
}

fn pick_prefab(project: &str) -> Result<Option<String>, String> {
    let assets = fs::canonicalize(Path::new(project).join("Assets")).map_err(|e| e.to_string())?;
    let Some(path) = rfd::FileDialog::new().set_directory(&assets).add_filter("Unity prefab", &["prefab"]).pick_file() else { return Ok(None); };
    let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if !path.starts_with(&assets) || path.extension().and_then(|v| v.to_str()) != Some("prefab") { return Err("Choose an imported prefab under Assets".into()); }
    let mut meta = path.as_os_str().to_os_string(); meta.push(".meta");
    let raw = fs::read_to_string(PathBuf::from(meta)).map_err(|e| e.to_string())?;
    let guid = raw.lines().find_map(|l| l.strip_prefix("guid: ")).ok_or("Missing GUID")?.trim();
    if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("Invalid GUID".into()); }
    Ok(Some(guid.to_ascii_lowercase()))
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some((child, log, _, _)) = &mut self.child {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let (_, log, task, args) = self.child.take().expect("finished child");
                    let output = Self::task_output(&log);
                    let published = output.lines().any(|line| line.trim() == "KAIHEN_SYNC_COMPLETE");
                    if published && (status.success() || status.code() == Some(2)) {
                        match self.load_catalog() {
                            Ok(()) => {
                                self.ready = true;
                                self.restore_last_avatar();
                                self.status = if status.success() {
                                    output.lines().filter_map(|line|
                                        line.strip_prefix("KAIHEN_SYNC_RESULT: ").or_else(|| line.strip_prefix("KAIHEN_REVIEW_NOTICE: ")))
                                        .collect::<Vec<_>>().join("\n")
                                } else {
                                    format!("処理の一部が停止しました。下記の原因を確認してください。\n{}",
                                        output.lines().filter_map(|line| if line.starts_with("stopped:") { Some(line) } else { line.strip_prefix("KAIHEN_REVIEW_NOTICE: ") }).collect::<Vec<_>>().join("\n"))
                                };
                            }
                            Err(e) => self.status = format!("Cannot read catalog: {e}\n{output}"),
                        }
                    } else if status.code() == Some(75) {
                        self.status = format!("Another local process is writing; retrying {task}...");
                        self.retry_at = Some((Instant::now() + Duration::from_secs(2), task, args));
                    } else { self.status = format!("Task did not confirm catalog and Vault publication ({status})\n{output}"); }
                    if status.code() != Some(75) && (!status.success() || !self.ready) {
                        if let Err(e) = log.reopen().and_then(|mut file| {
                            file.seek(SeekFrom::End(0))?;
                            writeln!(file, "\nTask {task} ended: {status}; catalog ready: {}", self.ready)
                        }) {
                            self.status.push_str(&format!("\n終了状態をログに追加できません: {e}"));
                        }
                        let target = self.root.join("logs/last-failed-task.log");
                        if let Err(e) = log.persist(&target) {
                            self.status.push_str(&format!("\nエラーログを保存できません: {e}"));
                        }
                    }
                }
                Ok(None) => {
                    if let Some(progress) = Self::task_output(log).lines().rev()
                        .find_map(|line| line.strip_prefix("KAIHEN_PROGRESS: ")) {
                        self.status = progress.to_owned();
                    }
                    ctx.request_repaint_after(Duration::from_millis(300));
                }
                Err(e) => { self.status = e.to_string(); }
            }
        }
        if self.retry_at.as_ref().is_some_and(|(at, _, _)| self.child.is_none() && Instant::now() >= *at) {
            let (_, task, args) = self.retry_at.take().expect("due retry");
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            if let Err(e) = self.start_task(task, &args) { self.status = e; }
        }
        let changed_at = self.input_watch.as_ref().and_then(|watch| {
            let mut state = watch.changes.lock().ok()?;
            if let Some(error) = state.error.take() { self.watch_error = Some(error); }
            state.changed_at
        });
        if changed_at.is_some_and(|at| at.elapsed() >= Duration::from_secs(3))
            && self.child.is_none() && self.retry_at.is_none() && !self.config_error {
            if let Err(e) = self.refresh() { self.status = e; }
        }
        ctx.request_repaint_after(Duration::from_secs(2));
        egui::TopBottomPanel::top("status-header").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("KaihenFactory");
                // The publisher supplies the actual, resolved output locations.
                // Do not reconstruct a Vault path from an editable parent setting.
                if self.ready {
                    if let (Some(db), Some(vault)) = (&self.catalog.duckdb_path, &self.catalog.vault_path) {
                        if ui.add_enabled(vault.join("index.md").is_file(), egui::Button::new("Vaultを開く"))
                            .on_hover_text(vault.display().to_string()).clicked() {
                            match open_obsidian(vault) {
                                Ok(true) => { self.status = "ObsidianにVaultを開くよう要求しました。".into(); }
                                Ok(false) => {
                                    ctx.copy_text(vault.to_string_lossy().into_owned());
                                    self.status = "初回登録が必要です。Obsidianの「フォルダを保管庫として開く」でコピー済みの保存先を指定してください。".into();
                                }
                                Err(e) => { self.status = e; }
                            }
                        }
                        if let Some(target) = db.parent() {
                            if ui.add_enabled(db.is_file(), egui::Button::new("DuckDBの保存先"))
                                .on_hover_text(target.display().to_string()).clicked() {
                                #[cfg(target_os = "windows")]
                                let result = Command::new("explorer.exe").arg(target).spawn();
                                #[cfg(target_os = "macos")]
                                let result = Command::new("open").arg(target).spawn();
                                #[cfg(not(any(target_os = "windows", target_os = "macos")))]
                                let result = Command::new("xdg-open").arg(target).spawn();
                                if let Err(e) = result { self.status = format!("保存先を開けません: {e}"); }
                            }
                        }
                        if ui.button("保存先をコピー").on_hover_text("共有前に個人情報を確認してください").clicked() {
                            ctx.copy_text(format!("DuckDB: {}\nObsidian Vault: {}", db.display(), vault.display()));
                        }
                    }
                }
                if !self.config_error && self.child.is_none() && self.retry_at.is_none()
                    && self.paths.iter().all(|p| !p.is_empty()) {
                    if ui.button("再同期").clicked() {
                        if let Err(e) = self.refresh() { self.status = e; }
                    }
                }
                let last_error = self.root.join("logs/last-failed-task.log");
                if last_error.is_file() && ui.button("前回のエラーログを開く")
                    .on_hover_text("端末内のログです。共有前に個人情報を確認してください。").clicked() {
                    #[cfg(target_os = "windows")]
                    let result = Command::new("notepad.exe").arg(&last_error).spawn();
                    #[cfg(target_os = "macos")]
                    let result = Command::new("open").arg(&last_error).spawn();
                    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
                    let result = Command::new("xdg-open").arg(&last_error).spawn();
                    if let Err(e) = result { self.status = format!("エラーログを開けません: {e}"); }
                }
                if !self.status.is_empty() && self.child.is_none() && self.retry_at.is_none()
                    && (!self.ready || self.catalog.uploads.iter().any(|r| matches!(r["state"].as_str(), Some("stopped" | "output_missing" | "upload_review_required" | "compatibility_unconfirmed")))
                        || self.watch_error.is_some()) {
                    if ui.button("エラーをコピー").on_hover_text("共有前に個人情報が含まれないか確認してください。").clicked() {
                        ctx.copy_text(self.status.clone());
                    }
                }
            });
            if self.paths.iter().any(|p| p.is_empty()) && !self.config_error {
                ui.label("最初に左側の「保存先」でBOOTHの保存フォルダを指定してください。設定が揃うと自動同期します。");
            }
            if let Some(error) = &self.watch_error {
                ui.label(format!("自動同期を監視できません：{error}"));
            }
            egui::ScrollArea::vertical().id_salt("task-status").max_height(84.0).show(ui, |ui| {
                if self.ready && self.child.is_none() && self.retry_at.is_none()
                    && changed_at.is_some() {
                    ui.label("入力の変更を検知しました。更新が落ち着くと自動同期します。");
                } else {
                    ui.add(egui::Label::new(egui::RichText::new(&self.status)).selectable(true));
                }
            });
            if Path::new(&self.project_root()).join("Library/KaihenFactory/active-attempt.json").is_file() { ui.label("Unityの処理中、または中断状態です。状況を確認してください。"); }
            let counts = [
                ("改変待ち", self.catalog.uploads.iter().filter(|r| r["state"] == "pending").count()),
                ("要確認の改変", self.catalog.uploads.iter().filter(|r| matches!(r["state"].as_str(), Some("stopped" | "output_missing" | "upload_review_required" | "compatibility_unconfirmed"))).count()),
                ("アップロード待ち", self.catalog.uploads.iter().filter(|r| r["state"] == "cau_registered").count()),
                ("アップロード済み", self.catalog.uploads.iter().filter(|r| r["state"] == "upload_confirmed_cau" || r["state"] == "upload_confirmed_manual").count()),
            ];
            let summary = counts.into_iter().filter(|(_, n)| *n > 0)
                .map(|(label, n)| format!("{label} {n}件")).collect::<Vec<_>>().join(" ｜ ");
            if !summary.is_empty() { ui.label(summary); }
            let issues = self.catalog.issues.iter().filter(|r| r["state"] == "open").count();
            if issues > 0 { ui.label(format!("未解決の問題 {issues}件（改変予約とは別）")); }
        });
        egui::SidePanel::left("selection-tools")
            .default_width(290.0).min_width(220.0).max_width(360.0).resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("selection-tools-scroll").show(ui, |ui| {
            ui.add_enabled_ui(self.child.is_none() && self.retry_at.is_none() && !self.config_error, |ui| {
                egui::CollapsingHeader::new("保存先").id_salt("Folders")
                    .default_open(self.paths.iter().any(|p| p.is_empty()))
                    .show(ui, |ui| {
                if self.paths[0].is_empty() {
                    ui.label("初回はBOOTH Library Managerの保存先を指定してください。");
                    ui.hyperlink_to("BOOTH Library Manager（公式導入案内）", "https://booth.pm/announcements/893");
                }
                #[cfg(target_os = "windows")]
                {
                    let standard_editor = std::env::var_os("ProgramFiles")
                        .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:/Program Files"))
                        .join("Unity/Hub/Editor/2022.3.22f1/Editor/Unity.exe");
                    let configured_editor = self.config["unity_editor"].as_str()
                        .is_some_and(|p| Path::new(p).is_absolute() && Path::new(p).is_file());
                    if !standard_editor.is_file() && !configured_editor {
                        ui.hyperlink_to("Unity 2022.3.22f1（公式インストール）", "https://unity.com/releases/editor/whats-new/2022.3.22f1");
                    }
                }
                for i in 0..2 {
                    ui.horizontal(|ui| {
                        ui.label(["BOOTHの保存先", "作業データの親フォルダ"][i]);
                        if ui.button(if self.paths[i].is_empty() { "選択" } else { "変更" }).clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.retry_at = None; self.input_watch = None; self.watch_error = None;
                                self.paths[i] = p.to_string_lossy().into_owned();
                                self.catalog = Catalog::default(); self.selections.clear(); self.issue_target = None; self.ready = false;
                                self.avatar = None; self.restore_avatar = true; self.items.clear(); self.compatible = false;
                                if self.paths.iter().all(|p| !p.is_empty()) {
                                    if let Err(e) = self.refresh() { self.status = e; }
                                }
                            }
                        }
                    });
                    ui.add(egui::Label::new(if self.paths[i].is_empty() { "未設定" } else { &self.paths[i] }).truncate())
                        .on_hover_text(&self.paths[i]);
                }
                ui.label(format!("作業先: {}", workspace(&self.config).unwrap_or(DEFAULT_WORKSPACE)));

                    });
            });

            ui.separator();
            ui.heading("コーデ");
            let avatar_name = self.avatar.as_ref().and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key))
                .map(|p| p.name.as_str()).unwrap_or("未選択");
            ui.label(format!("アバター: {avatar_name}"));
            ui.label(format!("衣装・小物: {}件", self.items.len()));
            if self.ready && self.avatar.is_none() {
                ui.label("右の商品一覧からアバターを選んでください。");
            }
            if self.ready && self.avatar.is_some() {
                ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("アバター名（省略可）").desired_width(f32::INFINITY));
                ui.label("登録方法");
                ui.radio_value(&mut self.update_target, None, "新しいアバター");
                for row in self.catalog.update_targets.iter().filter(|r| r["avatar_product_key"].as_str() == self.avatar.as_deref()) {
                    if let Some(id) = row["selection_id"].as_str() {
                        let label = format!("更新: {}", row["avatar_name"].as_str().unwrap_or("確認済みアバター"));
                        ui.radio_value(&mut self.update_target, Some(id.to_owned()), label);
                    }
                }
                if let Some(id) = self.update_target.as_deref() {
                    if self.catalog.update_targets.iter().any(|r| r["selection_id"].as_str() == Some(id)
                        && r["avatar_product_key"].as_str() == self.avatar.as_deref()) {
                        ui.label("CAUで開始すると既存アバターを更新します。公開状態は変更しません。UnityとContent Managerで対象を確認してください。");
                    } else {
                        ui.label("更新先が変更されたか、他の予約が存在します。登録方法を選び直してください。");
                    }
                }
                ui.label("アップロード対象");
                ui.horizontal_wrapped(|ui| {
                    for (selected, label) in self.platforms.iter_mut().zip(["Windows", "Quest", "iOS"]) {
                        ui.checkbox(selected, label);
                    }
                });
                if !self.platforms.iter().any(|p| *p) { ui.label("対象を1つ以上選んでください。"); }
                if self.platforms[1] || self.platforms[2] {
                    ui.label("対応するUnity Build Supportとモバイル向け資産が必要です。");
                }
                egui::CollapsingHeader::new("もちふぃった～プロファイル")
                    .id_salt("mochifitter-profiles").show(ui, |ui| {
                    if let Some(error) = &self.catalog.profile_error {
                        ui.label("公開プロファイル一覧を取得できません。").on_hover_text(error);
                    }
                    let avatar = self.avatar.as_ref().and_then(|key|
                        self.catalog.products.iter().find(|p| &p.product_key == key));
                    let mut targets: Vec<(&str, &str, &str)> = Vec::new();
                    if let Some(p) = avatar {
                        if let Some(id) = p.product_id.as_deref() { targets.push((&p.name, id, "forward")); }
                    }
                    for key in &self.items {
                        if let Some(p) = self.catalog.products.iter().find(|p| &p.product_key == key) {
                            for id in &p.listed_avatar_product_ids {
                                if targets.iter().any(|(_, target, direction)| *target == id.as_str() && *direction == "reverse") { continue; }
                                let name = self.catalog.products.iter().find(|a| a.product_id.as_deref() == Some(id.as_str()))
                                    .map(|a| a.name.as_str()).unwrap_or(id.as_str());
                                targets.push((name, id, "reverse"));
                            }
                        }
                    }
                    for (name, id, direction) in targets {
                        ui.label(format!("{name}：{}", if direction == "forward" { "変換先" } else { "衣装元候補" }));
                        let mut found = false;
                        for p in self.catalog.mochifitter_profiles.iter().filter(|p|
                            p["avatar_product_id"].as_str() == Some(id) && p[direction].as_bool() == Some(true)) {
                            found = true;
                            let label = format!("{} / {} / {}",
                                if p["free"].as_bool() == Some(true) { "無料" } else { "価格・配布条件を確認" },
                                if p["official"].as_bool() == Some(true) { "公式" } else { "非公式" },
                                if p["product_saved"].as_bool() == Some(true) { "商品保存済み・導入未確認" } else { "保存未確認" });
                            if let Some(url) = p["download_url"].as_str().filter(|url| {
                                url.strip_prefix("https://booth.pm/ja/items/").is_some_and(|id|
                                    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                            }) { ui.hyperlink_to(label, url); }
                            else { ui.label(label); }
                        }
                        if !found { ui.label("この方向の公開プロファイルは未確認"); }
                    }
                    ui.label("プロファイルの掲載・保存は変換成功を意味しません。");
                    ui.hyperlink_to("公開一覧", "https://github.com/eringiriri/mochifitter_list");
                });
                self.choose_known_combination(ui);
                let avatar_selected = self.avatar.as_ref().is_some_and(|key| self.selections.contains_key(key));
                if ui.button(if avatar_selected { "導入済みアバターPrefabに変更" } else { "導入済みアバターPrefabを選択" }).clicked() {
                    match pick_prefab(&self.project_root()) {
                        Ok(Some(g)) => { self.compatible = false; if let Some(key) = &self.avatar { self.selections.insert(key.clone(), SelectedPrefab { guid: g, package: None }); } }
                        Ok(None) => {}
                        Err(e) => self.status = e,
                    }
                }
                for key in self.items.clone() {
                    let name = self.catalog.products.iter().find(|p| p.product_key == key)
                        .map(|p| p.name.as_str()).unwrap_or(&key);
                    let remove = ui.horizontal(|ui| {
                        ui.label(name);
                        ui.button("外す").on_hover_text("この衣装を今回のコーデから外す").clicked()
                    }).inner;
                    if remove {
                        self.items.retain(|item| item != &key);
                        self.selections.remove(&key);
                        self.compatible = false;
                        continue;
                    }
                    if ui.button(if self.selections.contains_key(&key) { "導入済みPrefabを変更" } else { "導入済みPrefabを選択" }).clicked() {
                        match pick_prefab(&self.project_root()) {
                            Ok(Some(g)) => { self.selections.insert(key.clone(), SelectedPrefab { guid: g, package: None }); self.compatible = false; }
                            Ok(None) => {}
                            Err(e) => self.status = e,
                        }
                    }
                }
                let avatar_only = self.items.is_empty();
                if avatar_only {
                    ui.label("衣装なしでも改変できます。標準調整とCAUの準備を行います。");
                } else if self.matching_history() {
                    ui.label("以前アップロードした組み合わせです。Unityで見た目を確認してください。");
                } else {
                    ui.checkbox(&mut self.compatible, "すべての衣装と選んだPrefabがこのアバター用だと確認した");
                }
                let source = self.selection_source();
                if source.is_none() {
                    let missing = usize::from(!avatar_selected)
                        + self.items.iter().filter(|key| !self.selections.contains_key(*key)).count();
                    if missing > 0 {
                        ui.label(format!("未選択のPrefabが{missing}件あります。中央の候補から選んでください。"));
                    } else {
                        ui.label("商品ページで対応が記載されていても、別アバター用のPrefabは選ばないでください。");
                    }
                }
                if self.catalog.uploads.iter().any(|r| matches!(r["state"].as_str(), Some("pending" | "stopped" | "compatibility_unconfirmed"))) {
                    ui.label("保存済みの予約も一緒に実行します。不要な予約は下の「改変・アップロード状況」で取り消せます。");
                }
                ui.horizontal_wrapped(|ui| {
                    let label = if avatar_only { "アバターを改変する" }
                        else { "コーデを改変する" };
                    if ui.add_enabled(source.is_some(), egui::Button::new(label))
                        .on_hover_text("このコーデを保存し、未処理分を改変してUnityを開きます。アップロードは本人が確認して開始します。").clicked() {
                        match self.save_selection() {
                            Ok(saved) => {
                                self.status = match self.start_task("create-avatar", &["--", "--review"]) {
                                    Ok(()) => format!("{saved}。改変を実行中"),
                                    Err(e) => format!("{saved}; 改変を開始できませんでした。「保存済みの改変を再開」で再開してください。{e}"),
                                };
                            }
                            Err(e) => self.status = e,
                        }
                    }
                    if ui.add_enabled(self.selection_source().is_some(), egui::Button::new("改変予約を追加する"))
                        .on_hover_text("続けて別のコーデを選ぶ場合に使います。").clicked() {
                        self.status = match self.save_selection() { Ok(saved) => saved, Err(e) => e };
                    }
                });
            }
            if ui.add_enabled(self.ready, egui::Button::new("保存済みの改変を再開"))
                .on_hover_text("未処理のコーデを改変し、未アップロードの設定があればUnityを開きます。").clicked() {
                match self.start_task("create-avatar", &["--", "--review"]) {
                    Ok(()) => { self.status = "改変を実行中".into(); }
                    Err(e) => self.status = e.to_string(),
                }
            }

            ui.separator();
            let mut cancel_requested = None;
            let needs_attention = self.catalog.uploads.iter()
                .any(|r| matches!(r["state"].as_str(), Some("stopped" | "output_missing" | "upload_review_required" | "compatibility_unconfirmed")));
            egui::CollapsingHeader::new("改変・アップロード状況").id_salt("Avatar status").default_open(needs_attention).show(ui, |ui| {
                if self.catalog.uploads.is_empty() {
                    ui.label("まだ改変履歴がありません。");
                }
                for row in &self.catalog.uploads {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} | {} | {}", row["avatar_name"].as_str().unwrap_or(""), row["platform"].as_str().unwrap_or(""), upload_state_label(row["state"].as_str())));
                        if self.ready && matches!(row["state"].as_str(), Some("pending" | "stopped" | "compatibility_unconfirmed")) {
                            if let Some(id) = row["selection_id"].as_str() {
                                if ui.button("未生成の選択を取り消す").clicked() {
                                    cancel_requested = Some(id.to_owned());
                                }
                            }
                        }
                    });
                    if let Some(reason) = row["stop_reason"].as_str() {
                        ui.label(reason);
                    }
                }
            });
            if let Some(id) = cancel_requested {
                match self.start_task("cancel-avatar-request", &["--", id.as_str()]) {
                    Ok(()) => { self.status = "改変予約を取り消し中".into(); }
                    Err(e) => self.status = e,
                }
            }
            egui::CollapsingHeader::new("問題と対処").id_salt("Issues and resolutions").show(ui, |ui| {
                ui.label("端末内の記録です。認証情報や個人IDは入力しないでください。");
                egui::ScrollArea::vertical().id_salt("issues").max_height(180.0).show(ui, |ui| {
                    for row in &self.catalog.issues {
                        ui.label(format!("{} | {} | {} ({})",
                            row["state"].as_str().unwrap_or("unknown"),
                            row["stage"].as_str().unwrap_or("unknown"),
                            row["symptom"].as_str().unwrap_or(""),
                            row["occurrences"].as_u64().unwrap_or(0)));
                        if let Some(source) = row["occurrence_source"].as_str() { ui.label(format!("根拠: {source}")); }
                        if let Some(fix) = row["resolution"].as_str() { ui.label(format!("対処済み: {fix}")); }
                        if row["state"] == "open" && ui.button("この問題の解決を記録").clicked() {
                            if let (Some(id), Some(occurrence)) = (row["issue_id"].as_str(), row["last_event_id"].as_str()) {
                                self.issue_target = Some((id.to_owned(), occurrence.to_owned()));
                                self.issue_cause.clear(); self.issue_fix.clear(); self.issue_evidence.clear();
                            }
                        }
                    }
                });
                ui.text_edit_singleline(&mut self.issue_note);
                if ui.add_enabled(self.ready && !self.issue_note.trim().is_empty(), egui::Button::new("問題を記録")).clicked() {
                    match self.save_issue_event(json!({"event_type": "issue", "stage": "manual", "symptom": self.issue_note.trim()})) {
                        Ok(()) => { self.issue_note.clear(); self.status = "Issue recorded; refreshing catalog.".into(); }
                        Err(e) => self.status = e,
                    }
                }
                if let Some((id, occurrence)) = self.issue_target.clone() {
                    ui.label(format!("課題ID: {id}"));
                    ui.horizontal(|ui| { ui.label("原因（省略可）"); ui.text_edit_singleline(&mut self.issue_cause); });
                    ui.horizontal(|ui| { ui.label("対処"); ui.text_edit_singleline(&mut self.issue_fix); });
                    ui.horizontal(|ui| { ui.label("確認できた結果"); ui.text_edit_singleline(&mut self.issue_evidence); });
                    if ui.add_enabled(self.ready && !self.issue_fix.trim().is_empty() && !self.issue_evidence.trim().is_empty(), egui::Button::new("解決を記録")).clicked() {
                        match self.save_issue_event(json!({"event_type": "resolution", "issue_id": id, "occurrence_event_id": occurrence,
                            "cause": if self.issue_cause.trim().is_empty() { None } else { Some(self.issue_cause.trim()) },
                            "resolution": self.issue_fix.trim(), "evidence": self.issue_evidence.trim(), "resolution_result": "success"})) {
                            Ok(()) => { self.issue_target = None; self.status = "Resolution recorded; refreshing catalog.".into(); }
                            Err(e) => self.status = e,
                        }
                    }
                    if ui.button("記録を中止").clicked() { self.issue_target = None; }
                }
            });

                });
            });
        egui::SidePanel::right("product-catalog").default_width(340.0).min_width(250.0).max_width(420.0).resizable(true).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("BOOTHライブラリを開く", "https://booth.pm/library");
                ui.hyperlink_to("無料ダウンロード履歴", "https://accounts.booth.pm/library/free_downloads");
                ui.hyperlink_to("購入済み一括取得ツール", "https://booth.pm/ja/items/7858580")
                    .on_hover_text("Auto DL（任意）の配布ページを開く。導入・開始は本人が行います。");
                ui.hyperlink_to("無料衣装の自動取得ツール", "https://zenn.dev/yuhineru/articles/booth-free-collector-design")
                    .on_hover_text("Free Downloader（任意）の作者資料を開く。配布先は未確認です。");
            });
            ui.separator();
            ui.label("商品検索");
            ui.horizontal(|ui| {
                let clear_width = if self.search.is_empty() { 0.0 } else { 64.0 };
                ui.add(egui::TextEdit::singleline(&mut self.search)
                    .hint_text("商品名・カテゴリ・ID")
                    .desired_width((ui.available_width() - clear_width).max(64.0)));
                if !self.search.is_empty() && ui.button("解除").clicked() { self.search.clear(); }
            });
            if self.ready {
                ui.label(if self.avatar.is_none() { "1. アバターを選択" }
                    else { "2. 衣装・髪型・小物を追加し、左側から改変" });
            }
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [("candidates", "改変候補"), ("avatar", "アバター"),
                    ("clothing", "衣装・靴"), ("hair", "髪型"), ("accessory", "装飾品"),
                    ("unknown", "要確認"), ("tool", "補助ツール"), ("excluded", "対象外")] {
                    let count = self.catalog.products.iter().filter(|p| p.in_filter(key)).count();
                    if key == "candidates" || count > 0 {
                        ui.selectable_value(&mut self.product_filter, key, format!("{label} {count}"));
                    }
                }
            });
            if let Some(error) = &self.catalog.dictionary_error {
                ui.label("公開辞書を取得できないためBOOTHカテゴリで分類しています。").on_hover_text(error);
            }
            ui.separator();
            let selected_avatar_id = self.avatar.as_ref()
                .and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key))
                .and_then(|p| p.product_id.clone());
            if let Some(error) = &self.catalog.compatibility_error {
                ui.label("公開対応表を取得できません。衣装の対応は個別に確認してください。").on_hover_text(error);
            }
            if self.ready && self.catalog.compatibility_error.is_none() && selected_avatar_id.is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.listed_only, "商品ページ上の対応衣装のみ")
                        .on_hover_text("公開対応表で商品ページの対応が確認された衣装です。実際の適合はUnityで確認してください。");
                    ui.hyperlink_to("VRCatalogue (CC BY 4.0)", "https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data");
                });
            } else {
                self.listed_only = false;
            }
            let term = self.search.to_lowercase();
            let rows: Vec<usize> = self.catalog.products.iter().enumerate()
                .filter(|(_, p)| p.in_filter(self.product_filter))
                .filter(|(_, p)| !self.listed_only || p.role() == "avatar" || (p.can_item() && selected_avatar_id.as_ref()
                    .is_some_and(|id| p.listed_avatar_product_ids.contains(id))))
                .filter(|(_, p)| term.is_empty() || p.name.to_lowercase().contains(&term) || p.product_key.to_lowercase().contains(&term)
                    || p.product_id.as_deref().is_some_and(|id| id.contains(&term))
                    || p.product_type.as_deref().is_some_and(|category| category.to_lowercase().contains(&term)))
                .map(|(i, _)| i).collect();
            if rows.is_empty() {
                ui.label(if self.child.is_some() || self.retry_at.is_some() {
                    "商品一覧を読み込み中です。"
                } else if self.paths.iter().any(|p| p.is_empty()) {
                    "保存先を指定すると自動で商品を読み込みます。"
                } else if !self.ready {
                    "商品一覧を更新できていません。上部の状態を確認してください。"
                } else if self.listed_only {
                    "公開対応表と現在の条件に一致する商品がありません。絞り込みを解除すると他の候補も表示できます。"
                } else if !self.search.trim().is_empty() {
                    "検索条件に一致する商品がありません。"
                } else if !self.catalog.products.is_empty() {
                    "この分類に商品がありません。「要確認」も確認してください。"
                } else {
                    "BOOTH Library Managerに商品を追加してください。"
                });
            }
            let mut products_changed = false;
            egui::ScrollArea::vertical().show_rows(ui, 102.0, rows.len(), |ui, range| {
                for index in range {
                    let p = &self.catalog.products[rows[index]];
                    ui.horizontal(|ui| {
                        if let Some(uri) = p.image_uri.as_deref().filter(|uri| uri.starts_with("https://booth.pximg.net/")) {
                            ui.add(egui::Image::new(uri.to_owned()).fit_to_exact_size(egui::vec2(92.0, 92.0)));
                        } else { ui.allocate_space(egui::vec2(92.0, 92.0)); }
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(&p.name).truncate()).on_hover_text(&p.name);
                            ui.label(format!("{} · {} · {} packages", p.product_id.as_deref().unwrap_or(&p.product_key),
                                p.product_type.as_deref().unwrap_or("カテゴリ未確認"), p.package_count));
                            if selected_avatar_id.as_ref().is_some_and(|id| p.listed_avatar_product_ids.contains(id)) {
                                ui.label("商品ページに対応記載あり").on_hover_text("VRCatalogueの公開対応表。Unityでの適合は未確認です。");
                            } else if p.previous_avatar.is_some() || p.previous_item.is_some() {
                                ui.label("以前の改変で使ったPrefabあり");
                            } else if p.single_prefab.is_some() {
                                ui.label("Prefab自動選択可");
                            }
                            ui.add_enabled_ui(self.ready, |ui| {
                                if p.can_avatar() && ui.selectable_label(self.avatar.as_ref() == Some(&p.product_key),
                                    if self.avatar.as_ref() == Some(&p.product_key) { "選択中のアバター" } else { "アバターに選ぶ" }).clicked() {
                                    if self.avatar.as_ref() != Some(&p.product_key) {
                                        products_changed = true;
                                        self.update_target = None;
                                        if let Some(old) = &self.avatar { self.selections.remove(old); }
                                        self.selections.remove(&p.product_key);
                                        self.compatible = false;
                                        self.listed_only = self.catalog.compatibility_error.is_none() && p.product_id.is_some();
                                        if let Some(previous) = p.previous_avatar.as_ref().or(p.single_prefab.as_ref()) {
                                            self.selections.insert(p.product_key.clone(), SelectedPrefab::from(previous));
                                        }
                                    }
                                    self.avatar = Some(p.product_key.clone());
                                    self.items.retain(|k| k != &p.product_key);
                                }
                                let chosen = self.items.contains(&p.product_key);
                                if (chosen || p.can_item()) && ui.add_enabled(chosen || self.avatar.as_ref() != Some(&p.product_key), egui::Button::new(if chosen { "外す" } else { "追加" })).clicked() {
                                    products_changed = true;
                                    self.compatible = false;
                                    if chosen { self.items.retain(|k| k != &p.product_key); self.selections.remove(&p.product_key); }
                                    else {
                                        self.items.push(p.product_key.clone());
                                        if let Some(previous) = p.previous_item.as_ref().or(p.single_prefab.as_ref()) {
                                            self.selections.insert(p.product_key.clone(), SelectedPrefab::from(previous));
                                        }
                                    }
                                }
                            });
                        });
                    });
                }
            });
            if products_changed { self.reuse_known_combination(); }
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.ready && self.avatar.is_some() {
                egui::CollapsingHeader::new("未使用の衣装候補").id_salt("owned-outfit-suggestions").show(ui, |ui| {
                    let mut add = None;
                    for row in self.catalog.outfit_suggestions.iter().filter(|row|
                        row["avatar_product_key"].as_str() == self.avatar.as_deref()
                        && row["used_before"].as_bool() == Some(false)) {
                        let Some(key) = row["item_product_key"].as_str() else { continue; };
                        if self.items.iter().any(|item| item == key) { continue; }
                        let Some(product) = self.catalog.products.iter().find(|p| p.product_key == key && p.can_item()) else { continue; };
                        ui.horizontal(|ui| {
                            if let Some(uri) = product.image_uri.as_deref().filter(|uri| uri.starts_with("https://booth.pximg.net/")) {
                                ui.add(egui::Image::new(uri).fit_to_exact_size(egui::vec2(52.0, 52.0)));
                            }
                            ui.vertical(|ui| {
                                ui.label(&product.name);
                                if ui.add_enabled(self.child.is_none() && self.retry_at.is_none(), egui::Button::new("コーデに追加")).clicked() {
                                    add = Some(key.to_owned());
                                }
                            });
                        });
                    }
                    ui.label("所有済みの公開対応候補です。Prefabの実際の適合は未確認です。");
                    if let Some(key) = add {
                        self.items.push(key);
                        self.compatible = false;
                    }
                });
            }
            ui.heading("Prefabを選ぶ");
            if self.avatar.is_none() {
                ui.label("右の商品一覧からアバターを選ぶと候補が表示されます。");
            }
            egui::ScrollArea::vertical().id_salt("prefab-candidates").show(ui, |ui| {
                ui.add_enabled_ui(self.ready && self.child.is_none() && self.retry_at.is_none(), |ui| {
                    if let Some(key) = self.avatar.clone() {
                        self.choose_package_prefab(ui, &key, true);
                    }
                    for key in self.items.clone() {
                        self.choose_package_prefab(ui, &key, false);
                    }
                });
            });
        });
    }
}

fn install_japanese_font(ctx: &egui::Context) -> bool {
    // Use fonts installed by the OS, never copy them into the repository.
    let candidates = std::env::var_os("WINDIR").into_iter()
        .flat_map(|root| {
            let fonts = PathBuf::from(root).join("Fonts");
            ["meiryo.ttc", "YuGothR.ttc", "msgothic.ttc"].into_iter().map(move |name| fonts.join(name))
        })
        .chain([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc"),
        ]);
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded = false;
    let korean = std::env::var_os("WINDIR").into_iter()
        .map(|root| PathBuf::from(root).join("Fonts/malgun.ttf"))
        .chain([PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
                PathBuf::from("/System/Library/Fonts/AppleSDGothicNeo.ttc")]);
    for (name, path) in candidates.map(|p| ("local-japanese", p)).chain(korean.map(|p| ("local-korean", p))) {
        if fonts.font_data.contains_key(name) { continue; }
        if let Ok(bytes) = fs::read(path) {
            let name = name.to_owned();
            // The system TTC's default face is used; keep the bundled Latin faces.
            fonts.font_data.insert(name.clone(), egui::FontData::from_owned(bytes).into());
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(name.clone());
            }
            loaded = true;
        }
    }
    if loaded { ctx.set_fonts(fonts); }
    loaded
}

fn main() -> eframe::Result<()> {
    let root = std::env::current_dir().expect("miseから起動してください");
    // The OS releases this lock on exit, including after a crash.
    let lock_dir = root.join(".kaihenfactory");
    fs::create_dir_all(&lock_dir).expect("GUIロックの保存先を作成できません");
    let _gui_lock = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .open(lock_dir.join("gui.lock")).expect("GUIロックを開けません");
    match _gui_lock.try_lock() {
        Ok(()) => (),
        Err(fs::TryLockError::WouldBlock) => {
            eprintln!("KaihenFactoryは既に起動しています。");
            return Ok(());
        }
        Err(e) => {
            eprintln!("GUIロックの取得に失敗しました: {e}");
            std::process::exit(1);
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 760.0])
            .with_min_inner_size([720.0, 480.0])
            .with_resizable(true),
        ..Default::default()
    };
    eframe::run_native("KaihenFactory", options, Box::new(move |cc| {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = egui::Color32::from_rgb(247, 245, 239);
        visuals.override_text_color = Some(egui::Color32::from_rgb(37, 35, 33));
        visuals.selection.bg_fill = egui::Color32::from_rgb(231, 213, 175);
        cc.egui_ctx.set_visuals(visuals);
        let japanese = install_japanese_font(&cc.egui_ctx);
        let mut app = App::new(root);
        if !japanese {
            eprintln!("Japanese system font not found; install Meiryo or Noto Sans CJK.");
            if app.status.is_empty() {
                app.status = "Japanese system font not found. Install Meiryo or Noto Sans CJK.".into();
            }
        }
        Ok(Box::new(app))
    }))
}
