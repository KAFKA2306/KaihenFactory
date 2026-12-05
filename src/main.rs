use eframe::egui;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, io::Write, path::{Path, PathBuf}, process::{Child, Command}, time::{Duration, Instant}};

const KEYS: [&str; 3] = ["BOOTH_ROOT", "UNITY_PROJECT_ROOT", "OBSIDIAN_VAULT_ROOT"];

#[derive(Clone, Deserialize)]
struct Product {
    product_key: String,
    name: String,
    image_path: Option<String>,
    package_count: u64,
}

#[derive(Deserialize)]
struct Catalog {
    products: Vec<Product>,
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

struct App {
    root: PathBuf,
    config: Value,
    config_error: bool,
    paths: [String; 3],
    products: Vec<Product>,
    child: Option<Child>,
    ready: bool,
    retry_at: Option<Instant>,
    status: String,
    search: String,
    avatar: Option<String>,
    items: Vec<String>,
    name: String,
}

impl App {
    fn new(root: PathBuf) -> Self {
        let config_path = root.join("config.json");
        let (config, config_error, status) = match fs::read_to_string(&config_path) {
            Ok(raw) => match serde_json::from_str::<Value>(&raw) {
                Ok(v) if v.is_object() => (v, false, String::new()),
                _ => (Value::Null, true, "Invalid config.json; repair it before proceeding".into()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (
                json!({"paths": {}, "preferences": {"platforms": ["windows"], "visibility": "private", "budget": 0},
                       "proposal": {}, "packages": {"allow_install": false}, "local_ai": {"endpoint": null, "model": null, "supports_images": false, "max_calls": 0}}),
                false, String::new()
            ),
            Err(e) => (Value::Null, true, e.to_string()),
        };
        let paths = std::array::from_fn(|i| config["paths"][KEYS[i]].as_str().unwrap_or("").to_owned());
        let mut app = Self { root, config, config_error, paths, products: vec![], child: None,
            ready: false, retry_at: None, status, search: String::new(), avatar: None, items: vec![], name: String::new() };
        if !app.config_error && app.paths.iter().all(|p| !p.is_empty()) {
            // Display the last successful catalog while refreshing, but do not write a request until refresh succeeds.
            let _ = app.load_catalog();
            if let Err(e) = app.refresh() { app.status = e; }
        }
        app
    }

    fn load_catalog(&mut self) -> Result<(), String> {
        let p = Path::new(&self.paths[1]).join("Library/KaihenFactory/catalog.json");
        let c: Catalog = serde_json::from_slice(&fs::read(p).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        self.products = c.products;
        self.avatar = None;
        self.items.clear();
        Ok(())
    }

    fn refresh(&mut self) -> Result<(), String> {
        if self.config_error || self.child.is_some() { return Err("Cannot refresh now".into()); }
        self.ready = false;
        self.retry_at = None;
        self.config["paths"] = json!({
            "BOOTH_ROOT": self.paths[0], "UNITY_PROJECT_ROOT": self.paths[1], "OBSIDIAN_VAULT_ROOT": self.paths[2]
        });
        atomic_json(&self.root.join("config.json"), &self.config, true)?;
        self.child = Some(Command::new("mise").args(["run", "sync"]).current_dir(&self.root)
            .spawn().map_err(|e| format!("Cannot start mise: {e}"))?);
        self.status = "Refreshing local catalog...".into();
        Ok(())
    }

    fn save(&self) -> Result<String, String> {
        if !self.ready || self.child.is_some() { return Err("Refresh first".into()); }
        let avatar = self.avatar.as_ref().ok_or("Choose an avatar")?;
        if self.name.trim().is_empty() { return Err("Enter an avatar name".into()); }
        if self.items.is_empty() { return Err("Choose at least one item".into()); }
        let id = uuid::Uuid::new_v4().to_string();
        let items: Vec<Value> = self.items.iter().map(|key|
            json!({"product_key": key, "prefab_guid": null, "remove_objects": []})).collect();
        let request = json!({
            "selection_id": id, "origin": "manual", "avatar_product_key": avatar,
            "avatar_prefab_guid": null, "items": items, "avatar_name": self.name.trim(),
            "platforms": ["windows"], "visibility": "private", "upload_mode": "new",
            "upload_setting_id": null, "blueprint_id": null, "overrides": [],
            "decision": "proposed", "supersedes_selection_id": null
        });
        let path = Path::new(&self.paths[1]).join(".kaihenfactory/requests").join(format!("{id}.json"));
        atomic_json(&path, &request, false)?;
        Ok(format!("Saved draft {id}. Prefab compatibility is not yet resolved."))
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(Some(status)) => {
                    self.child = None;
                    self.ready = false;
                    if status.success() {
                        match self.load_catalog() {
                            Ok(()) => { self.ready = true; self.status = format!("{} folders", self.products.len()); }
                            Err(e) => self.status = e,
                        }
                    } else if status.code() == Some(75) {
                        self.status = "Another local process is writing; retrying...".into();
                        self.retry_at = Some(Instant::now() + Duration::from_secs(2));
                    } else { self.status = format!("Refresh stopped ({status}); see local terminal."); }
                }
                Ok(None) => ctx.request_repaint_after(Duration::from_millis(300)),
                Err(e) => { self.status = e.to_string(); }
            }
        }
        if let Some(at) = self.retry_at {
            if self.child.is_none() && Instant::now() >= at {
                if let Err(e) = self.refresh() { self.status = e; }
            } else { ctx.request_repaint_after(Duration::from_millis(300)); }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("KaihenFactory");
            ui.label(&self.status);
            ui.add_enabled_ui(self.child.is_none() && !self.config_error, |ui| {
                for i in 0..3 {
                    ui.horizontal(|ui| {
                        ui.label(KEYS[i]);
                        ui.label(if self.paths[i].is_empty() { "Not selected" } else { &self.paths[i] });
                        if ui.button("Choose").clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.retry_at = None;
                                self.paths[i] = p.to_string_lossy().into_owned();
                                self.products.clear(); self.ready = false;
                                self.avatar = None; self.items.clear();
                            }
                        }
                    });
                }
                if ui.add_enabled(self.paths.iter().all(|p| !p.is_empty()), egui::Button::new("Refresh catalog")).clicked() {
                    if let Err(e) = self.refresh() { self.status = e; }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Find folder");
                ui.text_edit_singleline(&mut self.search);
            });
            ui.label("Saved folders only. Product type, ownership metadata and compatibility are unconfirmed.");
            ui.label(format!("Avatar: {} | Items: {}", self.avatar.as_deref().unwrap_or("Not selected"), self.items.len()));
            ui.horizontal(|ui| { ui.label("Avatar name"); ui.text_edit_singleline(&mut self.name); });
            if ui.add_enabled(self.ready && self.avatar.is_some() && !self.items.is_empty(), egui::Button::new("Save draft")).clicked() {
                self.status = match self.save() { Ok(s) => s, Err(e) => e };
            }
            ui.separator();
            let term = self.search.to_lowercase();
            let rows: Vec<usize> = self.products.iter().enumerate()
                .filter(|(_, p)| p.name.to_lowercase().contains(&term) || p.product_key.to_lowercase().contains(&term))
                .map(|(i, _)| i).collect();
            let booth = PathBuf::from(&self.paths[0]);
            egui::ScrollArea::vertical().show_rows(ui, 102.0, rows.len(), |ui, range| {
                for index in range {
                    let p = &self.products[rows[index]];
                    ui.horizontal(|ui| {
                        if let Some(path) = &p.image_path {
                            let full = booth.join(path);
                            if let Ok(uri) = url::Url::from_file_path(full) {
                                ui.add(egui::Image::new(uri.to_string()).fit_to_exact_size(egui::vec2(92.0, 92.0)));
                            } else { ui.allocate_space(egui::vec2(92.0, 92.0)); }
                        } else { ui.allocate_space(egui::vec2(92.0, 92.0)); }
                        ui.vertical(|ui| {
                            ui.label(&p.name);
                            ui.label(format!("{} packages", p.package_count));
                            ui.add_enabled_ui(self.ready, |ui| {
                                if ui.selectable_label(self.avatar.as_ref() == Some(&p.product_key), "Avatar").clicked() {
                                    self.avatar = Some(p.product_key.clone());
                                    self.items.retain(|k| k != &p.product_key);
                                }
                                let chosen = self.items.contains(&p.product_key);
                                if ui.add_enabled(self.avatar.as_ref() != Some(&p.product_key), egui::Button::new(if chosen { "Remove item" } else { "Add item" })).clicked() {
                                    if chosen { self.items.retain(|k| k != &p.product_key); }
                                    else { self.items.push(p.product_key.clone()); }
                                }
                            });
                        });
                    });
                }
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let root = std::env::current_dir().expect("Run from the source checkout with mise");
    eframe::run_native("KaihenFactory", eframe::NativeOptions::default(), Box::new(move |cc| {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = egui::Color32::from_rgb(247, 245, 239);
        visuals.override_text_color = Some(egui::Color32::from_rgb(37, 35, 33));
        visuals.selection.bg_fill = egui::Color32::from_rgb(231, 213, 175);
        cc.egui_ctx.set_visuals(visuals);
        Ok(Box::new(App::new(root)))
    }))
}
