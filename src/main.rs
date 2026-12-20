use eframe::egui;
use notify::{EventKind, RecursiveMode, Watcher};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

mod dbt_pipeline;
mod kaihen_runtime;

const KEYS: [&str; 2] = ["BOOTH_ROOT", "UNITY_PROJECT_ROOT"];
const DEFAULT_WORKSPACE: &str = "KaihenFactory/default";
const MAX_PREVIEW_BYTES: u64 = 4 * 1024 * 1024;
const PREVIEW_UPLOAD_BUDGET_PER_FRAME: usize = 24;
const MAX_PREVIEW_CACHE_ENTRIES: usize = 128;
const MAX_PENDING_PREVIEWS: usize = 16;
const PREVIEW_THUMBNAIL_SIZE: (u32, u32) = (360, 360);
const MAX_LOCK_RETRIES: u8 = 5;

/// Tokens generated at build time from `design/foundation.tokens.json` (`KAFKA2306/design` `paper` theme).
mod theme {
    use super::egui;

    include!(concat!(env!("OUT_DIR"), "/design_tokens.rs"));

    const fn blend_srgb(base: egui::Color32, tint: egui::Color32, tint_pct: u16) -> egui::Color32 {
        let inv = 100 - tint_pct;
        let r = ((base.r() as u16 * inv + tint.r() as u16 * tint_pct + 50) / 100) as u8;
        let g = ((base.g() as u16 * inv + tint.g() as u16 * tint_pct + 50) / 100) as u8;
        let b = ((base.b() as u16 * inv + tint.b() as u16 * tint_pct + 50) / 100) as u8;
        egui::Color32::from_rgb(r, g, b)
    }

    pub const SURFACE_ALT: egui::Color32 = blend_srgb(CANVAS, BORDER, 16);
    pub const SUCCESS_FG: egui::Color32 = SUCCESS_TOKEN;
    pub const SUCCESS_BG: egui::Color32 = blend_srgb(SURFACE, SUCCESS_TOKEN, 7);
    pub const WARNING_FG: egui::Color32 = WARNING_TOKEN;
    pub const WARNING_BG: egui::Color32 = blend_srgb(SURFACE, WARNING_TOKEN, 7);
    pub const DANGER_FG: egui::Color32 = DANGER_TOKEN;
    pub const DANGER_BG: egui::Color32 = blend_srgb(SURFACE, DANGER_TOKEN, 7);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Tone {
        Neutral,
        Accent,
        Success,
        Warning,
        Danger,
    }

    pub fn build_style(base: &egui::Style) -> egui::Style {
        let mut style = base.clone();
        style.spacing.item_spacing = egui::vec2(SPACE_2, SPACE_1 + 2.0);
        style.spacing.button_padding = egui::vec2(SPACE_2 + 2.0, SPACE_1 + 1.0);
        style.spacing.window_margin = egui::Margin::same(SPACE_3 as i8);
        style.spacing.indent = SPACE_4;

        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::new(FONT_SIZE_TITLE - 2.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::new(FONT_SIZE_BODY - 0.5, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::new(FONT_SIZE_BODY - 1.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::new(FONT_SIZE_SMALL - 0.5, egui::FontFamily::Proportional),
        );

        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = CANVAS;
        visuals.window_fill = SURFACE;
        visuals.faint_bg_color = SURFACE_ALT;
        visuals.extreme_bg_color = SURFACE;
        visuals.code_bg_color = SURFACE_ALT;
        visuals.override_text_color = Some(FOREGROUND);
        visuals.selection.bg_fill = ACCENT;
        // Item 211: 2px primary focus stroke keeps keyboard/AccessKit focus clearly visible.
        visuals.selection.stroke = egui::Stroke::new(2.0_f32, PRIMARY);
        visuals.window_corner_radius = egui::CornerRadius::same(RADIUS);
        visuals.menu_corner_radius = egui::CornerRadius::same(RADIUS);
        visuals.window_shadow = egui::epaint::Shadow::NONE;
        visuals.popup_shadow = egui::epaint::Shadow::NONE;
        visuals.window_stroke = egui::Stroke::new(1.0_f32, BORDER);

        visuals.widgets.noninteractive.bg_fill = SURFACE;
        visuals.widgets.noninteractive.weak_bg_fill = SURFACE_ALT;
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, FOREGROUND);
        visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(RADIUS);

        visuals.widgets.inactive.bg_fill = SURFACE;
        visuals.widgets.inactive.weak_bg_fill = SURFACE;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, FOREGROUND);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(RADIUS);

        visuals.widgets.hovered.bg_fill = SURFACE_ALT;
        visuals.widgets.hovered.weak_bg_fill = SURFACE_ALT;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, PRIMARY);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, FOREGROUND);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(RADIUS);

        visuals.widgets.active.bg_fill = ACCENT;
        visuals.widgets.active.weak_bg_fill = ACCENT;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(2.0_f32, PRIMARY);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.5_f32, FOREGROUND);
        visuals.widgets.active.corner_radius = egui::CornerRadius::same(RADIUS);

        style.visuals = visuals;
        style
    }

    pub fn apply(ctx: &egui::Context) {
        let style = build_style(&ctx.style());
        ctx.set_theme(egui::ThemePreference::Light);
        ctx.set_style_of(egui::Theme::Light, style.clone());
        ctx.set_style_of(egui::Theme::Dark, style);
    }

    pub fn card_frame(selected: bool) -> egui::Frame {
        egui::Frame::NONE
            .fill(if selected { ACCENT } else { SURFACE })
            .stroke(egui::Stroke::new(
                if selected { 1.5_f32 } else { 1.0_f32 },
                if selected { PRIMARY } else { BORDER },
            ))
            .corner_radius(egui::CornerRadius::same(RADIUS))
            .inner_margin(egui::Margin::same(SPACE_2 as i8))
    }

    pub fn badge(ui: &mut egui::Ui, tone: Tone, text: &str) {
        let (bg, fg, border) = match tone {
            Tone::Neutral => (SURFACE_ALT, MUTED_FOREGROUND, BORDER),
            Tone::Accent => (ACCENT, FOREGROUND, PRIMARY),
            Tone::Success => (SUCCESS_BG, SUCCESS_FG, SUCCESS_FG),
            Tone::Warning => (WARNING_BG, WARNING_FG, WARNING_FG),
            Tone::Danger => (DANGER_BG, DANGER_FG, DANGER_FG),
        };
        egui::Frame::NONE
            .fill(bg)
            .stroke(egui::Stroke::new(1.0_f32, border))
            .corner_radius(egui::CornerRadius::same(RADIUS))
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                let wrap_mode = if text.chars().count() > 20 {
                    egui::TextWrapMode::Wrap
                } else {
                    egui::TextWrapMode::Extend
                };
                ui.add(
                    egui::Label::new(egui::RichText::new(text).size(11.5).color(fg))
                        .wrap_mode(wrap_mode),
                );
            });
    }

    pub fn primary_button(label: &str) -> egui::Button<'_> {
        egui::Button::new(egui::RichText::new(label).color(SURFACE))
            .fill(PRIMARY)
            .stroke(egui::Stroke::new(1.0_f32, PRIMARY))
            .corner_radius(egui::CornerRadius::same(RADIUS))
    }
}

fn workspace(config: &Value) -> Option<&str> {
    let value = config.get("workspace")?.as_str()?;
    let mut parts = value.split('/');
    let valid = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if parts.next().is_some_and(valid) && parts.next().is_some_and(valid) && parts.next().is_none() {
        Some(value)
    } else {
        None
    }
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

fn is_safe_booth_item_url(url: &str) -> bool {
    url.strip_prefix("https://booth.pm/")
        .is_some_and(|rest| !rest.is_empty() && !rest.contains(char::is_whitespace))
}

fn is_safe_https_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty() && rest.contains('.') && !rest.contains(char::is_whitespace))
}

fn update_profile_pair(existing: &str, is_source: bool, new_id: &str, profiles: &[Value]) -> String {
    let existing = existing.trim();
    let (source, target) = existing.split_once("->").map_or_else(
        || {
            // Legacy single IDs follow the same direction rule as the CLI resolver.
            let direction = profiles.iter()
                .find(|p| p["profile_id"].as_str().map(str::trim) == Some(existing))
                .map(|p| (p["reverse"].as_bool() == Some(true), p["forward"].as_bool() == Some(true)));
            match direction {
                Some((true, false)) => (existing, ""),
                Some((false, true)) => ("", existing),
                _ => (existing, existing),
            }
        },
        |(source, target)| (source.trim(), target.trim()),
    );
    if is_source {
        format!("{new_id}->{target}")
    } else {
        format!("{source}->{new_id}")
    }
}

fn is_safe_booth_image_url(url: &str) -> bool {
    url.starts_with("https://booth.pximg.net/") && !url.contains(char::is_whitespace)
}

fn resolve_mochifitter_avatar_name<'a>(
    avatar_product_id: &'a str,
    products: &'a [Product],
    profiles: &'a [Value],
) -> &'a str {
    products
        .iter()
        .find(|a| a.product_id.as_deref() == Some(avatar_product_id))
        .map(|a| a.name.as_str())
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            profiles.iter().find_map(|p| {
                if p["avatar_product_id"].as_str() == Some(avatar_product_id) {
                    p["avatar_name"]
                        .as_str()
                        .filter(|name| !name.trim().is_empty())
                } else {
                    None
                }
            })
        })
        .unwrap_or(avatar_product_id)
}

fn format_mochifitter_profile_row_label(p: &Value) -> String {
    let profile_id = p["profile_id"].as_str().unwrap_or("").trim();
    let avatar_name = p["avatar_name"].as_str().unwrap_or("").trim();
    let price = if p["free"].as_bool() == Some(true) {
        "無料"
    } else {
        "有料/要確認"
    };
    let origin = if p["official"].as_bool() == Some(true) {
        "公式"
    } else {
        "非公式"
    };
    let dl_status = if p["installed_locally"].as_bool() == Some(true) {
        "Unity導入済み"
    } else if p["product_saved"].as_bool() == Some(true) {
        "BOOTH保存済み"
    } else {
        "未導入"
    };
    let prefix = if profile_id.is_empty() {
        avatar_name.to_owned()
    } else if avatar_name.is_empty() {
        format!("#{profile_id}")
    } else {
        format!("#{profile_id} {avatar_name}")
    };
    format!("{prefix} / {price} / {origin} / {dl_status}")
}

fn dedup_preserve_order(urls: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for url in urls {
        if seen.insert(url.clone()) {
            out.push(url);
        }
    }
    out
}

fn is_missing_free_mochifitter_target(target: &Value) -> bool {
    target["missing_local"].as_bool() == Some(true) && target["free"].as_bool() == Some(true)
}

fn is_priority_mochifitter_target(target: &Value) -> bool {
    target["owned_avatar"].as_bool() == Some(true)
        || target["convertible_item_count"].as_i64().unwrap_or(0) > 0
}

fn safe_mochifitter_target_url(target: &Value, allow_external: bool) -> Option<String> {
    let url = target["download_url"].as_str()?;
    match target["url_kind"].as_str() {
        Some("booth") if is_safe_booth_item_url(url) => Some(url.to_owned()),
        Some("external") if allow_external && is_safe_https_url(url) => Some(url.to_owned()),
        _ => None,
    }
}

fn mochifitter_missing_free_booth_urls(targets: &[Value]) -> Vec<String> {
    dedup_preserve_order(
        targets
            .iter()
            .filter(|t| is_missing_free_mochifitter_target(t))
            .filter_map(|t| safe_mochifitter_target_url(t, false)),
    )
}

fn mochifitter_priority_missing_free_urls(targets: &[Value]) -> Vec<String> {
    dedup_preserve_order(
        targets
            .iter()
            .filter(|t| is_missing_free_mochifitter_target(t) && is_priority_mochifitter_target(t))
            .filter_map(|t| safe_mochifitter_target_url(t, true)),
    )
}

fn mochifitter_priority_missing_free_booth_urls(targets: &[Value]) -> Vec<String> {
    dedup_preserve_order(
        targets
            .iter()
            .filter(|t| is_missing_free_mochifitter_target(t) && is_priority_mochifitter_target(t))
            .filter_map(|t| safe_mochifitter_target_url(t, false)),
    )
}

fn mochifitter_owned_missing_free_booth_urls(targets: &[Value]) -> Vec<String> {
    dedup_preserve_order(
        targets
            .iter()
            .filter(|t| {
                is_missing_free_mochifitter_target(t)
                    && t["owned_avatar"].as_bool() == Some(true)
            })
            .filter_map(|t| safe_mochifitter_target_url(t, false)),
    )
}

// Read registration only. Obsidian owns its registry and the initial registration UI.
fn obsidian_vault_id(target: &Path) -> Option<String> {
    #[cfg(target_os = "windows")]
    let registry = PathBuf::from(std::env::var_os("APPDATA")?).join("obsidian").join("obsidian.json");
    #[cfg(target_os = "macos")]
    let registry = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/obsidian/obsidian.json");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let registry = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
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
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$ErrorActionPreference = 'Stop'; Start-Process -FilePath $env:KAIHEN_OBSIDIAN_URI",
        ])
        .env("KAIHEN_OBSIDIAN_URI", &uri)
        .status();
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg(&uri).status();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let status = Command::new("xdg-open").arg(&uri).status();
    let status = status.map_err(|e| format!("Obsidianを起動できません: {e}"))?;
    if !status.success() {
        return Err(format!(
            "Obsidianの起動に失敗しました ({status})。インストール後に一度Obsidianを起動してください。"
        ));
    }
    Ok(id.is_some())
}

#[derive(Clone, Deserialize)]
struct PreviousPrefab {
    guid: String,
    source: String,
    sha256: String,
}

#[derive(Clone)]
struct SelectedPrefab {
    guid: String,
    package: Option<Value>,
}

impl SelectedPrefab {
    fn matches_archive(&self, archive: &PackageCandidate) -> bool {
        self.package.as_ref().is_some_and(|package| {
            package["source"].as_str() == Some(archive.source.as_str())
                && package["sha256"].as_str() == Some(archive.sha256.as_str())
        })
    }
}

impl From<&PreviousPrefab> for SelectedPrefab {
    fn from(prefab: &PreviousPrefab) -> Self {
        Self {
            guid: prefab.guid.clone(),
            package: Some(json!({"source": prefab.source, "sha256": prefab.sha256})),
        }
    }
}

#[derive(Clone, Deserialize)]
struct Product {
    product_key: String,
    name: String,
    product_id: Option<String>,
    product_type: Option<String>,
    selection_role: Option<String>,
    #[serde(default)]
    selection_action: String,
    #[serde(default)]
    can_select_avatar: bool,
    #[serde(default)]
    can_add_item: bool,
    #[serde(default)]
    can_remove_item: bool,
    #[serde(default)]
    selection_block_reason: Option<String>,
    #[serde(default)]
    selection_status: String,
    #[serde(default)]
    card_subtitle: String,
    #[serde(default)]
    listed_outfit_count: u64,
    image_uri: Option<String>,
    #[serde(default)]
    packages: Vec<PackageCandidate>,
    #[serde(default)]
    previous_avatar: Option<PreviousPrefab>,
    #[serde(default)]
    last_avatar: Option<PreviousPrefab>,
    #[serde(default)]
    previous_item: Option<PreviousPrefab>,
    #[serde(default)]
    single_prefab: Option<PreviousPrefab>,
    #[serde(default)]
    default_avatar_prefab: Option<PreviousPrefab>,
    #[serde(default)]
    default_item_prefab: Option<PreviousPrefab>,
    #[serde(default)]
    triggers_base_clothing_strip: Option<bool>,
    #[serde(default)]
    strip_trigger_prefab_guids: Vec<String>,
    #[serde(default)]
    known_combinations: Option<Vec<Value>>,
    #[serde(default)]
    listed_avatar_product_ids: Vec<String>,
    #[serde(default)]
    added_at_ns: i64,
}

impl Product {
    fn role(&self) -> &str {
        self.selection_role.as_deref().unwrap_or("unknown")
    }
    fn can_avatar(&self) -> bool {
        self.can_select_avatar
    }
    fn can_item(&self) -> bool {
        self.can_add_item
    }
    fn can_remove_item(&self) -> bool {
        self.can_remove_item
    }
    fn in_filter(&self, filter: &str) -> bool {
        match filter {
            "candidates" => self.can_select_avatar || self.can_add_item,
            "wait" => self.selection_action != "none" && !self.can_select_avatar && !self.can_add_item,
            "avatar" | "clothing" | "hair" | "accessory" | "item" => {
                self.role() == filter && (self.can_select_avatar || self.can_add_item)
            }
            _ => self.role() == filter,
        }
    }
    fn subtitle(&self) -> &str {
        if !self.card_subtitle.is_empty() {
            &self.card_subtitle
        } else {
            self.product_type.as_deref().unwrap_or("未分類")
        }
    }
}

#[allow(dead_code)]
fn default_listed_only(compatibility_available: bool, avatar: Option<&Product>) -> bool {
    compatibility_available && avatar.is_some_and(|product| product.listed_outfit_count > 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum SortOrder {
    #[default]
    NameAsc,
    NameDesc,
    RecentlyAdded,
    OldestAdded,
}

impl SortOrder {
    const ALL: [Self; 4] = [Self::NameAsc, Self::NameDesc, Self::RecentlyAdded, Self::OldestAdded];
    fn label(self) -> &'static str {
        match self {
            Self::NameAsc => "名前順",
            Self::NameDesc => "名前逆順",
            Self::RecentlyAdded => "追加が新しい順",
            Self::OldestAdded => "追加が古い順",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum CompatibilityFilter {
    #[default]
    Compatible,
    Normal,
    Conversion,
    Unconfirmed,
    All,
}

impl CompatibilityFilter {
    fn label(self) -> &'static str {
        match self {
            Self::Compatible => "対応あり",
            Self::Normal => "通常対応",
            Self::Conversion => "変換対応",
            Self::Unconfirmed => "未確認",
            Self::All => "すべて",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AvatarRelation {
    Normal,
    Conversion,
    Unconfirmed,
}

impl AvatarRelation {
    fn label(self) -> &'static str {
        match self {
            Self::Normal => "通常対応",
            Self::Conversion => "変換対応",
            Self::Unconfirmed => "対応未確認",
        }
    }
}

fn display_name_sort_key(name: &str) -> String {
    // Item 203: use the same UUID-scrubbed deterministic display-name normalization
    // before comparing names, then break ties by product_key.
    kaihen_runtime::naming::sanitize_segment(name, "item").to_lowercase()
}

fn avatar_relation_for_product(
    product: &Product,
    avatar_key: Option<&str>,
    avatar_product_id: Option<&str>,
    combinations: &[Value],
) -> AvatarRelation {
    if let Some(av_key) = avatar_key {
        let mut has_conversion = false;
        for row in combinations {
            if row["avatar_product_key"].as_str() != Some(av_key)
                || row["item_product_key"].as_str() != Some(product.product_key.as_str())
            {
                continue;
            }
            match row["compatibility_tier"].as_str() {
                Some("confirmed" | "listed") => return AvatarRelation::Normal,
                Some("convertible") => has_conversion = true,
                _ => {}
            }
        }
        if has_conversion {
            return AvatarRelation::Conversion;
        }
    }
    if avatar_product_id.is_some_and(|id| {
        product
            .listed_avatar_product_ids
            .iter()
            .any(|listed| listed == id)
    }) {
        return AvatarRelation::Normal;
    }
    AvatarRelation::Unconfirmed
}

fn avatar_relation_counts(
    products: &[Product],
    combinations: &[Value],
    avatar_key: Option<&str>,
    avatar_product_id: Option<&str>,
) -> [usize; 3] {
    let mut counts = [0usize; 3];
    for product in products.iter().filter(|p| p.can_item()) {
        let relation = avatar_relation_for_product(
            product,
            avatar_key,
            avatar_product_id,
            combinations,
        );
        match relation {
            AvatarRelation::Normal => counts[0] += 1,
            AvatarRelation::Conversion => counts[1] += 1,
            AvatarRelation::Unconfirmed => counts[2] += 1,
        }
    }
    counts
}

fn empty_closet_cause(
    products: &[Product],
    busy_or_loading: bool,
    paths_empty: bool,
    ready: bool,
    search: &str,
    selected_avatar: bool,
    compat_filter: CompatibilityFilter,
    product_filter: &str,
) -> Option<(&'static str, Option<&'static str>)> {
    if busy_or_loading {
        return Some(("クローゼットを読み込み中です。", None));
    }
    if paths_empty {
        return Some(("上部の「環境・詳細」からBOOTHの保存先を指定すると自動で読み込みます。", None));
    }
    if !ready {
        return Some(("商品一覧を更新できていません。上部の「再同期」をお試しください。", None));
    }
    if products.is_empty() {
        return Some(("商品がありません。", None));
    }
    if !search.trim().is_empty() {
        return Some(("検索条件に一致する商品がありません。", Some("検索をクリア")));
    }
    if selected_avatar && compat_filter != CompatibilityFilter::All {
        let message = match compat_filter {
            CompatibilityFilter::Compatible => "選択したアバターに通常対応・変換対応の衣装がありません。",
            CompatibilityFilter::Normal => "選択したアバターに通常対応の衣装がありません。",
            CompatibilityFilter::Conversion => "選択したアバターに変換対応の衣装がありません。",
            CompatibilityFilter::Unconfirmed => "選択したアバターに未確認の衣装がありません。",
            CompatibilityFilter::All => unreachable!(),
        };
        return Some((message, Some("対応フィルターを解除")));
    }
    if product_filter != "candidates" {
        if product_filter == "wait" {
            return Some((
                "準備中の商品はありません。",
                Some("分類をすべてに戻す"),
            ));
        }
        return Some((
            "この分類に選べる商品がありません。",
            Some("分類をすべてに戻す"),
        ));
    }
    Some(("この分類に選べる商品がありません。", Some("分類をすべてに戻す")))
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct PrefabRendererNode {
    path: String,
    name: String,
    renderer_type: String,
    active: bool,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct PrefabCandidate {
    guid: String,
    path: String,
    preview_png: Option<bool>,
    role_hint: Option<String>,
    has_mesh_hint: bool,
    has_ma_or_vf_hint: bool,
    inspected: bool,
    prefab_asset_type: Option<String>,
    has_avatar_descriptor: bool,
    has_pipeline_manager: bool,
    has_animator: bool,
    is_humanoid: bool,
    has_skinned_mesh: bool,
    has_mesh_renderer: bool,
    has_modular_avatar: bool,
    has_vrcfury: bool,
    missing_scripts: i64,
    prefab_role: Option<String>,
    preview_source: Option<String>,
    preview_reason: Option<String>,
    source_prefab_chain: Vec<String>,
    nested_prefabs: Vec<String>,
    blendshapes: Vec<String>,
    materials: Vec<String>,
    attachable_paths: Vec<String>,
    renderer_nodes: Vec<PrefabRendererNode>,
    #[serde(default)]
    is_mod_base_variant: bool,
}

#[derive(Clone, Deserialize)]
struct PackageCandidate {
    source: String,
    sha256: String,
    #[serde(default)]
    prefabs: Vec<PrefabCandidate>,
    inspection_error: Option<String>,
}

#[derive(Clone, Deserialize)]
struct FreeBoothCandidate {
    #[allow(dead_code)]
    product_id: String,
    title: String,
    #[serde(default)]
    #[allow(dead_code)]
    selection_role: String,
    #[serde(default)]
    discovery_class: String,
    #[serde(default)]
    like_count: u64,
    #[serde(default)]
    quest_compatible: bool,
    #[serde(default)]
    compatible_avatars: Vec<String>,
    #[serde(default)]
    author: String,
    #[serde(default)]
    thumbnail_url: String,
    booth_url: String,
    #[serde(default)]
    matched_avatar_keys: Vec<String>,
    #[serde(default)]
    matched_avatar_names: Vec<String>,
    #[serde(default)]
    matched_count: u64,
}

#[derive(Default, Deserialize)]
struct Catalog {
    products: Vec<Product>,
    #[serde(default)]
    overview: Vec<Value>,
    #[serde(default)]
    uploads: Vec<Value>,
    #[serde(default)]
    issues: Vec<Value>,
    #[serde(default)]
    requests: Vec<Value>,
    #[serde(default)]
    public_knowledge: Vec<Value>,
    #[serde(default)]
    knowledge_error: Option<String>,
    #[serde(default)]
    dictionary_error: Option<String>,
    #[serde(default)]
    compatibility_error: Option<String>,
    #[serde(default)]
    profile_error: Option<String>,
    #[serde(default)]
    free_catalog_error: Option<String>,
    #[serde(default)]
    free_booth_candidates: Vec<FreeBoothCandidate>,
    #[serde(default)]
    mochifitter_profiles: Vec<Value>,
    #[serde(default)]
    mochifitter_free_targets: Vec<Value>,
    #[serde(default)]
    mod_bases: Vec<Value>,
    #[serde(default)]
    combination_rules: Vec<Value>,
    #[serde(default)]
    outfit_suggestion_cards: Vec<Value>,
    #[serde(default)]
    combinations: Vec<Value>,
    #[serde(default)]
    update_targets: Vec<Value>,
    #[serde(default)]
    platform_support: HashMap<String, bool>,
    #[serde(default)]
    proposals: Vec<Value>,
    #[serde(default)]
    duckdb_path: Option<PathBuf>,
    #[serde(default)]
    vault_path: Option<PathBuf>,
}

#[derive(Clone, Default, Deserialize)]
struct DownloadQueue {
    #[serde(default)]
    unfetched_registered: Vec<DownloadQueueRegisteredItem>,
    #[serde(default)]
    reserved_downloads: Vec<ReservedDownloadItem>,
    #[serde(default)]
    summary: DownloadQueueSummary,
}

#[derive(Clone, Default, Deserialize)]
struct DownloadQueueRegisteredItem {
    #[serde(default)]
    product_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    booth_url: String,
}

#[derive(Clone, Default, Deserialize)]
struct ReservedDownloadItem {
    #[serde(default)]
    product_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    booth_url: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    next_action: String,
    #[serde(default)]
    reserved_at_utc: String,
}

#[derive(Clone, Default, Deserialize)]
struct DownloadQueueSummary {
    #[serde(default)]
    unfetched_registered_3d: usize,
    #[serde(default)]
    reserved_downloads_total: usize,
    #[serde(default)]
    reserved_downloads_waiting: usize,
    #[serde(default)]
    reserved_downloads_needs_repair: usize,
    #[serde(default)]
    reserved_downloads_downloaded: usize,
}

#[derive(Clone)]
struct DownloadReserveFeedback {
    ok: bool,
    message: String,
    next_action: String,
}

const RESERVED_DOWNLOAD_WAITING_REASON: &str = "BOOTH保存先にまだダウンロードされていません。";
const RESERVED_DOWNLOAD_WAITING_NEXT: &str =
    "公式BOOTH Library Managerで商品をダウンロードし、BOOTH保存先へ保存したあと「再同期」を押してください。";
const RESERVED_DOWNLOAD_REPAIR_REASON: &str = "フォルダはありますが .unitypackage が見つかりません。";
const RESERVED_DOWNLOAD_REPAIR_NEXT: &str =
    "公式BOOTH Library Managerで再ダウンロードするか、.unitypackage を配置して「再同期」を押してください。";
const RESERVED_DOWNLOAD_DONE_REASON: &str = "BOOTH保存先にダウンロード済みです。";
const RESERVED_DOWNLOAD_DONE_NEXT: &str = "「再同期」を押すと衣装として一覧へ反映されます。";
const BOOTH_URL_INVALID_REASON: &str =
    "BOOTHの商品URLではありません。https://booth.pm/ja/items/<数字> の形式で入力してください。";
const BOOTH_URL_INVALID_NEXT: &str = "ブラウザのBOOTH商品ページのURLをコピーして入力し直してください。";

fn parse_booth_item_url(raw: &str) -> Result<(String, String), String> {
    let cleaned = raw.trim();
    let rest = cleaned
        .strip_prefix("https://booth.pm/ja/items/")
        .or_else(|| cleaned.strip_prefix("https://booth.pm/en/items/"))
        .ok_or_else(|| BOOTH_URL_INVALID_REASON.to_owned())?;
    let digits = rest.strip_suffix('/').unwrap_or(rest);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BOOTH_URL_INVALID_REASON.to_owned());
    }
    Ok((digits.to_owned(), format!("https://booth.pm/ja/items/{digits}")))
}

fn reserved_download_progress(state: &str) -> (&'static str, &'static str, &'static str) {
    match state {
        "downloaded" => (
            "downloaded",
            RESERVED_DOWNLOAD_DONE_REASON,
            RESERVED_DOWNLOAD_DONE_NEXT,
        ),
        "needs_repair" => (
            "needs_repair",
            RESERVED_DOWNLOAD_REPAIR_REASON,
            RESERVED_DOWNLOAD_REPAIR_NEXT,
        ),
        _ => (
            "waiting_for_download",
            RESERVED_DOWNLOAD_WAITING_REASON,
            RESERVED_DOWNLOAD_WAITING_NEXT,
        ),
    }
}

/// Reserve a download in the existing download-queue.json ledger. Local file I/O only:
/// never opens a browser, performs network access, or starts a subprocess.
fn reserve_download_in_queue(
    queue_path: &Path,
    raw_url: &str,
    title: Option<&str>,
    local_state: &str,
) -> Result<ReservedDownloadItem, String> {
    let (product_id, canonical) = parse_booth_item_url(raw_url)?;
    let mut queue = fs::read(queue_path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({"schema_version": 1}));
    let mut reserved: Vec<Value> = queue
        .get("reserved_downloads")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let previous_title = reserved
        .iter()
        .find(|row| row["product_id"].as_str() == Some(product_id.as_str()))
        .and_then(|row| row["title"].as_str())
        .map(str::to_owned);
    let cleaned_title = title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or(previous_title)
        .unwrap_or_else(|| format!("BOOTH商品 {product_id}"));
    let (state, reason, next_action) = reserved_download_progress(local_state);
    let now = format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    reserved.retain(|row| row["product_id"].as_str() != Some(product_id.as_str()));
    reserved.push(json!({
        "product_id": product_id,
        "title": cleaned_title,
        "booth_url": canonical,
        "reserved_at_utc": now,
        "state": state,
        "reason": reason,
        "next_action": next_action,
    }));
    reserved.sort_by_key(|row| {
        row["product_id"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(u64::MAX)
    });
    queue["reserved_downloads"] = Value::Array(reserved.clone());
    if let Some(summary) = queue.get_mut("summary").and_then(Value::as_object_mut) {
        summary.insert("reserved_downloads_total".into(), json!(reserved.len()));
        summary.insert(
            "reserved_downloads_waiting".into(),
            json!(reserved
                .iter()
                .filter(|r| r["state"].as_str() == Some("waiting_for_download"))
                .count()),
        );
        summary.insert(
            "reserved_downloads_needs_repair".into(),
            json!(reserved
                .iter()
                .filter(|r| r["state"].as_str() == Some("needs_repair"))
                .count()),
        );
        summary.insert(
            "reserved_downloads_downloaded".into(),
            json!(reserved
                .iter()
                .filter(|r| r["state"].as_str() == Some("downloaded"))
                .count()),
        );
    }
    atomic_json(queue_path, &queue, true)?;
    Ok(ReservedDownloadItem {
        product_id,
        title: cleaned_title,
        booth_url: canonical,
        state: state.to_owned(),
        reason: reason.to_owned(),
        next_action: next_action.to_owned(),
        reserved_at_utc: now,
    })
}

fn local_download_state(product_id: &str, queue: Option<&DownloadQueue>, products: &[Product]) -> &'static str {
    if let Some(item) = queue.and_then(|q| {
        q.unfetched_registered
            .iter()
            .find(|item| item.product_id == product_id)
    }) {
        if item.reason == "no_unitypackage" {
            return "needs_repair";
        }
        if item.reason == "not_in_booth_dir" {
            return "waiting_for_download";
        }
    }
    if products.iter().any(|p| {
        p.product_id.as_deref() == Some(product_id) && (!p.packages.is_empty() || p.can_add_item)
    }) {
        return "downloaded";
    }
    "waiting_for_download"
}

fn load_download_queue(project_root: &Path) -> Option<DownloadQueue> {
    let path = project_root.join("Library/KaihenFactory/download-queue.json");
    let raw = fs::read(path).ok()?;
    serde_json::from_slice(&raw).ok()
}

fn unfetched_registered_booth_urls(queue: &DownloadQueue) -> Vec<String> {
    queue
        .unfetched_registered
        .iter()
        .filter_map(|item| {
            let url = item.booth_url.trim();
            is_safe_booth_item_url(url).then(|| url.to_owned())
        })
        .collect()
}

struct ProductSearchEntry {
    name_low: String,
    key_low: String,
    id_low: String,
    type_low: String,
}

impl ProductSearchEntry {
    fn from_product(p: &Product) -> Self {
        Self {
            name_low: p.name.to_lowercase(),
            key_low: p.product_key.to_lowercase(),
            id_low: p.product_id.as_deref().unwrap_or_default().to_lowercase(),
            type_low: p.product_type.as_deref().unwrap_or_default().to_lowercase(),
        }
    }

    fn matches(&self, term: &str) -> bool {
        term.is_empty()
            || self.name_low.contains(term)
            || self.key_low.contains(term)
            || self.id_low.contains(term)
            || self.type_low.contains(term)
    }
}

#[derive(Default, PartialEq, Eq)]
struct FilterCacheKey {
    filter: &'static str,
    compat_filter: CompatibilityFilter,
    sort_order: SortOrder,
    search: String,
    selected_avatar_id: Option<String>,
    avatar_key: Option<String>,
    catalog_gen: u64,
}

#[derive(Default)]
struct CachedFlags {
    vault_ready: bool,
    duckdb_ready: bool,
    last_error_exists: bool,
    active_attempt_exists: bool,
    unity_editor_missing: bool,
    upload_counts: [usize; 4], // [pending, attention, cau_registered, confirmed]
    tryon_rendered_count: usize,
    needs_attention: bool,
    open_actionable_issue_count: usize,
    role_counts: [usize; 10],
}

#[derive(Clone, Default)]
struct SetupDiagnostics {
    unity_editor_found: bool,
    unity_hub_found: bool,
    unity_license_active: bool,
    windows_support: bool,
    quest_support: bool,
    ios_support: bool,
    vrc_get_available: bool,
    booth_manager_found: bool,
    booth_candidates: Vec<PathBuf>,
    workspace_initialized: bool,
    vpm_ok: Option<bool>,
    cau_playmode_ok: Option<bool>,
    mochifitter_installed: bool,
    mochifitter_downloaded: bool,
    unipeek_available: bool,
}

fn collect_local_setup_diagnostics(
    root: &Path,
    paths: &[String; 2],
    config: &Value,
    scan_booth_candidates: bool,
) -> SetupDiagnostics {
    let mut diag = SetupDiagnostics::default();
    let editor_path = kaihen_runtime::setup::find_unity_executable(
        root,
        kaihen_runtime::setup::DEFAULT_UNITY_VERSION,
    );
    if let Some(ed) = editor_path {
        diag.unity_editor_found = true;
        let ps = kaihen_runtime::setup::check_platform_support(&ed);
        diag.windows_support = ps["windows"].as_bool() == Some(true);
        diag.quest_support = ps["quest"].as_bool() == Some(true);
        diag.ios_support = ps["ios"].as_bool() == Some(true);
    }
    diag.unity_hub_found = kaihen_runtime::setup::find_unity_hub_executable().is_some();
    diag.unity_license_active = kaihen_runtime::setup::unity_license_likely_active();
    diag.vrc_get_available = kaihen_runtime::setup::find_vrc_get_executable().is_some();
    diag.booth_manager_found = kaihen_runtime::setup::find_booth_library_manager_executable().is_some();
    diag.unipeek_available = kaihen_runtime::setup::find_unipeek_bin().is_some();
    if scan_booth_candidates {
        diag.booth_candidates = kaihen_runtime::setup::detect_booth_folder_candidates();
    }
    if !paths[1].trim().is_empty() {
        let mut unity = PathBuf::from(&paths[1]);
        for part in workspace(config).unwrap_or(DEFAULT_WORKSPACE).split('/') {
            unity.push(part);
        }
        diag.workspace_initialized = unity.join("ProjectSettings/ProjectVersion.txt").is_file();
        if diag.workspace_initialized {
            if let Ok(pm) = kaihen_runtime::setup::inspect_cau_playmode_settings(&unity) {
                diag.cau_playmode_ok = pm["reload_domain_disabled"].as_bool();
            }
            if let Ok((expected, _)) = kaihen_runtime::setup::vpm_package_specs(root) {
                let mf_path = unity.join("Packages/vpm-manifest.json");
                let manifest = kaihen_runtime::fs_guard::read_json(&mf_path).unwrap_or_else(|_| json!({}));
                if let Ok(missing) = kaihen_runtime::setup::vpm_missing(&unity, &expected, &manifest) {
                    diag.vpm_ok = Some(missing.is_empty());
                }
            }
            let ors_ed = unity.join("Assets/OutfitRetargetingSystem/Editor");
            diag.mochifitter_installed = ors_ed.join("OutfitRetargetingSystem.dll").is_file()
                && ors_ed.join("Template.omochi").is_file();
            diag.mochifitter_downloaded = kaihen_runtime::setup::mochifitter_package_downloaded(
                root,
                Some(&unity.join("Library/KaihenFactory")),
            );
        }
    }
    if !diag.mochifitter_downloaded {
        diag.mochifitter_downloaded =
            kaihen_runtime::setup::mochifitter_package_downloaded(root, None);
    }
    diag
}

fn update_setup_diagnostics_from_output(diag: &mut SetupDiagnostics, output: &str) {
    let json_slice = output
        .find('{')
        .and_then(|start| output.rfind('}').filter(|&end| end >= start).map(|end| &output[start..=end]));
    let Some(raw) = json_slice else { return };
    let Ok(v) = serde_json::from_str::<Value>(raw) else { return };
    diag.unity_editor_found = v["unity_editor"].as_str().is_some();
    if let Some(ps) = v["platform_support"].as_object() {
        diag.windows_support = ps.get("windows").and_then(Value::as_bool) == Some(true);
        diag.quest_support = ps.get("quest").and_then(Value::as_bool) == Some(true);
        diag.ios_support = ps.get("ios").and_then(Value::as_bool) == Some(true);
    }
    if let Some(val) = v["vrc_get_available"].as_bool() {
        diag.vrc_get_available = val;
    }
    if let Some(val) = v["unity_hub_available"].as_bool() {
        diag.unity_hub_found = val;
    }
    if let Some(val) = v["unity_license_likely_active"].as_bool() {
        diag.unity_license_active = val;
    }
    if let Some(val) = v["booth_manager_available"].as_bool() {
        diag.booth_manager_found = val;
    }
    diag.workspace_initialized = v["workspace_initialized"].as_bool() != Some(false);
    diag.vpm_ok = v["vpm_ok"].as_bool();
    if let Some(pm) = v.get("cau_playmode_settings").and_then(Value::as_object) {
        diag.cau_playmode_ok = pm.get("reload_domain_disabled").and_then(Value::as_bool);
    }
    diag.mochifitter_installed = v["mochifitter_core_installed"].as_bool() == Some(true);
    if let Some(val) = v["mochifitter_core_downloaded"].as_bool() {
        diag.mochifitter_downloaded = val;
    }
    if let Some(up) = v.get("unipeek").and_then(Value::as_object) {
        diag.unipeek_available = up.get("available").and_then(Value::as_bool) == Some(true);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SetupChecklist {
    config_error: bool,
    paths_ready: bool,
    unity_editor_found: bool,
    unity_license_active: bool,
    vrc_get_available: bool,
    mochifitter_installed: bool,
    mochifitter_downloaded: bool,
    products_empty: bool,
    tryon_empty: bool,
    ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SetupPrimaryAction {
    None,
    ChooseBoothPath,
    OpenEnvDrawer,
    OpenUnityHub,
    InstallVrcGet,
}

impl SetupChecklist {
    fn evaluate(
        paths: &[String; 2],
        diag: &SetupDiagnostics,
        product_count: usize,
        tryon_count: usize,
        ready: bool,
        config_error: bool,
    ) -> Self {
        Self {
            config_error,
            paths_ready: paths.iter().all(|p| !p.trim().is_empty()),
            unity_editor_found: diag.unity_editor_found,
            unity_license_active: diag.unity_license_active,
            vrc_get_available: diag.vrc_get_available,
            mochifitter_installed: diag.mochifitter_installed,
            mochifitter_downloaded: diag.mochifitter_downloaded,
            products_empty: product_count == 0,
            tryon_empty: tryon_count == 0,
            ready,
        }
    }

    fn initial_setup_incomplete(&self) -> bool {
        self.config_error
            || !self.paths_ready
            || !self.unity_editor_found
            || !self.unity_license_active
            || !self.vrc_get_available
    }

    fn show_guide_block(&self) -> bool {
        self.initial_setup_incomplete() || (self.ready && self.tryon_empty)
    }

    fn needs_purchase_storage_guidance(&self) -> bool {
        self.products_empty && self.paths_ready
    }

    fn primary_action(&self, paths: &[String; 2]) -> SetupPrimaryAction {
        if self.config_error {
            return SetupPrimaryAction::OpenEnvDrawer;
        }
        if !self.paths_ready {
            return if paths[0].trim().is_empty() {
                SetupPrimaryAction::ChooseBoothPath
            } else {
                SetupPrimaryAction::OpenEnvDrawer
            };
        }
        if !self.unity_editor_found || !self.unity_license_active {
            return SetupPrimaryAction::OpenUnityHub;
        }
        if !self.vrc_get_available {
            return SetupPrimaryAction::InstallVrcGet;
        }
        SetupPrimaryAction::None
    }

    fn mochifitter_label(&self) -> &'static str {
        if self.mochifitter_installed {
            "✓ MochiFitter本体 導入済み"
        } else if self.mochifitter_downloaded {
            "✓ MochiFitter ダウンロード済み（BLM内・Unityプロジェクトへ未導入）"
        } else {
            "MochiFitter本体 未導入（変換衣装を使う場合に必要）"
        }
    }
}

fn parse_progress_step(raw: &str) -> Option<(u8, u8, String)> {
    let trimmed = raw.trim();
    let after_open = trimmed.strip_prefix('(')?;
    let (frac, rest) = after_open.split_once(')')?;
    let (cur_s, tot_s) = frac.split_once('/')?;
    let cur: u8 = cur_s.trim().parse().ok()?;
    let tot: u8 = tot_s.trim().parse().ok()?;
    if cur == 0 || tot == 0 || cur > tot {
        return None;
    }
    Some((cur, tot, rest.trim().to_owned()))
}

fn strip_internal_identifiers(raw: &str) -> String {
    let uuid_re = regex::Regex::new(
        r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b",
    )
    .expect("uuid regex");
    let mut cleaned = uuid_re.replace_all(raw, "（ID省略）").into_owned();
    let vr_re = regex::Regex::new(r"(?i)\b(?:avtr|usr)_[0-9a-f-]{36}\b").expect("vr id regex");
    cleaned = vr_re.replace_all(&cleaned, "（VRChat ID省略）").into_owned();
    let owner_re = regex::Regex::new(
        r"(?i)\b(?:pid|command|started_at_utc|condition_hash)=[^,\)\n]*",
    )
    .expect("owner regex");
    cleaned = owner_re.replace_all(&cleaned, "").into_owned();
    let hash_re = regex::Regex::new(r"(?i)\b[0-9a-f]{32,64}\b").expect("hash regex");
    cleaned = hash_re.replace_all(&cleaned, "（ID省略）").into_owned();
    cleaned
        .replace("()", "")
        .replace("（, ", "（")
        .replace(", ）", "）")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Sanitize a live runtime message without translating it. New runtime paths
/// must emit Japanese causes directly; masking English logs here would hide
/// regressions instead of surfacing them.
fn sanitize_user_message(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    strip_internal_identifiers(trimmed)
        .replace("check-setup --fix", "「足りない準備を自動修復」")
        .replace("mise run ", "")
        .replace("Config.json", "設定")
        .replace("config.json", "設定")
        .trim()
        .to_owned()
}

/// Legacy persisted history/events may still contain older English messages.
/// Translate them only for catalog/history display, never for new live output.
fn humanize_legacy_history_message(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    if low.contains("close unity editor first") || trimmed.contains("Unity Editorが開いている") {
        return "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再試行してください。".to_owned();
    }
    if low.contains("recover interrupted operation") || trimmed.contains("前回の中断状態を復元できません") {
        return "前回の中断状態が残っています。Unity Editorを閉じてから「安全に中断を取り消して再開」を押してください。".to_owned();
    }
    if low.contains("update target is unconfirmed") || trimmed.contains("更新先の候補が未確認") {
        return "更新先の候補が未確認か古いか、他の予約と競合しています。更新先を確認してから再試行してください。".to_owned();
    }
    if low.contains("choose a confirmed local avatar update target") || trimmed.contains("更新先のローカルアバター") {
        return "更新先のローカルアバターを確認して選んでください。".to_owned();
    }
    if low.contains("an update cannot target itself") || trimmed.contains("更新先に自分自身") {
        return "更新先に自分自身は指定できません。別のアバターを選んでください。".to_owned();
    }
    if low.contains("update target missing blueprint_id") || trimmed.contains("更新先のアップロード情報") {
        return "更新先のアップロード情報がありません。再同期してから選び直してください。".to_owned();
    }
    if low.contains("unresolved prerequisite") || trimmed.contains("前提条件が変わっていない") {
        return "前提条件が変わっていないため停止しています。表示された再開条件を確認してください。".to_owned();
    }
    if low.contains("another local writer holds the lock")
        || trimmed.contains("別の処理が実行中")
        || trimmed.contains("他プロセスが書き込みロック")
    {
        return "別の処理が実行中です。完了を待つか、少し待ってから再試行してください。".to_owned();
    }
    if low.contains("unity is already open") || trimmed.contains("Unity Editorが既に開いています") {
        return "Unity Editorが既に開いています。選択した衣装だけを確認するため、Unity Editorを閉じてからGUIで再試行してください。".to_owned();
    }
    if low.contains("unity launched for review") || trimmed.contains("確認用にUnityを起動しました") {
        return "確認用にUnityを起動しました。外観と設定を確認してからCAUを開始してください。".to_owned();
    }
    if low.contains("cannot open unity for review") || trimmed.contains("確認用にUnityを起動できませんでした") {
        return "確認用にUnityを起動できませんでした。Unityプロジェクトを手動で開いて確認してください。".to_owned();
    }
    if low.contains("no valid unity editor license") || low.contains("license is not active") {
        return "Unityのライセンス認証が完了していません。「Unity Hubを開く」からサインインとライセンス認証を行ってください。".to_owned();
    }
    if low.contains("matching unity executable not found") || low.contains("no unity version") {
        return "Unity 2022.3.22f1 が見つかりません。「環境・詳細」からUnity Hubを開いて導入し、「再診断」を押してください。".to_owned();
    }
    if low.contains("install vrc-get") || low.contains("vrc-get") && trimmed.contains("見つかりません") {
        return "Unity用ツール (vrc-get) が見つかりません。「環境・詳細」の「vrc-get を自動導入」を押してください。".to_owned();
    }
    if low.contains("configure booth_root") || low.contains("configure unity_project_root") {
        return "「環境・詳細」で BOOTHの保存フォルダ と 作業データの親フォルダ を設定してください。".to_owned();
    }
    if low.contains("cannot read catalog:") || low.contains("catalog") && trimmed.contains("読み込めません") {
        return "商品一覧データの読み込みに失敗しました。「再同期」をお試しください。".to_owned();
    }
    if low.contains("existing partial output") || trimmed.contains("既存の部分生成物") {
        return "既存の部分生成物があります。上書きせず、内容を確認してから再同期してください。".to_owned();
    }
    if low.contains("recorded output changed") || trimmed.contains("記録済みの出力が変更") {
        return "記録済みの出力が変更または欠落しています。再同期して確認してください。".to_owned();
    }
    if low.contains("recorded result does not match") || trimmed.contains("記録済みの結果が前回の中断処理") {
        return "記録済みの結果が前回の中断処理と一致しません。出力を保持しています。再同期して確認してください。".to_owned();
    }
    if low.contains("selected package does not belong") || trimmed.contains("選択したパッケージが対応する商品") {
        return "選択したパッケージが対応する商品に属していません。再同期してください。".to_owned();
    }
    if low.contains("no matching completed unity batch") || trimmed.contains("完了したUnity処理の結果") {
        return "完了したUnity処理の結果が選択内容と一致しません。再同期して確認してください。".to_owned();
    }
    if low.contains("missing unity build support") || trimmed.contains("Build Support が未導入") {
        return "必要なプラットフォームのUnity Build Supportが未導入です。Unity Hubから追加してから再試行してください。".to_owned();
    }
    if let Some(pos) = trimmed.find("依存アセットの候補が複数あり") {
        return sanitize_user_message(&trimmed[pos..]);
    }
    if low.contains("conflicting dependency candidates") {
        return "依存アセットの候補が複数あり、同じGUIDの内容が異なるため上書きせず停止しました。対象パッケージの版を整理するか、Unityへ目的の依存アセットを手動導入して再同期してください。".to_owned();
    }
    if low.contains("missing dependency guid")
        || low.contains("missing script dependency guid")
        || low.contains("missing non-script dependency")
        || trimmed.contains("非スクリプト依存")
        || trimmed.contains("スクリプト依存")
    {
        return "衣装やアバターに必要な依存データが見つかりません。診断詳細を確認してください。".to_owned();
    }
    if low.contains("previews are incomplete") || trimmed.contains("プレビューが揃っていません") {
        return "4アングルのプレビューが揃っていません。作り直してから承認してください。".to_owned();
    }
    if low.contains("choose a saved .unitypackage") || trimmed.contains("保存済み .unitypackage") {
        return "BOOTHの保存先にある .unitypackage を選んでください。".to_owned();
    }
    if low.contains("not a recognized mochifitter package") {
        return "MochiFitter用のパッケージとして認識できません。".to_owned();
    }
    if low.contains("blocked:") {
        return "別の処理が実行中です。完了を待つか、少し待ってから再試行してください。".to_owned();
    }
    sanitize_user_message(trimmed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum StatusPhase {
    #[default]
    Idle,
    Running,
    Success,
    Failure,
    NetworkFailure,
    LockWaiting,
    LockBlocked,
}

impl StatusPhase {
    fn is_failure(self) -> bool {
        matches!(
            self,
            StatusPhase::Failure | StatusPhase::NetworkFailure | StatusPhase::LockBlocked
        )
    }
}

fn output_suggests_network_failure(output: &str) -> bool {
    let low = output.to_ascii_lowercase();
    low.contains("timeout")
        || low.contains("timed out")
        || low.contains("dns")
        || low.contains("tls")
        || low.contains("ssl")
        || low.contains("connection")
        || low.contains("network")
        || low.contains("http")
        || output.contains("通信")
        || output.contains("接続")
        || output.contains("取得失敗")
        || output.contains("取得警告")
}

fn classify_task_failure_phase(output: &str) -> StatusPhase {
    if output_suggests_network_failure(output) {
        StatusPhase::NetworkFailure
    } else {
        StatusPhase::Failure
    }
}

#[cfg(test)]
fn catalog_has_public_warning(catalog: &Catalog) -> bool {
    catalog.dictionary_error.is_some()
        || catalog.compatibility_error.is_some()
        || catalog.profile_error.is_some()
        || catalog.free_catalog_error.is_some()
        || catalog.knowledge_error.is_some()
}

fn open_system_network_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32.exe")
            .args(["shell32.dll,Control_RunDLL", "inetcpl.cpl,,4"])
            .spawn()
            .map_err(|e| format!("通信設定画面を開けません: {e}"))?;
        return Ok(());
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("OSのネットワーク設定からプロキシや接続状態を確認してください。".into())
    }
}

fn open_windows_apps_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:appsfeatures"])
            .spawn()
            .map_err(|e| format!("アプリ設定画面を開けません: {e}"))?;
        return Ok(());
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("OSのアプリケーション管理画面から削除できます。".into())
    }
}

fn open_folder_in_explorer(target: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let result = Command::new("explorer.exe").arg(target).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(target).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let result = Command::new("xdg-open").arg(target).spawn();
    result.map(|_| ()).map_err(|e| format!("フォルダを開けません: {e}"))
}

const ROLE_FILTERS: [(&str, &str); 10] = [
    ("candidates", "選べる資産"),
    ("avatar", "アバター"),
    ("clothing", "衣装・靴"),
    ("hair", "髪型"),
    ("accessory", "装飾品"),
    ("item", "小道具"),
    ("wait", "準備中"),
    ("tool", "補助ツール"),
    ("unknown", "要確認"),
    ("excluded", "対象外"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum CenterTab {
    #[default]
    Gallery,
    Proposals,
    Prefabs,
}

#[allow(dead_code)]
fn truncate_id_prefix(id: &str, max_chars: usize) -> String {
    id.chars().take(max_chars).collect()
}

fn has_app_bundle(dir: &Path) -> bool {
    dir.join("config.json").is_file()
        || dir.join("mise.toml").is_file()
        || dir.join("src/kaihenfactory/kaihen.py").is_file()
}

fn is_cargo_target_bin(exe: &Path) -> bool {
    exe.ancestors().skip(1).any(|a| {
        a.file_name().is_some_and(|n| n == "target")
    })
}

fn resolve_app_root(cwd: Option<PathBuf>, exe: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(dir) = cwd.as_ref().filter(|d| has_app_bundle(d)) {
        return Ok(dir.clone());
    }
    if let Some(found) = exe.as_deref().and_then(|path| {
        path.ancestors()
            .skip(1)
            .find(|dir| has_app_bundle(dir))
            .map(Path::to_path_buf)
    }) {
        return Ok(found);
    }
    if let Some(parent) = exe
        .as_deref()
        .filter(|p| !is_cargo_target_bin(p))
        .and_then(Path::parent)
        .filter(|d| d.is_dir())
    {
        return Ok(parent.to_path_buf());
    }
    Err("KaihenFactory のアプリルートが見つかりません。\nkaihenfactory.exe のあるフォルダから起動してください。".into())
}

fn write_panic_report(root: &Path, summary: &str) {
    let log_dir = root.join("logs");
    if fs::create_dir_all(&log_dir).is_ok() {
        let _ = fs::write(log_dir.join("last-gui-crash.log"), summary);
    }
}

fn concise_status_line(raw: &str) -> String {
    let first = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if first.chars().count() > 140 {
        let truncated: String = first.chars().take(136).collect();
        format!("{truncated}…")
    } else {
        first.to_owned()
    }
}

fn extract_stopped_or_last_reason(output: &str) -> Option<String> {
    let reasons: Vec<&str> = output
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            trimmed
                .strip_prefix("stopped:")
                .or_else(|| trimmed.strip_prefix("blocked:"))
                .or_else(|| trimmed.strip_prefix("error:"))
                .or_else(|| trimmed.strip_prefix("エラー:"))
                .map(str::trim)
        })
        .filter(|s| !s.is_empty())
        .collect();
    if !reasons.is_empty() {
        return Some(reasons.join(" / "));
    }
    output
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("KAIHEN_"))
        .map(str::to_owned)
}

fn status_has_extra_detail(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty() && trimmed != concise_status_line(trimmed)
}

fn apply_accesskit_text_value(ui: &egui::Ui, resp: &mut egui::Response, text: &mut String) {
    let requested_value = ui.input(|i| {
        i.accesskit_action_requests(resp.id, egui::accesskit::Action::SetValue)
            .chain(i.accesskit_action_requests(
                resp.id,
                egui::accesskit::Action::ReplaceSelectedText,
            ))
            .filter_map(|req| match &req.data {
                Some(egui::accesskit::ActionData::Value(v)) => Some(v.as_ref().to_owned()),
                _ => None,
            })
            .last()
    });
    if let Some(value) = requested_value {
        let single_line = value.replace(['\r', '\n'], "");
        if *text != single_line {
            *text = single_line;
            resp.mark_changed();
            ui.ctx().request_repaint();
        }
        let updated = text.clone();
        ui.ctx().accesskit_node_builder(resp.id, |builder| {
            builder.set_value(updated);
        });
    }
    ui.ctx().accesskit_node_builder(resp.id, |builder| {
        builder.add_action(egui::accesskit::Action::SetValue);
        builder.add_action(egui::accesskit::Action::ReplaceSelectedText);
    });
}

fn explicit_accessible_label(label: &str) -> &str {
    let trimmed = label.trim();
    assert!(
        !trimmed.is_empty(),
        "AccessKit text field requires an explicit non-empty label"
    );
    trimmed
}

fn accessible_singleline_text_edit_named(
    ui: &mut egui::Ui,
    text: &mut String,
    label: &str,
    hint: &str,
    desired_width: f32,
) -> egui::Response {
    let accessible_label = explicit_accessible_label(label);
    let mut edit = egui::TextEdit::singleline(text).desired_width(desired_width);
    if !hint.is_empty() {
        edit = edit.hint_text(hint);
    }
    let mut resp = ui.add(edit);
    apply_accesskit_text_value(ui, &mut resp, text);
    // Every call site must pass an explicit descriptive name; never mask a
    // missing label with a generic "入力欄" fallback.
    ui.ctx().accesskit_node_builder(resp.id, |builder| {
        builder.set_label(accessible_label);
        builder.add_action(egui::accesskit::Action::SetValue);
        builder.add_action(egui::accesskit::Action::ReplaceSelectedText);
    });
    resp
}

struct IssuePartition<'a> {
    actionable_open: Vec<&'a Value>,
    warnings: Vec<&'a Value>,
    resolved: Vec<&'a Value>,
    historical: Vec<&'a Value>,
}

fn partition_issues(issues: &[Value]) -> IssuePartition<'_> {
    let mut actionable_open = Vec::new();
    let mut warnings = Vec::new();
    let mut resolved = Vec::new();
    let mut historical = Vec::new();
    for row in issues {
        let is_open = row["state"] == "open";
        let is_warning = row["event_type"] == "warning";
        if is_warning {
            warnings.push(row);
        } else if row["state"] == "superseded" {
            historical.push(row);
        } else if is_open {
            actionable_open.push(row);
        } else {
            resolved.push(row);
        }
    }
    IssuePartition {
        actionable_open,
        warnings,
        resolved,
        historical,
    }
}

fn count_archivable_stopped_uploads(uploads: &[Value]) -> usize {
    let mut ids = HashSet::new();
    for row in uploads {
        if row["state"].as_str() != Some("stopped") {
            continue;
        }
        if row["output_prefab_guid"].as_str().is_some_and(|s| !s.trim().is_empty()) {
            continue;
        }
        if let Some(id) = row["selection_id"].as_str().filter(|s| !s.trim().is_empty()) {
            ids.insert(id.to_owned());
        }
    }
    ids.len()
}

fn upload_has_preview_images(row: &Value, variant_previews_root: Option<&Path>) -> bool {
    if row["has_complete_previews"].as_bool() == Some(true)
        || matches!(row["preview_status"].as_str(), Some("rendered" | "partial"))
        || row["preview_paths"].as_array().is_some_and(|a| !a.is_empty())
    {
        return true;
    }
    if let (Some(root), Some(sel_id)) = (variant_previews_root, row["selection_id"].as_str()) {
        if uuid::Uuid::parse_str(sel_id).is_ok() {
            return ["front", "diagonal", "back", "feet"]
                .iter()
                .any(|angle| root.join(sel_id).join(format!("{angle}.png")).is_file());
        }
    }
    false
}

fn is_blocking_action_required_upload(row: &Value) -> bool {
    let st = row["state"].as_str().unwrap_or("");
    match st {
        "compatibility_unconfirmed" | "stopped" | "output_missing" => true,
        "upload_review_required" => {
            row["display_status_label"].as_str() == Some("Unityで確認")
                || row["progress_label"].as_str() == Some("Unityで確認")
        }
        _ => false,
    }
}

struct GalleryUploads<'a> {
    rendered: Vec<&'a Value>,
    action_required: Vec<&'a Value>,
    other: Vec<&'a Value>,
    rendered_review_required_count: usize,
    pending_count: usize,
    cau_registered_count: usize,
    confirmed_count: usize,
}

fn partition_gallery_uploads<'a>(
    uploads: &'a [Value],
    variant_previews_root: Option<&Path>,
) -> GalleryUploads<'a> {
    let mut rendered = Vec::new();
    let mut action_required = Vec::new();
    let mut other = Vec::new();
    let mut rendered_review_required_count = 0;
    let mut pending_count = 0;
    let mut cau_registered_count = 0;
    let mut confirmed_count = 0;

    for row in uploads {
        let st = row["state"].as_str().unwrap_or("");
        match st {
            "pending" => pending_count += 1,
            "cau_registered" => cau_registered_count += 1,
            "upload_confirmed_cau" | "upload_confirmed_manual" => confirmed_count += 1,
            _ => {}
        }
        let has_prev = upload_has_preview_images(row, variant_previews_root);
        if has_prev && !matches!(st, "cancelled" | "dismissed") {
            if st == "upload_review_required" {
                rendered_review_required_count += 1;
            }
            rendered.push(row);
        } else if is_blocking_action_required_upload(row) {
            action_required.push(row);
        } else {
            other.push(row);
        }
    }
    rendered.sort_by_key(|row| match row["state"].as_str().unwrap_or("") {
        "upload_review_required" => 0,
        "cau_registered" => 1,
        "upload_confirmed_cau" | "upload_confirmed_manual" => 2,
        _ => 3,
    });
    GalleryUploads {
        rendered,
        action_required,
        other,
        rendered_review_required_count,
        pending_count,
        cau_registered_count,
        confirmed_count,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReviewTargetView {
    selection_id: String,
    display_name: String,
    visibility: String,
    platforms: String,
}

fn cau_review_visibility_label(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "private" => "非公開 (private)".to_owned(),
        "public" => "公開 (public)".to_owned(),
        "" => "公開範囲未確認".to_owned(),
        other => other.to_owned(),
    }
}

fn review_costume_label(request: Option<&Value>, products: &[Product]) -> String {
    let names: Vec<String> = request
        .and_then(|r| r["items"].as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let key = item["product_key"].as_str().unwrap_or("");
                    products
                        .iter()
                        .find(|p| p.product_key == key)
                        .map(|p| p.name.trim())
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                        .or_else(|| {
                            item["name"]
                                .as_str()
                                .map(str::trim)
                                .filter(|name| !name.is_empty())
                                .map(str::to_owned)
                        })
                })
                .collect()
        })
        .unwrap_or_default();
    if names.is_empty() {
        "アバター単体".to_owned()
    } else {
        names.join("＋")
    }
}

fn build_review_confirmation(
    catalog: &Catalog,
    selected_ids: &[String],
) -> Result<Vec<ReviewTargetView>, String> {
    let targets =
        kaihen_runtime::setup::resolve_review_selection_from_uploads(&catalog.uploads, selected_ids)?;
    let mut bases = Vec::with_capacity(targets.len());
    for target in &targets {
        let avatar = target.avatar_name.trim();
        if avatar.is_empty()
            || kaihen_runtime::naming::is_uuid_like(avatar)
            || !kaihen_runtime::naming::is_valid_display_segment(avatar)
        {
            return Err(
                "選択したアバターの表示名が未設定または内部IDのみです。GUIで確認してから再同期してください。"
                    .into(),
            );
        }
        if target.platforms.is_empty()
            || target.platforms.iter().any(|p| !matches!(p.as_str(), "windows" | "quest" | "ios"))
        {
            return Err(
                "選択したコーデの対象プラットフォームが未確認です。再同期して選び直してください。".into(),
            );
        }
        if !matches!(target.visibility.as_str(), "private" | "public") {
            return Err(
                "選択したコーデの公開範囲が未確認です。再同期して選び直してください。".into(),
            );
        }
        let request = catalog
            .requests
            .iter()
            .find(|row| row["selection_id"].as_str() == Some(target.selection_id.as_str()));
        let costume = review_costume_label(request, &catalog.products);
        let platforms = target
            .platforms
            .iter()
            .map(|p| p.to_uppercase())
            .collect::<Vec<_>>()
            .join("/");
        bases.push(format!("{avatar} / {costume} ({platforms})"));
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for base in &bases {
        *counts.entry(base.clone()).or_insert(0) += 1;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    Ok(targets
        .into_iter()
        .zip(bases)
        .map(|(target, base)| {
            let display_name = if counts.get(&base).copied().unwrap_or(0) > 1 {
                let index = seen.entry(base.clone()).or_insert(0);
                *index += 1;
                format!("{base} #{index}")
            } else {
                base
            };
            let platforms = target
                .platforms
                .iter()
                .map(|p| p.to_uppercase())
                .collect::<Vec<_>>()
                .join(" / ");
            ReviewTargetView {
                selection_id: target.selection_id,
                display_name,
                visibility: cau_review_visibility_label(&target.visibility),
                platforms,
            }
        })
        .collect())
}

fn update_target_option_label(row: &Value) -> String {
    let name = row["avatar_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("確認済みアバター");
    format!("この VRChat アバターを更新（Blueprint 確認済み）: {name}")
}

fn update_target_block_reason(row: &Value, selected_id: Option<&str>) -> Option<String> {
    let has_blueprint = row["blueprint_id"]
        .as_str()
        .is_some_and(|b| !b.trim().is_empty());
    if !has_blueprint {
        return Some("Blueprintが未確認のため更新先に選べません。再同期してから選択してください。".into());
    }
    let pending = row["pending_updates"].as_i64().unwrap_or(0);
    if pending > 0 && selected_id != row["selection_id"].as_str() {
        return Some(format!(
            "未完了の更新予約が{pending}件あるため競合します。先にその更新予約を完了または取り消してから選択してください。"
        ));
    }
    None
}

fn open_review_task_args(selection_ids: &[String]) -> Vec<String> {
    let mut args = vec!["--".to_owned()];
    for id in selection_ids {
        args.push("--selection-id".to_owned());
        args.push(id.clone());
    }
    args
}

fn upload_card_display_name(row: &Value, fallback: &str) -> String {
    let candidate = row["display_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| row["avatar_name"].as_str().map(str::trim).filter(|s| !s.is_empty()));
    if let Some(candidate) = candidate {
        if !kaihen_runtime::naming::is_uuid_like(candidate) {
            let cleaned = strip_internal_identifiers(candidate);
            if !cleaned.is_empty() && cleaned != "（ID省略）" {
                return cleaned;
            }
        }
    }
    fallback.to_owned()
}

/// Item 203: resolve a request/proposal card title without exposing internal IDs.
fn request_card_display_name(row: &Value, products: &[Product]) -> String {
    let mut enriched = row.clone();
    if enriched["avatar_display_name"]
        .as_str()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        if let Some(name) = enriched["avatar_product_key"]
            .as_str()
            .and_then(|key| products.iter().find(|p| p.product_key == key))
            .map(|p| p.name.trim())
            .filter(|name| !name.is_empty())
        {
            enriched["avatar_display_name"] = json!(name);
        }
    }
    if let Some(items) = enriched["items"].as_array().cloned() {
        let mut enriched_items = Vec::with_capacity(items.len());
        for mut item in items {
            let has_name = ["display_name", "name"].iter().any(|field| {
                item[*field]
                    .as_str()
                    .map(str::trim)
                    .is_some_and(|s| !s.is_empty())
            });
            if !has_name {
                if let Some(name) = item["product_key"]
                    .as_str()
                    .and_then(|key| products.iter().find(|p| p.product_key == key))
                    .map(|p| p.name.trim())
                    .filter(|name| !name.is_empty())
                {
                    item["display_name"] = json!(name);
                }
            }
            enriched_items.push(item);
        }
        enriched["items"] = Value::Array(enriched_items);
    }
    let name = kaihen_runtime::actions::request_display_name(&enriched, None);
    if name.is_empty() || kaihen_runtime::naming::is_uuid_like(&name) {
        "改変予約".to_owned()
    } else {
        name
    }
}

fn normalize_new_generation_display_names(row: &mut Value, products: &[Product]) -> Result<(), String> {
    let valid = |value: &str| {
        !kaihen_runtime::naming::is_uuid_like(value)
            && kaihen_runtime::naming::is_valid_display_segment(value)
    };
    let product_name = |product_key: &str| {
        products
            .iter()
            .find(|p| p.product_key == product_key)
            .map(|p| p.name.trim().to_owned())
            .filter(|name| valid(name))
    };
    let avatar = row["avatar_display_name"]
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            row["avatar_product_key"]
                .as_str()
                .and_then(product_name)
        })
        .filter(|name| valid(name))
        .ok_or("元のコーデにアバターの表示名がありません。再同期してから選び直してください。")?;
    let items = row["items"]
        .as_array_mut()
        .ok_or("元のコーデの衣装リストが不正です。再同期して確認してください。")?;
    for (idx, item) in items.iter_mut().enumerate() {
        let item_name = item["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .or_else(|| item["product_key"].as_str().and_then(product_name))
            .filter(|name| valid(name))
            .ok_or_else(|| {
                format!(
                    "元のコーデに衣装 #{} の表示名がありません。再同期してから選び直してください。",
                    idx + 1
                )
            })?;
        if let Some(obj) = item.as_object_mut() {
            obj.insert("display_name".into(), json!(item_name));
        }
    }
    row["avatar_display_name"] = json!(avatar);
    row["display_name_schema"] = json!(2);
    Ok(())
}

fn upload_confirmation_summary(row: &Value) -> Option<(String, theme::Tone)> {
    let status = row["confirmation_status"].as_str().unwrap_or("");
    if status == "confirmed" {
        if let Some(bp) = row["blueprint_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some((format!("Blueprint ID: {bp}"), theme::Tone::Success));
        }
    }
    if matches!(status, "pending" | "ambiguous") {
        return Some(("確認中".to_owned(), theme::Tone::Warning));
    }
    if let Some(label) = row["confirmation_label"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        if label == "確認中" {
            return Some(("確認中".to_owned(), theme::Tone::Warning));
        }
        if label.starts_with("avtr_") {
            return Some((format!("Blueprint ID: {label}"), theme::Tone::Success));
        }
        return Some((label.to_owned(), theme::Tone::Neutral));
    }
    row["blueprint_id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|bp| (format!("Blueprint ID: {bp}"), theme::Tone::Success))
}

fn format_upload_guidance(row: &Value, prefer_stop_reason: bool) -> Option<String> {
    let raw = if prefer_stop_reason {
        row["stop_reason"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| row["action_hint"].as_str().filter(|s| !s.trim().is_empty()))
            .or_else(|| row["visual_qa_summary"].as_str().filter(|s| !s.trim().is_empty()))
    } else {
        row["action_hint"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| row["stop_reason"].as_str().filter(|s| !s.trim().is_empty()))
            .or_else(|| row["visual_qa_summary"].as_str().filter(|s| !s.trim().is_empty()))
    }?;
    let normalized = raw
        .replace(
            "編集画面から再改変するか、不要なら「除外」してください。",
            "「このコーデで再編集」で作り直すか、不要なら「Upload対象から外す」を押してください。",
        )
        .replace(
            "「外観OK（確認済み）」または再改変してください。",
            "「外観OK（CAU準備完了へ）」または「このコーデで再編集」で調整してください。",
        )
        .replace(
            "問題なければ「外観OK」でCAU準備完了へ進めます。",
            "問題なければ「外観OK（CAU準備完了へ）」でCAU準備完了へ進めます。",
        );
    Some(normalized)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ClosetCardActions {
    avatar_button: Option<(&'static str, bool)>,
    item_button: Option<(&'static str, bool)>,
}

fn closet_card_actions(product: &Product, is_av: bool, is_item: bool) -> ClosetCardActions {
    let avatar_button = if is_av {
        Some(("選択中", false))
    } else if product.can_avatar() {
        Some(("アバターに選ぶ", true))
    } else {
        None
    };
    let item_button = if is_item {
        Some(("衣装から外す", product.can_remove_item()))
    } else if !is_av && product.can_item() {
        Some(("衣装に追加", true))
    } else {
        None
    };
    ClosetCardActions {
        avatar_button,
        item_button,
    }
}

fn unused_outfit_disabled_reason(
    has_catalog: bool,
    is_selected: bool,
    tier: &str,
    has_conversion: bool,
    profiles_owned: bool,
    _profiles_free: bool,
) -> Option<&'static str> {
    if is_selected {
        return None;
    }
    if !has_catalog {
        return Some("カタログ同期完了後に追加できます");
    }
    if tier == "convertible" && !has_conversion && !profiles_owned {
        return Some("変換元アバター/プロファイル未導入（左の「もちふぃった～プロファイル」参照）");
    }
    None
}

#[derive(Clone)]
struct OutfitSuggestionCard {
    key: String,
    name: String,
    image_uri: Option<String>,
    tier: String,
    tier_label: String,
    conversion: Option<(PreviousPrefab, ItemFitDraft)>,
    evidence: String,
    profiles_owned: bool,
    profiles_free: bool,
    route_count: usize,
}

fn parse_mochifitter_route_conversion(route: &Value) -> Option<(PreviousPrefab, ItemFitDraft)> {
    if route["fit_mode"].as_str()? != "mochifitter" {
        return None;
    }
    let binding: PreviousPrefab = serde_json::from_value(route["prefab"].clone()).ok()?;
    let fit = ItemFitDraft {
        fit_mode: FitMode::MochiFitter,
        source_character: route["source_character"].as_str()?.to_owned(),
        target_character: route["target_character"].as_str()?.to_owned(),
        profile_id: route["profile_id"].as_str()?.to_owned(),
    };
    [
        &binding.guid,
        &binding.source,
        &binding.sha256,
        &fit.source_character,
        &fit.target_character,
        &fit.profile_id,
    ]
    .iter()
    .all(|s| !s.trim().is_empty())
    .then_some((binding, fit))
}

fn outfit_suggestion_card_from_row(row: &Value, product: &Product) -> OutfitSuggestionCard {
    let route = &row["route"];
    let default_route = &row["default_route"];
    let profiles_owned = row["profiles_owned"]
        .as_bool()
        .or_else(|| route["profiles_owned"].as_bool())
        .or_else(|| default_route["profiles_owned"].as_bool())
        .unwrap_or(false);
    let profiles_free = row["profiles_free"]
        .as_bool()
        .or_else(|| route["profiles_free"].as_bool())
        .or_else(|| default_route["profiles_free"].as_bool())
        .unwrap_or(false);
    let route_count = row["route_count"]
        .as_u64()
        .unwrap_or_else(|| if route.is_null() { 0 } else { 1 }) as usize;
    let conversion = if !route.is_null() {
        parse_mochifitter_route_conversion(route)
    } else if default_route["profiles_owned"].as_bool() == Some(true) {
        parse_mochifitter_route_conversion(default_route)
    } else {
        None
    };
    OutfitSuggestionCard {
        key: product.product_key.clone(),
        name: product.name.clone(),
        image_uri: product.image_uri.clone(),
        tier: row["compatibility_tier"].as_str().unwrap_or("listed").to_owned(),
        tier_label: row["compatibility_label"].as_str().unwrap_or("商品記載").to_owned(),
        conversion,
        evidence: row["evidence"].as_str().unwrap_or("").trim().to_owned(),
        profiles_owned,
        profiles_free,
        route_count,
    }
}

fn disambiguated_prefab_labels(paths: &[&str]) -> Vec<String> {
    let parsed: Vec<Vec<String>> = paths
        .iter()
        .map(|raw| {
            let mut parts: Vec<String> = raw
                .split(['/', '\\'])
                .filter(|seg| !seg.is_empty())
                .map(str::to_owned)
                .collect();
            if let Some(last) = parts.last_mut() {
                let stem = Path::new(last.as_str())
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(last.as_str())
                    .to_owned();
                *last = stem;
            }
            parts
        })
        .collect();

    let mut depths = vec![1usize; parsed.len()];
    let label_at = |parts: &[String], depth: usize, fallback: &str| -> String {
        if parts.is_empty() {
            return fallback.to_owned();
        }
        let take = depth.min(parts.len());
        parts[parts.len() - take..].join("/")
    };

    loop {
        let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, parts) in parsed.iter().enumerate() {
            let lbl = label_at(parts, depths[i], paths[i]);
            groups.entry(lbl.to_lowercase()).or_default().push(i);
        }
        let mut progressed = false;
        for idxs in groups.values() {
            if idxs.len() > 1 {
                for &i in idxs {
                    if depths[i] < parsed[i].len() {
                        depths[i] += 1;
                        progressed = true;
                    }
                }
            }
        }
        if !progressed {
            break;
        }
    }

    parsed
        .iter()
        .enumerate()
        .map(|(i, parts)| label_at(parts, depths[i], paths[i]))
        .collect()
}

fn deduplicated_packages_for_display<'a>(
    packages: &'a [PackageCandidate],
    current_selection: Option<&SelectedPrefab>,
) -> Vec<(&'a PackageCandidate, usize)> {
    let mut result: Vec<(&'a PackageCandidate, usize)> = Vec::new();
    let mut by_sha: HashMap<&str, usize> = HashMap::new();
    for pkg in packages {
        if pkg.inspection_error.is_none() && !pkg.sha256.is_empty() {
            if let Some(&idx) = by_sha.get(pkg.sha256.as_str()) {
                result[idx].1 += 1;
                if current_selection.is_some_and(|sel| sel.matches_archive(pkg) && !sel.matches_archive(result[idx].0)) {
                    result[idx].0 = pkg;
                }
                continue;
            }
            by_sha.insert(pkg.sha256.as_str(), result.len());
        }
        result.push((pkg, 1));
    }
    result
}

fn current_app_exe_for_child(exe: Option<&Path>) -> Option<&Path> {
    let exe = exe?;
    let is_cargo_test_harness = exe
        .parent()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n == "deps");
    (!is_cargo_test_harness && exe.is_file()).then_some(exe)
}

fn spawn_task_command(
    root: &Path,
    task: &str,
    args: &[&str],
    stdout: Stdio,
    stderr: Stdio,
) -> Result<Child, String> {
    let stripped_args: Vec<&str> = match args.first().copied() {
        Some("--") => args[1..].to_vec(),
        _ => args.to_vec(),
    };
    let exe_path = std::env::current_exe().ok();
    let launch_exe = current_app_exe_for_child(exe_path.as_deref())
        .map(Path::to_path_buf)
        .ok_or_else(|| "kaihenfactory.exe の実行パスを特定できませんでした。".to_owned())?;
    let mut cmd = Command::new(&launch_exe);
    cmd.arg("--task")
        .arg(task)
        .args(&stripped_args)
        .current_dir(root)
        .stdout(stdout)
        .stderr(stderr);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
        .map_err(|e| format!("KaihenFactory タスク ({task}) の起動に失敗しました: {e}"))
}

fn format_background_sync_install_output(output: &str) -> String {
    if let Some(line) = output
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("KaihenFactory "))
    {
        line.to_owned()
    } else {
        "0トークン定期同期 (Task Scheduler) を登録しました。".to_owned()
    }
}

fn upload_state_tone(state: Option<&str>) -> theme::Tone {
    match state.unwrap_or_default() {
        "stopped" | "compatibility_unconfirmed" => theme::Tone::Danger,
        "output_missing" | "upload_review_required" => theme::Tone::Warning,
        "cau_registered" => theme::Tone::Accent,
        "upload_confirmed_cau" | "upload_confirmed_manual" => theme::Tone::Success,
        "dismissed" | "cancelled" => theme::Tone::Neutral,
        _ => theme::Tone::Neutral,
    }
}

fn upload_validation_warning_texts(row: &Value) -> Vec<String> {
    match &row["validation_warnings"] {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        Value::String(s) if !s.trim().is_empty() => vec![s.trim().to_owned()],
        _ => Vec::new(),
    }
}

/// Item 179: translate stored VRChat SDK validation warnings into Japanese with a
/// concrete improvement suggestion before the user uploads anything.
fn upload_validation_warning_guidance(raw: &str) -> (String, String) {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("overall=verypoor") || (lower.contains("verypoor") && lower.contains("overall")) {
        return (
            "VRChatのパフォーマンス評価が VeryPoor（非常に重い）です。".into(),
            "使っていないPhysBone・PhysBone Collider・不要なメッシュ/マテリアルを減らし、Quest対応ならシェーダーとポリゴン数も見直してください。".into(),
        );
    }
    if lower.contains("phys bone transform count") {
        return (
            format!("PhysBoneのTransform数がVeryPoorしきい値を超えています（{raw}）。"),
            "使っていないPhysBoneを削除するか、揺れものの本数・ボーン階層を減らして128個以下を目指してください。".into(),
        );
    }
    if lower.contains("phys bone component count") {
        return (
            format!("PhysBoneコンポーネント数がVRChat SDKの上限を超えています（{raw}）。"),
            "衣装や髪の不要なPhysBoneコンポーネントを外して統合し、256個以下に減らしてください。".into(),
        );
    }
    if lower.contains("phys bone collider count") || lower.contains("physics collider count") {
        return (
            format!("PhysBone/Physicsコライダーが多すぎます（{raw}）。"),
            "接触判定が不要なコライダーを外し、1つのPhysBoneに集約して数を減らしてください（PhysBone Colliderは16個以下、Physics Colliderは8個以下が目安）。".into(),
        );
    }
    if lower.contains("gui-only texture autofix") || lower.contains("autofix") {
        if lower.contains("not logged in") || lower.contains("not active") {
            return (
                format!("VRChat SDKへ未ログインのため、GUI専用のテクスチャAutoFixが未適用です（{raw}）。"),
                "Unityで「VRChat SDK」→「Show Control Panel」→「Authentication」でログインし、SDK AutoFix/Builderを実行してからアップロードしてください。".into(),
            );
        }
        return (
            format!("GUI専用のテクスチャAutoFixが未適用のままです（{raw}）。"),
            "UnityのVRChat SDK Control PanelでAutoFixを実行するか、テクスチャのRead/Write・圧縮設定を確認してからアップロードしてください。".into(),
        );
    }
    if lower.contains("not logged in") || lower.contains("not active") {
        return (
            format!("VRChat SDKのログインまたはBuilderが未確認です（{raw}）。"),
            "Unityで「VRChat SDK」→「Show Control Panel」→「Authentication」でログインし、SDK AutoFix/Builderを確認してからアップロードしてください。".into(),
        );
    }
    if lower.contains("avatar does not contain an animator") || lower.contains("not configured as a humanoid") {
        return (
            format!("アバターのAnimator/Humanoid設定に問題があります（{raw}）。"),
            "アバターのAnimatorをHumanoidとして設定し、必要なボーン対応を確認してから再試行してください。".into(),
        );
    }
    if lower.contains("feet are beneath") {
        return (
            format!("アバターの足元が原点より下にあります（{raw}）。"),
            "「詳細オプション」の足元高さ調整 (floor_adjust_offset) または足ボーン位置を確認してください。".into(),
        );
    }
    (
        format!("VRChat SDKの警告があります（{raw}）。"),
        "UnityのVRChat SDK Control Panelで警告内容を確認し、必要な修正を済ませてからアップロードしてください。".into(),
    )
}

fn render_upload_validation_warnings(ui: &mut egui::Ui, row: &Value) {
    let warnings = upload_validation_warning_texts(row);
    if warnings.is_empty() {
        return;
    }
    ui.add_space(theme::SPACE_1);
    ui.label(
        egui::RichText::new(format!(
            "アップロード前のVRChat SDK警告と改善提案（{}件）",
            warnings.len()
        ))
        .small()
        .strong()
        .color(theme::WARNING_FG),
    );
    for raw in warnings {
        let (japanese, suggestion) = upload_validation_warning_guidance(&raw);
        ui.label(
            egui::RichText::new(format!("▲ {japanese}"))
                .small()
                .color(theme::WARNING_FG),
        );
        ui.label(
            egui::RichText::new(format!("改善案: {suggestion}"))
                .small()
                .color(theme::FOREGROUND),
        );
    }
    if upload_validation_warning_texts(row)
        .iter()
        .any(|w| w.to_ascii_lowercase().contains("not logged in"))
    {
        render_vrchat_sdk_login_steps(ui);
    }
}

fn render_vrchat_sdk_login_steps(ui: &mut egui::Ui) {
    ui.add_space(theme::SPACE_1);
    ui.label(
        egui::RichText::new("VRChat SDKへ未ログインの場合の手順").strong().small(),
    );
    for step in [
        "1. Unityのメニューで「VRChat SDK」→「Show Control Panel」を開く",
        "2. 「Authentication」タブでVRChatアカウントにログインする",
        "3. 「Build & Test」またはSDK AutoFixを確認して警告を解消する",
        "4. KaihenFactoryへ戻り、「Unity (CAU) を開く」からCAUの設定を確認してUploadする",
    ] {
        ui.label(egui::RichText::new(step).small().color(theme::MUTED_FOREGROUND));
    }
}

fn overview_count(catalog: &Catalog, metric: &str, category: &str) -> usize {
    catalog
        .overview
        .iter()
        .find(|row| row["metric"] == metric && row["category"] == category)
        .and_then(|row| row["count"].as_u64())
        .unwrap_or(0) as usize
}

fn compute_cached_flags(
    catalog: &Catalog,
    root: &Path,
    project_root: &Path,
    config: &Value,
    ready: bool,
) -> CachedFlags {
    let mut flags = CachedFlags::default();
    if ready {
        if let (Some(db), Some(vault)) = (&catalog.duckdb_path, &catalog.vault_path) {
            flags.vault_ready = vault.join("index.md").is_file();
            flags.duckdb_ready = db.is_file();
        }
    }
    flags.last_error_exists = root.join("logs/last-failed-task.log").is_file();
    flags.active_attempt_exists = !project_root.as_os_str().is_empty()
        && project_root.join("Library/KaihenFactory/active-attempt.json").is_file();

    #[cfg(target_os = "windows")]
    {
        let standard_editor = std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:/Program Files"))
            .join("Unity/Hub/Editor/2022.3.22f1/Editor/Unity.exe");
        let configured_editor = config["unity_editor"]
            .as_str()
            .is_some_and(|p| Path::new(p).is_absolute() && Path::new(p).is_file());
        flags.unity_editor_missing = !standard_editor.is_file() && !configured_editor;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = config;

    let variant_previews_root = (!project_root.as_os_str().is_empty())
        .then(|| project_root.join(".kaihenfactory/previews"));
    if !catalog.uploads.is_empty() {
        let gallery = partition_gallery_uploads(&catalog.uploads, variant_previews_root.as_deref());
        flags.upload_counts = [
            gallery.pending_count,
            gallery.action_required.len() + gallery.rendered_review_required_count,
            gallery.cau_registered_count,
            gallery.confirmed_count,
        ];
        flags.tryon_rendered_count = gallery.rendered.len();
    } else {
        flags.upload_counts = [
            overview_count(catalog, "upload_group", "pending"),
            overview_count(catalog, "upload_group", "attention"),
            overview_count(catalog, "upload_group", "cau_registered"),
            overview_count(catalog, "upload_group", "confirmed"),
        ];
        flags.tryon_rendered_count = overview_count(catalog, "upload_group", "tryon_rendered");
    }
    flags.needs_attention = flags.upload_counts[1] > 0;
    flags.open_actionable_issue_count = if !catalog.issues.is_empty() {
        partition_issues(&catalog.issues).actionable_open.len()
    } else {
        overview_count(catalog, "issue_kind", "actionable")
    };
    for (idx, (key, _)) in ROLE_FILTERS.iter().enumerate() {
        flags.role_counts[idx] = overview_count(catalog, "product_filter", key);
    }
    flags
}

fn issue_allows_manual_resolution(row: &Value) -> bool {
    if row["state"] != "open" {
        return false;
    }
    let has_selection = row["selection_id"]
        .as_str()
        .is_some_and(|s| !s.trim().is_empty());
    let is_batch_failure = matches!(row["event_type"].as_str(), Some("error" | "crash"));
    !(has_selection && is_batch_failure)
}

fn can_retry_from_issues(ready: bool, busy: bool, flags: &CachedFlags) -> bool {
    ready && !busy && (flags.upload_counts[0] > 0 || flags.upload_counts[1] > 0 || flags.open_actionable_issue_count > 0)
}

#[allow(dead_code)]
fn filter_product_indices(
    products: &[Product],
    search_index: &[ProductSearchEntry],
    filter: &str,
    listed_only: bool,
    selected_avatar_id: Option<&str>,
    term: &str,
) -> Vec<usize> {
    let term_low = term.trim().to_lowercase();
    products
        .iter()
        .enumerate()
        .filter(|(_, p)| p.in_filter(filter))
        .filter(|(_, p)| {
            !listed_only
                || p.role() == "avatar"
                || (p.can_item()
                    && selected_avatar_id
                        .is_some_and(|id| p.listed_avatar_product_ids.iter().any(|x| x == id)))
        })
        .filter(|(i, _)| {
            search_index
                .get(*i)
                .is_some_and(|entry| entry.matches(&term_low))
        })
        .map(|(i, _)| i)
        .collect()
}

fn filter_product_indices_advanced(
    products: &[Product],
    search_index: &[ProductSearchEntry],
    filter: &str,
    compat_filter: CompatibilityFilter,
    selected_avatar_key: Option<&str>,
    selected_avatar_product_id: Option<&str>,
    combinations: &[Value],
    term: &str,
    sort_order: SortOrder,
) -> Vec<usize> {
    let term_low = term.trim().to_lowercase();
    let mut rows: Vec<usize> = products
        .iter()
        .enumerate()
        .filter(|(_, p)| p.in_filter(filter))
        .filter(|(_, p)| {
            if !p.can_item() || selected_avatar_key.is_none() || compat_filter == CompatibilityFilter::All {
                return true;
            }
            let relation = avatar_relation_for_product(
                p,
                selected_avatar_key,
                selected_avatar_product_id,
                combinations,
            );
            match compat_filter {
                CompatibilityFilter::Compatible => relation != AvatarRelation::Unconfirmed,
                CompatibilityFilter::Normal => relation == AvatarRelation::Normal,
                CompatibilityFilter::Conversion => relation == AvatarRelation::Conversion,
                CompatibilityFilter::Unconfirmed => relation == AvatarRelation::Unconfirmed,
                CompatibilityFilter::All => true,
            }
        })
        .filter(|(i, _)| {
            search_index
                .get(*i)
                .is_some_and(|entry| entry.matches(&term_low))
        })
        .map(|(i, _)| i)
        .collect();
    rows.sort_by(|&a, &b| {
        let pa = &products[a];
        let pb = &products[b];
        let name_a = display_name_sort_key(&pa.name);
        let name_b = display_name_sort_key(&pb.name);
        match sort_order {
            SortOrder::NameAsc => name_a
                .cmp(&name_b)
                .then_with(|| pa.product_key.cmp(&pb.product_key)),
            SortOrder::NameDesc => name_b
                .cmp(&name_a)
                .then_with(|| pa.product_key.cmp(&pb.product_key)),
            SortOrder::RecentlyAdded => pb
                .added_at_ns
                .cmp(&pa.added_at_ns)
                .then_with(|| name_a.cmp(&name_b))
                .then_with(|| pa.product_key.cmp(&pb.product_key)),
            SortOrder::OldestAdded => pa
                .added_at_ns
                .cmp(&pb.added_at_ns)
                .then_with(|| name_a.cmp(&name_b))
                .then_with(|| pa.product_key.cmp(&pb.product_key)),
        }
    });
    rows
}

struct PreviewRequest {
    sha256: String,
    guid: String,
    previews_root: PathBuf,
}

struct PreviewResponse {
    sha256: String,
    guid: String,
    image: Option<(Vec<u8>, [usize; 2])>,
}

enum CachedPreview {
    Loading,
    Missing { last_used: u64 },
    Ready { texture: egui::TextureHandle, last_used: u64 },
}

enum PreviewLookup {
    NotPresent,
    NotRequested,
    Loading,
    Unavailable,
    Ready(egui::TextureId),
}

struct PreviewLoader {
    tx_req: mpsc::Sender<PreviewRequest>,
    rx_res: mpsc::Receiver<PreviewResponse>,
    pending: HashSet<(String, String)>,
    cache: HashMap<(String, String), CachedPreview>,
    previews_root: Option<PathBuf>,
    variant_previews_root: Option<PathBuf>,
    clock: u64,
}

impl PreviewLoader {
    fn new(ctx: egui::Context) -> Self {
        let (tx_req, rx_req) = mpsc::channel::<PreviewRequest>();
        let (tx_res, rx_res) = mpsc::channel::<PreviewResponse>();
        std::thread::Builder::new()
            .name("kf-preview-loader".into())
            .spawn(move || {
                let mut canonical_roots: HashMap<PathBuf, PathBuf> = HashMap::new();
                while let Ok(req) = rx_req.recv() {
                    let image = (|| -> Option<(Vec<u8>, [usize; 2])> {
                        let canon_root = if let Some(existing) = canonical_roots.get(&req.previews_root) {
                            existing.clone()
                        } else {
                            let c = fs::canonicalize(&req.previews_root).ok()?;
                            canonical_roots.insert(req.previews_root.clone(), c.clone());
                            c
                        };
                        let candidate = canon_root
                            .join(&req.sha256)
                            .join(format!("{}.png", req.guid))
                            .canonicalize()
                            .ok()?;
                        if !candidate.starts_with(&canon_root)
                            || candidate.metadata().ok()?.len() > MAX_PREVIEW_BYTES
                        {
                            return None;
                        }
                        let bytes = fs::read(candidate).ok()?;
                        let decoded = image::load_from_memory(&bytes).ok()?;
                        let (width, height) = (decoded.width(), decoded.height());
                        if width == 0 || height == 0 || width > 2048 || height > 2048 {
                            return None;
                        }
                        let thumbnail = decoded.thumbnail(PREVIEW_THUMBNAIL_SIZE.0, PREVIEW_THUMBNAIL_SIZE.1).to_rgba8();
                        let size = [thumbnail.width() as usize, thumbnail.height() as usize];
                        Some((thumbnail.into_raw(), size))
                    })();
                    if tx_res
                        .send(PreviewResponse {
                            sha256: req.sha256,
                            guid: req.guid,
                            image,
                        })
                        .is_err()
                    {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .ok();
        Self {
            tx_req,
            rx_res,
            pending: HashSet::new(),
            cache: HashMap::new(),
            previews_root: None,
            variant_previews_root: None,
            clock: 0,
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    fn evict_old_previews(&mut self) {
        while self.cache.len() > MAX_PREVIEW_CACHE_ENTRIES {
            let oldest = self.cache.iter().filter_map(|(key, entry)| {
                let last_used = match entry {
                    CachedPreview::Loading => return None,
                    CachedPreview::Missing { last_used } | CachedPreview::Ready { last_used, .. } => *last_used,
                };
                Some((key.clone(), last_used))
            }).min_by_key(|(_, last_used)| *last_used).map(|(key, _)| key);
            if let Some(key) = oldest {
                self.cache.remove(&key);
            } else {
                break;
            }
        }
    }

    fn reset_root(&mut self, duckdb_path: Option<&Path>, variant_root: Option<&Path>) {
        let new_root = duckdb_path.and_then(|p| p.parent()).map(|d| d.join("sources/previews"));
        let new_variant = variant_root.map(Path::to_path_buf);
        if self.previews_root != new_root || self.variant_previews_root != new_variant {
            self.previews_root = new_root;
            self.variant_previews_root = new_variant;
            self.cache.clear();
            self.pending.clear();
        }
    }

    fn drain(&mut self, ctx: &egui::Context) {
        for _ in 0..PREVIEW_UPLOAD_BUDGET_PER_FRAME {
            let Ok(res) = self.rx_res.try_recv() else {
                break;
            };
            let key = (res.sha256.clone(), res.guid.clone());
            self.pending.remove(&key);
            let last_used = self.next_tick();
            if let Some((rgba, size)) = res.image {
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                let texture = ctx.load_texture(
                    format!("prefab-{}-{}", res.sha256, res.guid),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                self.cache.insert(key, CachedPreview::Ready { texture, last_used });
            } else {
                self.cache.insert(key, CachedPreview::Missing { last_used });
            }
            self.evict_old_previews();
        }
        if !self.pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    fn get_or_request_at(&mut self, root_dir: Option<PathBuf>, folder: &str, stem: &str, visible: bool) -> PreviewLookup {
        let key = (folder.to_owned(), stem.to_owned());
        let last_used = self.next_tick();
        if let Some(cached) = self.cache.get_mut(&key) {
            return match cached {
                CachedPreview::Loading => PreviewLookup::Loading,
                CachedPreview::Missing { last_used: used } => {
                    *used = last_used;
                    PreviewLookup::Unavailable
                }
                CachedPreview::Ready { texture, last_used: used } => {
                    *used = last_used;
                    PreviewLookup::Ready(texture.id())
                }
            };
        }
        if !visible {
            return PreviewLookup::NotRequested;
        }
        if self.pending.len() >= MAX_PENDING_PREVIEWS {
            return PreviewLookup::Loading;
        }
        let Some(root) = root_dir else {
            self.cache.insert(key, CachedPreview::Missing { last_used });
            return PreviewLookup::Unavailable;
        };
        self.pending.insert(key.clone());
        self.cache.insert(key.clone(), CachedPreview::Loading);
        if self.tx_req.send(PreviewRequest {
            sha256: key.0.clone(),
            guid: key.1.clone(),
            previews_root: root,
        }).is_err() {
            self.pending.remove(&key);
            self.cache.insert(key, CachedPreview::Missing { last_used });
            return PreviewLookup::Unavailable;
        }
        PreviewLookup::Loading
    }

    fn get_or_request(&mut self, package_sha256: &str, prefab: &PrefabCandidate, visible: bool) -> PreviewLookup {
        if prefab.preview_png != Some(true)
            || package_sha256.len() != 64
            || prefab.guid.len() != 32
            || !package_sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || !prefab.guid.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return PreviewLookup::NotPresent;
        }
        self.get_or_request_at(self.previews_root.clone(), package_sha256, &prefab.guid, visible)
    }

    fn get_or_request_variant_angle(&mut self, selection_id: &str, angle: &str, visible: bool) -> PreviewLookup {
        if uuid::Uuid::parse_str(selection_id).is_err()
            || !matches!(angle, "front" | "diagonal" | "back" | "feet")
        {
            return PreviewLookup::NotPresent;
        }
        let available = self
            .variant_previews_root
            .as_ref()
            .is_some_and(|root| root.join(selection_id).join(format!("{angle}.png")).is_file());
        if !available {
            return PreviewLookup::NotPresent;
        }
        self.get_or_request_at(self.variant_previews_root.clone(), selection_id, angle, visible)
    }

    fn get_or_request_expression_preview(
        &mut self,
        selection_id: &str,
        file_stem: &str,
        visible: bool,
    ) -> PreviewLookup {
        let valid_id = uuid::Uuid::parse_str(selection_id)
            .is_ok_and(|u| u.to_string() == selection_id);
        let valid_stem = file_stem == "face"
            || file_stem
                .strip_prefix("expression_")
                .is_some_and(|digits| {
                    !digits.is_empty()
                        && digits.len() <= 4
                        && digits.bytes().all(|b| b.is_ascii_digit())
                        && digits.parse::<u32>().is_ok_and(|n| n > 0 && n <= 9999)
                });
        if !valid_id || !valid_stem {
            return PreviewLookup::NotPresent;
        }
        let available = self.variant_previews_root.as_ref().is_some_and(|root| {
            root.join(selection_id)
                .join(format!("{file_stem}.png"))
                .is_file()
        });
        if !available {
            return PreviewLookup::NotPresent;
        }
        self.get_or_request_at(
            self.variant_previews_root.clone(),
            selection_id,
            file_stem,
            visible,
        )
    }
}

fn atomic_json(path: &Path, value: &Value, replace: bool) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing parent")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(file.as_file_mut(), value).map_err(|e| e.to_string())?;
    file.as_file_mut().flush().map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    if replace {
        file.persist(path).map_err(|e| e.to_string())?;
    } else {
        file.persist_noclobber(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[derive(Default)]
struct InputChanges {
    changed_at: Option<Instant>,
    error: Option<String>,
    suppress_project_until: Option<Instant>,
}

impl InputChanges {
    fn record_change(&mut self, is_project_path: bool, now: Instant) -> bool {
        if is_project_path && self.suppress_project_until.is_some_and(|until| now < until) {
            return false;
        }
        self.changed_at = Some(now);
        true
    }

    fn clear_after_task(&mut self, now: Instant) {
        self.changed_at = None;
        self.suppress_project_until = Some(now + Duration::from_millis(750));
    }

    fn allow_project_changes(&mut self) {
        self.suppress_project_until = None;
    }
}

fn should_clear_input_watch_after_task(task: &str) -> bool {
    matches!(
        task,
        "refresh-catalog"
            | "reconcile-uploads"
            | "create-avatar"
            | "recover-attempt"
            | "propose"
            | "cancel-avatar-request"
            | "archive-stopped-requests"
            | "dismiss-avatar-upload"
            | "approve-avatar-visual"
            | "propose-edit"
    )
}

fn create_avatar_task_args(selection_id: Option<&str>) -> Vec<String> {
    match selection_id {
        Some(id) => vec!["--".into(), "--selection-id".into(), id.into()],
        None => Vec::new(),
    }
}

fn create_avatar_batch_task_args(selection_ids: &[String]) -> Vec<String> {
    if selection_ids.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["--".to_owned()];
    for id in selection_ids {
        args.push("--selection-id".to_owned());
        args.push(id.clone());
    }
    args
}

fn create_avatar_unity_only_task_args(selection_id: &str) -> Vec<String> {
    vec![
        "--".into(),
        "--selection-id".into(),
        selection_id.into(),
        "--unity-only".into(),
    ]
}

struct RunningTask {
    rx: mpsc::Receiver<std::io::Result<std::process::ExitStatus>>,
    log: tempfile::NamedTempFile,
    task: &'static str,
    args: Vec<String>,
    started_at: Instant,
}

impl RunningTask {
    fn spawn(
        mut child: Child,
        log: tempfile::NamedTempFile,
        task: &'static str,
        args: Vec<String>,
        ctx: egui::Context,
    ) -> Result<Self, String> {
        let started_at = Instant::now();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name(format!("kaihen-task-waiter-{task}"))
            .spawn(move || {
                let result = loop {
                    match child.try_wait() {
                        Ok(Some(status)) => break Ok(status),
                        Ok(None) => {
                            ctx.request_repaint();
                            std::thread::sleep(Duration::from_millis(250));
                        }
                        Err(err) => break Err(err),
                    }
                };
                drop(child);
                let _ = tx.send(result);
                ctx.request_repaint();
            })
            .map_err(|e| format!("タスク監視スレッドを起動できません: {e}"))?;
        Ok(Self { rx, log, task, args, started_at })
    }
}

/// Estimate a task duration from existing request/result file mtimes without
/// adding a new ledger. Pairs are matched by selection ID; non-positive or
/// implausibly long samples are ignored.
fn estimate_task_duration_from_history(project_root: &Path) -> Option<Duration> {
    let requests = project_root.join(".kaihenfactory/requests");
    let results = project_root.join(".kaihenfactory/results");
    let entries = fs::read_dir(&results).ok()?;
    let mut samples: Vec<(std::time::SystemTime, Duration)> = Vec::new();
    for entry in entries.flatten() {
        let result_path = entry.path();
        if result_path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(name) = result_path.file_name() else { continue };
        let request_path = requests.join(name);
        let (Ok(req_meta), Ok(res_meta)) = (fs::metadata(&request_path), fs::metadata(&result_path)) else {
            continue;
        };
        let (Ok(req_time), Ok(res_time)) = (req_meta.modified(), res_meta.modified()) else {
            continue;
        };
        let Ok(diff) = res_time.duration_since(req_time) else { continue };
        if diff.is_zero() || diff > Duration::from_secs(6 * 60 * 60) {
            continue;
        }
        samples.push((res_time, diff));
    }
    if samples.is_empty() {
        return None;
    }
    samples.sort_by(|a, b| b.0.cmp(&a.0));
    let recent = &samples[..samples.len().min(10)];
    let total_nanos: u128 = recent.iter().map(|(_, d)| d.as_nanos()).sum();
    let avg = Duration::from_nanos((total_nanos / recent.len() as u128) as u64);
    Some(avg)
}

fn format_duration_jp(duration: Duration) -> String {
    let secs = duration.as_secs();
    if secs >= 60 {
        let mins = secs / 60;
        let rem = secs % 60;
        if rem == 0 {
            format!("{mins}分")
        } else {
            format!("{mins}分{rem}秒")
        }
    } else {
        format!("{secs}秒")
    }
}

fn failure_resume_condition(phase: StatusPhase, active_attempt: bool, status: &str) -> String {
    if active_attempt {
        return "前回の未完了作業を元に戻してから再同期してください。".to_owned();
    }
    let human = sanitize_user_message(status);
    if phase == StatusPhase::NetworkFailure {
        return "ネットワーク・プロキシ設定を確認してから再同期してください。".to_owned();
    }
    if human.contains("Unity Editor") {
        return "Unity Editorを閉じてから再試行してください。".to_owned();
    }
    if human.contains("更新先") {
        return "更新先の候補を確認してから再試行してください。".to_owned();
    }
    if human.contains("前提条件") {
        return "表示された再開条件を解消してから再試行してください。".to_owned();
    }
    if human.contains("別の処理") {
        return "実行中の処理が完了してから再試行してください。".to_owned();
    }
    "原因を解消してから「再診断して修復」または「再同期」をお試しください。".to_owned()
}

struct InputWatch {
    _watcher: notify::RecommendedWatcher,
    changes: Arc<Mutex<InputChanges>>,
}

impl InputWatch {
    fn new(booth: &Path, project: &Path, config: &Value, ctx: egui::Context) -> Result<Self, String> {
        let booth = fs::canonicalize(booth).map_err(|e| e.to_string())?;
        let project_parent = project.parent().ok_or("Missing project parent")?;
        let parent = project_parent.ancestors().find(|p| p.is_dir()).ok_or("Missing workspace root")?;
        let project = fs::canonicalize(parent)
            .map_err(|e| e.to_string())?
            .join(project.strip_prefix(parent).map_err(|e| e.to_string())?);
        let project_tracked: Vec<PathBuf> = [
            ".kaihenfactory/requests",
            ".kaihenfactory/results",
            ".kaihenfactory/events",
            "Assets/KaihenFactory/Prefabs",
            "Assets/Uploader/KaihenFactory",
        ]
        .iter()
        .map(|p| project.join(p))
        .collect();
        let mut external_tracked: Vec<PathBuf> = vec![booth.clone()];
        let mut roots = vec![booth.clone(), fs::canonicalize(parent).map_err(|e| e.to_string())?];
        let db = match config.get("booth_library_db") {
            Some(value) if !value.is_null() => {
                let path = PathBuf::from(value.as_str().ok_or("Invalid booth_library_db")?);
                if !path.is_absolute() {
                    return Err("booth_library_db must be absolute".into());
                }
                Some(path)
            }
            _ => std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("pm.booth.library-manager/data.db")),
        };
        if let Some(db) = db {
            let parent = db
                .parent()
                .and_then(|p| p.ancestors().find(|p| p.is_dir()))
                .ok_or("Missing BOOTH database parent")?;
            let root = fs::canonicalize(parent).map_err(|e| e.to_string())?;
            let db = root.join(db.strip_prefix(parent).map_err(|e| e.to_string())?);
            let mut wal = db.as_os_str().to_os_string();
            wal.push("-wal");
            external_tracked.extend([db, PathBuf::from(wal)]);
            roots.push(root);
        }
        let changes = Arc::new(Mutex::new(InputChanges::default()));
        let shared = Arc::clone(&changes);
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(mut state) = shared.lock() {
                let mut wake = false;
                match event {
                    Ok(event) if !matches!(event.kind, EventKind::Access(_)) => {
                        let structure = matches!(
                            event.kind,
                            EventKind::Create(_)
                                | EventKind::Remove(_)
                                | EventKind::Modify(notify::event::ModifyKind::Name(_))
                        );
                        let is_external = event.need_rescan()
                            || event.paths.iter().any(|path| {
                                external_tracked
                                    .iter()
                                    .any(|p| path.starts_with(p) || (structure && p.starts_with(path)))
                            });
                        let is_project = !is_external
                            && event.paths.iter().any(|path| {
                                project_tracked
                                    .iter()
                                    .any(|p| path.starts_with(p) || (structure && p.starts_with(path)))
                            });
                        if is_external {
                            wake = state.record_change(false, Instant::now());
                        } else if is_project {
                            wake = state.record_change(true, Instant::now());
                        }
                    }
                    Ok(_) => {}
                    Err(error) => {
                        state.error = Some(error.to_string());
                        wake = true;
                    }
                }
                if wake {
                    ctx.request_repaint();
                }
            }
        })
        .map_err(|e| e.to_string())?;
        roots.sort_by_key(|p| p.components().count());
        let mut watched: Vec<PathBuf> = Vec::new();
        for root in roots {
            if watched.iter().any(|p| root.starts_with(p)) {
                continue;
            }
            watcher.watch(&root, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
            watched.push(root);
        }
        Ok(Self {
            _watcher: watcher,
            changes,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverrideKind {
    BlendShape,
    Toggle,
    MaterialColor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum FitMode {
    #[default]
    Native,
    MochiFitter,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct ItemFitDraft {
    fit_mode: FitMode,
    source_character: String,
    target_character: String,
    profile_id: String,
}

impl ItemFitDraft {
    fn missing_conversion_characters(&self) -> Option<&'static str> {
        if self.fit_mode != FitMode::MochiFitter {
            return None;
        }
        match (self.source_character.trim().is_empty(), self.target_character.trim().is_empty()) {
            (true, true) => Some("変換元と変換先"),
            (true, false) => Some("変換元"),
            (false, true) => Some("変換先"),
            (false, false) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RouteTier {
    Confirmed,
    Listed,
    ConvertiblePrepared,
    ConvertibleMissing,
    Unconfirmed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ItemRouteInfo {
    tier: RouteTier,
    fit_mode: FitMode,
    source_character: String,
    target_character: String,
    profile_id: String,
    evidence: String,
    profile_guidance: String,
    manual_override: bool,
}

impl Default for ItemRouteInfo {
    fn default() -> Self {
        Self {
            tier: RouteTier::Unconfirmed,
            fit_mode: FitMode::Native,
            source_character: String::new(),
            target_character: String::new(),
            profile_id: String::new(),
            evidence: "対応実績が未確認です。Step 3で明示的に確認してください。".into(),
            profile_guidance: String::new(),
            manual_override: false,
        }
    }
}

impl ItemRouteInfo {
    fn missing_profile(&self) -> bool {
        self.tier == RouteTier::ConvertibleMissing
    }

    fn auto_confirmed(&self) -> bool {
        !self.manual_override
            && matches!(
                self.tier,
                RouteTier::Confirmed | RouteTier::ConvertiblePrepared
            )
    }
}

fn route_tier_rank(row: &Value) -> u8 {
    match row["compatibility_tier"].as_str() {
        Some("confirmed") => 40,
        Some("listed") => 30,
        Some("convertible") => {
            let prepared = row["mochifitter_profiles_owned"].as_bool() == Some(true)
                || (row["source_profile_owned"].as_bool() == Some(true)
                    && row["target_profile_owned"].as_bool() == Some(true));
            if prepared {
                20
            } else {
                10
            }
        }
        _ => 0,
    }
}

fn item_route_from_combination_row(row: &Value) -> ItemRouteInfo {
    let tier = match row["compatibility_tier"].as_str() {
        Some("confirmed") => RouteTier::Confirmed,
        Some("listed") => RouteTier::Listed,
        Some("convertible") => {
            let prepared = row["mochifitter_profiles_owned"].as_bool() == Some(true)
                || (row["source_profile_owned"].as_bool() == Some(true)
                    && row["target_profile_owned"].as_bool() == Some(true));
            if prepared {
                RouteTier::ConvertiblePrepared
            } else {
                RouteTier::ConvertibleMissing
            }
        }
        _ => RouteTier::Unconfirmed,
    };
    let fit_mode = if tier == RouteTier::ConvertiblePrepared
        || tier == RouteTier::ConvertibleMissing
        || row["fit_mode"].as_str() == Some("mochifitter")
    {
        FitMode::MochiFitter
    } else {
        FitMode::Native
    };
    let source_character = row["source_character"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_owned();
    let target_character = row["target_character"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_owned();
    let profile_id = row["profile_id"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_owned();
    let evidence = row["evidence"].as_str().unwrap_or("").trim().to_owned();
    let profile_guidance = match tier {
        RouteTier::ConvertiblePrepared => format!(
            "変換プロファイル準備済み: {source_character} → {target_character}（Profile {profile_id}）。左の「もちふぃった～プロファイル」で適用内容を確認できます。"
        ),
        RouteTier::ConvertibleMissing => {
            "変換元プロファイルが未導入です。左の「もちふぃった～プロファイル」から取得し、Unityプロジェクトへ導入・適用してから再同期してください。".to_owned()
        }
        RouteTier::Confirmed => {
            if fit_mode == FitMode::MochiFitter {
                format!(
                    "過去の成功設定を復元: {source_character} → {target_character}（Profile {profile_id}）"
                )
            } else {
                "過去の成功実績から通常適用を自動選択しました。".to_owned()
            }
        }
        RouteTier::Listed => {
            "商品記載の通常適用候補です。Step 3で対応を確認してから保存します。".to_owned()
        }
        RouteTier::Unconfirmed => {
            "対応情報の記載がありません。Step 3で対応を確認してから保存します。".to_owned()
        }
    };
    ItemRouteInfo {
        tier,
        fit_mode,
        source_character,
        target_character,
        profile_id,
        evidence,
        profile_guidance,
        manual_override: false,
    }
}

fn best_combination_row<'a>(
    combinations: &'a [Value],
    avatar_key: &str,
    item_key: &str,
    selected_item_guid: Option<&str>,
) -> Option<&'a Value> {
    let mut best: Option<(u8, u8, &'a Value)> = None;
    for row in combinations {
        if row["avatar_product_key"].as_str() != Some(avatar_key)
            || row["item_product_key"].as_str() != Some(item_key)
        {
            continue;
        }
        let rank = route_tier_rank(row);
        if rank == 0 {
            continue;
        }
        let guid_match = selected_item_guid.is_some_and(|guid| {
            row["item_prefab_guid"]
                .as_str()
                .is_some_and(|g| g.eq_ignore_ascii_case(guid))
        });
        let score = (rank, u8::from(guid_match));
        if best.as_ref().map(|(r, g, _)| score > (*r, *g)).unwrap_or(true) {
            best = Some((score.0, score.1, row));
        }
    }
    best.map(|(_, _, row)| row)
}

fn route_for_pair(
    combinations: &[Value],
    avatar_key: &str,
    item_key: &str,
    selected_item_guid: Option<&str>,
    legacy_listed: bool,
) -> ItemRouteInfo {
    if let Some(row) = best_combination_row(combinations, avatar_key, item_key, selected_item_guid) {
        return item_route_from_combination_row(row);
    }
    if legacy_listed {
        return ItemRouteInfo {
            tier: RouteTier::Listed,
            fit_mode: FitMode::Native,
            evidence: "商品記載の対応候補（旧対応表）".into(),
            profile_guidance: "商品記載の通常適用候補です。Step 3で対応を確認してから保存します。".into(),
            ..ItemRouteInfo::default()
        };
    }
    ItemRouteInfo::default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProposalReadiness {
    Actionable,
    NeedsConfirmation,
    MissingProfile,
}

fn proposal_readiness(row: &Value) -> ProposalReadiness {
    if row["actionable_now"].as_bool() == Some(true) {
        ProposalReadiness::Actionable
    } else if row["conversion_required"].as_bool() == Some(true)
        && row["conversion_prepared"].as_bool() != Some(true)
    {
        ProposalReadiness::MissingProfile
    } else {
        ProposalReadiness::NeedsConfirmation
    }
}

fn proposal_missing_conditions(row: &Value) -> String {
    let conv = row["conversion_required"].as_bool() == Some(true);
    if conv {
        let src = row["source_character"].as_str().unwrap_or("").trim();
        let dst = row["target_character"].as_str().unwrap_or("").trim();
        let prof = row["profile_id"].as_str().unwrap_or("").trim();
        let pair = if !src.is_empty() && !dst.is_empty() {
            if prof.is_empty() {
                format!("{src} → {dst}")
            } else {
                format!("{src} → {dst}（Profile {prof}）")
            }
        } else {
            "変換元・変換先".to_owned()
        };
        format!(
            "必要なプロファイルが未導入です: {pair}。左の「もちふぃった～プロファイル」から取得し、Unityプロジェクトへ導入して再同期してください。"
        )
    } else {
        "必要な資産・プロファイルの準備ができていないため開始できません。".to_owned()
    }
}

fn proposal_confirmation_reason(row: &Value) -> String {
    if let Some(first) = row["caveats"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        format!("{first}。対応を確認してから試着してください。")
    } else {
        "対応実績が未確認です。対応を確認してから試着してください。".to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProposalTryonPlan {
    task: &'static str,
    args: Vec<String>,
    selection_id: String,
    saved_message: String,
    center_tab: &'static str,
    opens_unity_review: bool,
    registers_cau_selection: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TryonTrayEntry {
    id: u64,
    proposal: Value,
    confirm_unproven: bool,
    selection_id: Option<String>,
    last_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrayEntryView {
    title: String,
    status_label: String,
    tone: theme::Tone,
    cause: Option<String>,
    failed: bool,
}

#[derive(Default)]
struct TrayUiActions {
    batch_requested: bool,
    clear_requested: bool,
    remove_entry: Option<u64>,
    retry_entry: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ComparisonCandidate {
    selection_id: String,
    title: String,
    upload: Value,
    request: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ComparisonDiffField {
    label: &'static str,
    values: Vec<String>,
    differs: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ComparisonColumnSpec {
    selection_id: String,
    title: String,
    angle: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum ComparisonLayout {
    #[default]
    TwoUp,
    FourUp,
}

impl ComparisonLayout {
    fn columns(self) -> usize {
        match self {
            Self::TwoUp => 2,
            Self::FourUp => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum TryonAngle {
    #[default]
    Front,
    Diagonal,
    Back,
    Feet,
}

impl TryonAngle {
    const ALL: [Self; 4] = [Self::Front, Self::Diagonal, Self::Back, Self::Feet];

    fn key(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Diagonal => "diagonal",
            Self::Back => "back",
            Self::Feet => "feet",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Front => "正面",
            Self::Diagonal => "斜め",
            Self::Back => "背面",
            Self::Feet => "足元",
        }
    }
}

fn comparison_items_label(request: Option<&Value>, upload: &Value, products: &[Product]) -> String {
    let mut names: Vec<String> = Vec::new();
    if let Some(items) = request.and_then(|row| row["items"].as_array()) {
        for item in items {
            let key = item["product_key"].as_str().unwrap_or("");
            let name = products
                .iter()
                .find(|p| p.product_key == key && p.can_item())
                .map(|p| p.name.trim().to_owned())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    item["display_name"]
                        .as_str()
                        .or_else(|| item["name"].as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .or_else(|| {
                    if key.is_empty() {
                        None
                    } else {
                        let cleaned = strip_internal_identifiers(key);
                        (!cleaned.is_empty() && cleaned != "（ID省略）").then_some(cleaned)
                    }
                });
            if let Some(name) = name {
                names.push(name);
            }
        }
        if !names.is_empty() {
            return names.join("＋");
        }
        if items.is_empty() {
            return "アバター単体".to_owned();
        }
    }
    upload_card_display_name(upload, "アバター単体")
}

fn comparison_fit_label(request: Option<&Value>) -> String {
    let Some(req) = request else {
        return "通常適用 (native)".to_owned();
    };
    let fit = req["fit_mode"].as_str().unwrap_or("native");
    if fit.eq_ignore_ascii_case("mochifitter") {
        let src = req["source_character"].as_str().unwrap_or("").trim();
        let dst = req["target_character"].as_str().unwrap_or("").trim();
        let prof = req["profile_id"].as_str().unwrap_or("").trim();
        if src.is_empty() && dst.is_empty() {
            "MochiFitter変換".to_owned()
        } else if prof.is_empty() {
            format!("MochiFitter変換（{src} → {dst}）")
        } else {
            format!("MochiFitter変換（{src} → {dst} / Profile {prof}）")
        }
    } else {
        "通常適用 (native)".to_owned()
    }
}

fn comparison_platforms_label(request: Option<&Value>, upload: &Value) -> String {
    if let Some(platforms) = request
        .and_then(|row| row["platforms"].as_array())
        .filter(|a| !a.is_empty())
    {
        let names: Vec<String> = platforms
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty())
            .collect();
        if !names.is_empty() {
            return names.join(" / ");
        }
    }
    upload["platform"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_uppercase())
        .unwrap_or_else(|| "Platform未確認".to_owned())
}

fn comparison_visibility_label(request: Option<&Value>, upload: &Value) -> String {
    let raw = request
        .and_then(|row| row["visibility"].as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| upload["visibility"].as_str())
        .unwrap_or("");
    cau_review_visibility_label(raw)
}

fn comparison_adjustments_label(request: Option<&Value>) -> String {
    let Some(req) = request else {
        return "調整なし".to_owned();
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(overrides) = req["overrides"].as_array().filter(|a| !a.is_empty()) {
        let mut kinds: Vec<String> = Vec::new();
        for ov in overrides {
            let kind = match ov["kind"].as_str().unwrap_or("") {
                "blendshape" => "シェイプキー",
                "toggle" => "表示切替",
                "material_color" => "色",
                "" => continue,
                other => other,
            };
            if !kinds.iter().any(|k| k == kind) {
                kinds.push(kind.to_owned());
            }
        }
        if kinds.is_empty() {
            parts.push(format!("調整{}件", overrides.len()));
        } else {
            parts.push(format!("{} {}件", kinds.join("・"), overrides.len()));
        }
    }
    if let Some(removed) = req["remove_objects"].as_array().filter(|a| !a.is_empty()) {
        parts.push(format!("オブジェクト除去{}件", removed.len()));
    }
    if let Some(offset) = req["floor_adjust_offset"].as_f64().filter(|v| v.is_finite()) {
        parts.push(format!("床調整 {offset:+.2}m"));
    }
    if req["strip_base_clothing"].as_bool() == Some(true) {
        parts.push("素体衣装を自動除去".to_owned());
    }
    if let Some(removed) = req["mod_base_remove_objects"].as_array().filter(|a| !a.is_empty()) {
        parts.push(format!("ModBase除去{}件", removed.len()));
    }
    if let Some(keep) = req["mod_base_keep_objects"].as_array().filter(|a| !a.is_empty()) {
        parts.push(format!("ModBase保持{}件", keep.len()));
    }
    if let Some(items) = req["items"].as_array() {
        let removed: usize = items
            .iter()
            .map(|item| item["remove_objects"].as_array().map(Vec::len).unwrap_or(0))
            .sum();
        if removed > 0 {
            parts.push(format!("衣装パーツ除去{removed}件"));
        }
    }
    if parts.is_empty() {
        "調整なし".to_owned()
    } else {
        parts.join(" / ")
    }
}

fn comparison_status_label(upload: &Value) -> String {
    if let Some(label) = upload["display_status_label"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return label.to_owned();
    }
    if let Some(label) = upload["progress_label"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return label.to_owned();
    }
    match upload["state"].as_str().unwrap_or("") {
        "pending" => "試着作成待ち",
        "stopped" => "作成停止",
        "compatibility_unconfirmed" => "試着確認待ち",
        "output_missing" => "出力要確認",
        "cau_registered" => "CAU準備完了",
        "upload_review_required" => "外観要確認",
        "upload_confirmed_cau" | "upload_confirmed_manual" => "アップロード済み",
        _ => "状態不明",
    }
    .to_owned()
}

fn comparison_diff_fields(
    candidates: &[ComparisonCandidate],
    products: &[Product],
) -> Vec<ComparisonDiffField> {
    if candidates.is_empty() {
        return Vec::new();
    }
    let rows: Vec<Vec<(&'static str, String)>> = candidates
        .iter()
        .map(|cand| {
            let req = cand.request.as_ref();
            vec![
                ("衣装", comparison_items_label(req, &cand.upload, products)),
                ("適用方式", comparison_fit_label(req)),
                ("対象Platform", comparison_platforms_label(req, &cand.upload)),
                ("公開設定", comparison_visibility_label(req, &cand.upload)),
                ("調整", comparison_adjustments_label(req)),
                ("状態", comparison_status_label(&cand.upload)),
            ]
        })
        .collect();
    let mut fields = Vec::with_capacity(rows[0].len());
    for idx in 0..rows[0].len() {
        let label = rows[0][idx].0;
        let values: Vec<String> = rows.iter().map(|r| r[idx].1.clone()).collect();
        let differs = values.iter().skip(1).any(|value| value != &values[0]);
        fields.push(ComparisonDiffField {
            label,
            values,
            differs,
        });
    }
    fields
}

fn comparison_column_specs(
    candidates: &[ComparisonCandidate],
    layout: ComparisonLayout,
    angle: TryonAngle,
) -> Vec<ComparisonColumnSpec> {
    candidates
        .iter()
        .take(layout.columns())
        .map(|cand| ComparisonColumnSpec {
            selection_id: cand.selection_id.clone(),
            title: cand.title.clone(),
            angle: angle.key(),
        })
        .collect()
}

fn resolve_restored_item_fit(
    item: &Value,
    has_per_item_fit: bool,
    req_fit: &str,
    req_src: &str,
    req_dst: &str,
    req_prof: &str,
) -> ItemFitDraft {
    let item_fit_str = if has_per_item_fit {
        item["fit_mode"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or("native")
    } else {
        req_fit
    };
    if !item_fit_str.eq_ignore_ascii_case("mochifitter") {
        return ItemFitDraft::default();
    }
    if has_per_item_fit {
        ItemFitDraft {
            fit_mode: FitMode::MochiFitter,
            source_character: item["source_character"].as_str().unwrap_or("").trim().to_owned(),
            target_character: item["target_character"].as_str().unwrap_or("").trim().to_owned(),
            profile_id: item["profile_id"].as_str().unwrap_or("").trim().to_owned(),
        }
    } else {
        ItemFitDraft {
            fit_mode: FitMode::MochiFitter,
            source_character: req_src.trim().to_owned(),
            target_character: req_dst.trim().to_owned(),
            profile_id: req_prof.trim().to_owned(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisibilityMode {
    Private,
    Preserve,
}

impl VisibilityMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Preserve => "preserve",
        }
    }
}

fn normalize_object_path(raw: &str) -> Result<Option<String>, String> {
    let cleaned = raw.trim().replace('\\', "/").trim_matches('/').to_owned();
    if cleaned.is_empty() {
        return Ok(None);
    }
    if cleaned.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..") {
        return Err(format!("無効なオブジェクトパスです: {raw}"));
    }
    Ok(Some(cleaned))
}

fn parse_object_path_list(input: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for part in input.split([',', '\n', ';']) {
        if let Some(cleaned) = normalize_object_path(part)? {
            out.push(cleaned);
        }
    }
    Ok(out)
}

fn append_csv_token(buf: &mut String, token: &str) {
    let existing: Vec<&str> = buf
        .split([',', '\n', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if existing.iter().any(|&s| s == token) {
        return;
    }
    if !buf.trim().is_empty() {
        if !buf.trim_end().ends_with(',') {
            buf.push_str(", ");
        } else if !buf.ends_with(' ') {
            buf.push(' ');
        }
    }
    buf.push_str(token);
}

#[derive(Clone)]
struct OverrideDraft {
    kind: OverrideKind,
    target_path: String,
    name: String,
    value: f32,
    enabled: bool,
    color: [u8; 4],
}

impl OverrideDraft {
    fn new(kind: OverrideKind) -> Self {
        Self {
            kind,
            target_path: String::new(),
            name: if kind == OverrideKind::MaterialColor {
                "_Color".to_owned()
            } else {
                String::new()
            },
            value: 100.0,
            enabled: true,
            color: [255, 255, 255, 255],
        }
    }
}

fn serialize_modifications(
    remove_objects_input: &str,
    enable_floor_adjust: bool,
    floor_adjust_offset: f32,
    overrides_draft: &[OverrideDraft],
) -> Result<(Vec<String>, Option<f32>, Vec<Value>), String> {
    let remove_objects = parse_object_path_list(remove_objects_input)?;
    let floor_offset = if enable_floor_adjust {
        if !floor_adjust_offset.is_finite() || floor_adjust_offset.abs() > 2.0 {
            return Err("足元調整オフセットは -2.0m〜+2.0m の範囲で指定してください".into());
        }
        Some(floor_adjust_offset)
    } else {
        None
    };
    let mut overrides = Vec::with_capacity(overrides_draft.len());
    for entry in overrides_draft {
        let target = normalize_object_path(&entry.target_path)?.unwrap_or_default();
        match entry.kind {
            OverrideKind::BlendShape => {
                let name = entry.name.trim();
                if name.is_empty() {
                    return Err("BlendShape名を入力してください".into());
                }
                if !entry.value.is_finite() || !(0.0..=100.0).contains(&entry.value) {
                    return Err("BlendShapeの値は 0〜100 の範囲にしてください".into());
                }
                overrides.push(json!({
                    "kind": "blendshape",
                    "target_path": target,
                    "name": name,
                    "value": entry.value,
                }));
            }
            OverrideKind::Toggle => {
                if target.is_empty() {
                    return Err("Toggleの対象パス/オブジェクト名を入力してください".into());
                }
                overrides.push(json!({
                    "kind": "toggle",
                    "target_path": target,
                    "enabled": entry.enabled,
                }));
            }
            OverrideKind::MaterialColor => {
                if target.is_empty() {
                    return Err("MaterialColorの対象Rendererパス/オブジェクト名を入力してください".into());
                }
                let prop = entry.name.trim();
                let rgba = entry.color.map(|c| (f64::from(c) / 255.0 * 1000.0).round() / 1000.0);
                overrides.push(json!({
                    "kind": "material_color",
                    "target_path": target,
                    "name": prop,
                    "rgba": rgba,
                }));
            }
        }
    }
    Ok((remove_objects, floor_offset, overrides))
}

const EXPRESSION_DEFAULT_UNAVAILABLE_REASON: &str =
    "表情プレビューを生成できませんでした（Face Emoが初期化されていないか、表情キャプチャを利用できません）";

#[derive(Clone, Debug, PartialEq)]
struct ExpressionPresetView {
    id: String,
    display_name: String,
    preview_stem: String,
    overrides: Vec<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct ExpressionGalleryView {
    available: bool,
    status: String,
    reason: String,
    skipped_reasons: Vec<String>,
    face_stem: Option<String>,
    presets: Vec<ExpressionPresetView>,
}

fn sanitized_expression_text(raw: &str) -> String {
    strip_internal_identifiers(raw.trim())
}

fn expression_preview_file_stem(
    selection_id: &str,
    raw_path: &str,
    allow_face: bool,
) -> Option<String> {
    let canonical_id = uuid::Uuid::parse_str(selection_id).ok()?.to_string();
    if canonical_id != selection_id {
        return None;
    }
    let normalized = raw_path.trim().replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains("..") {
        return None;
    }
    let prefix = format!(".kaihenfactory/previews/{selection_id}/");
    let file = normalized.strip_prefix(&prefix)?;
    if file.contains('/') {
        return None;
    }
    if file == "face.png" {
        return allow_face.then(|| "face".to_owned());
    }
    let stem = file.strip_suffix(".png")?;
    let digits = stem.strip_prefix("expression_")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let index: u32 = digits.parse().ok()?;
    if index == 0 || index > 9999 {
        return None;
    }
    Some(stem.to_owned())
}

fn expression_override_identity(ov: &Value) -> Option<(String, String, String)> {
    let kind = ov["kind"].as_str()?.trim().to_ascii_lowercase();
    if !matches!(kind.as_str(), "blendshape" | "toggle" | "material_color") {
        return None;
    }
    let target = ov["target_path"]
        .as_str()
        .unwrap_or("")
        .trim()
        .replace('\\', "/")
        .trim_matches('/')
        .to_owned();
    let name = match kind.as_str() {
        "blendshape" | "material_color" => ov["name"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_owned(),
        _ => String::new(),
    };
    Some((kind, target, name))
}

fn normalize_expression_override(ov: &Value) -> Result<Value, String> {
    if !ov.is_object() {
        return Err("切り替え設定の形式が不正です".into());
    }
    let kind = ov["kind"].as_str().unwrap_or("").trim().to_ascii_lowercase();
    match kind.as_str() {
        "blendshape" => {
            let target = normalize_object_path(ov["target_path"].as_str().unwrap_or(""))?
                .unwrap_or_default();
            let name = ov["name"].as_str().unwrap_or("").trim();
            if name.is_empty() {
                return Err("BlendShape名が空です".into());
            }
            if name.chars().any(|c| c.is_control()) {
                return Err("BlendShape名が不正です".into());
            }
            let value = ov["value"].as_f64().ok_or("BlendShape値がありません")?;
            if !value.is_finite() || !(0.0..=100.0).contains(&value) {
                return Err(format!("BlendShape値が 0〜100 の範囲外です: {name}"));
            }
            Ok(json!({
                "kind": "blendshape",
                "target_path": target,
                "name": name,
                "value": value as f32,
            }))
        }
        "toggle" => {
            let target = normalize_object_path(ov["target_path"].as_str().unwrap_or(""))?
                .ok_or("Toggle対象パスが空です")?;
            let enabled = ov["enabled"]
                .as_bool()
                .ok_or("Toggle設定に enabled がありません")?;
            Ok(json!({
                "kind": "toggle",
                "target_path": target,
                "enabled": enabled,
            }))
        }
        _ => Err(format!("未対応の切り替え種別です: {kind}")),
    }
}

/// Item 212: fail-closed expression result parser. Only rendered/partial results
/// with real display names, canonical preview paths, and valid BlendShape/Toggle
/// overrides become selectable rows. Unavailable captures expose a reason only.
fn parse_expression_gallery(row: &Value) -> ExpressionGalleryView {
    let selection_id = row["selection_id"].as_str().map(str::trim).unwrap_or("");
    let status = row["expression_status"]
        .as_str()
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase();
    let reason = sanitized_expression_text(row["expression_reason"].as_str().unwrap_or(""));
    let skipped_reasons: Vec<String> = row["expression_skipped_reasons"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(sanitized_expression_text)
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut view = ExpressionGalleryView {
        available: false,
        status: status.clone(),
        reason: reason.clone(),
        skipped_reasons: skipped_reasons.clone(),
        face_stem: None,
        presets: Vec::new(),
    };
    if !matches!(status.as_str(), "rendered" | "partial") {
        view.reason = if !reason.is_empty() {
            reason
        } else if status.is_empty() || status == "unavailable" {
            EXPRESSION_DEFAULT_UNAVAILABLE_REASON.to_owned()
        } else if status == "skipped" {
            "表情プレビューはスキップされました".to_owned()
        } else {
            sanitized_expression_text(&format!("表情プレビューを利用できません (status={status})"))
        };
        return view;
    }
    if uuid::Uuid::parse_str(selection_id).is_err() {
        view.reason = "選択内容の識別子が不正なため表情プレビューを表示できません".to_owned();
        return view;
    }
    view.face_stem = row["face_preview_path"]
        .as_str()
        .and_then(|path| expression_preview_file_stem(selection_id, path, true));
    let mut consumed_reasons = skipped_reasons;
    let mut presets = Vec::new();
    if let Some(entries) = row["expression_presets"].as_array() {
        let mut seen_ids = HashSet::new();
        let mut seen_names = HashSet::new();
        let mut seen_stems = HashSet::new();
        for (index, entry) in entries.iter().enumerate() {
            let Some(id) = entry["id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
            else {
                consumed_reasons.push(format!(
                    "表情IDが未設定のプリセットをスキップしました ({})",
                    index + 1
                ));
                continue;
            };
            if !seen_ids.insert(id.clone()) {
                consumed_reasons.push("同じIDの表情プリセットをスキップしました".to_owned());
                continue;
            }
            let name = sanitized_expression_text(entry["display_name"].as_str().unwrap_or(""));
            if name.is_empty() {
                consumed_reasons.push(format!(
                    "表情名が未設定のプリセットをスキップしました ({})",
                    index + 1
                ));
                continue;
            }
            if !seen_names.insert(name.clone()) {
                consumed_reasons.push(format!("表情「{name}」は同名のためスキップしました"));
                continue;
            }
            let Some(preview_stem) = entry["preview_path"]
                .as_str()
                .and_then(|path| expression_preview_file_stem(selection_id, path, false))
            else {
                consumed_reasons.push(format!(
                    "表情「{name}」のプレビュー画像パスが不正なためスキップしました"
                ));
                continue;
            };
            if !seen_stems.insert(preview_stem.clone()) {
                consumed_reasons.push(format!(
                    "表情「{name}」のプレビュー画像が重複しているためスキップしました"
                ));
                continue;
            }
            let Some(raw_overrides) = entry["overrides"].as_array().filter(|a| !a.is_empty()) else {
                consumed_reasons.push(format!(
                    "表情「{name}」に切り替え設定がないためスキップしました"
                ));
                continue;
            };
            let mut overrides = Vec::with_capacity(raw_overrides.len());
            let mut keys = HashSet::new();
            let mut failure: Option<String> = None;
            for raw_override in raw_overrides {
                match normalize_expression_override(raw_override) {
                    Ok(normalized) => {
                        let Some(key) = expression_override_identity(&normalized) else {
                            failure = Some("切り替え設定の識別情報が不正です".to_owned());
                            break;
                        };
                        if !keys.insert(key) {
                            failure = Some("同じ対象の切り替え設定が重複しています".to_owned());
                            break;
                        }
                        overrides.push(normalized);
                    }
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            if let Some(error) = failure {
                consumed_reasons.push(sanitized_expression_text(&format!(
                    "表情「{name}」をスキップ: {error}"
                )));
                continue;
            }
            presets.push(ExpressionPresetView {
                id,
                display_name: name,
                preview_stem,
                overrides,
            });
        }
    }
    if presets.is_empty() {
        view.face_stem = None;
        view.presets.clear();
        let base = if !reason.is_empty() {
            reason
        } else {
            "利用できる表情プリセットの画像がありません".to_owned()
        };
        view.reason = match consumed_reasons.first() {
            Some(detail) => format!("{base}: {detail}"),
            None => base,
        };
        view.skipped_reasons = consumed_reasons;
        return view;
    }
    view.available = true;
    view.presets = presets;
    view.reason = if !reason.is_empty() {
        reason
    } else if status == "partial" {
        "一部の表情プレビューを生成できませんでした".to_owned()
    } else {
        String::new()
    };
    view.skipped_reasons = consumed_reasons;
    view
}

fn request_default_expression_preset_id(req: &Value) -> Option<String> {
    req["default_expression_preset_id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Item 212: persists only the chosen default expression into the saved request
/// using the existing BlendShape/Toggle override format. Other overrides are
/// preserved; output Prefabs, CAU settings, and history are never touched.
fn apply_expression_preset_to_request(
    request: &mut Value,
    preset: &ExpressionPresetView,
) -> Result<(), String> {
    let obj = request
        .as_object_mut()
        .ok_or("保存済みコーデの形式が不正です")?;
    let existing_values: Vec<Value> = match obj.get("overrides") {
        Some(Value::Array(items)) => items.clone(),
        Some(Value::Null) | None => Vec::new(),
        Some(_) => return Err("保存済みコーデの調整設定の形式が不正です".into()),
    };
    let mut remove_keys: HashSet<(String, String, String)> = HashSet::new();
    if let Some(previous) = obj
        .get("default_expression_override_keys")
        .and_then(Value::as_array)
    {
        for key in previous {
            if let Some(identity) = expression_override_identity(key) {
                remove_keys.insert(identity);
            }
        }
    }
    let mut new_keys: Vec<(String, String, String)> = Vec::new();
    for ov in &preset.overrides {
        let identity = expression_override_identity(ov)
            .ok_or("表情の切り替え設定の形式が不正です")?;
        remove_keys.insert(identity.clone());
        new_keys.push(identity);
    }
    let mut merged: Vec<Value> = existing_values
        .into_iter()
        .filter(|ov| match expression_override_identity(ov) {
            Some(identity) => !remove_keys.contains(&identity),
            None => true,
        })
        .collect();
    merged.extend(preset.overrides.iter().cloned());
    let key_values: Vec<Value> = new_keys
        .iter()
        .map(|(kind, target, name)| {
            json!({
                "kind": kind,
                "target_path": target,
                "name": name,
            })
        })
        .collect();
    obj.insert("overrides".into(), Value::Array(merged));
    obj.insert(
        "default_expression_preset_id".into(),
        json!(preset.id),
    );
    obj.insert(
        "default_expression_display_name".into(),
        json!(preset.display_name),
    );
    obj.insert(
        "default_expression_override_keys".into(),
        Value::Array(key_values),
    );
    Ok(())
}

/// Item 212: renders the gallery 表情 row. Selecting a preset only updates the
/// in-memory preview selection map; the one "この表情を既定にする" button returns
/// an adoption request for the selected real preset. Unavailable captures show
/// a reason and no empty/fake rows.
fn render_gallery_expression_row(
    ui: &mut egui::Ui,
    preview_loader: &mut PreviewLoader,
    preview_selection: &mut HashMap<String, String>,
    selection_id: &str,
    card_title: &str,
    expression: &ExpressionGalleryView,
    default_preset_id: Option<&str>,
    idle: bool,
    has_catalog: bool,
) -> Option<(String, String)> {
    let mut adopt_requested = None;
    ui.add_space(theme::SPACE_1);
    ui.label(egui::RichText::new("表情").strong());
    if !expression.available || expression.presets.is_empty() {
        let reason = if expression.reason.trim().is_empty() {
            EXPRESSION_DEFAULT_UNAVAILABLE_REASON
        } else {
            expression.reason.trim()
        };
        ui.label(
            egui::RichText::new(format!("表情プレビューなし: {reason}"))
                .small()
                .color(theme::WARNING_FG),
        );
        return None;
    }
    if !expression.reason.trim().is_empty() || !expression.skipped_reasons.is_empty() {
        let mut detail = if expression.reason.trim().is_empty() {
            "一部の表情プレビューを生成できませんでした".to_owned()
        } else {
            expression.reason.trim().to_owned()
        };
        let extra = expression
            .skipped_reasons
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(" / ");
        if !extra.is_empty() && !detail.contains(&extra) {
            detail = format!("{detail}: {extra}");
        }
        ui.label(
            egui::RichText::new(format!("表情プレビュー注意: {detail}"))
                .small()
                .color(theme::WARNING_FG),
        );
    }
    let expression_visible = ui.is_rect_visible(egui::Rect::from_min_size(
        ui.next_widget_position(),
        egui::vec2(ui.available_width(), 380.0),
    ));
    let mut selected_id = preview_selection
        .get(selection_id)
        .filter(|id| expression.presets.iter().any(|p| &p.id == *id))
        .cloned()
        .unwrap_or_else(|| expression.presets[0].id.clone());
    let tile_size = 92.0_f32;
    ui.horizontal_wrapped(|ui| {
        if let Some(face_stem) = expression.face_stem.as_deref() {
            ui.vertical(|ui| {
                match preview_loader.get_or_request_expression_preview(
                    selection_id,
                    face_stem,
                    expression_visible,
                ) {
                    PreviewLookup::Ready(tex) => {
                        let resp = ui.add(egui::Image::new((
                            tex,
                            egui::vec2(tile_size, tile_size),
                        )));
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Image,
                                true,
                                format!("素顔の顔アップ: {card_title}"),
                            )
                        });
                    }
                    state => {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(tile_size, tile_size),
                            egui::Sense::hover(),
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Image,
                                true,
                                format!("素顔の顔アップ: {card_title}"),
                            )
                        });
                        ui.painter().rect_filled(
                            rect,
                            egui::CornerRadius::same(theme::RADIUS),
                            theme::SURFACE_ALT,
                        );
                        let placeholder = match state {
                            PreviewLookup::Loading | PreviewLookup::NotRequested => "読込中…",
                            _ => "画像なし",
                        };
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            placeholder,
                            egui::FontId::proportional(11.0),
                            theme::MUTED_FOREGROUND,
                        );
                    }
                }
                ui.label(
                    egui::RichText::new("素顔")
                        .small()
                        .color(theme::MUTED_FOREGROUND),
                );
            });
        }
        for preset in &expression.presets {
            let is_selected = preset.id == selected_id;
            ui.vertical(|ui| {
                match preview_loader.get_or_request_expression_preview(
                    selection_id,
                    &preset.preview_stem,
                    expression_visible,
                ) {
                    PreviewLookup::Ready(tex) => {
                        let resp = ui.add(egui::Image::new((
                            tex,
                            egui::vec2(tile_size, tile_size),
                        )));
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Image,
                                true,
                                format!(
                                    "表情「{}」のプレビュー: {card_title}",
                                    preset.display_name
                                ),
                            )
                        });
                    }
                    state => {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(tile_size, tile_size),
                            egui::Sense::hover(),
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Image,
                                true,
                                format!(
                                    "表情「{}」のプレビュー: {card_title}",
                                    preset.display_name
                                ),
                            )
                        });
                        ui.painter().rect_filled(
                            rect,
                            egui::CornerRadius::same(theme::RADIUS),
                            theme::SURFACE_ALT,
                        );
                        let placeholder = match state {
                            PreviewLookup::Loading | PreviewLookup::NotRequested => "読込中…",
                            _ => "画像なし",
                        };
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            placeholder,
                            egui::FontId::proportional(11.0),
                            theme::MUTED_FOREGROUND,
                        );
                    }
                }
                if ui
                    .selectable_label(
                        is_selected,
                        egui::RichText::new(&preset.display_name).small(),
                    )
                    .on_hover_text(format!(
                        "「{}」のプレビューを表示します（プレビュー切替だけでは保存・送信設定を変更しません）",
                        preset.display_name
                    ))
                    .clicked()
                {
                    selected_id = preset.id.clone();
                    preview_selection.insert(selection_id.to_owned(), selected_id.clone());
                }
            });
        }
    });
    let selected = expression
        .presets
        .iter()
        .find(|p| p.id == selected_id)
        .unwrap_or(&expression.presets[0]);
    let is_default = default_preset_id == Some(selected.id.as_str());
    ui.add_space(theme::SPACE_1);
    ui.horizontal_top(|ui| {
        let large_size = 224.0_f32;
        match preview_loader.get_or_request_expression_preview(
            selection_id,
            &selected.preview_stem,
            true,
        ) {
            PreviewLookup::Ready(tex) => {
                let resp = ui.add(egui::Image::new((tex, egui::vec2(large_size, large_size))));
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Image,
                        true,
                        format!("選択中の表情: {}", selected.display_name),
                    )
                });
            }
            state => {
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(large_size, large_size),
                    egui::Sense::hover(),
                );
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Image,
                        true,
                        format!("選択中の表情: {}", selected.display_name),
                    )
                });
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius::same(theme::RADIUS),
                    theme::SURFACE_ALT,
                );
                let placeholder = match state {
                    PreviewLookup::Loading | PreviewLookup::NotRequested => "読込中…",
                    _ => "画像なし",
                };
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    placeholder,
                    egui::FontId::proportional(12.0),
                    theme::MUTED_FOREGROUND,
                );
            }
        }
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(format!("選択中の表情: {}", selected.display_name)).strong(),
            );
            if is_default {
                theme::badge(ui, theme::Tone::Success, "✓ 既定の表情");
            }
            ui.label(
                egui::RichText::new(
                    "プレビュー切替だけでは出力済みPrefab・CAU送信設定・履歴は変更されません。",
                )
                .small()
                .color(theme::MUTED_FOREGROUND),
            );
            if ui
                .add_enabled(idle && has_catalog, egui::Button::new("この表情を既定にする"))
                .on_hover_text(
                    "選択中の表情を、このコーデのBlendShape/Toggle調整として保存します（次回の生成から適用）。",
                )
                .on_disabled_hover_text("他の処理の完了後、またはカタログ読込後に実行できます。")
                .clicked()
            {
                adopt_requested = Some((selection_id.to_owned(), selected.id.clone()));
            }
        });
    });
    adopt_requested
}

fn combination_rule_pair_id(av_pk: &str, av_guid: &str, it_pk: &str, it_guid: &str) -> String {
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

fn combination_rule_specificity(rule: &Value) -> u8 {
    let av_guid = rule["avatar_prefab_guid"].as_str().unwrap_or("").trim();
    let av_pk = rule["avatar_product_key"].as_str().unwrap_or("").trim();
    let it_guid = rule["item_prefab_guid"].as_str().unwrap_or("").trim();
    let it_pk = rule["item_product_key"].as_str().unwrap_or("").trim();
    if !av_guid.is_empty() && !it_guid.is_empty() {
        4
    } else if av_guid.is_empty() && !av_pk.is_empty() && !it_guid.is_empty() {
        3
    } else if !av_guid.is_empty() && it_guid.is_empty() && !it_pk.is_empty() {
        2
    } else if av_guid.is_empty() && !av_pk.is_empty() && it_guid.is_empty() && !it_pk.is_empty() {
        1
    } else {
        0
    }
}

fn combination_rule_matches_pair(rule: &Value, av_pk: &str, av_guid: &str, it_pk: &str, it_guid: &str) -> bool {
    let r_av_pk = rule["avatar_product_key"].as_str().unwrap_or("").trim();
    let r_av_guid = rule["avatar_prefab_guid"].as_str().unwrap_or("").trim();
    let r_it_pk = rule["item_product_key"].as_str().unwrap_or("").trim();
    let r_it_guid = rule["item_prefab_guid"].as_str().unwrap_or("").trim();
    if (r_av_pk.is_empty() && r_av_guid.is_empty()) || (r_it_pk.is_empty() && r_it_guid.is_empty()) {
        return false;
    }
    if !r_av_guid.is_empty() && !r_av_guid.eq_ignore_ascii_case(av_guid) {
        return false;
    }
    if !r_av_pk.is_empty() && r_av_pk != av_pk {
        return false;
    }
    if !r_it_guid.is_empty() && !r_it_guid.eq_ignore_ascii_case(it_guid) {
        return false;
    }
    if !r_it_pk.is_empty() && r_it_pk != it_pk {
        return false;
    }
    true
}

fn is_helper_renderer_node(node: &PrefabRendererNode) -> bool {
    if matches!(
        node.renderer_type.as_str(),
        "ParticleSystemRenderer" | "TrailRenderer" | "LineRenderer"
    ) {
        return true;
    }
    let hay = format!("{} {}", node.path, node.name).to_ascii_lowercase();
    ["helper", "gizmo", "collider", "proxy", "anchor", "dummy", "shadow", "particle"]
        .iter()
        .any(|tok| hay.contains(tok))
}

fn is_priority_body_blendshape(shape: &str) -> bool {
    let low = shape.trim().to_ascii_lowercase();
    low.contains("shrink_")
        || low.contains("breast")
        || low.contains("bust")
        || low.contains("nipple")
        || low.contains("thigh")
        || low.contains("waist")
        || low.contains("chest")
        || low.contains("belly")
        || low.contains("squeeze")
        || low.contains("foot_heel")
        || low.contains("hip_")
        || low.contains("_hip")
}

fn prioritize_blendshapes(shapes: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut priority = Vec::new();
    let mut rest = Vec::new();
    let mut vrc_rest = Vec::new();
    for s in shapes {
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed.contains("---") || !seen.insert(trimmed.to_owned()) {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        if low.starts_with("vrc.") {
            vrc_rest.push(trimmed.to_owned());
        } else if is_priority_body_blendshape(trimmed) {
            priority.push(trimmed.to_owned());
        } else {
            rest.push(trimmed.to_owned());
        }
    }
    priority.extend(rest);
    priority.extend(vrc_rest);
    priority
}

fn default_avatar_blendshape_target(pf: &PrefabCandidate, shape: &str) -> String {
    let active_smrs: Vec<&PrefabRendererNode> = pf
        .renderer_nodes
        .iter()
        .filter(|n| {
            n.renderer_type == "SkinnedMeshRenderer"
                && n.active
                && !n.path.is_empty()
                && !is_helper_renderer_node(n)
        })
        .collect();
    if active_smrs.len() == 1 {
        return active_smrs[0].path.clone();
    }
    if is_priority_body_blendshape(shape) {
        let non_exact_body: Vec<&&PrefabRendererNode> = active_smrs
            .iter()
            .filter(|n| {
                let leaf = n.name.trim();
                leaf.to_ascii_lowercase().contains("body") && leaf != "Body"
            })
            .collect();
        if non_exact_body.len() == 1 {
            return non_exact_body[0].path.clone();
        }
        if non_exact_body.is_empty() {
            let exact_body: Vec<&&PrefabRendererNode> = active_smrs
                .iter()
                .filter(|n| n.name.trim() == "Body")
                .collect();
            if exact_body.len() == 1 {
                return exact_body[0].path.clone();
            }
        }
    }
    String::new()
}

fn default_outfit_blendshape_target(pf: &PrefabCandidate) -> String {
    let non_helper_smrs: Vec<&PrefabRendererNode> = pf
        .renderer_nodes
        .iter()
        .filter(|n| {
            n.renderer_type == "SkinnedMeshRenderer"
                && !n.path.is_empty()
                && !is_helper_renderer_node(n)
        })
        .collect();
    let active_smrs: Vec<&&PrefabRendererNode> =
        non_helper_smrs.iter().filter(|n| n.active).collect();
    if active_smrs.len() == 1 {
        return active_smrs[0].path.clone();
    }
    if non_helper_smrs.len() == 1 {
        return non_helper_smrs[0].path.clone();
    }
    active_smrs
        .first()
        .map(|n| n.path.clone())
        .or_else(|| non_helper_smrs.first().map(|n| n.path.clone()))
        .or_else(|| {
            pf.renderer_nodes
                .iter()
                .find(|n| n.renderer_type == "SkinnedMeshRenderer" && !n.path.is_empty())
                .map(|n| n.path.clone())
        })
        .or_else(|| pf.attachable_paths.first().cloned())
        .unwrap_or_default()
}

fn request_has_saveable_combination_adjustments(req: &Value) -> bool {
    let has_items = req["items"].as_array().is_some_and(|a| !a.is_empty());
    if !has_items {
        return false;
    }
    if req["overrides"].as_array().is_some_and(|a| !a.is_empty()) {
        return true;
    }
    if req["remove_objects"].as_array().is_some_and(|a| !a.is_empty()) {
        return true;
    }
    if req["floor_adjust_offset"].as_f64().is_some_and(|v| v.is_finite()) {
        return true;
    }
    if req["mod_base_remove_objects"].as_array().is_some_and(|a| !a.is_empty())
        || req["mod_base_keep_objects"].as_array().is_some_and(|a| !a.is_empty())
    {
        return true;
    }
    req["items"].as_array().is_some_and(|items| {
        items.iter().any(|it| it["remove_objects"].as_array().is_some_and(|r| !r.is_empty()))
    })
}

fn override_draft_from_value(ov: &Value) -> Option<OverrideDraft> {
    let kind_str = ov["kind"].as_str()?;
    let target_path = ov["target_path"].as_str().unwrap_or("").to_owned();
    let ov_name = ov["name"].as_str().unwrap_or("").to_owned();
    match kind_str {
        "blendshape" => {
            let mut d = OverrideDraft::new(OverrideKind::BlendShape);
            d.target_path = target_path;
            d.name = ov_name;
            d.value = ov["value"].as_f64().unwrap_or(100.0) as f32;
            Some(d)
        }
        "toggle" => {
            let mut d = OverrideDraft::new(OverrideKind::Toggle);
            d.target_path = target_path;
            d.enabled = ov["enabled"].as_bool().unwrap_or(true);
            Some(d)
        }
        "material_color" => {
            let mut d = OverrideDraft::new(OverrideKind::MaterialColor);
            d.target_path = target_path;
            d.name = ov_name;
            if let Some(rgba) = ov["rgba"].as_array().filter(|a| a.len() == 4) {
                for i in 0..4 {
                    let c = rgba[i].as_f64().unwrap_or(1.0).clamp(0.0, 1.0);
                    d.color[i] = (c * 255.0).round() as u8;
                }
            }
            Some(d)
        }
        _ => None,
    }
}

fn override_draft_key(ov: &OverrideDraft) -> (u8, String, String) {
    let tp = ov.target_path.trim().to_ascii_lowercase();
    match ov.kind {
        OverrideKind::Toggle => (0, tp, String::new()),
        OverrideKind::BlendShape => (1, tp, ov.name.trim().to_owned()),
        OverrideKind::MaterialColor => (2, tp, ov.name.trim().to_owned()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReviewWatchState {
    Launching,
    PackageResolverStalled,
    Timeout,
    Ready,
    Exited,
}

#[derive(Clone)]
struct ReviewWatch {
    selection_ids: Vec<String>,
    started_at: Instant,
    last_progress_at: Instant,
    last_log_len: Option<u64>,
    last_log_mtime: Option<std::time::SystemTime>,
    log_tail: String,
    state: ReviewWatchState,
    detail: String,
}

const REVIEW_WATCH_STALL_SECS: u64 = 45;
const REVIEW_WATCH_TIMEOUT_SECS: u64 = 180;

fn detect_review_watch_state(
    elapsed: Duration,
    since_progress: Duration,
    log_tail: &str,
    lock_exists: bool,
) -> (ReviewWatchState, String) {
    let lower = log_tail.to_ascii_lowercase();
    if lower.contains("kaihenfactory: loaded") && lower.contains("selected cau_registered setting") {
        return (
            ReviewWatchState::Ready,
            "選択したCAU設定をUnityへ読み込みました。VRChat SDK Control PanelのログインとCAU設定を確認してください。".into(),
        );
    }
    if elapsed >= Duration::from_secs(REVIEW_WATCH_TIMEOUT_SECS) {
        return (
            ReviewWatchState::Timeout,
            format!(
                "Unityの起動/パッケージ準備が{}秒以上進みません。Unity Editorを強制終了せず、状態を再確認するかUnityを手動で確認してから安全に再試行してください。",
                REVIEW_WATCH_TIMEOUT_SECS
            ),
        );
    }
    let package_resolver_active = lower.contains("resolving package")
        || lower.contains("package manager")
        || lower.contains("packageresolver")
        || lower.contains("package resolution")
        || lower.contains("resolving packages");
    if package_resolver_active && since_progress >= Duration::from_secs(REVIEW_WATCH_STALL_SECS) {
        return (
            ReviewWatchState::PackageResolverStalled,
            format!(
                "Package Resolverのログ更新が{}秒以上止まっています。Unityは自動終了しません。状態を再確認し、必要ならUnity Editorを閉じてから安全に再試行してください。",
                REVIEW_WATCH_STALL_SECS
            ),
        );
    }
    if !lock_exists && elapsed >= Duration::from_secs(10) {
        return (
            ReviewWatchState::Exited,
            "Unity Editorの起動を確認できません（終了したか、まだプロジェクトを開いていません）。Unityを手動で確認してから安全に再試行できます。".into(),
        );
    }
    if package_resolver_active {
        return (
            ReviewWatchState::Launching,
            format!(
                "Unity起動中: Package Resolverが実行中です（経過 {}）。",
                format_duration_jp(elapsed)
            ),
        );
    }
    (
        ReviewWatchState::Launching,
        format!(
            "Unity Editorの起動を待っています（経過 {}）。",
            format_duration_jp(elapsed)
        ),
    )
}

fn unity_editor_log_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        return std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("Unity/Editor/Editor.log"));
    }
    #[cfg(target_os = "macos")]
    {
        return std::env::var_os("HOME").map(|h| {
            PathBuf::from(h).join("Library/Logs/Unity/Editor.log")
        });
    }
    #[allow(unreachable_code)]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/unity3d/Editor.log"))
    }
}

fn read_log_tail(path: &Path, max_bytes: u64) -> Option<(u64, std::time::SystemTime, String)> {
    let meta = fs::metadata(path).ok()?;
    let len = meta.len();
    let modified = meta.modified().ok()?;
    let mut file = fs::File::open(path).ok()?;
    let start = len.saturating_sub(max_bytes);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(max_bytes).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Some((len, modified, text))
}

struct App {
    ctx: egui::Context,
    root: PathBuf,
    config: Value,
    config_error: bool,
    paths: [String; 2],
    catalog: Catalog,
    download_queue: Option<DownloadQueue>,
    download_reserve_input: String,
    download_reserve_feedback: Option<DownloadReserveFeedback>,
    review_watch: Option<ReviewWatch>,
    last_open_review_ids: Vec<String>,
    #[cfg(test)]
    review_watch_frozen: bool,
    #[cfg(test)]
    capture_tasks: bool,
    #[cfg(test)]
    captured_tasks: Vec<(String, Vec<String>)>,
    catalog_gen: u64,
    search_index: Vec<ProductSearchEntry>,
    filter_cache_key: FilterCacheKey,
    filtered_rows: Vec<usize>,
    cached_flags: CachedFlags,
    last_log_poll: Instant,
    preview_loader: PreviewLoader,
    prefab_search: HashMap<String, String>,
    free_show_all: bool,
    remove_objects_input: String,
    enable_floor_adjust: bool,
    floor_adjust_offset: f32,
    overrides_draft: Vec<OverrideDraft>,
    item_removals: HashMap<String, String>,
    item_attach_targets: HashMap<String, String>,
    item_fits: HashMap<String, ItemFitDraft>,
    item_routes: HashMap<String, ItemRouteInfo>,
    selections: std::collections::BTreeMap<String, SelectedPrefab>,
    issue_note: String,
    issue_target: Option<(String, String)>,
    issue_cause: String,
    issue_fix: String,
    issue_evidence: String,
    child: Option<RunningTask>,
    ready: bool,
    pre_task_ready: bool,
    retry_at: Option<(Instant, &'static str, Vec<String>, u8)>,
    retry_attempt: u8,
    blocked_retry: Option<(&'static str, Vec<String>, String)>,
    check_setup_report: Option<String>,
    ai_edit_inputs: HashMap<String, String>,
    pending_ai_edit_clear: Option<String>,
    input_watch: Option<InputWatch>,
    watch_error: Option<String>,
    status: String,
    status_phase: StatusPhase,
    status_detail: String,
    search: String,
    product_filter: &'static str,
    compat_filter: CompatibilityFilter,
    sort_order: SortOrder,
    avatar: Option<String>,
    restore_avatar: bool,
    items: Vec<String>,
    name: String,
    compatible: bool,
    platforms: [bool; 3],
    update_target: Option<String>,
    visibility_mode: VisibilityMode,
    public_confirmed: bool,
    selected_proposal_id: Option<String>,
    active_proposal_id: Option<String>,
    active_proposal_origin: Option<String>,
    active_proposal_key: Option<String>,
    superseding_selection_id: Option<String>,
    mod_base_strip_clothing: bool,
    mod_base_strip_manual: bool,
    mod_base_strip_paths: HashSet<String>,
    mod_base_keep_paths: HashSet<String>,
    mod_base_loaded_guid: Option<String>,
    combo_rule_loaded_key: Option<String>,
    combo_rule_manual_edit: bool,
    active_combination_rule_ids: Vec<String>,
    center_tab: CenterTab,
    show_env_drawer: bool,
    setup_diag: SetupDiagnostics,
    review_selected_ids: Vec<String>,
    review_confirm_open: bool,
    tryon_tray: Vec<TryonTrayEntry>,
    next_tray_entry_id: u64,
    comparison_layout: ComparisonLayout,
    comparison_angle: TryonAngle,
    comparison_focus: Option<String>,
    comparison_zoom: Option<String>,
    comparison_adopted_id: Option<String>,
    expression_preview_selection: HashMap<String, String>,
}

impl App {
    fn new(root: PathBuf, ctx: egui::Context) -> Self {
        let config_path = root.join("config.json");
        let (config, config_error, status) = match fs::read_to_string(&config_path) {
            Ok(raw) => match serde_json::from_str::<Value>(&raw) {
                Ok(v) if v.is_object() => (v, false, String::new()),
                _ => (Value::Null, true, "設定ファイル (config.json) を読み込めません。書式を確認してください。".into()),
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
            }
            Err(e) => (Value::Null, true, e.to_string()),
        };
        let (config_error, status) = if !config_error && workspace(&config).is_none() {
            (true, "作業フォルダ設定 (workspace) は group/project の形式で指定してください。".into())
        } else {
            (config_error, status)
        };
        let paths = std::array::from_fn(|i| config["paths"][KEYS[i]].as_str().unwrap_or("").to_owned());
        let preview_loader = PreviewLoader::new(ctx.clone());
        let setup_diag = collect_local_setup_diagnostics(&root, &paths, &config, paths[0].is_empty());
        let initial_phase = if config_error || !status.is_empty() {
            StatusPhase::Failure
        } else {
            StatusPhase::Idle
        };
        let mut app = Self {
            ctx,
            root,
            config,
            config_error,
            paths,
            catalog: Catalog::default(),
            download_queue: None,
            download_reserve_input: String::new(),
            download_reserve_feedback: None,
            review_watch: None,
            last_open_review_ids: Vec::new(),
            #[cfg(test)]
            review_watch_frozen: false,
            #[cfg(test)]
            capture_tasks: false,
            #[cfg(test)]
            captured_tasks: Vec::new(),
            catalog_gen: 0,
            search_index: Vec::new(),
            filter_cache_key: FilterCacheKey::default(),
            filtered_rows: Vec::new(),
            cached_flags: CachedFlags::default(),
            last_log_poll: Instant::now() - Duration::from_secs(1),
            preview_loader,
            prefab_search: HashMap::new(),
            free_show_all: false,
            remove_objects_input: String::new(),
            enable_floor_adjust: false,
            floor_adjust_offset: 0.0,
            overrides_draft: Vec::new(),
            item_removals: HashMap::new(),
            item_attach_targets: HashMap::new(),
            item_fits: HashMap::new(),
            item_routes: HashMap::new(),
            selections: Default::default(),
            issue_note: String::new(),
            issue_target: None,
            issue_cause: String::new(),
            issue_fix: String::new(),
            issue_evidence: String::new(),
            child: None,
            ready: false,
            pre_task_ready: false,
            retry_at: None,
            retry_attempt: 0,
            blocked_retry: None,
            check_setup_report: None,
            ai_edit_inputs: HashMap::new(),
            pending_ai_edit_clear: None,
            input_watch: None,
            watch_error: None,
            status,
            status_phase: initial_phase,
            status_detail: String::new(),
            search: String::new(),
            product_filter: "candidates",
            compat_filter: CompatibilityFilter::Compatible,
            sort_order: SortOrder::NameAsc,
            avatar: None,
            restore_avatar: true,
            items: vec![],
            name: String::new(),
            compatible: false,
            platforms: [true, false, false],
            update_target: None,
            visibility_mode: VisibilityMode::Private,
            public_confirmed: false,
            selected_proposal_id: None,
            active_proposal_id: None,
            active_proposal_origin: None,
            active_proposal_key: None,
            superseding_selection_id: None,
            mod_base_strip_clothing: false,
            mod_base_strip_manual: false,
            mod_base_strip_paths: HashSet::new(),
            mod_base_keep_paths: HashSet::new(),
            mod_base_loaded_guid: None,
            combo_rule_loaded_key: None,
            combo_rule_manual_edit: false,
            active_combination_rule_ids: Vec::new(),
            center_tab: CenterTab::Gallery,
            show_env_drawer: false,
            setup_diag,
            review_selected_ids: Vec::new(),
            review_confirm_open: false,
            tryon_tray: Vec::new(),
            next_tray_entry_id: 1,
            comparison_layout: ComparisonLayout::default(),
            comparison_angle: TryonAngle::default(),
            comparison_focus: None,
            comparison_zoom: None,
            comparison_adopted_id: None,
            expression_preview_selection: HashMap::new(),
        };
        if app.paths.iter().any(|p| p.is_empty()) || app.config_error {
            app.show_env_drawer = true;
        }
        app.refresh_cached_flags();
        if !app.config_error && app.paths.iter().all(|p| !p.is_empty()) {
            // Display the last successful catalog while refreshing, but do not write a request until refresh succeeds.
            if app.load_catalog().is_ok() {
                app.restore_last_avatar();
            }
            if let Err(e) = app.refresh() {
                app.status = e;
            }
        }
        app
    }

    fn workspace_path(&self, index: usize) -> PathBuf {
        let mut path = PathBuf::from(&self.paths[index]);
        if self.paths[index].is_empty() {
            return path;
        }
        for part in workspace(&self.config).unwrap_or(DEFAULT_WORKSPACE).split('/') {
            path.push(part);
        }
        path
    }

    fn project_root(&self) -> String {
        self.workspace_path(1).to_string_lossy().into_owned()
    }

    fn refresh_cached_flags(&mut self) {
        let proj = self.workspace_path(1);
        self.cached_flags = compute_cached_flags(&self.catalog, &self.root, &proj, &self.config, self.ready);
        let prev_vpm = self.setup_diag.vpm_ok;
        let prev_pm = self.setup_diag.cau_playmode_ok;
        let mut diag = collect_local_setup_diagnostics(
            &self.root,
            &self.paths,
            &self.config,
            self.paths[0].is_empty(),
        );
        if diag.vpm_ok.is_none() {
            diag.vpm_ok = prev_vpm;
        }
        if diag.cau_playmode_ok.is_none() {
            diag.cau_playmode_ok = prev_pm;
        }
        self.setup_diag = diag;
    }

    fn load_catalog(&mut self) -> Result<(), String> {
        let project_root = PathBuf::from(self.project_root());
        let p = project_root.join("Library/KaihenFactory/catalog.json");
        let c: Catalog = serde_json::from_slice(&fs::read(p).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        self.catalog = c;
        self.download_queue = load_download_queue(&project_root);
        self.catalog_gen = self.catalog_gen.wrapping_add(1);
        if !self.combo_rule_manual_edit {
            self.combo_rule_loaded_key = None;
        }
        if self.selected_proposal_id.as_ref().is_some_and(|id| {
            !self.catalog.proposals.iter().any(|row| {
                row["decision"].as_str() == Some("proposed")
                    && row["selection_id"].as_str() == Some(id.as_str())
            })
        }) {
            self.selected_proposal_id = None;
        }
        self.search_index = self.catalog.products.iter().map(ProductSearchEntry::from_product).collect();
        let variant_previews = self.workspace_path(1).join(".kaihenfactory/previews");
        self.preview_loader
            .reset_root(self.catalog.duckdb_path.as_deref(), Some(&variant_previews));
        if self.product_filter != "candidates"
            && !self.catalog.products.iter().any(|p| p.in_filter(self.product_filter))
        {
            self.product_filter = "candidates";
        }
        if self
            .avatar
            .as_ref()
            .is_some_and(|k| !self.catalog.products.iter().any(|p| &p.product_key == k && p.can_avatar()))
        {
            self.avatar = None;
            self.compatible = false;
        }
        self.items.retain(|k| self.catalog.products.iter().any(|p| {
            &p.product_key == k && p.can_remove_item()
        }));
        let before = self.selections.len();
        let products = &self.catalog.products;
        let avatar = &self.avatar;
        let items = &self.items;
        self.selections.retain(|key, selection| {
            if avatar.as_ref() != Some(key) && !items.contains(key) {
                return false;
            }
            let Some(value) = &selection.package else {
                return true;
            };
            products.iter().find(|p| &p.product_key == key).is_some_and(|product| {
                product.packages.iter().any(|p| {
                    value["source"].as_str() == Some(p.source.as_str())
                        && value["sha256"].as_str() == Some(p.sha256.as_str())
                        && p.inspection_error.is_none()
                        && p.prefabs.iter().any(|f| f.guid == selection.guid)
                })
            })
        });
        if self.selections.len() != before {
            self.compatible = false;
        }
        // Recompute item routes against the refreshed combinations; if a previously
        // blocked conversion became ready after a profile install, apply its route.
        let was_missing_profile: Vec<String> = self
            .items
            .iter()
            .filter(|k| {
                self.item_routes
                    .get(*k)
                    .is_some_and(ItemRouteInfo::missing_profile)
            })
            .cloned()
            .collect();
        self.item_routes.retain(|k, _| self.items.contains(k));
        self.refresh_item_routes_only();
        for key in was_missing_profile {
            let now_ready = self
                .item_routes
                .get(&key)
                .is_some_and(ItemRouteInfo::auto_confirmed);
            if now_ready {
                self.apply_route_for_item(&key);
            }
        }
        self.mod_base_loaded_guid = None;
        self.sync_mod_base_for_current_avatar(true);
        self.refresh_cached_flags();
        Ok(())
    }

    fn clear_closet_empty_cause(&mut self, action_label: &str) {
        match action_label {
            "検索をクリア" => self.search.clear(),
            "対応フィルターを解除" => self.compat_filter = CompatibilityFilter::All,
            "分類をすべてに戻す" => self.product_filter = "candidates",
            _ => {}
        }
    }

    fn ensure_filtered_rows(&mut self, selected_avatar_id: Option<&str>) {
        let desired = FilterCacheKey {
            filter: self.product_filter,
            compat_filter: self.compat_filter,
            sort_order: self.sort_order,
            search: self.search.clone(),
            selected_avatar_id: selected_avatar_id.map(str::to_owned),
            avatar_key: self.avatar.clone(),
            catalog_gen: self.catalog_gen,
        };
        if self.filter_cache_key != desired {
            self.filtered_rows = filter_product_indices_advanced(
                &self.catalog.products,
                &self.search_index,
                self.product_filter,
                self.compat_filter,
                self.avatar.as_deref(),
                selected_avatar_id,
                &self.catalog.combinations,
                &self.search,
                self.sort_order,
            );
            self.filter_cache_key = desired;
        }
    }

    fn restore_last_avatar(&mut self) {
        if !self.restore_avatar {
            return;
        }
        if self.avatar.is_some() || !self.items.is_empty() {
            self.restore_avatar = false;
            return;
        }
        if let Some((key, prefab)) = self
            .catalog
            .products
            .iter()
            .filter(|p| p.can_avatar())
            .find_map(|p| p.last_avatar.as_ref().map(|f| (p.product_key.clone(), SelectedPrefab::from(f))))
        {
            self.compat_filter = CompatibilityFilter::Compatible;
            self.selections.insert(key.clone(), prefab);
            self.avatar = Some(key);
            self.restore_avatar = false;
            self.mod_base_loaded_guid = None;
            self.sync_mod_base_for_current_avatar(true);
        } else if self.ready {
            self.restore_avatar = false;
        }
    }

    fn clear_input_watch_after_task(&self) {
        if let Some(watch) = &self.input_watch {
            if let Ok(mut state) = watch.changes.lock() {
                state.clear_after_task(Instant::now());
            }
        }
    }

    fn allow_project_watch_changes(&self) {
        if let Some(watch) = &self.input_watch {
            if let Ok(mut state) = watch.changes.lock() {
                state.allow_project_changes();
            }
        }
    }

    fn set_status_error(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_phase = StatusPhase::Failure;
        self.status_detail.clear();
    }

    fn set_status_idle(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_phase = StatusPhase::Idle;
        self.status_detail.clear();
    }

    fn set_status_running(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_phase = StatusPhase::Running;
    }

    fn set_task_success(&mut self, status: impl Into<String>, detail: impl Into<String>) {
        self.status = status.into();
        self.status_phase = StatusPhase::Success;
        self.status_detail = detail.into();
    }

    fn set_task_failure(&mut self, status: impl Into<String>, detail: impl Into<String>, phase: StatusPhase) {
        self.status = status.into();
        self.status_phase = phase;
        self.status_detail = detail.into();
    }

    fn start_task(&mut self, task: &'static str, args: &[&str]) -> Result<(), String> {
        self.start_task_with_retry(task, args, 0)
    }

    fn start_task_with_retry(&mut self, task: &'static str, args: &[&str], retry_attempt: u8) -> Result<(), String> {
        // Changes after task start are retained for the next sync.
        if let Some(watch) = &self.input_watch {
            watch.changes.lock().map_err(|e| e.to_string())?.changed_at = None;
        }
        #[cfg(test)]
        if self.capture_tasks {
            self.captured_tasks.push((
                task.to_owned(),
                args.iter().map(|s| (*s).to_owned()).collect(),
            ));
            self.retry_attempt = retry_attempt;
            self.blocked_retry = None;
            self.status_phase = StatusPhase::Running;
            self.status_detail.clear();
            return Ok(());
        }
        let log_dir = self.root.join("logs");
        fs::create_dir_all(&log_dir).map_err(|e| format!("ログ保存先を作成できません: {e}"))?;
        let mut log = tempfile::NamedTempFile::new_in(&log_dir).map_err(|e| e.to_string())?;
        writeln!(log, "KaihenFactory {} | task: {task}", env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?;
        log.as_file_mut().flush().map_err(|e| e.to_string())?;
        let mut stderr = log.reopen().map_err(|e| e.to_string())?;
        stderr.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        let stdout = stderr.try_clone().map_err(|e| e.to_string())?;
        let child = spawn_task_command(&self.root, task, args, Stdio::from(stdout), Stdio::from(stderr))?;
        let running = RunningTask::spawn(
            child,
            log,
            task,
            args.iter().map(|s| (*s).to_owned()).collect(),
            self.ctx.clone(),
        )?;
        self.child = Some(running);
        self.retry_attempt = retry_attempt;
        self.blocked_retry = None;
        self.pre_task_ready = self.ready;
        self.ready = false;
        self.status_phase = StatusPhase::Running;
        self.status_detail.clear();
        self.last_log_poll = Instant::now() - Duration::from_secs(1);
        self.refresh_cached_flags();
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
        if file.take(8192).read_to_end(&mut bytes).is_err() {
            return String::new();
        }
        // A bounded log tail may start inside a UTF-8 code point.
        let start = if len > 8192 {
            bytes.iter().position(|b| b & 0b1100_0000 != 0b1000_0000).unwrap_or(bytes.len())
        } else {
            0
        };
        String::from_utf8_lossy(&bytes[start..]).trim().to_owned()
    }

    fn reserve_download(&mut self, raw_url: &str, title: Option<&str>) {
        let queue_path = Path::new(&self.project_root()).join("Library/KaihenFactory/download-queue.json");
        if let Some(parent) = queue_path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                self.download_reserve_feedback = Some(DownloadReserveFeedback {
                    ok: false,
                    message: format!("ダウンロード予約を保存できません: {e}"),
                    next_action: "Unity作業フォルダの保存先と権限を確認して再試行してください。".into(),
                });
                return;
            }
        }
        let local_state = parse_booth_item_url(raw_url)
            .ok()
            .map(|(pid, _)| local_download_state(&pid, self.download_queue.as_ref(), &self.catalog.products))
            .unwrap_or("waiting_for_download");
        match reserve_download_in_queue(&queue_path, raw_url, title, local_state) {
            Ok(entry) => {
                self.download_queue = load_download_queue(Path::new(&self.project_root()));
                let state_label = match entry.state.as_str() {
                    "downloaded" => "ダウンロード済み",
                    "needs_repair" => "要再ダウンロード",
                    _ => "DL待ち",
                };
                let from_input = raw_url.trim() == self.download_reserve_input.trim();
                self.download_reserve_feedback = Some(DownloadReserveFeedback {
                    ok: true,
                    message: format!("ダウンロードを予約しました: {}（{state_label}）", entry.title),
                    next_action: entry.next_action.clone(),
                });
                if from_input {
                    self.download_reserve_input.clear();
                }
                self.set_status_idle(format!(
                    "ダウンロードを予約しました: {}。{}",
                    entry.title, entry.next_action
                ));
            }
            Err(e) => {
                self.download_reserve_feedback = Some(DownloadReserveFeedback {
                    ok: false,
                    message: e,
                    next_action: BOOTH_URL_INVALID_NEXT.to_owned(),
                });
                self.set_status_error(format!("ダウンロードを予約できません: {BOOTH_URL_INVALID_REASON}"));
            }
        }
    }

    fn poll_review_watch(&mut self, ctx: &egui::Context) {
        if self.review_watch.is_none() {
            return;
        }
        let now = Instant::now();
        #[cfg(test)]
        let poll_log = !self.review_watch_frozen;
        #[cfg(not(test))]
        let poll_log = true;
        let latest_log = if poll_log {
            unity_editor_log_path().and_then(|p| read_log_tail(&p, 65_536))
        } else {
            None
        };
        let lock_exists = self.workspace_path(1).join("Temp/UnityLockfile").is_file();
        let Some(watch) = self.review_watch.as_mut() else {
            return;
        };
        if let Some((len, mtime, tail)) = latest_log {
            let changed = watch.last_log_len != Some(len) || watch.last_log_mtime != Some(mtime);
            if changed {
                watch.last_log_len = Some(len);
                watch.last_log_mtime = Some(mtime);
                watch.log_tail = tail;
                watch.last_progress_at = now;
            }
        }
        let elapsed = now.saturating_duration_since(watch.started_at);
        let since_progress = now.saturating_duration_since(watch.last_progress_at);
        let (state, detail) =
            detect_review_watch_state(elapsed, since_progress, &watch.log_tail, lock_exists);
        watch.state = state;
        watch.detail = detail;
        if !matches!(state, ReviewWatchState::Ready | ReviewWatchState::Exited) {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn apply_configured_path(&mut self, index: usize, path: PathBuf) {
        self.retry_at = None;
        self.input_watch = None;
        self.watch_error = None;
        self.paths[index] = path.to_string_lossy().into_owned();
        if !self.config_error {
            let paths = json!({
                "BOOTH_ROOT": self.paths[0],
                "UNITY_PROJECT_ROOT": self.paths[1]
            });
            let mut config = self.config.clone();
            config["paths"] = paths;
            if atomic_json(&self.root.join("config.json"), &config, true).is_ok() {
                self.config = config;
            }
        }
        self.catalog = Catalog::default();
        self.catalog_gen = self.catalog_gen.wrapping_add(1);
        self.search_index.clear();
        self.filtered_rows.clear();
        self.selections.clear();
        self.issue_target = None;
        self.ready = false;
        self.avatar = None;
        self.restore_avatar = true;
        self.clear_draft_selection(false);
        self.refresh_cached_flags();
        if self.paths.iter().all(|p| !p.is_empty()) {
            if let Err(e) = self.refresh() {
                self.set_status_error(e);
            }
        } else {
            self.set_status_idle("保存先を更新しました。残りの保存先を指定すると自動で読み込みます。");
        }
    }

    fn apply_default_data_root(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(home) = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            let data = home.join("KaihenFactoryData");
            match fs::create_dir_all(&data) {
                Ok(()) => {
                    self.apply_configured_path(1, data);
                    return;
                }
                Err(e) => {
                    self.set_status_error(format!("既定の作業フォルダを作成できません: {e}"));
                    return;
                }
            }
        }
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            self.apply_configured_path(1, p);
        }
    }

    fn open_last_error_log(&mut self) {
        let last_error = self.root.join("logs/last-failed-task.log");
        #[cfg(target_os = "windows")]
        let result = Command::new("notepad.exe").arg(&last_error).spawn();
        #[cfg(target_os = "macos")]
        let result = Command::new("open").arg(&last_error).spawn();
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let result = Command::new("xdg-open").arg(&last_error).spawn();
        if let Err(e) = result {
            self.set_status_error(format!("エラーログを開けません: {e}"));
        }
    }

    fn run_check_setup_fix(&mut self) {
        let can_fix = !self.config_error && self.paths.iter().all(|p| !p.trim().is_empty());
        let args: &[&str] = if can_fix { &["--", "--fix"] } else { &[] };
        match self.start_task("check-setup", args) {
            Ok(()) => {
                self.set_status_running(if can_fix {
                    "Unity・依存ツールの自動修復と再診断を実行中..."
                } else {
                    "環境診断を実行中..."
                });
            }
            Err(e) => self.set_status_error(e),
        }
    }

    fn refresh(&mut self) -> Result<(), String> {
        if self.config_error || self.child.is_some() || self.retry_at.is_some() {
            return Err("他の処理の完了後に再同期してください".into());
        }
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
            match InputWatch::new(
                Path::new(&self.paths[0]),
                Path::new(&self.project_root()),
                &self.config,
                self.ctx.clone(),
            ) {
                Ok(watch) => {
                    self.input_watch = Some(watch);
                    self.watch_error = None;
                }
                Err(e) => self.watch_error = Some(e),
            }
        }
        self.start_task("refresh-catalog", &[])?;
        self.set_status_running("(1/5) 購入商品と対応情報を読み込み中...");
        Ok(())
    }

    fn choose_package_prefab(&mut self, ui: &mut egui::Ui, key: &str, avatar: bool) {
        let Some(product) = self.catalog.products.iter().find(|p| p.product_key == key).cloned() else {
            return;
        };
        let mut packages: Vec<_> = product.packages.iter().collect();
        let is_avatar_prefab = |f: &PrefabCandidate| {
            f.has_avatar_descriptor
                || f.prefab_role.as_deref() == Some("avatar")
                || f.role_hint.as_deref() == Some("descriptor_candidate")
        };
        packages.sort_by_key(|p| {
            (p.prefabs.iter().any(is_avatar_prefab) != avatar, p.source.as_str())
        });
        let raw_refs: Vec<PackageCandidate> = packages.iter().map(|p| (*p).clone()).collect();
        let current_selection = self.selections.get(key).cloned();
        let display_packages = deduplicated_packages_for_display(&raw_refs, current_selection.as_ref());
        let total_prefabs: usize = display_packages.iter().map(|(pkg, _)| pkg.prefabs.len()).sum();
        let archive_missing = current_selection.as_ref().is_some_and(|selection| {
            selection.package.is_some() && !product.packages.iter().any(|pkg| {
                selection.matches_archive(pkg) && pkg.prefabs.iter().any(|pf| pf.guid == selection.guid)
            })
        });
        let header_text = if archive_missing {
            format!("再選択が必要: {}（保存した版がありません）", product.name)
        } else if current_selection.is_some() {
            format!("✓ {}（Prefab候補 {total_prefabs}件）", product.name)
        } else {
            format!("○ {}（Prefab候補 {total_prefabs}件）", product.name)
        };
        let mut selected = None;
        egui::CollapsingHeader::new(header_text)
            .id_salt((key, avatar))
            .default_open(archive_missing || current_selection.is_none())
            .show(ui, |ui| {
                let filter_entry = self.prefab_search.entry(key.to_owned()).or_default();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("種類を絞り込み (Prefab)").small().color(theme::MUTED_FOREGROUND));
                    accessible_singleline_text_edit_named(ui, filter_entry, "Prefabを絞り込み", "名前で絞り込み", 220.0);
                    if ui.add_enabled(!filter_entry.is_empty(), egui::Button::new("解除")).clicked() {
                        filter_entry.clear();
                    }
                });
                let prefab_term = self.prefab_search.get(key).map(|s| s.trim().to_lowercase()).unwrap_or_default();

                let card_w = 164.0_f32;
                let cols = ((ui.available_width() + theme::SPACE_2) / (card_w + theme::SPACE_2))
                    .floor()
                    .max(1.0) as usize;

                for (package, dup_count) in display_packages {
                    ui.horizontal_wrapped(|ui| {
                        let pkg_name = package.source.rsplit(['/', '\\', '!']).next().unwrap_or(&package.source);
                        let mut package_detail = package.inspection_error.as_ref().map_or_else(
                            || package.source.clone(),
                            |error| format!("{}\n{}", package.source, error),
                        );
                        if dup_count > 1 {
                            package_detail.push_str(&format!("\n（同一内容のアーカイブが合計 {dup_count} 箇所にあります）"));
                        }
                        ui.label(egui::RichText::new(pkg_name).strong()).on_hover_text(package_detail);
                        theme::badge(
                            ui,
                            if package.inspection_error.is_some() { theme::Tone::Danger } else { theme::Tone::Neutral },
                            if package.inspection_error.is_some() { "解析停止".to_owned() }
                            else { format!("{} Prefabs", package.prefabs.len()) }.as_str(),
                        );
                    });

                    let prefab_paths: Vec<&str> = package.prefabs.iter().map(|f| f.path.as_str()).collect();
                    let prefab_labels = disambiguated_prefab_labels(&prefab_paths);
                    let mut candidates: Vec<(&PrefabCandidate, String)> = package
                        .prefabs
                        .iter()
                        .zip(prefab_labels)
                        .filter(|(f, _)| prefab_term.is_empty() || f.path.to_lowercase().contains(&prefab_term))
                        .collect();
                    candidates.sort_by_key(|(f, _)| {
                        let is_util = f.prefab_role.as_deref() == Some("utility");
                        let mod_rank = if avatar {
                            if f.is_mod_base_variant { 0 } else { 1 }
                        } else {
                            0
                        };
                        (is_util, is_avatar_prefab(f) != avatar, mod_rank, f.path.as_str())
                    });
                    if candidates.is_empty() {
                        ui.label(egui::RichText::new("一致する種類 (Prefab) がありません。").small().color(theme::MUTED_FOREGROUND));
                        continue;
                    }

                    for row_chunk in candidates.chunks(cols) {
                        let preview_row = egui::Rect::from_min_size(
                            ui.next_widget_position(),
                            egui::vec2(ui.available_width(), 196.0),
                        );
                        let preview_row_visible = ui.is_rect_visible(preview_row);
                        ui.horizontal_top(|ui| {
                            for (prefab, label) in row_chunk {
                                let prefab = *prefab;
                                let active = current_selection.as_ref().is_some_and(|selection| {
                                    selection.guid == prefab.guid && selection.matches_archive(package)
                                });
                                let preview = self.preview_loader.get_or_request(
                                    &package.sha256,
                                    prefab,
                                    preview_row_visible,
                                );
                                let mut details = vec![prefab.path.clone()];
                                if let Some(role) = prefab.prefab_role.as_deref() {
                                    details.push(format!("役割: {role}"));
                                }
                                if prefab.inspected {
                                    let mut tags = Vec::new();
                                    if prefab.has_avatar_descriptor { tags.push("Descriptor"); }
                                    if prefab.is_humanoid { tags.push("Humanoid"); }
                                    if prefab.has_modular_avatar { tags.push("MA"); }
                                    if prefab.has_vrcfury { tags.push("VRCFury"); }
                                    if !tags.is_empty() {
                                        details.push(format!("構成: {}", tags.join(", ")));
                                    }
                                    if !prefab.materials.is_empty() {
                                        details.push(format!("Material: {}件", prefab.materials.len()));
                                    }
                                    if !prefab.blendshapes.is_empty() {
                                        details.push(format!("BlendShape: {}件", prefab.blendshapes.len()));
                                    }
                                    if !prefab.attachable_paths.is_empty() {
                                        details.push(format!("装着先候補: {}件", prefab.attachable_paths.len()));
                                    }
                                }
                                if let Some(reason) = prefab.preview_reason.as_deref().filter(|s| !s.is_empty()) {
                                    details.push(format!("画像補足: {reason}"));
                                }
                                let hover_text = details.join("\n");

                                let resp = theme::card_frame(active).show(ui, |ui| {
                                    ui.set_width(card_w - 18.0);
                                    ui.vertical(|ui| {
                                        let preview_clicked = match preview {
                                            PreviewLookup::Ready(texture) => ui.add(
                                                egui::Image::new((texture, egui::vec2(132.0, 108.0)))
                                                    .sense(egui::Sense::click()),
                                            ).on_hover_text(&hover_text).clicked(),
                                            state => {
                                                let (rect, resp) = ui.allocate_exact_size(
                                                    egui::vec2(132.0, 108.0),
                                                    egui::Sense::click(),
                                                );
                                                ui.painter().rect_filled(
                                                    rect,
                                                    egui::CornerRadius::same(theme::RADIUS),
                                                    theme::SURFACE_ALT,
                                                );
                                                let placeholder = match state {
                                                    PreviewLookup::NotPresent => {
                                                        if let Some(reason) = prefab.preview_reason.as_deref().filter(|s| !s.is_empty()) {
                                                            if reason.contains("Mesh") { "設定用データ\n(見た目なし)" }
                                                            else if reason.contains("待ち") { "検査待ち" }
                                                            else { "プレビューなし" }
                                                        } else if prefab.prefab_role.as_deref() == Some("utility") {
                                                            "設定用データ"
                                                        } else {
                                                            "プレビューなし"
                                                        }
                                                    }
                                                    PreviewLookup::NotRequested => "読込待ち",
                                                    PreviewLookup::Loading => "読込中...",
                                                    PreviewLookup::Unavailable => "画像を読めません",
                                                    PreviewLookup::Ready(_) => unreachable!(),
                                                };
                                                let galley = ui.painter().layout(
                                                    placeholder.to_owned(),
                                                    egui::FontId::proportional(11.0),
                                                    theme::MUTED_FOREGROUND,
                                                    rect.width() - 12.0,
                                                );
                                                let pos = rect.center() - galley.size() * 0.5;
                                                ui.painter().galley(pos, galley, theme::MUTED_FOREGROUND);
                                                resp.on_hover_text(&hover_text).clicked()
                                            }
                                        };
                                        let title_clicked = ui
                                            .add(
                                                egui::Button::new(label.as_str())
                                                    .selected(active)
                                                    .wrap_mode(egui::TextWrapMode::Wrap),
                                            )
                                            .on_hover_text(&hover_text)
                                            .clicked();
                                        ui.horizontal_wrapped(|ui| {
                                            if is_avatar_prefab(prefab) {
                                                theme::badge(
                                                    ui,
                                                    theme::Tone::Accent,
                                                    if prefab.has_avatar_descriptor { "◆ 本体確定" } else { "◆ 本体候補" },
                                                );
                                                if prefab.is_mod_base_variant {
                                                    theme::badge(ui, theme::Tone::Success, "素体");
                                                }
                                            } else if prefab.prefab_role.as_deref() == Some("utility") {
                                                theme::badge(ui, theme::Tone::Neutral, "・補助パーツ");
                                            } else {
                                                theme::badge(ui, theme::Tone::Neutral, "○ パーツ");
                                            }
                                            if active {
                                                theme::badge(ui, theme::Tone::Success, "選択中");
                                            }
                                        });
                                        preview_clicked || title_clicked
                                    })
                                    .inner
                                });
                                if resp.inner {
                                    selected = Some((
                                        prefab.guid.clone(),
                                        json!({"source": package.source, "sha256": package.sha256}),
                                    ));
                                }
                            }
                        });
                        ui.add_space(theme::SPACE_1);
                    }
                    ui.add_space(theme::SPACE_2);
                }
            });
        if let Some((guid, package)) = selected {
            self.selections.insert(
                key.to_owned(),
                SelectedPrefab {
                    guid,
                    package: Some(package),
                },
            );
            self.compatible = false;
            if avatar {
                self.sync_mod_base_for_current_avatar(true);
            }
        }
    }

    fn save_issue_event(&self, mut event: Value) -> Result<(), String> {
        if !self.ready {
            return Err("先に「再同期」を完了してください".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis() as u64;
        event["schema_version"] = json!(1);
        event["event_id"] = json!(&id);
        event["occurred_at_epoch_ms"] = json!(millis);
        event["source"] = json!("manual");
        self.allow_project_watch_changes();
        let path = Path::new(&self.project_root())
            .join(".kaihenfactory/events")
            .join(format!("{id}.json"));
        atomic_json(&path, &event, false)
    }

    fn matching_product_history(&self) -> impl Iterator<Item = &Value> + '_ {
        self.avatar
            .as_ref()
            .and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key))
            .and_then(|p| p.known_combinations.as_ref())
            .into_iter()
            .flatten()
            .filter(move |row| {
                row["items"].as_array().is_some_and(|items| {
                    !items.is_empty()
                        && items.len() == self.items.len()
                        && items
                            .iter()
                            .zip(&self.items)
                            .all(|(item, key)| item["product_key"].as_str() == Some(key.as_str()))
                })
            })
    }

    fn matching_history(&self) -> bool {
        let Some(selection) = self.avatar.as_ref().and_then(|key| self.selections.get(key)) else {
            return false;
        };
        self.matching_product_history().any(|row| {
            row["avatar_prefab_guid"].as_str() == Some(selection.guid.as_str())
                && selection.package.as_ref() == Some(&row["avatar_package"])
                && row["items"].as_array().is_some_and(|items| {
                    items.iter().zip(&self.items).all(|(item, key)| {
                        self.selections.get(key).is_some_and(|selection| {
                            item["prefab_guid"].as_str() == Some(selection.guid.as_str())
                                && selection.package.as_ref() == Some(&item["package"])
                        })
                    })
                })
        })
    }

    fn update_avatar_prefab_binding(row: &Value) -> Result<SelectedPrefab, String> {
        let guid = row["avatar_prefab_guid"]
            .as_str()
            .ok_or("アバターPrefab情報がありません")?;
        if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("アバターPrefab情報が不正です".into());
        }
        let package = row["avatar_package"].as_object().and_then(|pkg| {
            let source = pkg.get("source").and_then(Value::as_str)?;
            let sha = pkg.get("sha256").and_then(Value::as_str)?;
            (!source.is_empty() && !sha.is_empty()).then(|| json!({"source": source, "sha256": sha}))
        });
        Ok(SelectedPrefab {
            guid: guid.to_owned(),
            package,
        })
    }

    /// Item 209: start a fresh private draft for the same avatar so the user can pick
    /// another outfit. Only the avatar Prefab/Platform are preserved; no request,
    /// history, generated Prefab, publish state, or task is created or modified.
    fn prepare_next_outfit_draft(&mut self, req: &Value) -> Result<String, String> {
        let av_key = req["avatar_product_key"]
            .as_str()
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .ok_or("元の予約にアバター情報がありません")?
            .to_owned();
        let product = self
            .catalog
            .products
            .iter()
            .find(|p| p.product_key == av_key && p.can_avatar())
            .ok_or("元のアバターが現在の一覧で選択できません。再同期してください")?;
        let avatar_name = product.name.clone();
        let binding = Self::update_avatar_prefab_binding(req)?;
        let platforms = req["platforms"]
            .as_array()
            .map(|plats| {
                [
                    plats.iter().any(|v| v.as_str() == Some("windows")),
                    plats.iter().any(|v| v.as_str() == Some("quest")),
                    plats.iter().any(|v| v.as_str() == Some("ios")),
                ]
            })
            .filter(|p| p.iter().any(|v| *v))
            .unwrap_or([true, false, false]);
        self.clear_draft_selection(false);
        self.avatar = Some(av_key.clone());
        self.selections.insert(av_key, binding);
        self.platforms = platforms;
        self.compatible = false;
        self.visibility_mode = VisibilityMode::Private;
        self.public_confirmed = false;
        self.update_target = None;
        self.name.clear();
        self.mod_base_strip_manual = false;
        self.restore_avatar = false;
        self.sync_mod_base_for_current_avatar(true);
        Ok(format!(
            "「{avatar_name}」のまま次の服を着る下書きを用意しました。新しい衣装を選んでください（元の履歴・生成済みPrefab・公開設定は変更していません）。"
        ))
    }

    fn clear_draft_selection(&mut self, keep_avatar_selection: bool) {
        self.name.clear();
        self.update_target = None;
        self.visibility_mode = VisibilityMode::Private;
        self.public_confirmed = false;
        self.items.clear();
        self.item_fits.clear();
        self.item_routes.clear();
        self.item_removals.clear();
        self.item_attach_targets.clear();
        self.active_proposal_id = None;
        self.active_proposal_origin = None;
        self.active_proposal_key = None;
        self.superseding_selection_id = None;
        self.selected_proposal_id = None;
        if keep_avatar_selection {
            if let Some(av) = self.avatar.as_deref() {
                self.selections.retain(|key, _| key == av);
            } else {
                self.selections.clear();
            }
        } else {
            self.selections.clear();
        }
        self.compatible = false;
        self.remove_objects_input.clear();
        self.enable_floor_adjust = false;
        self.floor_adjust_offset = 0.0;
        self.overrides_draft.clear();
        self.mod_base_strip_manual = false;
        self.mod_base_loaded_guid = None;
        self.combo_rule_loaded_key = None;
        self.combo_rule_manual_edit = false;
        self.active_combination_rule_ids.clear();
        self.sync_mod_base_for_current_avatar(true);
    }

    fn current_avatar_prefab_guid(&self) -> Option<String> {
        let av = self.avatar.as_deref()?;
        self.selections.get(av).map(|s| s.guid.to_lowercase())
    }

    fn current_mod_base_entry(&self) -> Option<&Value> {
        let guid = self.current_avatar_prefab_guid()?;
        self.catalog.mod_bases.iter().find(|row| {
            row["prefab_guid"].as_str().map(|s| s.eq_ignore_ascii_case(&guid)).unwrap_or(false)
        })
    }

    fn has_clothing_item_selected(&self) -> bool {
        self.items.iter().any(|k| {
            self.catalog.products.iter().find(|p| &p.product_key == k).is_some_and(|p| {
                if let Some(sel) = self.selections.get(k) {
                    if !p.strip_trigger_prefab_guids.is_empty() {
                        return p
                            .strip_trigger_prefab_guids
                            .iter()
                            .any(|g| g.eq_ignore_ascii_case(&sel.guid));
                    }
                }
                p.triggers_base_clothing_strip
                    .unwrap_or_else(|| p.role() == "clothing")
            })
        })
    }

    fn sync_mod_base_for_current_avatar(&mut self, force_guid_reload: bool) {
        let has_clothing = self.has_clothing_item_selected();
        let guid_opt = self.current_avatar_prefab_guid();
        if force_guid_reload || guid_opt != self.mod_base_loaded_guid {
            self.mod_base_strip_paths.clear();
            self.mod_base_keep_paths.clear();
            if let Some(entry) = self.current_mod_base_entry().cloned() {
                if let Some(rems) = entry["recommended_remove_objects"].as_array() {
                    for v in rems {
                        if let Some(s) = v.as_str() {
                            self.mod_base_strip_paths.insert(s.to_owned());
                        }
                    }
                }
                if let Some(keeps) = entry["recommended_keep_objects"].as_array() {
                    for v in keeps {
                        if let Some(s) = v.as_str() {
                            self.mod_base_keep_paths.insert(s.to_owned());
                        }
                    }
                }
                let entry_strip = entry["strip_base_clothing"].as_bool().unwrap_or(true);
                self.mod_base_strip_clothing = has_clothing && entry_strip;
            } else {
                self.mod_base_strip_clothing = has_clothing;
            }
            self.mod_base_loaded_guid = guid_opt;
        } else if !self.mod_base_strip_manual {
            let entry_strip = self
                .current_mod_base_entry()
                .and_then(|e| e["strip_base_clothing"].as_bool())
                .unwrap_or(true);
            self.mod_base_strip_clothing = has_clothing && entry_strip;
        }
    }

    fn save_mod_base_override(&mut self) -> Result<(), String> {
        let guid = self.current_avatar_prefab_guid().ok_or("アバターPrefabを選択してください")?;
        let path = self.workspace_path(1).join(".kaihenfactory/mod_bases.json");
        let mut map = if path.is_file() {
            fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .filter(|v| v.is_object())
                .unwrap_or_else(|| json!({}))
        } else {
            json!({})
        };
        let mut rem: Vec<String> = self.mod_base_strip_paths.iter().cloned().collect();
        rem.sort();
        let mut keep: Vec<String> = self.mod_base_keep_paths.iter().cloned().collect();
        keep.sort();
        map[&guid] = json!({
            "strip_base_clothing": self.mod_base_strip_clothing,
            "remove_objects": rem,
            "keep_objects": keep,
            "updated_at": format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)),
        });
        atomic_json(&path, &map, true)?;
        self.set_status_idle("改変用素体 (ModBase) 設定をこのPrefabの既定に保存しました。");
        Ok(())
    }

    fn current_combination_key(&self) -> Option<String> {
        let av = self.avatar.as_deref()?;
        if self.items.is_empty() {
            return None;
        }
        let av_guid = self.selections.get(av).map(|s| s.guid.to_ascii_lowercase()).unwrap_or_default();
        let mut parts: Vec<String> = self
            .items
            .iter()
            .map(|k| {
                let g = self.selections.get(k).map(|s| s.guid.to_ascii_lowercase()).unwrap_or_default();
                format!("{k}:{g}")
            })
            .collect();
        parts.sort();
        Some(format!("{av}:{av_guid}|{}", parts.join(",")))
    }

    fn matching_combination_rules(&self) -> Vec<(String, Value)> {
        let Some(av_pk) = self.avatar.as_deref() else {
            return Vec::new();
        };
        if self.items.is_empty() || self.catalog.combination_rules.is_empty() {
            return Vec::new();
        }
        let av_guid = self.selections.get(av_pk).map(|s| s.guid.to_ascii_lowercase()).unwrap_or_default();
        let mut matched: Vec<((u8, u8, String, String, usize), String, Value)> = Vec::new();
        for (idx, it_pk) in self.items.iter().enumerate() {
            let it_guid = self.selections.get(it_pk).map(|s| s.guid.to_ascii_lowercase()).unwrap_or_default();
            for rule in &self.catalog.combination_rules {
                if !combination_rule_matches_pair(rule, av_pk, &av_guid, it_pk, &it_guid) {
                    continue;
                }
                let spec = combination_rule_specificity(rule);
                let src_rank = if rule["source"].as_str().unwrap_or("user_saved").eq_ignore_ascii_case("user_saved") {
                    1
                } else {
                    0
                };
                let updated = rule["updated_at"].as_str().unwrap_or("").to_owned();
                let rid = rule["rule_id"].as_str().unwrap_or("").to_owned();
                matched.push(((spec, src_rank, updated, rid, idx), it_pk.clone(), rule.clone()));
            }
        }
        matched.sort_by(|a, b| a.0.cmp(&b.0));
        matched.into_iter().map(|(_, it_pk, rule)| (it_pk, rule)).collect()
    }

    fn sync_combination_rules_for_current_selection(&mut self, force_reload: bool) {
        let key_opt = self.current_combination_key();
        let key_changed = key_opt != self.combo_rule_loaded_key;
        if !force_reload && !key_changed {
            return;
        }
        self.combo_rule_loaded_key = key_opt.clone();
        if key_changed {
            self.combo_rule_manual_edit = false;
        }
        let matched = self.matching_combination_rules();
        let mut seen_ids = HashSet::new();
        self.active_combination_rule_ids = matched
            .iter()
            .filter_map(|(_, r)| r["rule_id"].as_str().map(str::to_owned))
            .filter(|id| !id.is_empty() && seen_ids.insert(id.clone()))
            .collect();
        if matched.is_empty() || self.combo_rule_manual_edit {
            return;
        }
        let mut merged_overrides: Vec<OverrideDraft> = Vec::new();
        let mut merged_override_pos: HashMap<(u8, String, String), usize> = HashMap::new();
        let mut merged_base_rem: Vec<String> = Vec::new();
        let mut merged_item_rem: HashMap<String, Vec<String>> = HashMap::new();
        let mut rule_strip: Option<bool> = None;
        let mut rule_mb_rem: Option<HashSet<String>> = None;
        let mut rule_mb_keep: Option<HashSet<String>> = None;
        let mut rule_floor: Option<f32> = None;

        for (it_pk, rule) in &matched {
            if let Some(strip) = rule["strip_base_clothing"].as_bool() {
                rule_strip = Some(strip);
            }
            if let Some(arr) = rule["mod_base_remove_objects"].as_array() {
                let set = rule_mb_rem.get_or_insert_with(HashSet::new);
                for v in arr {
                    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        set.insert(s.to_owned());
                    }
                }
            }
            if let Some(arr) = rule["mod_base_keep_objects"].as_array() {
                let set = rule_mb_keep.get_or_insert_with(HashSet::new);
                for v in arr {
                    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        set.insert(s.to_owned());
                    }
                }
            }
            if let Some(arr) = rule["remove_objects"].as_array() {
                for v in arr {
                    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        if !merged_base_rem.iter().any(|x| x == s) {
                            merged_base_rem.push(s.to_owned());
                        }
                    }
                }
            }
            if let Some(arr) = rule["item_remove_objects"].as_array() {
                let list = merged_item_rem.entry(it_pk.clone()).or_default();
                for v in arr {
                    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        if !list.iter().any(|x| x == s) {
                            list.push(s.to_owned());
                        }
                    }
                }
            }
            if let Some(ovs) = rule["overrides"].as_array() {
                for ov in ovs {
                    if let Some(draft) = override_draft_from_value(ov) {
                        let k = override_draft_key(&draft);
                        if let Some(&pos) = merged_override_pos.get(&k) {
                            merged_overrides[pos] = draft;
                        } else {
                            merged_override_pos.insert(k, merged_overrides.len());
                            merged_overrides.push(draft);
                        }
                    }
                }
            }
            if let Some(off) = rule["floor_adjust_offset"].as_f64().filter(|v| v.is_finite()) {
                rule_floor = Some(off as f32);
            }
        }

        if let Some(strip) = rule_strip {
            self.mod_base_strip_clothing = strip;
            self.mod_base_strip_manual = true;
        }
        if let Some(rems) = rule_mb_rem {
            self.mod_base_strip_paths = rems;
        }
        if let Some(keeps) = rule_mb_keep {
            for k in &keeps {
                self.mod_base_strip_paths.remove(k);
            }
            self.mod_base_keep_paths = keeps;
        }
        if !merged_base_rem.is_empty() {
            self.remove_objects_input = merged_base_rem.join(", ");
        }
        for (it_pk, list) in merged_item_rem {
            if !list.is_empty() {
                self.item_removals.insert(it_pk, list.join(", "));
            }
        }
        if !merged_overrides.is_empty() {
            self.overrides_draft = merged_overrides;
        }
        if let Some(off) = rule_floor {
            self.enable_floor_adjust = true;
            self.floor_adjust_offset = off;
        }
    }

    fn upsert_toggle_override(&mut self, target_path: &str, enabled: bool) {
        let trimmed = target_path.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(existing) = self.overrides_draft.iter_mut().find(|ov| {
            ov.kind == OverrideKind::Toggle && ov.target_path.trim().eq_ignore_ascii_case(trimmed)
        }) {
            existing.enabled = enabled;
        } else {
            let mut d = OverrideDraft::new(OverrideKind::Toggle);
            d.target_path = trimmed.to_owned();
            d.enabled = enabled;
            self.overrides_draft.push(d);
        }
        self.combo_rule_manual_edit = true;
    }

    fn upsert_blendshape_override(&mut self, target_path: &str, name: &str, value: f32) {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return;
        }
        let trimmed_path = target_path.trim();
        if let Some(existing) = self.overrides_draft.iter_mut().find(|ov| {
            ov.kind == OverrideKind::BlendShape
                && ov.target_path.trim().eq_ignore_ascii_case(trimmed_path)
                && ov.name.trim() == trimmed_name
        }) {
            existing.value = value;
        } else {
            let mut d = OverrideDraft::new(OverrideKind::BlendShape);
            d.target_path = trimmed_path.to_owned();
            d.name = trimmed_name.to_owned();
            d.value = value;
            self.overrides_draft.push(d);
        }
        self.combo_rule_manual_edit = true;
    }

    fn save_current_combination_rule(&mut self) -> Result<Vec<String>, String> {
        let av_pk = self.avatar.clone().ok_or("アバターを選択してください")?;
        if self.items.is_empty() {
            return Err("組合せルールを保存するには衣装・アイテムを1つ以上選んでください".into());
        }
        let av_guid = self.selections.get(&av_pk).map(|s| s.guid.to_ascii_lowercase()).unwrap_or_default();
        let (remove_objects, floor_offset, overrides) = serialize_modifications(
            &self.remove_objects_input,
            self.enable_floor_adjust,
            self.floor_adjust_offset,
            &self.overrides_draft,
        )?;
        let mut mb_rem: Vec<String> = self.mod_base_strip_paths.iter().cloned().collect();
        mb_rem.sort();
        let mut mb_keep: Vec<String> = self.mod_base_keep_paths.iter().cloned().collect();
        mb_keep.sort();

        let path = self.workspace_path(1).join(".kaihenfactory/combination_rules.json");
        let mut map = serde_json::Map::new();
        if path.is_file() {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                    if let Some(arr) = parsed.get("rules").and_then(Value::as_array) {
                        for entry in arr {
                            let rid = entry["rule_id"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .unwrap_or_else(|| {
                                    combination_rule_pair_id(
                                        entry["avatar_product_key"].as_str().unwrap_or(""),
                                        entry["avatar_prefab_guid"].as_str().unwrap_or(""),
                                        entry["item_product_key"].as_str().unwrap_or(""),
                                        entry["item_prefab_guid"].as_str().unwrap_or(""),
                                    )
                                });
                            map.insert(rid, entry.clone());
                        }
                    } else if let Some(obj) = parsed.as_object() {
                        for (k, v) in obj {
                            map.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
        }

        let updated_at = format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        );
        let mut saved_ids = Vec::new();
        for it_pk in &self.items {
            let it_guid = self.selections.get(it_pk).map(|s| s.guid.to_ascii_lowercase()).unwrap_or_default();
            let item_rem = self
                .item_removals
                .get(it_pk)
                .map(|raw| parse_object_path_list(raw))
                .transpose()?
                .unwrap_or_default();
            let rid = combination_rule_pair_id(&av_pk, &av_guid, it_pk, &it_guid);
            let spec = if !av_guid.is_empty() && !it_guid.is_empty() {
                4
            } else if !it_guid.is_empty() {
                3
            } else if !av_guid.is_empty() {
                2
            } else {
                1
            };
            let entry = json!({
                "rule_id": rid,
                "avatar_product_key": av_pk,
                "avatar_prefab_guid": av_guid,
                "item_product_key": it_pk,
                "item_prefab_guid": it_guid,
                "strip_base_clothing": self.mod_base_strip_clothing,
                "mod_base_remove_objects": mb_rem,
                "mod_base_keep_objects": mb_keep,
                "remove_objects": remove_objects,
                "item_remove_objects": item_rem,
                "overrides": overrides,
                "floor_adjust_offset": floor_offset,
                "note": "Saved from GUI",
                "source": "user_saved",
                "updated_at": updated_at,
                "specificity_rank": spec,
            });
            map.insert(rid.clone(), entry.clone());
            if let Some(pos) = self.catalog.combination_rules.iter().position(|r| r["rule_id"].as_str() == Some(rid.as_str())) {
                self.catalog.combination_rules[pos] = entry;
            } else {
                self.catalog.combination_rules.push(entry);
            }
            saved_ids.push(rid);
        }
        atomic_json(&path, &Value::Object(map), true)?;
        self.active_combination_rule_ids = saved_ids.clone();
        self.combo_rule_loaded_key = self.current_combination_key();
        self.set_status_idle(format!(
            "現在の調整を組合せルールに保存しました（{}件）。次回から0トークンで自動適用されます。",
            saved_ids.len()
        ));
        Ok(saved_ids)
    }

    fn effective_item_fit(&self, key: &str) -> ItemFitDraft {
        self.item_fits.get(key).cloned().unwrap_or_default()
    }

    fn legacy_listed_for_pair(&self, avatar_key: &str, item_key: &str) -> bool {
        let Some(avatar_id) = self
            .catalog
            .products
            .iter()
            .find(|p| p.product_key == avatar_key)
            .and_then(|p| p.product_id.as_deref())
        else {
            return false;
        };
        self.catalog
            .products
            .iter()
            .find(|p| p.product_key == item_key)
            .is_some_and(|p| p.listed_avatar_product_ids.iter().any(|id| id == avatar_id))
    }

    fn resolve_route_for_item(&self, key: &str) -> ItemRouteInfo {
        let Some(avatar_key) = self.avatar.as_deref() else {
            return ItemRouteInfo::default();
        };
        let selected_guid = self.selections.get(key).map(|s| s.guid.as_str());
        let legacy = self.legacy_listed_for_pair(avatar_key, key);
        route_for_pair(
            &self.catalog.combinations,
            avatar_key,
            key,
            selected_guid,
            legacy,
        )
    }

    fn apply_route_for_item(&mut self, key: &str) {
        let Some(avatar_key) = self.avatar.clone() else {
            return;
        };
        let selected_guid = self.selections.get(key).map(|s| s.guid.clone());
        let row = best_combination_row(
            &self.catalog.combinations,
            &avatar_key,
            key,
            selected_guid.as_deref(),
        )
        .cloned();
        if let Some(row) = &row {
            let guid = row["item_prefab_guid"].as_str().unwrap_or("").trim();
            if guid.len() == 32 && guid.bytes().all(|b| b.is_ascii_hexdigit()) {
                let source = row["item_package_source"].as_str().unwrap_or("").trim();
                let sha = row["item_package_sha256"].as_str().unwrap_or("").trim();
                let package = if !source.is_empty() && !sha.is_empty() {
                    Some(json!({"source": source, "sha256": sha}))
                } else {
                    None
                };
                self.selections.insert(
                    key.to_owned(),
                    SelectedPrefab {
                        guid: guid.to_ascii_lowercase(),
                        package,
                    },
                );
            }
        }
        let route = self.resolve_route_for_item(key);
        match route.fit_mode {
            FitMode::MochiFitter => {
                self.item_fits.insert(
                    key.to_owned(),
                    ItemFitDraft {
                        fit_mode: FitMode::MochiFitter,
                        source_character: route.source_character.clone(),
                        target_character: route.target_character.clone(),
                        profile_id: route.profile_id.clone(),
                    },
                );
            }
            FitMode::Native => {
                self.item_fits.remove(key);
            }
        }
        self.item_routes.insert(key.to_owned(), route);
    }

    fn apply_routes_to_current_items(&mut self) {
        for key in self.items.clone() {
            self.apply_route_for_item(&key);
        }
    }

    fn refresh_item_routes_only(&mut self) {
        let items = self.items.clone();
        for key in items {
            let route = self.resolve_route_for_item(&key);
            self.item_routes.insert(key, route);
        }
    }

    fn item_route_missing_reason(&self, key: &str) -> Option<String> {
        let route = self.item_routes.get(key)?;
        if !route.missing_profile() {
            return None;
        }
        let name = self
            .catalog
            .products
            .iter()
            .find(|p| p.product_key == key)
            .map(|p| p.name.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("衣装");
        Some(format!(
            "「{name}」は変換元プロファイルが未導入のため通常適用へフォールバックできません。左の「もちふぃった～プロファイル」から取得・Unityへ導入して再同期してください。"
        ))
    }

    fn item_needs_explicit_confirmation(&self, key: &str) -> bool {
        !self
            .item_routes
            .get(key)
            .is_some_and(ItemRouteInfo::auto_confirmed)
    }

    fn restore_selection_from_request(
        &mut self,
        row: &Value,
        allow_empty_items: bool,
        preserve_proposal_meta: bool,
        check_proposal_actionable: bool,
    ) -> Result<String, String> {
        if self.catalog.products.is_empty() {
            return Err("カタログの読み込みを待っています".into());
        }
        if check_proposal_actionable && row["actionable_now"].as_bool() != Some(true) {
            return Err("この提案はBOOTHからの取得またはプロファイル準備が先に必要です".into());
        }
        let av_key = row["avatar_product_key"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| self.avatar.clone())
            .ok_or("アバターを選択してください")?;
        if !self.catalog.products.iter().any(|p| p.product_key == av_key && p.can_avatar()) {
            return Err("選択されたアバターが現在利用できません。".into());
        }
        let parse_binding = |guid_val: &Value, package: &Value, require_pkg: bool| -> Result<SelectedPrefab, String> {
            let guid = guid_val.as_str().ok_or("Missing prefab GUID")?;
            if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Invalid saved prefab binding".into());
            }
            let has_pkg = package["source"].as_str().is_some() && package["sha256"].as_str().is_some();
            if require_pkg && !has_pkg {
                return Err("Invalid saved package binding".into());
            }
            Ok(SelectedPrefab {
                guid: guid.to_owned(),
                package: if has_pkg { Some(package.clone()) } else { None },
            })
        };
        let mut new_selections = std::collections::BTreeMap::new();
        new_selections.insert(
            av_key.clone(),
            parse_binding(&row["avatar_prefab_guid"], &row["avatar_package"], false)?,
        );
        let req_fit = row["fit_mode"].as_str().unwrap_or("native");
        let req_src = row["source_character"].as_str().unwrap_or("").to_owned();
        let req_dst = row["target_character"].as_str().unwrap_or("").to_owned();
        let req_prof = row["profile_id"].as_str().unwrap_or("").to_owned();

        let mut new_items = Vec::new();
        let mut new_item_fits = HashMap::new();
        let mut new_removals = HashMap::new();
        let mut new_attach_targets = HashMap::new();

        if let Some(arr) = row["items"].as_array() {
            let has_per_item_fit = arr.iter().any(|it| it["fit_mode"].as_str().is_some_and(|s| !s.trim().is_empty()));
            for item in arr {
                let key = item["product_key"].as_str().ok_or("Missing product key")?.to_owned();
                if !self.catalog.products.iter().any(|p| p.product_key == key && p.can_item())
                    || new_selections.contains_key(&key)
                {
                    return Err("過去のコーデに現在選択できない商品があります。".into());
                }
                new_selections.insert(
                    key.clone(),
                    parse_binding(&item["prefab_guid"], &item["package"], false)?,
                );
                let item_fit = resolve_restored_item_fit(
                    item,
                    has_per_item_fit,
                    req_fit,
                    &req_src,
                    &req_dst,
                    &req_prof,
                );
                new_item_fits.insert(key.clone(), item_fit);
                if let Some(att) = item["attach_target"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    new_attach_targets.insert(key.clone(), att.to_owned());
                }
                if let Some(rems) = item["remove_objects"].as_array() {
                    let joined: Vec<&str> = rems.iter().filter_map(|v| v.as_str()).filter(|s| !s.trim().is_empty()).collect();
                    if !joined.is_empty() {
                        new_removals.insert(key.clone(), joined.join(", "));
                    }
                }
                new_items.push(key);
            }
        }
        if !allow_empty_items && new_items.is_empty() {
            return Err("Missing outfit list".into());
        }

        let mut new_overrides = Vec::new();
        if let Some(ovs) = row["overrides"].as_array() {
            for ov in ovs {
                let kind_str = ov["kind"].as_str().unwrap_or_default();
                let target_path = ov["target_path"].as_str().unwrap_or("").to_owned();
                let ov_name = ov["name"].as_str().unwrap_or("").to_owned();
                match kind_str {
                    "blendshape" => {
                        let mut d = OverrideDraft::new(OverrideKind::BlendShape);
                        d.target_path = target_path;
                        d.name = ov_name;
                        d.value = ov["value"].as_f64().unwrap_or(100.0) as f32;
                        new_overrides.push(d);
                    }
                    "toggle" => {
                        let mut d = OverrideDraft::new(OverrideKind::Toggle);
                        d.target_path = target_path;
                        d.enabled = ov["enabled"].as_bool().unwrap_or(true);
                        new_overrides.push(d);
                    }
                    "material_color" => {
                        let mut d = OverrideDraft::new(OverrideKind::MaterialColor);
                        d.target_path = target_path;
                        d.name = ov_name;
                        if let Some(rgba) = ov["rgba"].as_array().filter(|a| a.len() == 4) {
                            for i in 0..4 {
                                let c = rgba[i].as_f64().unwrap_or(1.0).clamp(0.0, 1.0);
                                d.color[i] = (c * 255.0).round() as u8;
                            }
                        }
                        new_overrides.push(d);
                    }
                    _ => {}
                }
            }
        }

        self.clear_draft_selection(false);
        self.avatar = Some(av_key.clone());
        self.items = new_items;
        self.selections = new_selections;
        self.item_fits = new_item_fits;
        self.item_removals = new_removals;
        self.item_attach_targets = new_attach_targets;
        self.overrides_draft = new_overrides;
        self.item_routes.clear();
        self.refresh_item_routes_only();
        if preserve_proposal_meta {
            self.seed_proposal_routes(row);
        }
        self.mod_base_loaded_guid = None;
        self.sync_mod_base_for_current_avatar(true);
        if let Some(strip) = row["strip_base_clothing"].as_bool() {
            self.mod_base_strip_clothing = strip;
            self.mod_base_strip_manual = true;
        }
        if let Some(rems) = row["mod_base_remove_objects"].as_array() {
            self.mod_base_strip_paths = rems.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        }
        if let Some(keeps) = row["mod_base_keep_objects"].as_array() {
            self.mod_base_keep_paths = keeps.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        }

        if let Some(rems) = row["remove_objects"].as_array() {
            let joined: Vec<&str> = rems.iter().filter_map(|v| v.as_str()).filter(|s| !s.trim().is_empty()).collect();
            self.remove_objects_input = joined.join(", ");
        }
        if let Some(off) = row["floor_adjust_offset"].as_f64().filter(|v| v.is_finite()) {
            self.enable_floor_adjust = true;
            self.floor_adjust_offset = off as f32;
        }
        if let Some(plats) = row["platforms"].as_array().filter(|a| !a.is_empty()) {
            self.platforms = [
                plats.iter().any(|v| v.as_str() == Some("windows")),
                plats.iter().any(|v| v.as_str() == Some("quest")),
                plats.iter().any(|v| v.as_str() == Some("ios")),
            ];
            if !self.platforms.iter().any(|p| *p) {
                self.platforms = [true, false, false];
            }
        }
        if !preserve_proposal_meta {
            if let Some(av_name) = row["avatar_name"].as_str().filter(|s| !s.trim().is_empty()) {
                self.name = av_name.to_owned();
            }
        } else {
            self.name = row["avatar_name"].as_str().unwrap_or("").to_owned();
        }
        if row["upload_mode"].as_str() == Some("update") {
            if let Some(upd_id) = row["update_from_selection_id"].as_str() {
                if self.catalog.update_targets.iter().any(|r| {
                    r["selection_id"].as_str() == Some(upd_id)
                        && r["avatar_product_key"].as_str() == Some(av_key.as_str())
                        && r["blueprint_id"].as_str().is_some_and(|b| !b.trim().is_empty())
                        && (r["pending_updates"].as_i64().unwrap_or(0) <= 1)
                }) {
                    self.update_target = Some(upd_id.to_owned());
                    self.visibility_mode = VisibilityMode::Preserve;
                }
            }
        }

        if preserve_proposal_meta {
            self.active_proposal_id = row["selection_id"].as_str().map(str::to_owned);
            self.active_proposal_origin = row["origin"].as_str().map(str::to_owned);
            self.active_proposal_key = row["proposal_key"].as_str().map(str::to_owned);
        }
        let saved_confirmed = row["compatibility_confirmed"].as_bool() == Some(true)
            && matches!(
                row["compatibility_source"].as_str(),
                Some("manual" | "previous_upload" | "mochifitter")
            );
        self.compatible = saved_confirmed;
        self.combo_rule_loaded_key = self.current_combination_key();
        self.combo_rule_manual_edit = true;
        self.active_combination_rule_ids = self
            .matching_combination_rules()
            .into_iter()
            .filter_map(|(_, r)| r["rule_id"].as_str().map(str::to_owned))
            .collect();
        Ok("コーデ設定を左側の「コーデ構成」に読み込みました。内容・対象を確認のうえ実行してください。".into())
    }

    fn restore_selection_for_reedit(&mut self, row: &Value, upload_state: Option<&str>) -> Result<String, String> {
        let mut msg = self.restore_selection_from_request(row, true, false, false)?;
        let should_supersede = matches!(
            upload_state,
            Some("compatibility_unconfirmed" | "stopped" | "pending")
        );
        if should_supersede {
            if let Some(old_id) = row["selection_id"].as_str() {
                self.superseding_selection_id = Some(old_id.to_owned());
                msg.push_str("（保存すると元の未完了予約を自動的に置き換えます）");
            }
        }
        Ok(msg)
    }

    fn apply_known_combination(&mut self, row: &Value) -> Result<(), String> {
        self.restore_selection_from_request(row, false, false, false).map(|_| ())
    }

    fn add_item(&mut self, key: &str, reuse_known: bool) {
        let Some(p) = self.catalog.products.iter().find(|p| p.product_key == key).cloned() else {
            return;
        };
        if !self.items.iter().any(|k| k == &p.product_key) {
            self.items.push(p.product_key.clone());
        }
        if let Some(default_pf) = p
            .default_item_prefab
            .as_ref()
            .or(p.previous_item.as_ref())
            .or(p.single_prefab.as_ref())
        {
            self.selections.insert(p.product_key.clone(), SelectedPrefab::from(default_pf));
        }
        self.compatible = false;
        self.apply_route_for_item(&p.product_key);
        if reuse_known {
            self.reuse_known_combination();
        }
    }

    fn apply_outfit_suggestion_card(&mut self, chosen: &OutfitSuggestionCard) {
        self.add_item(&chosen.key, false);
        if let Some((binding, fit)) = &chosen.conversion {
            self.selections.insert(chosen.key.clone(), SelectedPrefab::from(binding));
            self.item_fits.insert(chosen.key.clone(), fit.clone());
            self.item_routes.insert(
                chosen.key.clone(),
                ItemRouteInfo {
                    tier: RouteTier::ConvertiblePrepared,
                    fit_mode: FitMode::MochiFitter,
                    source_character: fit.source_character.clone(),
                    target_character: fit.target_character.clone(),
                    profile_id: fit.profile_id.clone(),
                    evidence: chosen.evidence.clone(),
                    profile_guidance: format!(
                        "変換プロファイル準備済み: {} → {}（Profile {}）",
                        fit.source_character, fit.target_character, fit.profile_id
                    ),
                    manual_override: false,
                },
            );
        } else if chosen.tier != "convertible" {
            self.item_fits.remove(&chosen.key);
        }
        if chosen.route_count > 1 {
            self.set_status_idle(format!(
                "{} を衣装に追加しました（Prefab/変換候補が {}件あります。必要に応じて「適用方式・詳細」または「Prefab調整」で調整してください）。",
                chosen.name, chosen.route_count
            ));
        }
    }

    fn reuse_known_combination(&mut self) {
        let row = {
            let mut matches = self.matching_product_history();
            let Some(row) = matches.next().cloned() else {
                return;
            };
            if matches.next().is_some() {
                return;
            }
            row
        };
        if let Err(e) = self.apply_known_combination(&row) {
            self.set_status_error(e);
        }
    }

    fn choose_known_combination(&mut self, ui: &mut egui::Ui) {
        if self.catalog.products.is_empty() || !self.items.is_empty() {
            return;
        }
        let Some(product) = self
            .avatar
            .as_ref()
            .and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key && p.can_avatar()))
        else {
            return;
        };
        let Some(rows) = product.known_combinations.as_ref() else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        let mut selected = None;
        egui::CollapsingHeader::new("以前のコーデ")
            .id_salt("known-combinations")
            .default_open(true)
            .show(ui, |ui| {
                for (index, row) in rows.iter().enumerate() {
                    let Some(items) = row["items"].as_array() else {
                        continue;
                    };
                    let names: Option<Vec<&str>> = items
                        .iter()
                        .map(|item| {
                            let key = item["product_key"].as_str()?;
                            self.catalog
                                .products
                                .iter()
                                .find(|p| p.product_key == key && p.can_item())
                                .map(|p| p.name.as_str())
                        })
                        .collect();
                    let Some(names) = names else {
                        continue;
                    };
                    if names.is_empty() {
                        continue;
                    }
                    ui.push_id(index, |ui| {
                        if ui
                            .button(names.join(" + "))
                            .on_hover_text("過去にアップロードした組み合わせを選択します。改変やアップロードはまだ開始しません。")
                            .clicked()
                        {
                            selected = Some(row.clone());
                        }
                    });
                }
            });
        if let Some(row) = selected {
            if let Err(e) = self.apply_known_combination(&row) {
                self.set_status_error(e);
            }
        }
    }

    fn selected_prefab_info(&self, key: &str) -> Option<PrefabCandidate> {
        let sel = self.selections.get(key)?;
        let prod = self.catalog.products.iter().find(|p| p.product_key == key)?;
        let mut matched: Option<(&str, &PrefabCandidate)> = None;
        for pkg in prod
            .packages
            .iter()
            .filter(|pkg| sel.package.is_none() || sel.matches_archive(pkg))
        {
            for pf in pkg.prefabs.iter().filter(|pf| pf.guid == sel.guid) {
                match matched {
                    None => matched = Some((pkg.sha256.as_str(), pf)),
                    Some((sha, prev)) => {
                        if sha != pkg.sha256.as_str() || prev.path != pf.path {
                            return None;
                        }
                        if !prev.inspected && pf.inspected {
                            matched = Some((pkg.sha256.as_str(), pf));
                        }
                    }
                }
            }
        }
        matched.map(|(_, pf)| pf.clone())
    }

    fn seed_proposal_routes(&mut self, row: &Value) {
        let has_meta = row.get("proposal_tier").is_some()
            || row.get("past_success").is_some()
            || row.get("conversion_prepared").is_some();
        if !has_meta {
            return;
        }
        let tier_str = row["proposal_tier"]
            .as_str()
            .or_else(|| row["compatibility_tier"].as_str())
            .unwrap_or("");
        let past_success = row["past_success"].as_bool() == Some(true);
        let conversion_prepared = row["conversion_prepared"].as_bool() == Some(true);
        for key in self.items.clone() {
            let fit = self.effective_item_fit(&key);
            let tier = if past_success || tier_str == "confirmed" {
                RouteTier::Confirmed
            } else if tier_str == "convertible" {
                if conversion_prepared {
                    RouteTier::ConvertiblePrepared
                } else {
                    RouteTier::ConvertibleMissing
                }
            } else if tier_str == "listed" {
                RouteTier::Listed
            } else {
                RouteTier::Unconfirmed
            };
            let profile_guidance = match tier {
                RouteTier::Confirmed => {
                    if fit.fit_mode == FitMode::MochiFitter {
                        format!(
                            "過去の成功設定を復元: {} → {}（Profile {}）",
                            fit.source_character, fit.target_character, fit.profile_id
                        )
                    } else {
                        "過去の成功実績から通常適用を自動選択しました。".to_owned()
                    }
                }
                RouteTier::ConvertiblePrepared => format!(
                    "変換プロファイル準備済み: {} → {}（Profile {}）",
                    fit.source_character, fit.target_character, fit.profile_id
                ),
                RouteTier::ConvertibleMissing => proposal_missing_conditions(row),
                RouteTier::Listed => {
                    "商品記載の対応候補です。対応を確認してから試着します。".to_owned()
                }
                RouteTier::Unconfirmed => proposal_confirmation_reason(row),
            };
            self.item_routes.insert(
                key,
                ItemRouteInfo {
                    tier,
                    fit_mode: fit.fit_mode,
                    source_character: fit.source_character.clone(),
                    target_character: fit.target_character.clone(),
                    profile_id: fit.profile_id.clone(),
                    evidence: row["proposal_reason"].as_str().unwrap_or("").to_owned(),
                    profile_guidance,
                    manual_override: false,
                },
            );
        }
    }

    fn apply_proposal(&mut self, row: &Value) -> Result<String, String> {
        self.restore_selection_from_request(row, row["origin"].as_str() == Some("natural_language"), true, true)
    }

    fn plan_proposal_tryon(
        &mut self,
        row: &Value,
        confirm_unproven: bool,
    ) -> Result<ProposalTryonPlan, String> {
        let readiness = proposal_readiness(row);
        match readiness {
            ProposalReadiness::MissingProfile => {
                return Err(proposal_missing_conditions(row));
            }
            ProposalReadiness::NeedsConfirmation if !confirm_unproven => {
                return Err(proposal_confirmation_reason(row));
            }
            _ => {}
        }
        self.restore_selection_from_request(
            row,
            row["origin"].as_str() == Some("natural_language"),
            true,
            false,
        )?;
        if readiness == ProposalReadiness::NeedsConfirmation {
            // Explicit confirmation of a previously unproven pair records
            // compatibility_confirmed=true / compatibility_source=manual on save.
            self.compatible = true;
        }
        let (selection_id, saved_message) = self.save_selection()?;
        let args = create_avatar_task_args(Some(selection_id.as_str()));
        Ok(ProposalTryonPlan {
            task: "create-avatar",
            args,
            selection_id,
            saved_message,
            center_tab: "gallery",
            opens_unity_review: false,
            registers_cau_selection: false,
        })
    }

    fn start_proposal_tryon(
        &mut self,
        row: &Value,
        confirm_unproven: bool,
    ) -> Result<ProposalTryonPlan, String> {
        let plan = self.plan_proposal_tryon(row, confirm_unproven)?;
        self.center_tab = CenterTab::Gallery;
        let args_ref: Vec<&str> = plan.args.iter().map(String::as_str).collect();
        match self.start_task(plan.task, &args_ref) {
            Ok(()) => Ok(plan),
            Err(e) => Err(format!(
                "{}; 作成を開始できませんでした。「保存済みを実行」で再開してください。{e}",
                plan.saved_message
            )),
        }
    }

    fn add_to_tryon_tray(&mut self, row: &Value, confirm_unproven: bool) -> Result<String, String> {
        let readiness = proposal_readiness(row);
        match readiness {
            ProposalReadiness::MissingProfile => return Err(proposal_missing_conditions(row)),
            ProposalReadiness::NeedsConfirmation if !confirm_unproven => {
                return Err(proposal_confirmation_reason(row));
            }
            _ => {}
        }
        let proposal_id = row["selection_id"]
            .as_str()
            .ok_or("提案の識別子がありません。")?;
        if self
            .tryon_tray
            .iter()
            .any(|entry| entry.proposal["selection_id"].as_str() == Some(proposal_id))
        {
            return Ok("この提案はすでに試着トレイに追加済みです。".to_owned());
        }
        let id = self.next_tray_entry_id;
        self.next_tray_entry_id = self.next_tray_entry_id.wrapping_add(1);
        let title = request_card_display_name(row, &self.catalog.products);
        self.tryon_tray.push(TryonTrayEntry {
            id,
            proposal: row.clone(),
            confirm_unproven,
            selection_id: None,
            last_error: None,
        });
        Ok(format!(
            "「{title}」を試着トレイに追加しました（{}件）。「4アングル試着」タブでまとめてバッチ試着を開始できます。",
            self.tryon_tray.len()
        ))
    }

    fn tray_failure_cause(&self, row: &Value) -> String {
        let selection_id = row["selection_id"].as_str().unwrap_or("");
        if let Some(issue) = self.catalog.issues.iter().find(|issue| {
            issue["state"].as_str() == Some("open")
                && issue["selection_id"].as_str() == Some(selection_id)
        }) {
            let summary = issue["symptom_summary"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    issue["symptom"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                });
            if let Some(summary) = summary {
                return humanize_legacy_history_message(summary);
            }
        }
        if let Some(text) = format_upload_guidance(row, true) {
            return text;
        }
        "試着の作成に失敗しました。原因を確認してから、この案だけ再試行してください。".to_owned()
    }

    fn tray_entry_view(&self, entry: &TryonTrayEntry) -> TrayEntryView {
        let title = {
            let name = request_card_display_name(&entry.proposal, &self.catalog.products);
            if name.trim().is_empty() || name == "改変予約" {
                "提案コーデ".to_owned()
            } else {
                name
            }
        };
        if let Some(err) = entry.last_error.as_ref().filter(|s| !s.trim().is_empty()) {
            return TrayEntryView {
                title,
                status_label: "開始できません".to_owned(),
                tone: theme::Tone::Danger,
                cause: Some(err.clone()),
                failed: true,
            };
        }
        let Some(selection_id) = entry.selection_id.as_deref() else {
            return TrayEntryView {
                title,
                status_label: "トレイ待機".to_owned(),
                tone: theme::Tone::Neutral,
                cause: None,
                failed: false,
            };
        };
        let Some(row) = self
            .catalog
            .uploads
            .iter()
            .find(|row| row["selection_id"].as_str() == Some(selection_id))
        else {
            return TrayEntryView {
                title,
                status_label: "試着待ち（再同期で反映）".to_owned(),
                tone: theme::Tone::Accent,
                cause: None,
                failed: false,
            };
        };
        let state = row["state"].as_str().unwrap_or("");
        let label = row["display_status_label"]
            .as_str()
            .or_else(|| row["progress_label"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| comparison_status_label(row));
        match state {
            "stopped" | "compatibility_unconfirmed" | "output_missing" => TrayEntryView {
                title,
                status_label: label,
                tone: upload_state_tone(Some(state)),
                cause: Some(self.tray_failure_cause(row)),
                failed: true,
            },
            "upload_review_required" => TrayEntryView {
                title,
                status_label: label,
                tone: upload_state_tone(Some(state)),
                cause: None,
                failed: false,
            },
            "cau_registered" | "upload_confirmed_cau" | "upload_confirmed_manual" | "pending" => {
                TrayEntryView {
                    title,
                    status_label: label,
                    tone: upload_state_tone(Some(state)),
                    cause: None,
                    failed: false,
                }
            }
            _ => TrayEntryView {
                title,
                status_label: label,
                tone: upload_state_tone(Some(state)),
                cause: format_upload_guidance(row, true),
                failed: false,
            },
        }
    }

    fn start_tray_batch_tryon(&mut self) -> Result<Vec<String>, String> {
        if !self.ready {
            return Err("先に「再同期」を完了してください。".into());
        }
        if self.child.is_some() || self.retry_at.is_some() {
            return Err("他の処理の完了を待っています…".into());
        }
        let pending_indices: Vec<usize> = self
            .tryon_tray
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.selection_id.is_none())
            .map(|(idx, _)| idx)
            .collect();
        if pending_indices.is_empty() {
            return Err("トレイに未実行の提案がありません。失敗した案は「この案だけ再試行」で個別に再試行できます。".into());
        }
        let mut selection_ids: Vec<String> = Vec::new();
        for idx in pending_indices {
            let (proposal, confirm_unproven) = {
                let entry = &self.tryon_tray[idx];
                (entry.proposal.clone(), entry.confirm_unproven)
            };
            match self.plan_proposal_tryon(&proposal, confirm_unproven) {
                Ok(plan) => {
                    if !selection_ids.contains(&plan.selection_id) {
                        selection_ids.push(plan.selection_id.clone());
                    }
                    if let Some(entry) = self.tryon_tray.get_mut(idx) {
                        entry.selection_id = Some(plan.selection_id);
                        entry.last_error = None;
                    }
                }
                Err(error) => {
                    if let Some(entry) = self.tryon_tray.get_mut(idx) {
                        entry.last_error = Some(error);
                    }
                }
            }
        }
        if selection_ids.is_empty() {
            let causes: Vec<String> = self
                .tryon_tray
                .iter()
                .filter_map(|entry| entry.last_error.clone())
                .collect();
            return Err(if causes.is_empty() {
                "トレイの提案を開始できませんでした。".to_owned()
            } else {
                format!("トレイの提案を開始できませんでした: {}", causes.join(" / "))
            });
        }
        let args = create_avatar_batch_task_args(&selection_ids);
        let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
        self.center_tab = CenterTab::Gallery;
        if let Err(error) = self.start_task("create-avatar", &args_ref) {
            return Err(format!(
                "{}件の提案を保存しましたが、バッチ試着を開始できませんでした。保存済みを実行で再開してください。{error}",
                selection_ids.len()
            ));
        }
        Ok(selection_ids)
    }

    fn retry_tray_entry(&mut self, entry_id: u64) -> Result<String, String> {
        let index = self
            .tryon_tray
            .iter()
            .position(|entry| entry.id == entry_id)
            .ok_or("再試行するトレイの案が見つかりません。")?;
        let entry = self.tryon_tray[index].clone();
        let view = self.tray_entry_view(&entry);
        if !view.failed {
            return Err("失敗した案だけを個別に再試行できます。".into());
        }
        if self.child.is_some() || self.retry_at.is_some() {
            return Err("他の処理の完了を待っています…".into());
        }
        let selection_id = if let Some(id) = entry.selection_id.clone() {
            id
        } else {
            match self.plan_proposal_tryon(&entry.proposal, entry.confirm_unproven) {
                Ok(plan) => {
                    if let Some(stored) = self.tryon_tray.get_mut(index) {
                        stored.selection_id = Some(plan.selection_id.clone());
                        stored.last_error = None;
                    }
                    plan.selection_id
                }
                Err(error) => {
                    if let Some(stored) = self.tryon_tray.get_mut(index) {
                        stored.last_error = Some(error.clone());
                    }
                    return Err(error);
                }
            }
        };
        let args = create_avatar_task_args(Some(selection_id.as_str()));
        let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
        self.center_tab = CenterTab::Gallery;
        self.start_task("create-avatar", &args_ref)?;
        Ok(selection_id)
    }

    fn apply_tray_actions(&mut self, actions: TrayUiActions) {
        if let Some(entry_id) = actions.remove_entry {
            self.tryon_tray.retain(|entry| entry.id != entry_id);
            self.set_status_idle("試着トレイから案を外しました。");
        }
        if actions.clear_requested && !self.tryon_tray.is_empty() {
            self.tryon_tray.clear();
            self.comparison_focus = None;
            self.comparison_zoom = None;
            self.set_status_idle("試着トレイを空にしました。");
        }
        if let Some(entry_id) = actions.retry_entry {
            match self.retry_tray_entry(entry_id) {
                Ok(_) => self.set_status_running("失敗した案だけを再試行中…"),
                Err(error) => self.set_status_error(error),
            }
        }
        if actions.batch_requested {
            match self.start_tray_batch_tryon() {
                Ok(ids) => self.set_status_running(format!(
                    "{}件の提案をまとめてバッチ試着中（1回の実行で順番に処理します）",
                    ids.len()
                )),
                Err(error) => self.set_status_error(error),
            }
        }
    }

    fn render_tryon_tray_panel(
        &self,
        ui: &mut egui::Ui,
        idle: bool,
        has_catalog: bool,
    ) -> TrayUiActions {
        let mut actions = TrayUiActions::default();
        if self.tryon_tray.is_empty() {
            return actions;
        }
        let pending_count = self
            .tryon_tray
            .iter()
            .filter(|entry| entry.selection_id.is_none())
            .count();
        theme::card_frame(false).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("試着トレイ").strong());
                theme::badge(ui, theme::Tone::Neutral, &format!("{}件", self.tryon_tray.len()));
                if pending_count > 0 {
                    theme::badge(ui, theme::Tone::Accent, &format!("未実行 {pending_count}件"));
                }
                if ui
                    .add_enabled(
                        idle && has_catalog && pending_count > 0,
                        theme::primary_button("まとめてバッチ試着を開始"),
                    )
                    .on_hover_text("トレイの未実行案を1つのバッチで順番に4アングル試着します（Unity (CAU) は自動で開きません）。")
                    .on_disabled_hover_text("同期・処理完了後、または未実行の案がある場合に開始できます。")
                    .clicked()
                {
                    actions.batch_requested = true;
                }
                if ui
                    .add_enabled(idle, egui::Button::new("トレイを空にする"))
                    .on_hover_text("トレイの対応付けだけを空にします。保存済みの履歴や生成結果は削除しません。")
                    .clicked()
                {
                    actions.clear_requested = true;
                }
            });
            ui.label(
                egui::RichText::new("追加した案をまとめて順番に試着し、結果を横並びで比較できます。比較しただけではCAU送信対象になりません。")
                    .small()
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.add_space(theme::SPACE_1);
            for entry in &self.tryon_tray {
                let view = self.tray_entry_view(entry);
                theme::card_frame(view.failed).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(&view.title).strong());
                        theme::badge(ui, view.tone, &view.status_label);
                        if view.failed {
                            theme::badge(ui, theme::Tone::Danger, "要再試行");
                        }
                    });
                    if let Some(cause) = view.cause.as_deref() {
                        ui.label(
                            egui::RichText::new(format!("原因: {cause}"))
                                .small()
                                .color(if view.failed {
                                    theme::DANGER_FG
                                } else {
                                    theme::MUTED_FOREGROUND
                                }),
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        if view.failed {
                            if ui
                                .add_enabled(idle, egui::Button::new("この案だけ再試行"))
                                .on_hover_text("この失敗した案だけを再試行します。他の案は巻き込みません。")
                                .on_disabled_hover_text("処理の完了後に実行できます。")
                                .clicked()
                            {
                                actions.retry_entry = Some(entry.id);
                            }
                        }
                        if ui
                            .add_enabled(idle, egui::Button::new("トレイから外す"))
                            .on_hover_text("この案を試着トレイから外します。保存済みの履歴は削除しません。")
                            .clicked()
                        {
                            actions.remove_entry = Some(entry.id);
                        }
                    });
                });
                ui.add_space(theme::SPACE_1);
            }
        });
        ui.add_space(theme::SPACE_2);
        actions
    }

    fn comparison_request_for(&self, selection_id: &str) -> Option<Value> {
        let path = Path::new(&self.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{selection_id}.json"));
        if let Ok(raw) = fs::read(path) {
            if let Ok(value) = serde_json::from_slice::<Value>(&raw) {
                if value.is_object() {
                    return Some(value);
                }
            }
        }
        self.catalog
            .requests
            .iter()
            .find(|row| row["selection_id"].as_str() == Some(selection_id))
            .cloned()
    }

    fn comparison_candidate_from_upload(&self, row: &Value) -> Option<ComparisonCandidate> {
        let selection_id = row["selection_id"].as_str()?.trim();
        if selection_id.is_empty() {
            return None;
        }
        let request = self.comparison_request_for(selection_id);
        let title = {
            let by_upload = upload_card_display_name(row, "");
            if !by_upload.is_empty() && by_upload != "試着アバター" {
                by_upload
            } else if let Some(req) = request.as_ref() {
                request_card_display_name(req, &self.catalog.products)
            } else {
                "試着アバター".to_owned()
            }
        };
        Some(ComparisonCandidate {
            selection_id: selection_id.to_owned(),
            title,
            upload: row.clone(),
            request,
        })
    }

    fn comparison_candidates(&self, rendered_rows: &[&Value]) -> Vec<ComparisonCandidate> {
        let tray_ids: HashSet<&str> = self
            .tryon_tray
            .iter()
            .filter_map(|entry| entry.selection_id.as_deref())
            .collect();
        let mut tray_candidates: Vec<ComparisonCandidate> = rendered_rows
            .iter()
            .filter(|row| {
                row["selection_id"]
                    .as_str()
                    .is_some_and(|id| tray_ids.contains(id))
            })
            .filter_map(|row| self.comparison_candidate_from_upload(row))
            .collect();
        if tray_candidates.len() >= 2 {
            tray_candidates.truncate(4);
            return tray_candidates;
        }
        if rendered_rows.len() < 2 {
            return Vec::new();
        }
        rendered_rows
            .iter()
            .filter_map(|row| self.comparison_candidate_from_upload(row))
            .take(4)
            .collect()
    }

    fn duplicate_comparison_candidate(
        &mut self,
        selection_id: &str,
    ) -> Result<(String, String), String> {
        if !self.ready {
            return Err("先に「再同期」を完了してください。".into());
        }
        let base_id = uuid::Uuid::parse_str(selection_id)
            .map_err(|_| "選択内容の識別子が不正です。".to_owned())?
            .to_string();
        let request_path = Path::new(&self.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{base_id}.json"));
        let mut base: Value = if let Ok(raw) = fs::read(&request_path) {
            serde_json::from_slice(&raw).map_err(|e| format!("元のコーデを読み込めません: {e}"))?
        } else {
            self.catalog
                .requests
                .iter()
                .find(|row| row["selection_id"].as_str() == Some(base_id.as_str()))
                .cloned()
                .ok_or("複製する保存済みコーデが見つかりません。再同期してから選び直してください。")?
        };
        if base["decision"].as_str() != Some("accepted") {
            return Err("複製できる保存済みコーデが見つかりません。".into());
        }
        let new_id = uuid::Uuid::new_v4().to_string();
        let fit_mode = base["fit_mode"].as_str().unwrap_or("native").to_owned();
        let obj = base
            .as_object_mut()
            .ok_or("元のコーデの形式が不正です。")?;
        for derived in [
            "request_hash",
            "saved_at_ns",
            "is_current",
            "display_name",
            "base_display_name",
            "display_status_label",
            "progress_label",
            "state",
            "proposal_key",
            "proposal_score",
            "condition_hash",
            "supersedes_selection_id",
            "request_item_names",
            "avatar_product_name",
        ] {
            obj.remove(derived);
        }
        obj.insert("selection_id".into(), json!(new_id));
        obj.insert("decision".into(), json!("proposed"));
        obj.insert("origin".into(), json!("manual"));
        obj.insert("actionable_now".into(), json!(true));
        obj.insert(
            "conversion_required".into(),
            json!(fit_mode.eq_ignore_ascii_case("mochifitter")),
        );
        obj.insert("conversion_prepared".into(), json!(true));
        obj.insert("caveats".into(), json!([]));
        obj.insert(
            "proposal_reason".into(),
            json!("比較スタジオの候補を複製して作成した別案です。"),
        );
        let mut new_request = Value::Object(obj.clone());
        normalize_new_generation_display_names(&mut new_request, &self.catalog.products)?;
        let title = request_card_display_name(&new_request, &self.catalog.products);
        let path = Path::new(&self.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{new_id}.json"));
        atomic_json(&path, &new_request, false)?;
        self.catalog.proposals.push(new_request.clone());
        self.restore_selection_from_request(&new_request, true, true, false)?;
        self.comparison_focus = Some(base_id);
        Ok((
            new_id,
            format!("「{title}」を複製して別案を作成しました（元の案と履歴は変更していません）。"),
        ))
    }

    fn adopt_comparison_candidate(&mut self, selection_id: &str) -> Result<(bool, String), String> {
        if !self.ready {
            return Err("先に「再同期」を完了してください。".into());
        }
        if self.child.is_some() || self.retry_at.is_some() {
            return Err("他の処理の完了を待ってから採用してください。".into());
        }
        let id = uuid::Uuid::parse_str(selection_id)
            .map_err(|_| "選択内容の識別子が不正です。".to_owned())?
            .to_string();
        let row = self
            .catalog
            .uploads
            .iter()
            .find(|row| row["selection_id"].as_str() == Some(id.as_str()))
            .cloned()
            .ok_or("採用する試着結果がカタログに見つかりません。再同期してから選び直してください。")?;
        let state = row["state"].as_str().unwrap_or("");
        let can_approve = row["can_approve_visual"].as_bool() == Some(true);
        if !(can_approve || state == "cau_registered") {
            return Err(format_upload_guidance(&row, true)
                .unwrap_or_else(|| "この案はまだ採用できる状態ではありません。".to_owned()));
        }
        let title = {
            let name = upload_card_display_name(&row, "");
            if name.is_empty() {
                "選択した案".to_owned()
            } else {
                name
            }
        };
        let previous_selected = self.review_selected_ids.clone();
        let previous_adopted = self.comparison_adopted_id.clone();
        self.review_selected_ids = vec![id.clone()];
        self.comparison_adopted_id = Some(id.clone());
        self.comparison_focus = Some(id.clone());
        if can_approve {
            if let Err(error) = self.start_task("approve-avatar-visual", &["--", id.as_str()]) {
                self.review_selected_ids = previous_selected;
                self.comparison_adopted_id = previous_adopted;
                return Err(error);
            }
            Ok((
                true,
                format!(
                    "「{title}」を採用し、外観OKとしてCAU準備を開始しています（他の案は送信対象に含めません）。"
                ),
            ))
        } else {
            Ok((
                false,
                format!(
                    "「{title}」をCAU準備完了の送信対象として採用しました（他の案は送信対象に含めません）。"
                ),
            ))
        }
    }

    fn adopt_default_expression(
        &mut self,
        selection_id: &str,
        preset_id: &str,
    ) -> Result<String, String> {
        if !self.ready {
            return Err("先に「再同期」を完了してください。".into());
        }
        if self.child.is_some() || self.retry_at.is_some() {
            return Err("他の処理の完了を待ってから既定の表情に設定してください。".into());
        }
        let id = uuid::Uuid::parse_str(selection_id)
            .map_err(|_| "選択内容の識別子が不正です。".to_owned())?
            .to_string();
        let row = self
            .catalog
            .uploads
            .iter()
            .find(|row| row["selection_id"].as_str() == Some(id.as_str()))
            .cloned()
            .ok_or("表情を設定する試着結果がカタログに見つかりません。再同期してから選び直してください。")?;
        let expression = parse_expression_gallery(&row);
        if !expression.available {
            return Err(format!("既定の表情を設定できません: {}", expression.reason));
        }
        let preset = expression
            .presets
            .iter()
            .find(|preset| preset.id == preset_id.trim())
            .cloned()
            .ok_or("選択した表情が試着結果に見つかりません。再同期してから選び直してください。")?;
        let path = Path::new(&self.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{id}.json"));
        let raw = fs::read(&path)
            .map_err(|_| "保存済みコーデが見つかりません。再同期してから選び直してください。".to_owned())?;
        let mut request: Value = serde_json::from_slice(&raw)
            .map_err(|e| format!("保存済みコーデを読み込めません: {e}"))?;
        if request["selection_id"].as_str() != Some(id.as_str()) {
            return Err("保存済みコーデの識別子が一致しません。".into());
        }
        apply_expression_preset_to_request(&mut request, &preset)?;
        self.allow_project_watch_changes();
        atomic_json(&path, &request, true)?;
        let mut updated = false;
        for row in &mut self.catalog.requests {
            if row["selection_id"].as_str() == Some(id.as_str()) {
                if let Some(obj) = row.as_object_mut() {
                    obj.insert("overrides".into(), request["overrides"].clone());
                    obj.insert(
                        "default_expression_preset_id".into(),
                        request["default_expression_preset_id"].clone(),
                    );
                    obj.insert(
                        "default_expression_display_name".into(),
                        request["default_expression_display_name"].clone(),
                    );
                    obj.insert(
                        "default_expression_override_keys".into(),
                        request["default_expression_override_keys"].clone(),
                    );
                }
                updated = true;
                break;
            }
        }
        if !updated {
            self.catalog.requests.push(request);
        }
        Ok(format!(
            "「{}」を既定の表情に保存しました（次回の生成から既存のBlendShape/Toggle調整として適用されます。出力済みPrefab・CAU送信設定・履歴は変更していません）。",
            preset.display_name
        ))
    }

    fn reject_proposal(&mut self, row: &Value) -> Result<(), String> {
        if !self.ready {
            return Err("先に「再同期」を完了してください".into());
        }
        let target_id = row["selection_id"]
            .as_str()
            .ok_or("提案の識別子が未確認です。再同期してから見送ってください。")?;
        let origin = row["origin"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .ok_or("提案の取得元が未確認です。再同期してから見送ってください。")?;
        let avatar_name = row["avatar_name"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .ok_or("提案のアバター名が未確認です。再同期してから見送ってください。")?;
        let platforms = row["platforms"]
            .as_array()
            .cloned()
            .filter(|values| !values.is_empty())
            .ok_or("提案の対象プラットフォームが未確認です。再同期してから見送ってください。")?;
        let visibility = row["visibility"]
            .as_str()
            .filter(|value| matches!(*value, "private" | "public"))
            .ok_or("提案の公開範囲が未確認です。再同期してから見送ってください。")?;
        let fit_mode = row["fit_mode"]
            .as_str()
            .filter(|value| matches!(*value, "native" | "mochifitter"))
            .ok_or("提案の適用方式が未確認です。再同期してから見送ってください。")?;
        let actionable_now = row["actionable_now"]
            .as_bool()
            .ok_or("提案の実行可否が未確認です。再同期してから見送ってください。")?;
        let id = uuid::Uuid::new_v4().to_string();
        let rejection = json!({
            "selection_id": id,
            "origin": origin,
            "decision": "rejected",
            "supersedes_selection_id": target_id,
            "avatar_product_key": row["avatar_product_key"],
            "avatar_prefab_guid": row["avatar_prefab_guid"],
            "avatar_package": row["avatar_package"],
            "items": row["items"],
            "avatar_name": avatar_name,
            "avatar_display_name": row["avatar_display_name"],
            "platforms": platforms,
            "visibility": visibility,
            "upload_mode": "new",
            "fit_mode": fit_mode,
            "overrides": [],
            "compatibility_confirmed": false,
            "compatibility_source": "proposal",
            "proposal_key": row["proposal_key"],
            "actionable_now": actionable_now,
            "condition_hash": row["condition_hash"],
        });
        let path = Path::new(&self.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{id}.json"));
        atomic_json(&path, &rejection, false)?;
        if self.active_proposal_id.as_deref() == Some(target_id) {
            self.active_proposal_id = None;
            self.active_proposal_origin = None;
            self.active_proposal_key = None;
        }
        if self.selected_proposal_id.as_deref() == Some(target_id) {
            self.selected_proposal_id = None;
        }
        self.set_status_idle("提案を見送りました（履歴へ保存し再同期します）");
        self.refresh()?;
        Ok(())
    }

    fn platform_installed(&self, key: &str) -> bool {
        if self.catalog.platform_support.is_empty() {
            // Legacy catalogs without platform_support remain compatible.
            return key == "windows";
        }
        // A missing key in a populated support map is unconfirmed, never assumed.
        self.catalog.platform_support.get(key).copied().unwrap_or(false)
    }

    fn missing_selected_platform_names(&self) -> Vec<&'static str> {
        if self.catalog.platform_support.is_empty() {
            return Vec::new();
        }
        [("windows", "Windows"), ("quest", "Quest"), ("ios", "iOS")]
            .into_iter()
            .zip(self.platforms)
            .filter_map(|((k, lbl), sel)| (sel && !self.platform_installed(k)).then_some(lbl))
            .collect()
    }

    fn selection_source(&self) -> Option<&'static str> {
        self.selections.get(self.avatar.as_ref()?)?;
        if !self.ready
            || !self.platforms.iter().any(|p| *p)
            || !self.missing_selected_platform_names().is_empty()
            || (self.visibility_mode == VisibilityMode::Preserve && self.update_target.is_none())
            || self.items.iter().any(|key| !self.selections.contains_key(key))
            || self.update_target.as_ref().is_some_and(|id| {
                !self.catalog.update_targets.iter().any(|r| {
                    r["selection_id"].as_str() == Some(id.as_str())
                        && r["avatar_product_key"].as_str() == self.avatar.as_deref()
                        && update_target_block_reason(r, Some(id.as_str())).is_none()
                })
            })
        {
            return None;
        }
        if self.items.is_empty() {
            return Some("avatar_only");
        }
        let mut any_mf = false;
        let mut requires_confirmation = false;
        for key in &self.items {
            if self.item_route_missing_reason(key).is_some() {
                return None;
            }
            let fit = self.effective_item_fit(key);
            if fit.fit_mode == FitMode::MochiFitter {
                any_mf = true;
                if fit.missing_conversion_characters().is_some() {
                    return None;
                }
            }
            if self.item_needs_explicit_confirmation(key) {
                requires_confirmation = true;
            }
        }
        if any_mf {
            if requires_confirmation && !self.compatible {
                None
            } else {
                Some("mochifitter")
            }
        } else if self.matching_history() {
            Some("previous_upload")
        } else if !requires_confirmation {
            Some("previous_upload")
        } else if self.compatible {
            Some("manual")
        } else {
            None
        }
    }

    fn action_disabled_reason(&self) -> Option<String> {
        if self.config_error {
            return Some("設定を確認してください（「環境・詳細」から保存先を設定できます）".into());
        }
        if self.child.is_some() || self.retry_at.is_some() {
            return Some("処理の完了を待っています…".into());
        }
        if self.paths.iter().any(|p| p.trim().is_empty()) {
            return Some("上部の「環境・詳細」で BOOTHの保存先 と作業フォルダを指定してください".into());
        }
        if !self.ready {
            return Some("上部の「再同期」で商品一覧を読み込んでください".into());
        }
        let Some(avatar_key) = self.avatar.as_ref() else {
            return Some("Step 1：右のクローゼットからアバターを選んでください".into());
        };
        if !self.selections.contains_key(avatar_key) {
            return Some("中央の「Prefab調整」からアバターPrefabを1つ選んでください".into());
        }
        let missing_items = self.items.iter().filter(|k| !self.selections.contains_key(*k)).count();
        if missing_items > 0 {
            return Some(format!("中央の「Prefab調整」から未選択の衣装Prefab（{missing_items}件）を選んでください"));
        }
        if !self.platforms.iter().any(|p| *p) {
            return Some("「詳細オプション」で対象Platformを1つ以上選んでください".into());
        }
        let missing_plats = self.missing_selected_platform_names();
        if !missing_plats.is_empty() {
            return Some(format!(
                "「詳細オプション」で未導入の {} Build Support が選ばれています",
                missing_plats.join("・")
            ));
        }
        for key in &self.items {
            if let Some(reason) = self.item_route_missing_reason(key) {
                return Some(reason);
            }
            let fit = self.effective_item_fit(key);
            if let Some(missing) = fit.missing_conversion_characters() {
                let name = self
                    .catalog
                    .products
                    .iter()
                    .find(|p| &p.product_key == key)
                    .map(|p| p.name.trim())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("変換衣装");
                return Some(format!("「{name}」の{missing}を適用方式・詳細の「変換設定を変更」で指定してください"));
            }
        }
        if self.selection_source().is_none() {
            return Some("Step 3：試着確認チェックを入れると4アングル試着を作成できます".into());
        }
        None
    }

    fn save_selection(&mut self) -> Result<(String, String), String> {
        if !self.ready {
            return Err("先に「再同期」を完了してください".into());
        }
        let avatar = self.avatar.as_ref().ok_or("アバターを選んでください")?.clone();
        let avatar_display_name = self
            .catalog
            .products
            .iter()
            .find(|p| p.product_key == avatar)
            .map(|p| p.name.trim().to_owned())
            .filter(|name| {
                !kaihen_runtime::naming::is_uuid_like(name)
                    && kaihen_runtime::naming::is_valid_display_segment(name)
            })
            .ok_or("選択したアバターの表示名が未設定または内部IDのみです。再同期して選び直してください。")?;
        let name = if self.name.trim().is_empty() {
            std::iter::once(&avatar)
                .chain(self.items.iter())
                .map(|key| {
                    self.catalog
                        .products
                        .iter()
                        .find(|p| &p.product_key == key)
                        .map(|p| p.name.as_str())
                        .unwrap_or(key.as_str())
                })
                .collect::<Vec<_>>()
                .join(" + ")
        } else {
            self.name.trim().to_owned()
        };
        let source = self.selection_source().ok_or("衣装と選択したPrefabの対応・変換元/先を確認してください")?;
        let (remove_objects, floor_adjust_offset, overrides) = serialize_modifications(
            &self.remove_objects_input,
            self.enable_floor_adjust,
            self.floor_adjust_offset,
            &self.overrides_draft,
        )?;
        let id = uuid::Uuid::new_v4().to_string();
        let mut items: Vec<Value> = Vec::with_capacity(self.items.len());
        let mut item_display_names: Vec<String> = Vec::with_capacity(self.items.len());
        let mut any_mf = false;
        for key in &self.items {
            let item_display_name = self
                .catalog
                .products
                .iter()
                .find(|p| &p.product_key == key)
                .map(|p| p.name.trim().to_owned())
                .filter(|name| {
                    !kaihen_runtime::naming::is_uuid_like(name)
                        && kaihen_runtime::naming::is_valid_display_segment(name)
                })
                .ok_or_else(|| {
                    format!(
                        "衣装の表示名が未設定または内部IDのみです（{key}）。再同期して選び直してください。"
                    )
                })?;
            let item_rem = self
                .item_removals
                .get(key)
                .map(|raw| parse_object_path_list(raw))
                .transpose()?
                .unwrap_or_default();
            let item_attach = self
                .item_attach_targets
                .get(key)
                .and_then(|raw| normalize_object_path(raw).transpose())
                .transpose()?;
            let fit = self.effective_item_fit(key);
            let mut item_obj = json!({
                "product_key": key,
                "prefab_guid": self.selections.get(key).map(|s| &s.guid),
                "display_name": item_display_name,
                "package": self.selections.get(key).and_then(|s| s.package.as_ref()),
                "remove_objects": item_rem,
                "fit_mode": if fit.fit_mode == FitMode::MochiFitter { "mochifitter" } else { "native" },
            });
            item_display_names.push(item_display_name);
            if fit.fit_mode == FitMode::MochiFitter {
                any_mf = true;
                let s_char = fit.source_character.trim().to_owned();
                let t_char = fit.target_character.trim().to_owned();
                let prof = fit.profile_id.trim().to_owned();
                item_obj["source_character"] = json!(s_char);
                item_obj["target_character"] = json!(t_char);
                if !prof.is_empty() {
                    item_obj["profile_id"] = json!(prof);
                }
            }
            if let Some(att) = item_attach {
                item_obj["attach_target"] = json!(att);
            }
            items.push(item_obj);
        }
        let platforms: Vec<_> = ["windows", "quest", "ios"]
            .into_iter()
            .zip(self.platforms)
            .filter_map(|(platform, selected)| selected.then_some(platform))
            .collect();
        let fit_mode_str = if any_mf { "mochifitter" } else { "native" };
        let visibility_str = self.visibility_mode.as_str();
        let origin_str = self.active_proposal_origin.as_deref().unwrap_or("manual");
        let mut request = json!({
            "selection_id": id,
            "origin": origin_str,
            "display_name_schema": 2,
            "avatar_product_key": avatar,
            "avatar_prefab_guid": self.selections.get(&avatar).map(|s| &s.guid),
            "avatar_package": self.selections.get(&avatar).and_then(|s| s.package.as_ref()),
            "items": items,
            "avatar_name": name,
            "avatar_display_name": avatar_display_name,
            "platforms": platforms,
            "visibility": visibility_str,
            "public_confirmed": false,
            "upload_mode": if self.update_target.is_some() { "update" } else { "new" },
            "fit_mode": fit_mode_str,
            "update_from_selection_id": self.update_target,
            "upload_setting_id": null,
            "blueprint_id": null,
            "overrides": overrides,
            "decision": "accepted",
            "supersedes_selection_id": self.active_proposal_id.as_deref().or(self.superseding_selection_id.as_deref()),
            "compatibility_confirmed": matches!(source, "previous_upload" | "manual" | "mochifitter"),
            "compatibility_source": source
        });
        if let Some(pk) = &self.active_proposal_key {
            request["proposal_key"] = json!(pk);
        }
        let mut mb_rem: Vec<&str> = self.mod_base_strip_paths.iter().map(String::as_str).collect();
        mb_rem.sort();
        let mut mb_keep: Vec<&str> = self.mod_base_keep_paths.iter().map(String::as_str).collect();
        mb_keep.sort();
        request["strip_base_clothing"] = json!(self.mod_base_strip_clothing);
        request["mod_base_remove_objects"] = json!(mb_rem);
        request["mod_base_keep_objects"] = json!(mb_keep);
        if !remove_objects.is_empty() {
            request["remove_objects"] = json!(remove_objects);
        }
        if let Some(offset) = floor_adjust_offset {
            request["floor_adjust_offset"] = json!(offset);
        }
        self.allow_project_watch_changes();
        let path = Path::new(&self.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{id}.json"));
        atomic_json(&path, &request, false)?;
        let saved_display_name =
            kaihen_runtime::naming::systematic_name(&avatar_display_name, &item_display_names);
        self.clear_draft_selection(true);
        Ok((id, format!("改変予約を保存しました: {saved_display_name}")))
    }
}

fn extract_lock_owner_diagnostics(output: &str) -> String {
    let mut lines: Vec<String> = output
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("blocked:").map(str::trim))
        .filter(|line| !line.is_empty())
        .map(sanitize_user_message)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        lines.push("別の処理が実行中です。完了してから再試行してください。".to_owned());
    }
    lines.sort();
    lines.dedup();
    strip_internal_identifiers(&lines.join(" / "))
}

fn issue_card_cause_summary(row: &Value) -> String {
    let summary_raw = row["symptom_summary"].as_str().unwrap_or("").trim();
    let detail_raw = row["symptom_detail"].as_str().unwrap_or("").trim();
    let summary = humanize_legacy_history_message(summary_raw);
    let detail = if detail_raw.is_empty() || detail_raw == summary_raw {
        String::new()
    } else {
        let first = detail_raw
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("");
        let cleaned = humanize_legacy_history_message(first);
        if cleaned.is_empty() || cleaned == summary {
            String::new()
        } else {
            concise_status_line(&cleaned)
        }
    };
    match (summary.is_empty(), detail.is_empty()) {
        (true, true) => "原因を特定できません。診断詳細を確認してください。".to_owned(),
        (true, false) => detail,
        (false, true) => summary,
        (false, false) => format!("{summary}（{detail}）"),
    }
}

fn local_llm_configured() -> bool {
    let url = std::env::var("KAIHEN_LOCAL_LLM_URL").unwrap_or_default();
    let model = std::env::var("KAIHEN_LOCAL_LLM_MODEL").unwrap_or_default();
    !url.trim().is_empty() && !model.trim().is_empty()
}

fn format_check_setup_output(output: &str) -> String {
    let json_slice = output
        .find('{')
        .and_then(|start| output.rfind('}').filter(|&end| end >= start).map(|end| &output[start..=end]));
    if let Some(raw) = json_slice {
        if let Ok(v) = serde_json::from_str::<Value>(raw) {
            let mut lines = Vec::new();
            let ok = v["ok"].as_bool() == Some(true);
            lines.push(if ok {
                "✓ 環境診断: 準備完了".to_owned()
            } else {
                "▲ 環境診断: 不足・要確認項目あり".to_owned()
            });
            if let Some(ed) = v["unity_editor"].as_str() {
                lines.push(format!("Unity Editor: {ed}"));
            } else if let Some(err) = v["unity_editor_error"].as_str() {
                lines.push(format!("Unity Editor: 未検出 ({err})"));
            }
            if let Some(ps) = v["platform_support"].as_object() {
                let win = if ps.get("windows").and_then(Value::as_bool) == Some(true) { "OK" } else { "未導入" };
                let quest = if ps.get("quest").and_then(Value::as_bool) == Some(true) { "OK" } else { "未導入" };
                let ios = if ps.get("ios").and_then(Value::as_bool) == Some(true) { "OK" } else { "未導入" };
                lines.push(format!("Build Support: Windows={win} / Quest={quest} / iOS={ios}"));
            }
            let vpm_ok = v["vpm_ok"].as_bool() == Some(true);
            let ws_init = v["workspace_initialized"].as_bool() != Some(false);
            let missing_cnt = v["vpm_missing"].as_array().map(|a| a.len()).unwrap_or(0);
            lines.push(if !ws_init {
                let vrc_get_ok = v["vrc_get_available"].as_bool() == Some(true);
                if vrc_get_ok {
                    "VPM管理ツール (vrc-get): 導入済み（BOOTH保存先設定後の初回同期でUnity環境を自動作成します）".to_owned()
                } else {
                    "VPM管理ツール (vrc-get): 未検出（Unityのパッケージ準備に必要です）".to_owned()
                }
            } else if vpm_ok {
                "必要なUnityツール (VPM): OK".to_owned()
            } else {
                format!("必要なUnityツール (VPM): {missing_cnt}件不足（Unityを閉じて「再同期」を押してください）")
            });
            let mf_installed = v["mochifitter_core_installed"].as_bool() == Some(true);
            let mf_downloaded = v["mochifitter_core_downloaded"].as_bool() == Some(true)
                || v["mochifitter_status"].as_str() == Some("downloaded");
            lines.push(if mf_installed {
                "MochiFitter本体: 導入済み".to_owned()
            } else if mf_downloaded {
                "MochiFitter本体: ダウンロード済み（BLM内・Unityプロジェクトへは未導入）".to_owned()
            } else {
                "MochiFitter本体: 未導入（非対応衣装の変換時に必要）".to_owned()
            });
            if !mf_installed && mf_downloaded {
                lines.push("次の操作: 「足りない準備を自動修復」で Unity プロジェクトへ導入するか、BLM内のMochiFitterパッケージをUnityへインポートしてください。変換時は「もちふぃった～プロファイル」から変換元・変換先プロファイルを適用します。".to_owned());
            } else if !mf_installed {
                lines.push("次の操作: 公式BOOTH Library ManagerでMochiFitterをダウンロードし、「足りない準備を自動修復」またはUnityへ手動インポートで導入してから、変換時にプロファイルを適用してください。".to_owned());
            }
            if let Some(pm) = v.get("cau_playmode_settings").and_then(Value::as_object) {
                let disabled = pm.get("reload_domain_disabled").and_then(Value::as_bool) == Some(true);
                let found = pm.get("editor_settings_found").and_then(Value::as_bool) == Some(true);
                let repaired = pm.get("repaired").and_then(Value::as_bool) == Some(true);
                lines.push(if disabled {
                    if repaired {
                        "アップロード設定 (Reload Domain無効): OK（自動修復済み）".to_owned()
                    } else {
                        "アップロード設定 (Reload Domain無効): OK".to_owned()
                    }
                } else if found {
                    "▲ アップロード設定: Reload Domainが有効（Unityを閉じて「足りない準備を自動修復」または「再同期」で修復可）".to_owned()
                } else {
                    "アップロード設定: EditorSettings.asset 未検出".to_owned()
                });
            }
            if let Some(up) = v.get("unipeek").and_then(Value::as_object) {
                let up_avail = up.get("available").and_then(Value::as_bool) == Some(true);
                let up_src = up.get("source").and_then(Value::as_str).unwrap_or("optional");
                lines.push(if up_avail {
                    format!("サムネイル高速化 (unipeek・任意): 利用可能 ({up_src})")
                } else {
                    "サムネイル高速化 (unipeek・任意): 未導入（動作には必須ではありません）".to_owned()
                });
            }
            return lines.join("\n");
        }
    }
    output.trim().to_owned()
}

fn pick_prefab(project: &str) -> Result<Option<String>, String> {
    let assets = fs::canonicalize(Path::new(project).join("Assets"))
        .map_err(|e| format!("UnityのAssetsフォルダを開けません（先に「再同期」で環境を作成してください）: {e}"))?;
    let Some(path) = rfd::FileDialog::new()
        .set_directory(&assets)
        .add_filter("Unity prefab", &["prefab"])
        .pick_file()
    else {
        return Ok(None);
    };
    let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if !path.starts_with(&assets) || path.extension().and_then(|v| v.to_str()) != Some("prefab") {
        return Err("Unityプロジェクト内の Assets フォルダ配下にある .prefab を選んでください".into());
    }
    let mut meta = path.as_os_str().to_os_string();
    meta.push(".meta");
    let raw = fs::read_to_string(PathBuf::from(meta)).map_err(|e| format!(".meta ファイルを読めません: {e}"))?;
    let guid = raw.lines().find_map(|l| l.strip_prefix("guid: ")).ok_or("Prefabの識別子 (guid) が見つかりません")?.trim();
    if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Prefabの識別子 (guid) の形式が不正です".into());
    }
    Ok(Some(guid.to_ascii_lowercase()))
}

fn render_issue_card(
    ui: &mut egui::Ui,
    row: &Value,
    uploads: &[Value],
) -> Option<(String, String)> {
    let mut selected_target = None;
    let is_open = row["state"] == "open";
    let is_superseded = row["state"] == "superseded";
    let is_warning = row["event_type"] == "warning";
    theme::card_frame(false).show(ui, |ui| {
        ui.set_max_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            theme::badge(
                ui,
                if is_superseded {
                    theme::Tone::Neutral
                } else if !is_open {
                    theme::Tone::Success
                } else if is_warning {
                    theme::Tone::Warning
                } else {
                    theme::Tone::Danger
                },
                if is_superseded {
                    "履歴（旧候補）"
                } else if !is_open {
                    "✓ 解決済み"
                } else if is_warning {
                    "⚠ 警告"
                } else {
                    "! 未解決"
                },
            );
            ui.label(
                egui::RichText::new(format!(
                    "{} ({}回)",
                    row["stage_label"].as_str().unwrap_or("段階不明"),
                    row["occurrences"].as_u64().unwrap_or(0)
                ))
                .small(),
            );
            if let Some(sel_id) = row["selection_id"].as_str().filter(|s| !s.is_empty()) {
                let avatar_label = uploads
                    .iter()
                    .find(|u| u["selection_id"].as_str() == Some(sel_id))
                    .map(|u| upload_card_display_name(u, "改変予約"))
                    .unwrap_or_else(|| "改変予約".to_owned());
                ui.label(
                    egui::RichText::new(avatar_label)
                        .small()
                        .color(theme::MUTED_FOREGROUND),
                );
            }
        });
        let cause_summary = issue_card_cause_summary(row);
        ui.add(egui::Label::new(egui::RichText::new(&cause_summary)).wrap());
        if is_superseded {
            ui.label(
                egui::RichText::new("古い候補（置換・取消済みの予約）の失敗記録です。現在の対応対象ではありません。")
                    .small()
                    .color(theme::MUTED_FOREGROUND),
            );
        }
        if is_open {
            if let Some(resume) = row["resume_condition"].as_str().filter(|s| !s.trim().is_empty()) {
                ui.label(
                    egui::RichText::new(format!("再開条件: {resume}"))
                        .small()
                        .color(if is_warning {
                            theme::MUTED_FOREGROUND
                        } else {
                            theme::WARNING_FG
                        }),
                );
            }
        }
        egui::CollapsingHeader::new("診断詳細")
            .id_salt(("issue-detail", row["issue_id"].as_str().unwrap_or_default()))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        row["symptom_detail"].as_str().unwrap_or("診断詳細がありません"),
                    )
                    .wrap()
                    .selectable(true),
                );
                if let Some(prereqs) = row["missing_prerequisites"].as_array().filter(|a| !a.is_empty()) {
                    ui.label(egui::RichText::new("前提・不足条件:").small().strong());
                    for mp in prereqs {
                        let summary = mp["summary"].as_str().unwrap_or("-");
                        ui.label(egui::RichText::new(format!("・{summary}")).small());
                        if let Some(refs) = mp["referrers"].as_array().filter(|r| !r.is_empty()) {
                            let joined = refs
                                .iter()
                                .filter_map(|v| v.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            ui.label(
                                egui::RichText::new(format!("  参照元: {joined}"))
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        }
                    }
                }
                if let Some(ref_rows) = row["referenced_by"].as_array().filter(|a| !a.is_empty()) {
                    ui.label(egui::RichText::new("対象GUIDと全参照元:").small().strong());
                    for rb in ref_rows {
                        let guid = rb["guid"].as_str().unwrap_or("-");
                        let joined = rb["referrers"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .unwrap_or_default();
                        ui.label(
                            egui::RichText::new(format!("・{guid} <- {joined}"))
                                .small()
                                .color(theme::MUTED_FOREGROUND),
                        );
                    }
                } else if let Some(guids) = row["missing_guids"].as_array().filter(|a| !a.is_empty()) {
                    let joined = guids
                        .iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    ui.label(
                        egui::RichText::new(format!("対象GUID: {joined}"))
                            .small()
                            .color(theme::MUTED_FOREGROUND),
                    );
                }
                if let Some(source) = row["occurrence_source"].as_str() {
                    ui.label(
                        egui::RichText::new(format!("根拠: {source}"))
                            .small()
                            .color(theme::MUTED_FOREGROUND),
                    );
                }
                if let Some(pks) = row["public_remedy_candidates"].as_array().filter(|a| !a.is_empty()) {
                    ui.separator();
                    ui.label(
                        egui::RichText::new("外部公開知見の対処候補（未実証 / unverified — 参考のみ）:")
                            .small()
                            .strong(),
                    );
                    for pk in pks {
                        let src_title = pk["source_title"].as_str().unwrap_or("出典");
                        let src_url = pk["source_url"].as_str().unwrap_or("");
                        let upd = pk["updated_at"].as_str().unwrap_or("公開日不明");
                        let ev = pk["evidence_type"].as_str().unwrap_or("public_knowledge_note");
                        if src_url.starts_with("https://") || src_url.starts_with("http://") {
                            ui.hyperlink_to(format!("・{src_title} ({ev} · {upd})"), src_url);
                        } else {
                            ui.label(egui::RichText::new(format!("・{src_title} ({ev} · {upd})")).small());
                        }
                        if let Some(rems) = pk["remedy_candidates"].as_array() {
                            for rem in rems.iter().filter_map(|v| v.as_str()) {
                                ui.label(
                                    egui::RichText::new(format!("  - {rem}"))
                                        .small()
                                        .color(theme::MUTED_FOREGROUND),
                                );
                            }
                        }
                    }
                }
            });
        if let Some(fix) = row["resolution"].as_str() {
            ui.label(egui::RichText::new(format!("対処済み: {fix}")).small().color(theme::SUCCESS_FG));
        }
        if is_open && ui.button("この問題を選択").clicked() {
            if let (Some(id), Some(occurrence)) = (row["issue_id"].as_str(), row["last_event_id"].as_str()) {
                selected_target = Some((id.to_owned(), occurrence.to_owned()));
            }
        }
    });
    selected_target
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::CANVAS.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw_ui(ctx);
    }
}

impl App {
    fn draw_ui(&mut self, ctx: &egui::Context) {
        self.preview_loader.drain(ctx);
        self.poll_review_watch(ctx);

        if let Some(running) = &self.child {
            match running.rx.try_recv() {
                Ok(Ok(status)) => {
                    let RunningTask { log, task, args, .. } = self.child.take().expect("finished child");
                    if should_clear_input_watch_after_task(task) {
                        self.clear_input_watch_after_task();
                    }
                    let output = Self::task_output(&log);
                    let published = output.lines().any(|line| line.trim() == "KAIHEN_SYNC_COMPLETE");
                    if task == "check-setup" && (status.success() || status.code() == Some(2)) {
                        self.ready = self.pre_task_ready;
                        self.retry_attempt = 0;
                        self.blocked_retry = None;
                        let summary = format_check_setup_output(&output);
                        self.check_setup_report = Some(summary.clone());
                        self.show_env_drawer = true;
                        let summary_line = summary.lines().next().unwrap_or("環境診断が完了しました。").to_owned();
                        if status.success() {
                            self.set_task_success(summary_line, output.clone());
                        } else {
                            self.set_task_failure(summary_line, output.clone(), StatusPhase::Failure);
                        }
                        self.refresh_cached_flags();
                        update_setup_diagnostics_from_output(&mut self.setup_diag, &output);
                        if args.iter().any(|a| a == "--fix")
                            && status.success()
                            && !self.ready
                            && !self.config_error
                            && self.paths.iter().all(|p| !p.trim().is_empty())
                        {
                            let _ = self.refresh();
                        }
                    } else if task == "install-vrc-get" && status.success() {
                        self.ready = self.pre_task_ready;
                        self.retry_attempt = 0;
                        self.blocked_retry = None;
                        self.set_task_success(
                            "VPM管理ツール (vrc-get) の導入が完了しました。続けて「足りない準備を自動修復」または「再同期」を押してください。",
                            output.clone(),
                        );
                        self.refresh_cached_flags();
                    } else if task == "open-review" && (status.success() || status.code() == Some(2)) {
                        self.ready = self.pre_task_ready;
                        self.retry_attempt = 0;
                        self.blocked_retry = None;
                        let notice = output
                            .lines()
                            .filter_map(|line| line.strip_prefix("KAIHEN_REVIEW_NOTICE: "))
                            .collect::<Vec<_>>()
                            .join("\n");
                        let final_status = if notice.is_empty() {
                            if status.success() {
                                "Unity (CAU) を起動しました。".into()
                            } else {
                                "CAU準備完了のアバターがありません。".into()
                            }
                        } else {
                            sanitize_user_message(&notice)
                        };
                        if status.success() && notice.contains("確認用にUnityを起動しました") {
                            let now = Instant::now();
                            let mut ids = self.last_open_review_ids.clone();
                            if ids.is_empty() {
                                let mut iter = args.iter();
                                while let Some(arg) = iter.next() {
                                    if arg == "--selection-id" {
                                        if let Some(id) = iter.next() {
                                            ids.push(id.clone());
                                        }
                                    }
                                }
                            }
                            self.review_watch = Some(ReviewWatch {
                                selection_ids: ids,
                                started_at: now,
                                last_progress_at: now,
                                last_log_len: None,
                                last_log_mtime: None,
                                log_tail: String::new(),
                                state: ReviewWatchState::Launching,
                                detail: "Unity Editorの起動を待っています。".into(),
                            });
                        }
                        if status.success() {
                            self.set_task_success(final_status, output.clone());
                        } else {
                            self.set_task_failure(final_status, output.clone(), StatusPhase::Failure);
                        }
                        self.refresh_cached_flags();
                    } else if task == "background-sync-install" && status.success() {
                        self.ready = self.pre_task_ready;
                        self.retry_attempt = 0;
                        self.blocked_retry = None;
                        self.set_task_success(format_background_sync_install_output(&output), output.clone());
                        self.refresh_cached_flags();
                    } else if task == "propose-edit" && status.success() {
                        self.ready = self.pre_task_ready;
                        self.retry_attempt = 0;
                        self.blocked_retry = None;
                        if let Some(sel_id) = self.pending_ai_edit_clear.take() {
                            self.ai_edit_inputs.remove(&sel_id);
                        }
                        let msg = output
                            .lines()
                            .rev()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("AI微調整案を保存しました。")
                            .trim()
                            .to_owned();
                        self.set_task_success(msg, output.clone());
                        self.refresh_cached_flags();
                        let _ = self.refresh();
                    } else if published && (status.success() || status.code() == Some(2)) {
                        match self.load_catalog() {
                            Ok(()) => {
                                self.ready = true;
                                self.restore_last_avatar();
                                self.refresh_cached_flags();
                                let final_status = if status.success() {
                                    output
                                        .lines()
                                        .filter_map(|line| {
                                            line.strip_prefix("KAIHEN_SYNC_RESULT: ")
                                                .or_else(|| line.strip_prefix("KAIHEN_REVIEW_NOTICE: "))
                                        })
                                        .collect::<Vec<_>>()
                                        .join("\n")
                                } else {
                                    let reason = output
                                        .lines()
                                        .filter_map(|line| {
                                            if let Some(rest) = line.strip_prefix("stopped:") {
                                                Some(rest.trim())
                                            } else {
                                                line.strip_prefix("KAIHEN_REVIEW_NOTICE: ")
                                            }
                                        })
                                        .filter(|s| !s.is_empty())
                                        .collect::<Vec<_>>()
                                        .join(" / ");
                                    if reason.is_empty() {
                                        "処理の一部が停止しました。エラー内容を確認してください。".to_owned()
                                    } else {
                                        format!("処理の一部が停止しました：{}", sanitize_user_message(&reason))
                                    }
                                };
                                if status.success() {
                                    // A successful exit always wins over raw log words such as
                                    // "error" or public-catalog warnings.
                                    self.set_task_success(final_status, output.clone());
                                } else {
                                    let phase = classify_task_failure_phase(&output);
                                    self.set_task_failure(final_status, output.clone(), phase);
                                }
                                if task == "create-avatar"
                                    && args.iter().any(|a| a == "--unity-only")
                                    && (status.success()
                                        || output
                                            .lines()
                                            .any(|line| line.trim() == "KAIHEN_UNITY_RESUME_MUTATED"))
                                {
                                    let done_status = self.status.clone();
                                    if self.refresh().is_ok() {
                                        self.set_task_success(format!("{done_status} / 一覧を更新中…"), output.clone());
                                    }
                                }
                            }
                            Err(e) => {
                                self.refresh_cached_flags();
                                self.set_task_failure(
                                    format!("商品一覧データの読み込みに失敗しました: {e}"),
                                    output.clone(),
                                    StatusPhase::Failure,
                                );
                            }
                        }
                    } else if status.code() == Some(75) {
                        let diag = extract_lock_owner_diagnostics(&output);
                        let next_attempt = self.retry_attempt.saturating_add(1);
                        if next_attempt <= MAX_LOCK_RETRIES {
                            self.set_task_failure(
                                format!(
                                    "書き込みロック待機中 ({task}: 自動再試行 {next_attempt}/{MAX_LOCK_RETRIES}) — {diag}"
                                ),
                                output.clone(),
                                StatusPhase::LockWaiting,
                            );
                            self.retry_at = Some((
                                Instant::now() + Duration::from_secs(2),
                                task,
                                args,
                                next_attempt,
                            ));
                            let wake_ctx = self.ctx.clone();
                            let _ = std::thread::Builder::new()
                                .name("kaihen-retry-wake".into())
                                .spawn(move || {
                                    std::thread::sleep(Duration::from_millis(2050));
                                    wake_ctx.request_repaint();
                                });
                        } else {
                            self.retry_at = None;
                            self.retry_attempt = 0;
                            self.blocked_retry = Some((task, args, diag.clone()));
                            self.set_task_failure(
                                format!(
                                    "書き込みロックが解放されないため自動再試行を停止しました ({task}, 上限 {MAX_LOCK_RETRIES}回): {diag}"
                                ),
                                output.clone(),
                                StatusPhase::LockBlocked,
                            );
                        }
                        self.refresh_cached_flags();
                    } else {
                        if matches!(task, "check-setup" | "install-vrc-get" | "propose-edit" | "open-review" | "background-sync-install") {
                            self.ready = self.pre_task_ready;
                            self.pending_ai_edit_clear = None;
                        }
                        self.retry_attempt = 0;
                        self.refresh_cached_flags();
                        let final_status = if task == "background-sync-install" {
                            format!("定期同期の登録に失敗しました ({status})")
                        } else if task == "install-vrc-get" {
                            "VPM管理ツール (vrc-get) の自動導入に失敗しました。".to_owned()
                        } else if let Some(reason) = extract_stopped_or_last_reason(&output) {
                            format!("処理を完了できませんでした：{}", sanitize_user_message(&reason))
                        } else {
                            format!("処理の完了とカタログ更新を確認できませんでした ({status})")
                        };
                        let phase = classify_task_failure_phase(&output);
                        self.set_task_failure(final_status, output.clone(), phase);
                    }
                    if published && (status.success() || status.code() == Some(2)) {
                        self.retry_attempt = 0;
                        self.blocked_retry = None;
                    }
                    let task_succeeded = (task == "check-setup" && (status.success() || status.code() == Some(2)))
                        || (task == "install-vrc-get" && status.success())
                        || (task == "open-review" && (status.success() || status.code() == Some(2)))
                        || (task == "propose-edit" && status.success())
                        || (task == "background-sync-install" && status.success())
                        || (published && status.success() && self.ready);
                    let persist_log = (status.code() != Some(75) || self.retry_at.is_none()) && !task_succeeded;
                    if persist_log {
                        if let Err(e) = log.reopen().and_then(|mut file| {
                            file.seek(SeekFrom::End(0))?;
                            writeln!(file, "\nTask {task} ended: {status}; catalog ready: {}", self.ready)
                        }) {
                            self.status_detail.push_str(&format!("\n終了状態をログに追加できません: {e}"));
                        }
                        let target = self.root.join("logs/last-failed-task.log");
                        if let Err(e) = log.persist(&target) {
                            self.status_detail.push_str(&format!("\nエラーログを保存できません: {e}"));
                        }
                        self.refresh_cached_flags();
                    }
                }
                Ok(Err(e)) => {
                    let RunningTask { task, .. } = self.child.take().expect("errored child");
                    if should_clear_input_watch_after_task(task) {
                        self.clear_input_watch_after_task();
                    }
                    self.ready = self.pre_task_ready;
                    self.set_status_error(e.to_string());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if self.last_log_poll.elapsed() >= Duration::from_millis(250) {
                        self.last_log_poll = Instant::now();
                        if let Some(progress) = Self::task_output(&running.log)
                            .lines()
                            .rev()
                            .find_map(|line| line.strip_prefix("KAIHEN_PROGRESS: "))
                        {
                            self.set_status_running(progress.to_owned());
                        }
                    }
                    ctx.request_repaint_after(Duration::from_millis(300));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let RunningTask { task, .. } = self.child.take().expect("disconnected child");
                    if should_clear_input_watch_after_task(task) {
                        self.clear_input_watch_after_task();
                    }
                    self.ready = self.pre_task_ready;
                    self.set_status_error("タスク監視スレッドが予期せず終了しました。");
                }
            }
        }
        if let Some((at, _, _, _)) = &self.retry_at {
            if self.child.is_none() && Instant::now() >= *at {
                let (_, task, args, attempt) = self.retry_at.take().expect("due retry");
                let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                if let Err(e) = self.start_task_with_retry(task, &args_ref, attempt) {
                    self.set_status_error(e);
                }
            } else {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }
        let changed_at = self.input_watch.as_ref().and_then(|watch| {
            let mut state = watch.changes.lock().ok()?;
            if let Some(error) = state.error.take() {
                self.watch_error = Some(error);
            }
            state.changed_at
        });
        if let Some(at) = changed_at {
            let debounce = Duration::from_secs(3);
            if at.elapsed() >= debounce && self.child.is_none() && self.retry_at.is_none() && !self.config_error {
                if let Err(e) = self.refresh() {
                    self.set_status_error(e);
                }
            } else if at.elapsed() < debounce {
                ctx.request_repaint_after(debounce - at.elapsed());
            }
        }

        egui::TopBottomPanel::top("status-header").show(ctx, |ui| {
            ui.add_space(theme::SPACE_1);
            let idle = self.child.is_none() && self.retry_at.is_none();
            let db = self.catalog.duckdb_path.clone();
            let vault = self.catalog.vault_path.clone();
            ui.horizontal_wrapped(|ui| {
                ui.heading(egui::RichText::new("KaihenFactory").strong().color(theme::FOREGROUND));
                ui.add_space(theme::SPACE_2);
                // Fixed 3-step auto-closet indicator
                let step1_done = self.avatar.is_some();
                let step2_done = step1_done && !self.items.is_empty();
                let step3_ready = self.cached_flags.tryon_rendered_count > 0 || self.cached_flags.upload_counts[2] > 0;
                theme::badge(
                    ui,
                    if step1_done { theme::Tone::Success } else { theme::Tone::Accent },
                    if step1_done { "✓ 1. アバター" } else { "1. アバターを選ぶ" },
                );
                ui.label(egui::RichText::new("→").small().color(theme::MUTED_FOREGROUND));
                theme::badge(
                    ui,
                    if step2_done { theme::Tone::Success } else if step1_done { theme::Tone::Accent } else { theme::Tone::Neutral },
                    if step2_done { "✓ 2. 衣装" } else { "2. 衣装を選ぶ" },
                );
                ui.label(egui::RichText::new("→").small().color(theme::MUTED_FOREGROUND));
                theme::badge(
                    ui,
                    if step3_ready { theme::Tone::Success } else { theme::Tone::Neutral },
                    "3. 4アングル試着",
                );

                ui.add_space(theme::SPACE_3);
                // Fixed 3 dbt counters (never appear/disappear)
                theme::badge(
                    ui,
                    if self.cached_flags.tryon_rendered_count > 0 { theme::Tone::Success } else { theme::Tone::Neutral },
                    &format!("試着ギャラリー {}", self.cached_flags.tryon_rendered_count),
                );
                theme::badge(
                    ui,
                    if self.cached_flags.upload_counts[2] > 0 { theme::Tone::Accent } else { theme::Tone::Neutral },
                    &format!("CAU準備完了 {}", self.cached_flags.upload_counts[2]),
                );
                theme::badge(
                    ui,
                    if self.cached_flags.upload_counts[1] > 0 { theme::Tone::Warning } else { theme::Tone::Neutral },
                    &format!("要確認 {}", self.cached_flags.upload_counts[1]),
                );

                ui.add_space(theme::SPACE_2);
                // Fixed 3 header actions
                if ui.add_enabled(
                    !self.config_error && idle && self.paths.iter().all(|p| !p.is_empty()),
                    egui::Button::new("再同期"),
                )
                .on_hover_text("BOOTH資産・公開対応表・試着履歴を同期します")
                .on_disabled_hover_text("保存先を設定するか、現在の処理が終わるまで待ってください")
                .clicked()
                {
                    if let Err(e) = self.refresh() {
                        self.set_status_error(e);
                    }
                }
                if ui.add_enabled(
                    self.ready && self.cached_flags.vault_ready && vault.is_some(),
                    egui::Button::new("Vaultを開く"),
                )
                .on_hover_text("改変履歴や対応情報をまとめた記録ノート (Obsidian Vault) を開きます")
                .on_disabled_hover_text("同期完了後に記録ノート (Obsidian Vault) を開けます")
                .clicked()
                {
                    if let Some(vault) = vault.as_deref() {
                        match open_obsidian(vault) {
                            Ok(true) => self.set_status_idle("ObsidianにVaultを開くよう要求しました。"),
                            Ok(false) => {
                                ctx.copy_text(vault.to_string_lossy().into_owned());
                                self.set_status_idle("初回登録が必要です。Obsidianの「フォルダを保管庫として開く」でコピー済みの保存先を指定してください。");
                            }
                            Err(e) => self.set_status_error(e),
                        }
                    }
                }
                let env_label = if self.show_env_drawer { "環境・詳細 ▴" } else { "環境・詳細 ▾" };
                if ui.selectable_label(self.show_env_drawer, env_label).clicked() {
                    self.show_env_drawer = !self.show_env_drawer;
                }
            });

            // Single concise status line (full logs & paths live inside 環境・詳細)
            let display_status = sanitize_user_message(&self.status);
            let phase = self.status_phase;
            let phase_failure = phase.is_failure();
            let active_attempt_pending = self.cached_flags.active_attempt_exists && idle;
            let summary_line = if self.paths.iter().any(|p| p.is_empty()) && !self.config_error {
                "初回設定：下の「環境・詳細」で BOOTHの保存フォルダ を指定すると自動で読み込みが始まります。".to_owned()
            } else if active_attempt_pending {
                if phase_failure && !display_status.is_empty() {
                    format!(
                        "▲ 前回の作成処理が途中で止まっています（{}）。「安全に中断を取り消して再開」をお試しください。",
                        concise_status_line(&display_status)
                    )
                } else {
                    "▲ 前回の作成処理が途中で止まっています。「安全に中断を取り消して再開」で元に戻して再開できます。".to_owned()
                }
            } else if let Some(error) = &self.watch_error {
                format!("▲ 自動更新の監視が停止しています（右上の「再同期」で更新できます）：{}", concise_status_line(&sanitize_user_message(error)))
            } else if self.ready && idle && changed_at.is_some() {
                "ファイルの変更を検知しました。更新が落ち着くと自動で再同期します。".to_owned()
            } else if !display_status.is_empty() {
                concise_status_line(&display_status)
            } else {
                String::new()
            };
            if !summary_line.is_empty() {
                let summary_color = if self.paths.iter().any(|p| p.is_empty())
                    || self.cached_flags.active_attempt_exists
                    || self.blocked_retry.is_some()
                    || phase_failure
                    || phase == StatusPhase::LockWaiting
                    || self.watch_error.is_some()
                {
                    theme::WARNING_FG
                } else if phase == StatusPhase::Success {
                    theme::SUCCESS_FG
                } else {
                    theme::MUTED_FOREGROUND
                };
                ui.label(egui::RichText::new(summary_line).small().color(summary_color));
            }
            if let Some(running) = &self.child {
                if let Some((step, total, step_text)) = parse_progress_step(&display_status) {
                    let remaining = total.saturating_sub(step);
                    let progress = (step as f32 / total as f32).clamp(0.05, 1.0);
                    ui.add(
                        egui::ProgressBar::new(progress)
                            .desired_height(14.0)
                            .text(format!("工程 {step}/{total}（残り {remaining}工程）: {step_text}")),
                    );
                } else {
                    let progress_text = if display_status.is_empty() {
                        "処理中…".to_owned()
                    } else {
                        concise_status_line(&display_status)
                    };
                    ui.add(
                        egui::ProgressBar::new(0.45)
                            .animate(true)
                            .desired_height(12.0)
                            .text(progress_text),
                    );
                }
                let elapsed = running.started_at.elapsed();
                let estimate = estimate_task_duration_from_history(Path::new(&self.project_root()));
                let timing_line = match estimate {
                    Some(estimate) => format!(
                        "経過 {} / 目安 {}（あなたの操作は不要です）",
                        format_duration_jp(elapsed),
                        format_duration_jp(estimate)
                    ),
                    None => format!(
                        "経過 {}（あなたの操作は不要です）",
                        format_duration_jp(elapsed)
                    ),
                };
                ui.label(
                    egui::RichText::new(timing_line)
                        .small()
                        .color(theme::MUTED_FOREGROUND),
                );
            }
            let normal_empty_sync = self.ready
                && self.catalog.products.is_empty()
                && phase == StatusPhase::Success;
            let show_recovery_bar = idle
                && !normal_empty_sync
                && (self.cached_flags.active_attempt_exists
                    || (!self.paths.iter().any(|p| p.trim().is_empty())
                        && (phase.is_failure() || self.watch_error.is_some())));
            if show_recovery_bar {
                let blocked = self.blocked_retry.clone();
                let cause = if let Some((_, _, diag)) = &blocked {
                    sanitize_user_message(diag)
                } else if active_attempt_pending {
                    if phase_failure && !display_status.is_empty() {
                        format!(
                            "前回の作成処理が途中で止まっています。{}",
                            concise_status_line(&display_status)
                        )
                    } else {
                        "前回の作成処理が途中で止まっています。".to_owned()
                    }
                } else if let Some(error) = &self.watch_error {
                    format!(
                        "自動更新の監視が停止しています。{}",
                        concise_status_line(&sanitize_user_message(error))
                    )
                } else if !display_status.is_empty() {
                    concise_status_line(&display_status)
                } else {
                    "処理を完了できませんでした。".to_owned()
                };
                let primary_phase = if blocked.is_some() { StatusPhase::LockBlocked } else { phase };
                let resume_source = blocked
                    .as_ref()
                    .map(|(_, _, diag)| diag.as_str())
                    .unwrap_or(self.status.as_str());
                let resume = failure_resume_condition(
                    primary_phase,
                    active_attempt_pending && blocked.is_none(),
                    resume_source,
                );
                let (badge_tone, badge_text) = if blocked.is_some() || primary_phase == StatusPhase::LockBlocked {
                    (theme::Tone::Danger, "ロック競合で停止")
                } else if active_attempt_pending {
                    (theme::Tone::Warning, "前回の処理が未完了")
                } else if primary_phase == StatusPhase::NetworkFailure {
                    (theme::Tone::Warning, "通信エラー")
                } else if self.watch_error.is_some() {
                    (theme::Tone::Warning, "自動更新の監視が停止")
                } else {
                    (theme::Tone::Danger, "要対応")
                };
                let raw_log = if self.status_detail.trim().is_empty() {
                    self.status.clone()
                } else {
                    self.status_detail.clone()
                };
                let mut start_recover = false;
                let mut start_retry: Option<(&'static str, Vec<String>)> = None;
                let mut run_fix = false;
                let mut run_refresh = false;
                let mut run_network_retry = false;
                let mut open_log = false;
                let mut close_blocked = false;
                theme::card_frame(false).show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        theme::badge(ui, badge_tone, badge_text);
                        ui.add(egui::Label::new(egui::RichText::new(&cause)).wrap());
                    });
                    ui.label(
                        egui::RichText::new(format!("再開条件: {resume}"))
                            .small()
                            .color(theme::WARNING_FG),
                    );
                    ui.horizontal_wrapped(|ui| {
                        // Exactly one primary button for the current failure state.
                        if let Some((blocked_task, blocked_args, _)) = &blocked {
                            if ui
                                .add_enabled(self.child.is_none(), theme::primary_button("再試行"))
                                .clicked()
                            {
                                start_retry = Some((*blocked_task, blocked_args.clone()));
                            }
                        } else if active_attempt_pending {
                            if ui
                                .add_enabled(!self.config_error, theme::primary_button("安全に中断を取り消して再開"))
                                .on_hover_text("途中で止まった作業を安全な状態に戻し、一覧を再同期します。")
                                .clicked()
                            {
                                start_recover = true;
                            }
                        } else if primary_phase == StatusPhase::NetworkFailure {
                            if ui
                                .add_enabled(!self.config_error, theme::primary_button("通信設定を確認して再試行"))
                                .on_hover_text("Windowsのネットワーク/プロキシ設定を確認し、再同期を実行します。")
                                .clicked()
                            {
                                run_network_retry = true;
                            }
                        } else if self.watch_error.is_some() {
                            if ui
                                .add_enabled(
                                    !self.config_error && self.paths.iter().all(|p| !p.trim().is_empty()),
                                    theme::primary_button("再同期"),
                                )
                                .on_hover_text("保存先の監視を再開し、一覧を再同期します。")
                                .clicked()
                            {
                                run_refresh = true;
                            }
                        } else if ui
                            .add_enabled(!self.config_error, theme::primary_button("再診断して修復"))
                            .on_hover_text("Unity・必要ツール・設定を点検し、直せる問題を自動で修復します。")
                            .clicked()
                        {
                            run_fix = true;
                        }
                        // Secondary actions stay non-primary.
                        if !active_attempt_pending
                            && blocked.is_none()
                            && primary_phase != StatusPhase::NetworkFailure
                            && self.watch_error.is_none()
                        {
                            if ui
                                .add_enabled(
                                    !self.config_error
                                        && self.child.is_none()
                                        && self.paths.iter().all(|p| !p.trim().is_empty()),
                                    egui::Button::new("再同期"),
                                )
                                .clicked()
                            {
                                run_refresh = true;
                            }
                        }
                        if blocked.is_some() && ui.button("閉じる").clicked() {
                            close_blocked = true;
                        }
                        if !self.show_env_drawer && ui.button("環境・詳細を開く").clicked() {
                            self.show_env_drawer = true;
                        }
                    });
                    egui::CollapsingHeader::new("詳細")
                        .id_salt("task-failure-detail")
                        .default_open(false)
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("task-failure-detail-scroll")
                                .max_height(140.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&raw_log).small())
                                            .wrap()
                                            .selectable(true),
                                    );
                                });
                            if self.cached_flags.last_error_exists && ui.button("エラーログを開く").clicked() {
                                open_log = true;
                            }
                        });
                });
                if start_recover {
                    match self.start_task("recover-attempt", &[]) {
                        Ok(()) => self.set_status_running("(1/2) 前回の中断状態を安全に確認・復元中..."),
                        Err(e) => self.set_status_error(e),
                    }
                }
                if let Some((task, args)) = start_retry {
                    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                    if let Err(e) = self.start_task(task, &args_ref) {
                        self.set_status_error(e);
                    }
                }
                if run_fix {
                    self.run_check_setup_fix();
                }
                if run_network_retry {
                    let _ = open_system_network_settings();
                    if self.paths.iter().all(|p| !p.trim().is_empty()) {
                        if let Err(e) = self.refresh() {
                            self.set_status_error(e);
                        }
                    }
                }
                if run_refresh {
                    if let Err(e) = self.refresh() {
                        self.set_status_error(e);
                    }
                }
                if open_log {
                    self.open_last_error_log();
                }
                if close_blocked {
                    self.blocked_retry = None;
                    self.set_status_idle("ロック競合の案内を閉じました。ロック解放後に再同期してください。");
                }
            }
            if let Some((_, retry_task, retry_args, retry_attempt)) = self.retry_at.clone() {
                ui.horizontal_wrapped(|ui| {
                    theme::badge(
                        ui,
                        theme::Tone::Warning,
                        &format!("ロック待機 {retry_attempt}/{MAX_LOCK_RETRIES}"),
                    );
                    if ui.button("今すぐ再試行").clicked() {
                        self.retry_at = None;
                        let args_ref: Vec<&str> = retry_args.iter().map(String::as_str).collect();
                        if let Err(e) = self.start_task_with_retry(retry_task, &args_ref, retry_attempt) {
                            self.set_status_error(e);
                        }
                    }
                    if ui.button("待機をキャンセル").clicked() {
                        self.retry_at = None;
                        self.retry_attempt = 0;
                        let diag = self.status.clone();
                        self.blocked_retry = Some((retry_task, retry_args, diag));
                        self.status_phase = StatusPhase::LockBlocked;
                        self.status = "書き込みロックの待機をキャンセルしました。ロック解放後に「再試行」できます。".into();
                    }
                });
            }

            if self.show_env_drawer {
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("env-drawer-scroll")
                    .max_height(if self.check_setup_report.is_some() { 300.0 } else { 240.0 })
                    .show(ui, |ui| {
                theme::card_frame(false).show(ui, |ui| {
                    ui.add_enabled_ui(idle && !self.config_error, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("保存先と初回準備").strong());
                            if self.setup_diag.booth_manager_found {
                                if ui.small_button("BOOTH Library Managerを開く")
                                    .on_hover_text("公式のBOOTH Library Managerを開きます（購入・ログイン・ダウンロードは本人が行います）。")
                                    .clicked()
                                {
                                    if let Err(e) = kaihen_runtime::setup::open_booth_library_manager() {
                                        self.set_status_error(e);
                                    }
                                }
                            } else {
                                ui.hyperlink_to("BOOTH Library Manager（公式入手）", "https://booth.pm/announcements/893");
                            }
                            if self.setup_diag.unity_hub_found {
                                if ui.small_button("Unity Hubを開く")
                                    .on_hover_text("Unity 2022.3.22f1 の導入やサインイン・ライセンス確認を行います。")
                                    .clicked()
                                {
                                    if let Err(e) = kaihen_runtime::setup::open_unity_hub() {
                                        self.set_status_error(e);
                                    }
                                }
                            } else {
                                ui.hyperlink_to("Unity Hub をダウンロード", "https://unity.com/download");
                            }
                            ui.hyperlink_to("Unity 2022.3.22f1 導入ガイド", "https://unity.com/releases/editor/whats-new/2022.3.22f1");
                        });
                        ui.label(
                            egui::RichText::new("購入・ログイン・ダウンロードは公式 BOOTH Library Manager で行います。Unity 2022.3.22f1（Windows / Quest用 Android Build Support）導入と Unity Hub サインイン後に「再診断」を押してください。")
                                .small()
                                .color(theme::MUTED_FOREGROUND),
                        );

                        let mut picked_path: Option<(usize, PathBuf)> = None;
                        for i in 0..2 {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(["BOOTHの保存先", "作業データの親フォルダ"][i]);
                                if ui.button(if self.paths[i].is_empty() { "フォルダを選ぶ…" } else { "変更…" }).clicked() {
                                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                        picked_path = Some((i, p));
                                    }
                                }
                                if i == 1 && self.paths[1].is_empty() && cfg!(target_os = "windows") {
                                    if ui.small_button("既定フォルダを使う (%USERPROFILE%\\KaihenFactoryData)").clicked() {
                                        self.apply_default_data_root();
                                    }
                                }
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(if self.paths[i].is_empty() { "未設定" } else { &self.paths[i] })
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&self.paths[i]);
                            });
                        }
                        if self.paths[0].is_empty() && !self.setup_diag.booth_candidates.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new("検出されたBOOTH保存先の候補:").small().color(theme::SUCCESS_FG));
                                for cand in self.setup_diag.booth_candidates.clone() {
                                    let disp = cand.to_string_lossy().into_owned();
                                    if ui.small_button(format!("この候補を使う: {disp}")).clicked() {
                                        picked_path = Some((0, cand));
                                    }
                                }
                            });
                        }
                        if let Some((idx, path)) = picked_path {
                            self.apply_configured_path(idx, path);
                        }

                        ui.add_space(theme::SPACE_1);
                        ui.horizontal_wrapped(|ui| {
                            theme::badge(
                                ui,
                                if self.setup_diag.unity_editor_found { theme::Tone::Success } else { theme::Tone::Warning },
                                if self.setup_diag.unity_editor_found { "✓ Unity 2022.3.22f1" } else { "▲ Unity 2022.3.22f1 未導入" },
                            );
                            theme::badge(
                                ui,
                                if self.setup_diag.unity_license_active { theme::Tone::Success } else { theme::Tone::Warning },
                                if self.setup_diag.unity_license_active { "✓ Unityライセンス確認済" } else { "▲ Unity Hubで認証確認" },
                            );
                            theme::badge(
                                ui,
                                if self.setup_diag.vrc_get_available { theme::Tone::Success } else { theme::Tone::Warning },
                                if self.setup_diag.vrc_get_available { "✓ vrc-get 導入済" } else { "▲ vrc-get 未導入" },
                            );
                            theme::badge(
                                ui,
                                if self.setup_diag.windows_support { theme::Tone::Success } else { theme::Tone::Neutral },
                                if self.setup_diag.windows_support { "Windows OK" } else { "Windows 未導入" },
                            );
                            theme::badge(
                                ui,
                                if self.setup_diag.quest_support { theme::Tone::Success } else { theme::Tone::Neutral },
                                if self.setup_diag.quest_support { "Quest OK" } else { "Quest 未導入" },
                            );
                            let (mf_tone, mf_label) = if self.setup_diag.mochifitter_installed {
                                (theme::Tone::Success, "✓ MochiFitter 導入済")
                            } else if self.setup_diag.mochifitter_downloaded {
                                (theme::Tone::Accent, "✓ MochiFitter DL済（BLM内・Unity未導入）")
                            } else {
                                (theme::Tone::Warning, "▲ MochiFitter 未導入")
                            };
                            theme::badge(ui, mf_tone, mf_label);
                        });
                        if !self.setup_diag.mochifitter_installed && self.setup_diag.mochifitter_downloaded {
                            ui.label(
                                egui::RichText::new("MochiFitterはBLM内にダウンロード済みですがUnityプロジェクトへは未導入です。次の操作: 「足りない準備を自動修復」で導入するか、BLM内のMochiFitterパッケージをUnityへインポートしてください。変換時は「もちふぃった～プロファイル」から変換元・変換先プロファイルを適用します。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        } else if !self.setup_diag.mochifitter_installed {
                            ui.label(
                                egui::RichText::new("MochiFitter本体は未導入です（非対応衣装の変換時に必要）。次の操作: 公式BOOTH Library Managerでダウンロードし、「足りない準備を自動修復」またはUnityへの手動インポートで導入してから、変換時に「もちふぃった～プロファイル」を適用してください。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        }
                    });

                    ui.add_space(theme::SPACE_1);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("作業名: {}", workspace(&self.config).unwrap_or(DEFAULT_WORKSPACE)))
                                .small()
                                .color(theme::MUTED_FOREGROUND),
                        );
                        if !self.setup_diag.vrc_get_available {
                            if ui.add_enabled(idle && !self.config_error, theme::primary_button("vrc-get を自動導入"))
                                .on_hover_text("UnityのVRChatパッケージ準備に必要なツール (vrc-get) を自動で導入します。")
                                .clicked()
                            {
                                match self.start_task("install-vrc-get", &[]) {
                                    Ok(()) => self.set_status_running("(1/2) VPM管理ツール (vrc-get) を自動導入中..."),
                                    Err(e) => self.set_status_error(e),
                                }
                            }
                            ui.hyperlink_to("vrc-get 手動入手", "https://github.com/vrc-get/vrc-get/releases");
                        }
                        let repair_label = if self.setup_diag.vrc_get_available {
                            theme::primary_button("足りない準備を自動修復")
                        } else {
                            egui::Button::new("足りない準備を自動修復")
                        };
                        if ui.add_enabled(
                            idle && !self.config_error && self.paths.iter().all(|p| !p.trim().is_empty()),
                            repair_label,
                        )
                        .on_hover_text("Unityプロジェクトの作成・必要ツールの導入・アップロード用設定を自動修復します。")
                        .on_disabled_hover_text("BOOTHの保存先と作業フォルダを設定し、他の処理が終わってから押せます。")
                        .clicked()
                        {
                            self.run_check_setup_fix();
                        }
                        if ui.add_enabled(
                            idle && !self.config_error,
                            egui::Button::new("再診断"),
                        )
                        .on_hover_text("Unity・Build Support・必要パッケージ・MochiFitter の準備状況を診断します。")
                        .on_disabled_hover_text("他の処理が終わってから実行してください。")
                        .clicked()
                        {
                            match self.start_task("check-setup", &[]) {
                                Ok(()) => self.set_status_running("環境診断を実行中..."),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if ui.add_enabled(self.ready && self.cached_flags.duckdb_ready && db.is_some(), egui::Button::new("データ保存フォルダ"))
                            .on_hover_text("ローカルデータベース (DuckDB) と出力データの保存フォルダを開きます")
                            .on_disabled_hover_text("同期完了後に開けます")
                            .clicked()
                        {
                            if let Some(target) = db.as_deref().and_then(Path::parent) {
                                if let Err(e) = open_folder_in_explorer(target) {
                                    self.set_status_error(e);
                                }
                            }
                        }
                        if ui.add_enabled(self.ready && db.is_some() && vault.is_some(), egui::Button::new("保存先をコピー"))
                            .on_hover_text("共有前に個人情報を確認してください")
                            .on_disabled_hover_text("同期完了後にコピーできます")
                            .clicked()
                        {
                            if let (Some(db), Some(vault)) = (db.as_deref(), vault.as_deref()) {
                                ctx.copy_text(format!("ローカルDB (DuckDB): {}\n記録ノート (Obsidian Vault): {}", db.display(), vault.display()));
                            }
                        }
                        if ui.add_enabled(self.cached_flags.last_error_exists, egui::Button::new("前回のエラーログ"))
                            .on_hover_text("端末内のログです。共有前に個人情報を確認してください。")
                            .on_disabled_hover_text("保存済みのエラーログはありません")
                            .clicked()
                        {
                            self.open_last_error_log();
                        }
                        let bg_sync_supported = cfg!(target_os = "windows");
                        if ui.add_enabled(
                            bg_sync_supported && idle && !self.config_error && self.paths.iter().all(|p| !p.is_empty()),
                            egui::Button::new("定期同期を登録"),
                        )
                        .on_hover_text("Windowsログイン時と60分ごとに、購入した衣装の取り込みを自動で同期します。")
                        .on_disabled_hover_text(if !bg_sync_supported {
                            "定期同期の自動登録は Windows のみ対応しています。"
                        } else {
                            "保存先を設定し、他の処理が終わってから実行してください。"
                        })
                        .clicked()
                        {
                            match self.start_task("background-sync-install", &[]) {
                                Ok(()) => self.set_status_running("定期同期を登録中..."),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if ui.add_enabled(!self.status.is_empty() && idle, egui::Button::new("状態テキストをコピー"))
                            .on_hover_text("共有前に個人情報が含まれないか確認してください。")
                            .on_disabled_hover_text("コピーする状態メッセージがありません")
                            .clicked()
                        {
                            ctx.copy_text(self.status.clone());
                        }
                    });
                    if let Some(report) = self.check_setup_report.clone() {
                        ui.add_space(theme::SPACE_1);
                        theme::card_frame(false).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("環境診断結果").strong());
                                if ui.small_button("閉じる").clicked() {
                                    self.check_setup_report = None;
                                }
                            });
                            ui.add(egui::Label::new(egui::RichText::new(&report).small()).selectable(true));
                        });
                    }
                    if status_has_extra_detail(&self.status) {
                        egui::ScrollArea::vertical().id_salt("task-status-full").max_height(72.0).show(ui, |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&display_status).small()).selectable(true));
                        });
                    }
                    ui.add_space(theme::SPACE_1);
                    egui::CollapsingHeader::new(format!("バージョン情報・更新・旧版復元・削除方法 (v{})", env!("CARGO_PKG_VERSION")))
                        .id_salt("app-version-update-uninstall")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "現在バージョン: v{}（BOOTH専売・SHA-256検証対応 / 暫定未署名ビルド）",
                                    env!("CARGO_PKG_VERSION")
                                ))
                                .small(),
                            );
                            ui.label(
                                egui::RichText::new("・更新・旧版へ戻す: BOOTH購入履歴または配布ページから希望バージョンのインストーラー (KaihenFactory-Setup.exe) を実行して上書きするだけで更新・旧版復元できます。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            ui.label(
                                egui::RichText::new("・アンインストール: Windowsの「設定 > アプリ」から削除できます。プログラム本体のみ削除され、購入済みBOOTH資産・設定・KaihenFactoryData・Unityプロジェクト・改変履歴は端末内に安全に残ります。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.hyperlink_to("更新を確認 / 配布ページを開く", "https://github.com/KAFKA2306/KaihenFactory/releases");
                                ui.hyperlink_to("BOOTH購入ライブラリ", "https://booth.pm/library");
                                if ui.small_button("導入フォルダを開く").clicked() {
                                    if let Err(e) = open_folder_in_explorer(&self.root) {
                                        self.set_status_error(e);
                                    }
                                }
                                if cfg!(target_os = "windows") && ui.small_button("Windowsのアプリ設定を開く").clicked() {
                                    if let Err(e) = open_windows_apps_settings() {
                                        self.set_status_error(e);
                                    }
                                }
                            });
                        });
                });
                });
            }
            ui.add_space(theme::SPACE_1);
        });

        egui::TopBottomPanel::bottom("selection-actions")
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_space(theme::SPACE_1);
                ui.horizontal_wrapped(|ui| {
                    let source = self.selection_source();
                    let idle = self.child.is_none() && self.retry_at.is_none();
                    let action_available = self.ready && idle && source.is_some();
                    let disabled_reason = self.action_disabled_reason();
                    let resume_saved_label = "保存済みを実行";
                    if ui.add_enabled(action_available, theme::primary_button("4アングル試着を作成"))
                        .on_hover_text("選択を保存して4アングル試着とCAU準備を作成します（アップロードは本人がUnityで開始します）。")
                        .on_disabled_hover_text(disabled_reason.as_deref().unwrap_or("作成条件を満たしていません"))
                        .clicked()
                    {
                        match self.save_selection() {
                            Ok((saved_id, saved)) => {
                                self.center_tab = CenterTab::Gallery;
                                let args = create_avatar_task_args(Some(saved_id.as_str()));
                                let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                                match self.start_task("create-avatar", &args_ref) {
                                    Ok(()) => {
                                        self.set_status_running(format!("{saved}。4アングル試着を作成中"));
                                    }
                                    Err(e) => {
                                        self.set_status_error(format!(
                                            "{saved}; 作成を開始できませんでした。「{resume_saved_label}」で再開してください。{e}"
                                        ));
                                    }
                                }
                            }
                            Err(e) => self.set_status_error(e),
                        }
                    }
                    if ui.add_enabled(action_available, egui::Button::new("予約だけ保存"))
                        .on_hover_text("続けて別のコーデを選ぶ場合に使います。")
                        .on_disabled_hover_text(disabled_reason.as_deref().unwrap_or("保存条件を満たしていません"))
                        .clicked()
                    {
                        match self.save_selection() {
                            Ok((_, saved)) => self.set_status_idle(saved),
                            Err(e) => self.set_status_error(e),
                        }
                    }
                    let has_saved_work = self.cached_flags.upload_counts[0] > 0
                        || self.cached_flags.upload_counts[1] > 0
                        || self.cached_flags.upload_counts[2] > 0
                        || self.cached_flags.active_attempt_exists;
                    if ui.add_enabled(
                        self.ready && idle && has_saved_work,
                        egui::Button::new(resume_saved_label),
                    )
                    .on_hover_text("保存済みの未処理コーデを作成して4アングル試着とCAU設定を準備します（Unityは「Unity (CAU) を開く」から起動できます）。")
                    .on_disabled_hover_text("実行待ち・確認待ちの保存済みコーデはありません。")
                    .clicked()
                    {
                        self.center_tab = CenterTab::Gallery;
                        let args = create_avatar_task_args(None);
                        let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                        match self.start_task("create-avatar", &args_ref) {
                            Ok(()) => self.set_status_running("保存済みコーデを作成中"),
                            Err(e) => self.set_status_error(e),
                        }
                    }
                    ui.add_space(theme::SPACE_2);
                    if let Some(reason) = &disabled_reason {
                        ui.label(egui::RichText::new(reason).small().color(theme::MUTED_FOREGROUND));
                    } else {
                        ui.label(
                            egui::RichText::new("✓ 準備完了：4アングル試着とCAU設定を作成できます")
                                .small()
                                .color(theme::SUCCESS_FG),
                        );
                    }
                });
                ui.add_space(theme::SPACE_1);
            });

        egui::SidePanel::left("selection-tools")
            .default_width(292.0)
            .min_width(252.0)
            .max_width(380.0)
            .resizable(true)
            .frame(egui::Frame::side_top_panel(&ctx.style()).fill(theme::CANVAS))
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.style_mut().spacing.text_edit_width = 160.0;
                let panel_inner_w = ui.available_width();
                egui::ScrollArea::vertical()
                    .id_salt("selection-tools-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                    ui.set_max_width((panel_inner_w - 10.0).max(180.0));
                    ui.heading("コーデ構成");
                    let avatar_product = self
                        .avatar
                        .as_ref()
                        .and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key))
                        .cloned();
                    let avatar_name = avatar_product
                        .as_ref()
                        .map(|p| p.name.as_str())
                        .unwrap_or("未選択");
                    let avatar_selected = self.avatar.as_ref().is_some_and(|key| self.selections.contains_key(key));
                    theme::card_frame(self.avatar.is_some()).show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            if let Some(uri) = avatar_product
                                .as_ref()
                                .and_then(|p| p.image_uri.as_deref())
                                .filter(|u| is_safe_booth_image_url(u))
                            {
                                ui.add(egui::Image::new(uri.to_owned()).fit_to_exact_size(egui::vec2(52.0, 52.0)));
                            }
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new("Step 1 · アバター").small().color(theme::MUTED_FOREGROUND));
                                ui.add(egui::Label::new(egui::RichText::new(avatar_name).strong()).truncate())
                                    .on_hover_text(avatar_name);
                                ui.horizontal_wrapped(|ui| {
                                    if self.avatar.is_some() {
                                        theme::badge(
                                            ui,
                                            if avatar_selected { theme::Tone::Success } else { theme::Tone::Warning },
                                            if avatar_selected { "✓ Prefab確定" } else { "▲ Prefab要選択" },
                                        );
                                        if ui.small_button("Prefab調整").clicked() {
                                            self.center_tab = CenterTab::Prefabs;
                                        }
                                    } else {
                                        ui.label(
                                            egui::RichText::new("右のクローゼットから選択")
                                                .small()
                                                .color(theme::MUTED_FOREGROUND),
                                        );
                                    }
                                });
                            });
                        });
                    });
                    if self.avatar.is_some() {
                        ui.add_space(theme::SPACE_2);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(format!("Step 2 · 衣装・小物（{}件）", self.items.len())).strong());
                            let mf_count = self.items.iter().filter(|k| self.effective_item_fit(k).fit_mode == FitMode::MochiFitter).count();
                            let native_count = self.items.len().saturating_sub(mf_count);
                            if mf_count > 0 && native_count > 0 {
                                theme::badge(ui, theme::Tone::Accent, "混在コーデ");
                            } else if mf_count > 0 {
                                theme::badge(ui, theme::Tone::Accent, "変換あり");
                            }
                        });
                        if self.items.is_empty() {
                            ui.label(
                                egui::RichText::new("右のクローゼットまたは中央の「おすすめコーデ」から衣装を追加できます（アバター単体でも試着可能）。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        }
                        self.choose_known_combination(ui);
                        for key in self.items.clone() {
                            let item_product = self.catalog.products.iter().find(|p| p.product_key == key).cloned();
                            let name = item_product.as_ref().map(|p| p.name.as_str()).unwrap_or(&key);
                            let mut fit_changed = false;
                            let mut fit = self.effective_item_fit(&key);
                            let has_item_prefab = self.selections.contains_key(&key);
                            let mut removed = false;
                            theme::card_frame(false).show(ui, |ui| {
                                ui.set_max_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.set_width(ui.available_width());
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button("外す").on_hover_text("この衣装を今回のコーデから外す").clicked() {
                                            removed = true;
                                        }
                                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                            ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate())
                                                .on_hover_text(name);
                                        });
                                    });
                                });
                                ui.horizontal_wrapped(|ui| {
                                    if fit.fit_mode == FitMode::MochiFitter {
                                        let route_lbl = if !fit.source_character.is_empty() && !fit.target_character.is_empty() {
                                            format!("変換: {}→{}", fit.source_character, fit.target_character)
                                        } else {
                                            "MochiFitter変換 (要指定)".to_owned()
                                        };
                                        theme::badge(
                                            ui,
                                            if fit.missing_conversion_characters().is_some() { theme::Tone::Warning } else { theme::Tone::Accent },
                                            &route_lbl,
                                        );
                                    } else {
                                        theme::badge(ui, theme::Tone::Neutral, "通常適用");
                                    }
                                    if !has_item_prefab {
                                        theme::badge(ui, theme::Tone::Warning, "Prefab要選択");
                                        if ui.small_button("選ぶ").clicked() {
                                            self.center_tab = CenterTab::Prefabs;
                                        }
                                    }
                                });
                                if let Some(missing) = fit.missing_conversion_characters() {
                                    ui.label(
                                        egui::RichText::new(format!("▲ {missing}が未選択です。「適用方式・詳細」の「変換設定を変更」で指定してください。"))
                                            .small()
                                            .color(theme::WARNING_FG),
                                    );
                                }
                                if let Some(route) = self.item_routes.get(&key) {
                                    if route.missing_profile() {
                                        ui.label(
                                            egui::RichText::new(format!("▲ {}", route.profile_guidance))
                                                .small()
                                                .color(theme::WARNING_FG),
                                        );
                                    } else if matches!(route.tier, RouteTier::Confirmed | RouteTier::ConvertiblePrepared) {
                                        ui.label(
                                            egui::RichText::new(route.profile_guidance.as_str())
                                                .small()
                                                .color(theme::SUCCESS_FG),
                                        );
                                    } else if !route.profile_guidance.is_empty() {
                                        ui.label(
                                            egui::RichText::new(route.profile_guidance.as_str())
                                                .small()
                                                .color(theme::MUTED_FOREGROUND),
                                        );
                                    }
                                }
                                let item_pf = self.selected_prefab_info(&key);
                                let base_pf = self.avatar.as_deref().and_then(|ak| self.selected_prefab_info(ak));
                                let avatar_product_id = self.avatar.as_deref()
                                    .and_then(|ak| self.catalog.products.iter().find(|p| p.product_key == ak))
                                    .and_then(|p| p.product_id.clone());
                                egui::CollapsingHeader::new("適用方式・詳細")
                                    .id_salt(("item-mods", &key))
                                    .default_open(fit.missing_conversion_characters().is_some())
                                    .show(ui, |ui| {
                                        ui.label(egui::RichText::new("この衣装の適用方式").small().color(theme::MUTED_FOREGROUND));
                                        ui.horizontal_wrapped(|ui| {
                                            if ui.radio_value(&mut fit.fit_mode, FitMode::Native, "通常適用").clicked() {
                                                fit_changed = true;
                                                self.compatible = false;
                                            }
                                            if ui.radio_value(&mut fit.fit_mode, FitMode::MochiFitter, "MochiFitter変換").clicked() {
                                                fit_changed = true;
                                                self.compatible = false;
                                            }
                                        });
                                        ui.add_enabled_ui(fit.fit_mode == FitMode::MochiFitter, |ui| {
                                            egui::CollapsingHeader::new("変換設定を変更")
                                                .id_salt(("item-conversion-settings", &key))
                                                .default_open(false)
                                                .show(ui, |ui| {
                                            ui.label(egui::RichText::new("変換元キャラ").small().color(theme::MUTED_FOREGROUND));
                                            if accessible_singleline_text_edit_named(ui, &mut fit.source_character, "変換元キャラクター", "例: shinano", f32::INFINITY).changed() {
                                                fit_changed = true;
                                                self.compatible = false;
                                            }
                                            ui.label(egui::RichText::new("変換先キャラ").small().color(theme::MUTED_FOREGROUND));
                                            if accessible_singleline_text_edit_named(ui, &mut fit.target_character, "変換先キャラクター", "例: milltina", f32::INFINITY).changed() {
                                                fit_changed = true;
                                                self.compatible = false;
                                            }
                                            ui.label(egui::RichText::new("Profile ID（任意・元ID->先ID）").small().color(theme::MUTED_FOREGROUND));
                                            if accessible_singleline_text_edit_named(ui, &mut fit.profile_id, "Profile ID（変換元IDから変換先ID）", "例: 520->195（片側空欄可）", f32::INFINITY).changed() {
                                                fit_changed = true;
                                                self.compatible = false;
                                            }
                                            let mut cand_profiles: Vec<(&Value, &str, bool)> = Vec::new();
                                            if let Some(ip) = &item_product {
                                                for src_av_id in &ip.listed_avatar_product_ids {
                                                    for mp in self.catalog.mochifitter_profiles.iter().filter(|m| m["avatar_product_id"].as_str() == Some(src_av_id.as_str()) && m["reverse"].as_bool() == Some(true)) {
                                                        cand_profiles.push((mp, "元PF", true));
                                                    }
                                                }
                                            }
                                            if let Some(av_id) = avatar_product_id.as_deref() {
                                                for mp in self.catalog.mochifitter_profiles.iter().filter(|m| m["avatar_product_id"].as_str() == Some(av_id) && m["forward"].as_bool() == Some(true)) {
                                                    cand_profiles.push((mp, "先PF", false));
                                                }
                                            }
                                            if !cand_profiles.is_empty() {
                                                ui.horizontal_wrapped(|ui| {
                                                    for (mp, dir_lbl, is_source) in cand_profiles.into_iter().take(8) {
                                                        let pid = mp["profile_id"].as_str().unwrap_or("");
                                                        let avn = mp["avatar_name"].as_str().unwrap_or("");
                                                        let owned_str = if mp["installed_locally"].as_bool() == Some(true) {
                                                            "導入済"
                                                        } else if mp["product_saved"].as_bool() == Some(true) {
                                                            "保存済"
                                                        } else {
                                                            "未取得"
                                                        };
                                                        if ui.small_button(format!("{dir_lbl}:{pid} ({avn}/{owned_str})"))
                                                            .on_hover_text(format!("{avn} / Profile {pid} ({owned_str})"))
                                                            .clicked()
                                                        {
                                                            fit.profile_id = update_profile_pair(&fit.profile_id, is_source, pid, &self.catalog.mochifitter_profiles);
                                                            if let Some(ck) = mp["avatar_name_key"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                                                                if is_source {
                                                                    fit.source_character = ck.to_owned();
                                                                } else {
                                                                    fit.target_character = ck.to_owned();
                                                                }
                                                            }
                                                            fit_changed = true;
                                                            self.compatible = false;
                                                        }
                                                    }
                                                });
                                            }
                                                });
                                        });
                                        if ui
                                            .small_button(if has_item_prefab { "導入済みPrefabに変更…" } else { "導入済みPrefabを選択…" })
                                            .clicked()
                                        {
                                            match pick_prefab(&self.project_root()) {
                                                Ok(Some(g)) => {
                                                    self.selections.insert(
                                                        key.clone(),
                                                        SelectedPrefab { guid: g, package: None },
                                                    );
                                                    self.compatible = false;
                                                }
                                                Ok(None) => {}
                                                Err(e) => self.set_status_error(e),
                                            }
                                        }
                                        let att_entry = self.item_attach_targets.entry(key.clone()).or_default();
                                        ui.label(egui::RichText::new("装着先 (ボーン / パス、空=Root)").small().color(theme::MUTED_FOREGROUND));
                                        accessible_singleline_text_edit_named(ui, att_entry, "衣装の装着先ボーンまたはパス", "例: Head / RightHand / ...", f32::INFINITY);
                                        ui.horizontal_wrapped(|ui| {
                                            for bone in ["Head", "Neck", "Chest", "Hips", "LeftHand", "RightHand"] {
                                                if ui.small_button(bone).clicked() {
                                                    *att_entry = bone.to_owned();
                                                }
                                            }
                                            if let Some(bp) = &base_pf {
                                                for path in bp.attachable_paths.iter().take(6) {
                                                    let lbl = path.rsplit('/').next().unwrap_or(path);
                                                    if ui.small_button(lbl).on_hover_text(path).clicked() {
                                                        *att_entry = path.clone();
                                                    }
                                                }
                                            }
                                        });
                                        let rem_entry = self.item_removals.entry(key.clone()).or_default();
                                        ui.label(egui::RichText::new("このアイテム内で非表示にする対象").small().color(theme::MUTED_FOREGROUND));
                                        accessible_singleline_text_edit_named(ui, rem_entry, "このアイテム内で非表示にする対象", "カンマ区切り", f32::INFINITY);
                                        let hide_targets: Vec<(String, String)> = item_pf
                                            .as_ref()
                                            .map(|ip| {
                                                ip.renderer_nodes
                                                    .iter()
                                                    .filter(|n| !is_helper_renderer_node(n))
                                                    .filter_map(|n| {
                                                        let path = if !n.path.trim().is_empty() {
                                                            n.path.trim()
                                                        } else {
                                                            n.name.trim()
                                                        };
                                                        (!path.is_empty()).then(|| {
                                                            let lbl = path.rsplit('/').next().unwrap_or(path).to_owned();
                                                            (lbl, path.to_owned())
                                                        })
                                                    })
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        let mut toggle_override_target: Option<String> = None;
                                        if !hide_targets.is_empty() {
                                            ui.horizontal_wrapped(|ui| {
                                                for (lbl, path) in hide_targets.iter().take(8) {
                                                    if ui.small_button(format!("- {lbl}")).on_hover_text(path).clicked() {
                                                        append_csv_token(rem_entry, path);
                                                    }
                                                    if ui.small_button(format!("Toggle:{lbl}")).on_hover_text(format!("表示OFFの調整を追加: {path}")).clicked() {
                                                        toggle_override_target = Some(path.clone());
                                                    }
                                                }
                                            });
                                        }
                                        if let Some(path) = toggle_override_target {
                                            self.upsert_toggle_override(&path, false);
                                        }
                                        if let Some(ip) = &item_pf {
                                            let prioritized_item_shapes = prioritize_blendshapes(&ip.blendshapes);
                                            if !prioritized_item_shapes.is_empty() {
                                                let default_target = default_outfit_blendshape_target(ip);
                                                ui.horizontal_wrapped(|ui| {
                                                    for shape in prioritized_item_shapes.iter().take(6) {
                                                        let btn = ui.small_button(format!("Shape:{shape}"));
                                                        let btn = if default_target.is_empty() {
                                                            btn
                                                        } else {
                                                            btn.on_hover_text(&default_target)
                                                        };
                                                        if btn.clicked() {
                                                            self.upsert_blendshape_override(&default_target, shape, 100.0);
                                                        }
                                                    }
                                                });
                                            }
                                        }
                                    });
                            });
                            if removed {
                                self.items.retain(|item| item != &key);
                                self.selections.remove(&key);
                                self.item_fits.remove(&key);
                                self.item_routes.remove(&key);
                                self.item_removals.remove(&key);
                                self.item_attach_targets.remove(&key);
                                self.compatible = false;
                                continue;
                            }
                            if fit_changed {
                                if let Some(route) = self.item_routes.get_mut(&key) {
                                    route.manual_override = true;
                                    route.fit_mode = fit.fit_mode;
                                } else {
                                    self.item_routes.insert(
                                        key.clone(),
                                        ItemRouteInfo {
                                            tier: RouteTier::Unconfirmed,
                                            fit_mode: fit.fit_mode,
                                            source_character: fit.source_character.clone(),
                                            target_character: fit.target_character.clone(),
                                            profile_id: fit.profile_id.clone(),
                                            evidence: "手動設定".into(),
                                            profile_guidance: "手動で適用方式を変更しました。内容を確認してから保存します。".into(),
                                            manual_override: true,
                                        },
                                    );
                                }
                            }
                            if fit_changed || self.item_fits.contains_key(&key) {
                                self.item_fits.insert(key.clone(), fit);
                            }
                        }

                        ui.add_space(theme::SPACE_2);
                        let avatar_only = self.items.is_empty();
                        let mf_count = self.items.iter().filter(|k| self.effective_item_fit(k).fit_mode == FitMode::MochiFitter).count();
                        let requires_explicit_confirmation = self
                            .items
                            .iter()
                            .any(|k| self.item_needs_explicit_confirmation(k));
                        if avatar_only {
                            ui.label(
                                egui::RichText::new("Step 3 · 衣装なしでも4アングル試着・CAU準備を作成できます。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        } else if !requires_explicit_confirmation {
                            ui.horizontal_wrapped(|ui| {
                                theme::badge(ui, theme::Tone::Success, "✓ 対応と変換設定を自動確認済み");
                                ui.label(
                                    egui::RichText::new("過去の成功実績または導入済みプロファイルから適用方式を選択しました")
                                        .small()
                                        .color(theme::MUTED_FOREGROUND),
                                );
                            });
                        } else if mf_count > 0 {
                            ui.checkbox(
                                &mut self.compatible,
                                "Step 3 · 選択した衣装の適用方式（通常/変換）とPrefabを確認した",
                            );
                        } else if self.matching_history() {
                            ui.horizontal_wrapped(|ui| {
                                theme::badge(ui, theme::Tone::Success, "✓ 過去の確認実績あり");
                                ui.label(
                                    egui::RichText::new("試着後に見た目を確認できます")
                                        .small()
                                        .color(theme::MUTED_FOREGROUND),
                                );
                            });
                        } else {
                            ui.checkbox(&mut self.compatible, "Step 3 · 選んだ衣装をこのアバターに試着する");
                        }

                        ui.separator();
                        self.sync_mod_base_for_current_avatar(false);
                        self.sync_combination_rules_for_current_selection(false);
                        if !self.active_combination_rule_ids.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                theme::badge(ui, theme::Tone::Success, "保存済み組合せルール適用中");
                                ui.label(
                                    egui::RichText::new(format!("0トークン ({}件)", self.active_combination_rule_ids.len()))
                                        .small()
                                        .color(theme::MUTED_FOREGROUND),
                                )
                                .on_hover_text(self.active_combination_rule_ids.join("\n"));
                            });
                        }
                        let mb_entry_cloned = self.current_mod_base_entry().cloned();
                        egui::CollapsingHeader::new("詳細オプション")
                            .id_salt("advanced-outfit-options")
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new("アバター名（省略時は自動命名）").small().color(theme::MUTED_FOREGROUND));
                                accessible_singleline_text_edit_named(ui, &mut self.name, "アバター名（省略可）", "アバター名（省略可）", f32::INFINITY);
                                if ui
                                    .small_button(if avatar_selected { "導入済みアバターPrefabに変更…" } else { "導入済みアバターPrefabを選択…" })
                                    .clicked()
                                {
                                    match pick_prefab(&self.project_root()) {
                                        Ok(Some(g)) => {
                                            self.compatible = false;
                                            if let Some(key) = &self.avatar {
                                                self.selections.insert(key.clone(), SelectedPrefab { guid: g, package: None });
                                            }
                                        }
                                        Ok(None) => {}
                                        Err(e) => self.set_status_error(e),
                                    }
                                }
                                let prev_update_target = self.update_target.clone();
                                ui.label(egui::RichText::new("登録方法（新規は非公開 / 更新は既存維持）").small().color(theme::MUTED_FOREGROUND));
                                ui.radio_value(&mut self.update_target, None, "新しいアバターとして保存（非公開）");
                                let update_candidates: Vec<Value> = self
                                    .catalog
                                    .update_targets
                                    .iter()
                                    .filter(|r| r["avatar_product_key"].as_str() == self.avatar.as_deref())
                                    .cloned()
                                    .collect();
                                if update_candidates.is_empty() {
                                    ui.label(
                                        egui::RichText::new("更新できる確認済みVRChatアバターがありません。「新しいアバターとして保存（非公開）」が既定です。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                }
                                for row in &update_candidates {
                                    let Some(id) = row["selection_id"].as_str() else {
                                        continue;
                                    };
                                    let selected = self.update_target.as_deref() == Some(id);
                                    let label = update_target_option_label(row);
                                    let reason =
                                        update_target_block_reason(row, selected.then_some(id));
                                    ui.add_enabled_ui(reason.is_none(), |ui| {
                                        ui.radio_value(&mut self.update_target, Some(id.to_owned()), label);
                                    });
                                    if let Some(reason) = reason {
                                        ui.label(
                                            egui::RichText::new(format!("▲ {reason}"))
                                                .small()
                                                .color(theme::WARNING_FG),
                                        );
                                    }
                                }
                                if self.update_target != prev_update_target {
                                    self.visibility_mode = if self.update_target.is_some() {
                                        VisibilityMode::Preserve
                                    } else {
                                        VisibilityMode::Private
                                    };
                                    self.public_confirmed = false;
                                }
                                self.visibility_mode = if self.update_target.is_some() {
                                    VisibilityMode::Preserve
                                } else {
                                    VisibilityMode::Private
                                };
                                self.public_confirmed = false;
                                ui.label(egui::RichText::new("対応機種 (Platform)").small().color(theme::MUTED_FOREGROUND));
                                ui.horizontal_wrapped(|ui| {
                                    let installed_by_platform =
                                        ["windows", "quest", "ios"].map(|key| self.platform_installed(key));
                                    for (((selected, label), key), installed) in self
                                        .platforms
                                        .iter_mut()
                                        .zip(["Windows", "Quest", "iOS"])
                                        .zip(["windows", "quest", "ios"])
                                        .zip(installed_by_platform)
                                    {
                                        let _ = key;
                                        let caption = if installed { label.to_owned() } else { format!("{label} (未導入)") };
                                        ui.checkbox(selected, caption);
                                    }
                                });
                                if !self.platforms.iter().any(|p| *p) {
                                    theme::badge(ui, theme::Tone::Danger, "! 対応機種を1つ以上選択");
                                }
                                let missing_plats = self.missing_selected_platform_names();
                                if !missing_plats.is_empty() {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Unity Hubで {} Build Support の導入が必要です。",
                                            missing_plats.join("・")
                                        ))
                                        .small()
                                        .color(theme::DANGER_FG),
                                    );
                                }
                                egui::CollapsingHeader::new(format!(
                                    "素体自動除去 (ModBase) · {}件",
                                    if self.mod_base_strip_clothing { self.mod_base_strip_paths.len() } else { 0 }
                                ))
                                .id_salt("avatar-modbase")
                                .default_open(false)
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        let is_variant = mb_entry_cloned.as_ref().and_then(|e| e["is_mod_base_variant"].as_bool()) == Some(true);
                                        theme::badge(
                                            ui,
                                            if is_variant { theme::Tone::Success } else { theme::Tone::Neutral },
                                            if is_variant { "素体専用Variant" } else { "自動衣装除去" },
                                        );
                                        if ui.add_enabled(
                                            self.current_avatar_prefab_guid().is_some() && self.child.is_none(),
                                            egui::Button::new("既定に保存"),
                                        )
                                        .on_disabled_hover_text("アバターPrefabを選択すると既定保存できます。")
                                        .clicked()
                                        {
                                            if let Err(e) = self.save_mod_base_override() {
                                                self.set_status_error(e);
                                            } else {
                                                let _ = self.refresh();
                                            }
                                        }
                                    });
                                    if ui.checkbox(
                                        &mut self.mod_base_strip_clothing,
                                        "衣装装着時に元アバターの服・下着・靴を自動OFF",
                                    ).changed() {
                                        self.mod_base_strip_manual = true;
                                    }
                                    if let Some(nodes) = mb_entry_cloned.as_ref().and_then(|e| e["nodes"].as_array()) {
                                        ui.add_enabled_ui(self.mod_base_strip_clothing, |ui| {
                                            egui::ScrollArea::vertical().id_salt("modbase-nodes").max_height(140.0).show(ui, |ui| {
                                                for node in nodes {
                                                    let Some(path) = node["path"].as_str() else { continue };
                                                    let cat = node["category"].as_str().unwrap_or("other");
                                                    if cat == "helper" {
                                                        continue;
                                                    }
                                                    let active = node["active"].as_bool().unwrap_or(true);
                                                    let mut strip = self.mod_base_strip_paths.contains(path);
                                                    let cat_ja = match cat {
                                                        "clothing" => "服",
                                                        "underwear" => "下着",
                                                        "footwear" => "靴",
                                                        "accessory" => "小物",
                                                        "body" => "体・顔",
                                                        "hair" => "髪",
                                                        "kemono" => "耳・尾",
                                                        _ => "他",
                                                    };
                                                    let label = format!(
                                                        "[{}] {}{}",
                                                        cat_ja,
                                                        node["name"].as_str().unwrap_or(path),
                                                        if !active { " (初期OFF)" } else { "" }
                                                    );
                                                    if ui.checkbox(&mut strip, label).on_hover_text(path).changed() {
                                                        if strip {
                                                            self.mod_base_strip_paths.insert(path.to_owned());
                                                            self.mod_base_keep_paths.remove(path);
                                                        } else {
                                                            self.mod_base_strip_paths.remove(path);
                                                            self.mod_base_keep_paths.insert(path.to_owned());
                                                        }
                                                    }
                                                }
                                            });
                                        });
                                    }
                                });
                                egui::CollapsingHeader::new("除去・シェイプ・色・足元調整")
                                    .id_salt("avatar-modifications")
                                    .default_open(false)
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            if ui
                                                .add_enabled(
                                                    self.avatar.is_some() && !self.items.is_empty() && self.child.is_none(),
                                                    egui::Button::new("現在の調整を組合せルールに保存"),
                                                )
                                                .on_hover_text("現在のアバター×衣装のON/OFF・体型・除去・足元設定を端末内に保存し、次回から追加費用なしで自動適用します。")
                                                .on_disabled_hover_text("アバターと衣装を選び、他の処理が終わってから保存できます。")
                                                .clicked()
                                            {
                                                match self.save_current_combination_rule() {
                                                    Ok(_) => {
                                                        let _ = self.refresh();
                                                    }
                                                    Err(e) => self.set_status_error(e),
                                                }
                                            }
                                        });
                                        let base_pf = self.avatar.as_deref().and_then(|ak| self.selected_prefab_info(ak));
                                        let selected_item_pfs: Vec<(String, PrefabCandidate)> = self
                                            .items
                                            .iter()
                                            .filter_map(|k| {
                                                let pf = self.selected_prefab_info(k)?;
                                                let lbl = self
                                                    .catalog
                                                    .products
                                                    .iter()
                                                    .find(|p| &p.product_key == k)
                                                    .map(|p| p.name.clone())
                                                    .unwrap_or_else(|| k.clone());
                                                Some((lbl, pf))
                                            })
                                            .collect();

                                        // Clickable ON/OFF toggles for inspected Avatar & Selected Outfit renderer_nodes.
                                        let mut toggle_nodes: Vec<(String, String, bool)> = Vec::new();
                                        let mut seen_toggle_paths: HashSet<String> = HashSet::new();
                                        if let Some(bp) = &base_pf {
                                            for node in bp.renderer_nodes.iter().filter(|n| !is_helper_renderer_node(n)) {
                                                let path = if !node.path.trim().is_empty() {
                                                    node.path.trim()
                                                } else {
                                                    node.name.trim()
                                                };
                                                if path.is_empty() || !seen_toggle_paths.insert(path.to_ascii_lowercase()) {
                                                    continue;
                                                }
                                                let name = if !node.name.trim().is_empty() {
                                                    node.name.trim()
                                                } else {
                                                    path
                                                };
                                                toggle_nodes.push((format!("[アバター] {name}"), path.to_owned(), node.active));
                                            }
                                        }
                                        for (item_lbl, ip) in &selected_item_pfs {
                                            let short_item: String = item_lbl.chars().take(12).collect();
                                            for node in ip.renderer_nodes.iter().filter(|n| !is_helper_renderer_node(n)) {
                                                let path = if !node.path.trim().is_empty() {
                                                    node.path.trim()
                                                } else {
                                                    node.name.trim()
                                                };
                                                if path.is_empty() || !seen_toggle_paths.insert(path.to_ascii_lowercase()) {
                                                    continue;
                                                }
                                                let name = if !node.name.trim().is_empty() {
                                                    node.name.trim()
                                                } else {
                                                    path
                                                };
                                                toggle_nodes.push((format!("[衣装:{short_item}] {name}"), path.to_owned(), node.active));
                                            }
                                        }
                                        if !toggle_nodes.is_empty() {
                                            egui::CollapsingHeader::new(format!(
                                                "オブジェクト表示 ON/OFF（アバター / 選択衣装 · {}件）",
                                                toggle_nodes.len()
                                            ))
                                            .id_salt("combo-renderer-toggles")
                                            .default_open(false)
                                            .show(ui, |ui| {
                                                egui::ScrollArea::vertical()
                                                    .id_salt("combo-renderer-toggles-scroll")
                                                    .max_height(150.0)
                                                    .show(ui, |ui| {
                                                        for (label, path, default_active) in &toggle_nodes {
                                                            let mut enabled = self
                                                                .overrides_draft
                                                                .iter()
                                                                .find(|ov| {
                                                                    ov.kind == OverrideKind::Toggle
                                                                        && ov.target_path.trim().eq_ignore_ascii_case(path)
                                                                })
                                                                .map(|ov| ov.enabled)
                                                                .unwrap_or(*default_active);
                                                            if ui.checkbox(&mut enabled, label).on_hover_text(path).changed() {
                                                                self.upsert_toggle_override(path, enabled);
                                                            }
                                                        }
                                                    });
                                            });
                                        }

                                        // Quick BlendShape chips from BOTH avatar and selected outfit prefabs.
                                        let avatar_shapes = base_pf
                                            .as_ref()
                                            .map(|bp| prioritize_blendshapes(&bp.blendshapes))
                                            .unwrap_or_default();
                                        let outfit_shapes: Vec<(String, String, Vec<String>)> = selected_item_pfs
                                            .iter()
                                            .filter_map(|(lbl, ip)| {
                                                let prioritized = prioritize_blendshapes(&ip.blendshapes);
                                                if prioritized.is_empty() {
                                                    return None;
                                                }
                                                let default_target = default_outfit_blendshape_target(ip);
                                                Some((lbl.clone(), default_target, prioritized))
                                            })
                                            .collect();
                                        if !avatar_shapes.is_empty() || !outfit_shapes.is_empty() {
                                            egui::CollapsingHeader::new("クイック BlendShape（アバター / 選択衣装）")
                                                .id_salt("combo-quick-blendshapes")
                                                .default_open(false)
                                                .show(ui, |ui| {
                                                    if !avatar_shapes.is_empty() {
                                                        ui.label(
                                                            egui::RichText::new("アバター BlendShape")
                                                                .small()
                                                                .color(theme::MUTED_FOREGROUND),
                                                        );
                                                        ui.horizontal_wrapped(|ui| {
                                                            for shape in avatar_shapes.iter().take(12) {
                                                                let avatar_target = base_pf
                                                                    .as_ref()
                                                                    .map(|bp| default_avatar_blendshape_target(bp, shape))
                                                                    .unwrap_or_default();
                                                                let btn = ui.small_button(shape);
                                                                let btn = if avatar_target.is_empty() {
                                                                    btn
                                                                } else {
                                                                    btn.on_hover_text(&avatar_target)
                                                                };
                                                                if btn.clicked() {
                                                                    self.upsert_blendshape_override(&avatar_target, shape, 100.0);
                                                                }
                                                            }
                                                        });
                                                    }
                                                    for (item_lbl, target_path, shapes) in &outfit_shapes {
                                                        let short_item: String = item_lbl.chars().take(16).collect();
                                                        ui.label(
                                                            egui::RichText::new(format!("衣装 BlendShape ({short_item})"))
                                                                .small()
                                                                .color(theme::MUTED_FOREGROUND),
                                                        );
                                                        ui.horizontal_wrapped(|ui| {
                                                            for shape in shapes.iter().take(12) {
                                                                if ui.small_button(shape).on_hover_text(target_path).clicked() {
                                                                    self.upsert_blendshape_override(target_path, shape, 100.0);
                                                                }
                                                            }
                                                        });
                                                    }
                                                });
                                        }

                                        ui.label(egui::RichText::new("非表示にする既存オブジェクト（カンマ区切り）").small().color(theme::MUTED_FOREGROUND));
                                        if accessible_singleline_text_edit_named(ui, &mut self.remove_objects_input, "非表示にする既存オブジェクト", "例: BaseDress, Shoes", f32::INFINITY).changed() {
                                            self.combo_rule_manual_edit = true;
                                        }
                                        if let Some(bp) = &base_pf {
                                            if !bp.attachable_paths.is_empty() {
                                                ui.horizontal_wrapped(|ui| {
                                                    for path in bp.attachable_paths.iter().take(10) {
                                                        let lbl = path.rsplit('/').next().unwrap_or(path);
                                                        if ui.small_button(format!("非表示:{lbl}")).on_hover_text(path).clicked() {
                                                            append_csv_token(&mut self.remove_objects_input, path);
                                                            self.combo_rule_manual_edit = true;
                                                        }
                                                    }
                                                });
                                            }
                                        }
                                        ui.horizontal(|ui| {
                                            if ui.checkbox(&mut self.enable_floor_adjust, "足元高さ調整 (m)").changed() {
                                                self.combo_rule_manual_edit = true;
                                            }
                                            if self.enable_floor_adjust {
                                                if ui.add(
                                                    egui::DragValue::new(&mut self.floor_adjust_offset)
                                                        .range(-2.0..=2.0)
                                                        .speed(0.005)
                                                        .suffix(" m"),
                                                ).changed() {
                                                    self.combo_rule_manual_edit = true;
                                                }
                                            }
                                        });
                                        ui.horizontal_wrapped(|ui| {
                                            if ui.button("+ 体型・表情 (BlendShape)").clicked() {
                                                self.overrides_draft.push(OverrideDraft::new(OverrideKind::BlendShape));
                                                self.combo_rule_manual_edit = true;
                                            }
                                            if ui.button("+ 色変更 (Color)").clicked() {
                                                self.overrides_draft.push(OverrideDraft::new(OverrideKind::MaterialColor));
                                                self.combo_rule_manual_edit = true;
                                            }
                                            if ui.button("+ 表示切替 (Toggle)").clicked() {
                                                self.overrides_draft.push(OverrideDraft::new(OverrideKind::Toggle));
                                                self.combo_rule_manual_edit = true;
                                            }
                                        });
                                        let mut remove_override_idx = None;
                                        let mut override_edited = false;
                                        for (idx, ov) in self.overrides_draft.iter_mut().enumerate() {
                                            ui.push_id(idx, |ui| {
                                                theme::card_frame(false).show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        let title = match ov.kind {
                                                            OverrideKind::BlendShape => "体型・表情 (BlendShape)",
                                                            OverrideKind::Toggle => "表示切替 (Toggle)",
                                                            OverrideKind::MaterialColor => "色変更 (Material Color)",
                                                        };
                                                        theme::badge(ui, theme::Tone::Neutral, title);
                                                        if ui.button("削除").clicked() {
                                                            remove_override_idx = Some(idx);
                                                        }
                                                    });
                                                    if accessible_singleline_text_edit_named(
                                                        ui,
                                                        &mut ov.target_path,
                                                        if ov.kind == OverrideKind::BlendShape {
                                                            "BlendShapeの対象Meshパス"
                                                        } else {
                                                            "対象オブジェクトまたはパス"
                                                        },
                                                        if ov.kind == OverrideKind::BlendShape {
                                                            "対象Meshパス（省略時自動）"
                                                        } else {
                                                            "対象オブジェクト / パス"
                                                        },
                                                        f32::INFINITY,
                                                    ).changed() {
                                                        override_edited = true;
                                                    }
                                                    match ov.kind {
                                                        OverrideKind::BlendShape => {
                                                            if accessible_singleline_text_edit_named(ui, &mut ov.name, "BlendShape名", "BlendShape名", f32::INFINITY).changed() {
                                                                override_edited = true;
                                                            }
                                                            if ui.add(egui::Slider::new(&mut ov.value, 0.0..=100.0).text("重み")).changed() {
                                                                override_edited = true;
                                                            }
                                                        }
                                                        OverrideKind::Toggle => {
                                                            if ui.checkbox(&mut ov.enabled, "表示 (ON)").changed() {
                                                                override_edited = true;
                                                            }
                                                        }
                                                        OverrideKind::MaterialColor => {
                                                            ui.horizontal(|ui| {
                                                                if accessible_singleline_text_edit_named(
                                                                    ui,
                                                                    &mut ov.name,
                                                                    "Shaderプロパティ名",
                                                                    "Shader Prop (_Color)",
                                                                    (ui.available_width() - 48.0).max(80.0),
                                                                ).changed() {
                                                                    override_edited = true;
                                                                }
                                                                if ui.color_edit_button_srgba_unmultiplied(&mut ov.color).changed() {
                                                                    override_edited = true;
                                                                }
                                                            });
                                                        }
                                                    }
                                                });
                                            });
                                        }
                                        if override_edited {
                                            self.combo_rule_manual_edit = true;
                                        }
                                        if let Some(idx) = remove_override_idx {
                                            self.overrides_draft.remove(idx);
                                            self.combo_rule_manual_edit = true;
                                        }
                                    });
                            });

                        egui::CollapsingHeader::new("もちふぃった～プロファイル")
                            .id_salt("mochifitter-profiles")
                            .default_open(false)
                            .show(ui, |ui| {
                                if let Some(error) = &self.catalog.profile_error {
                                    ui.label("公開プロファイル一覧を取得できません。").on_hover_text(error);
                                }
                                let avatar = self
                                    .avatar
                                    .as_ref()
                                    .and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key));
                                let mut targets: Vec<(&str, &str, &str)> = Vec::new();
                                if let Some(p) = avatar {
                                    if let Some(id) = p.product_id.as_deref() {
                                        targets.push((&p.name, id, "forward"));
                                    }
                                }
                                for key in &self.items {
                                    if let Some(p) = self.catalog.products.iter().find(|p| &p.product_key == key) {
                                        for id in &p.listed_avatar_product_ids {
                                            if targets.iter().any(|(_, target, direction)| *target == id.as_str() && *direction == "reverse") {
                                                continue;
                                            }
                                            let name = resolve_mochifitter_avatar_name(
                                                id.as_str(),
                                                &self.catalog.products,
                                                &self.catalog.mochifitter_profiles,
                                            );
                                            targets.push((name, id, "reverse"));
                                        }
                                    }
                                }
                                for (name, id, direction) in targets {
                                    ui.label(format!("{name}：{}", if direction == "forward" { "変換先 (順方向)" } else { "衣装元候補 (逆方向)" }));
                                    let mut found = false;
                                    for p in self.catalog.mochifitter_profiles.iter().filter(|p| {
                                        p["avatar_product_id"].as_str() == Some(id) && p[direction].as_bool() == Some(true)
                                    }) {
                                        found = true;
                                        let label = format_mochifitter_profile_row_label(p);
                                        if let Some(url) = p["download_url"].as_str().filter(|u| is_safe_https_url(u)) {
                                            ui.hyperlink_to(label, url);
                                        } else {
                                            ui.label(label);
                                        }
                                    }
                                    if !found {
                                        ui.label("この方向の公開プロファイルは未確認");
                                    }
                                }
                                let booth_urls = mochifitter_missing_free_booth_urls(&self.catalog.mochifitter_free_targets);
                                let priority_urls = mochifitter_priority_missing_free_urls(&self.catalog.mochifitter_free_targets);
                                let priority_booth_urls = mochifitter_priority_missing_free_booth_urls(&self.catalog.mochifitter_free_targets);
                                let owned_booth_urls = mochifitter_owned_missing_free_booth_urls(&self.catalog.mochifitter_free_targets);
                                let priority_external_count = priority_urls.len().saturating_sub(priority_booth_urls.len());
                                ui.add_space(theme::SPACE_1);
                                ui.horizontal_wrapped(|ui| {
                                    if ui.add_enabled(
                                        !priority_urls.is_empty(),
                                        egui::Button::new(format!("必要無料URL一括コピー ({}件)", priority_urls.len())),
                                    )
                                    .on_hover_text(format!(
                                        "所持アバターおよび着せ替え候補に必要な未導入無料URLを重複除去してコピーします（BOOTH {}件 / 外部 {}件）。",
                                        priority_booth_urls.len(),
                                        priority_external_count
                                    ))
                                    .on_disabled_hover_text("所持アバター・着せ替え候補に必要な未導入無料プロファイルはありません。")
                                    .clicked()
                                    {
                                        ui.ctx().copy_text(priority_urls.join("\n"));
                                        self.set_status_idle(format!(
                                            "必要な未導入無料MochiFitter URL {}件（BOOTH {}件 / 外部 {}件）をクリップボードへコピーしました。",
                                            priority_urls.len(),
                                            priority_booth_urls.len(),
                                            priority_external_count
                                        ));
                                    }
                                    if ui.add_enabled(
                                        !owned_booth_urls.is_empty(),
                                        egui::Button::new(format!("所持BOOTHをブラウザで開く ({}件)", owned_booth_urls.len())),
                                    )
                                    .on_hover_text("所持アバターの未導入無料BOOTHページを最大5件までブラウザで開きます。公式BOOTH Library Managerまたはブラウザで保存後、「再同期」してください。")
                                    .on_disabled_hover_text("所持アバターに未導入の無料BOOTHプロファイルはありません。")
                                    .clicked()
                                    {
                                        let open_count = owned_booth_urls.len().min(5);
                                        for url in owned_booth_urls.iter().take(open_count) {
                                            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                                        }
                                        self.set_status_idle(if owned_booth_urls.len() > open_count {
                                            format!(
                                                "所持アバターの未導入無料BOOTH {}件中 先頭{}件をブラウザで開きました（保存後「再同期」）。",
                                                owned_booth_urls.len(),
                                                open_count
                                            )
                                        } else {
                                            format!(
                                                "所持アバターの未導入無料BOOTH {}件をブラウザで開きました（保存後「再同期」）。",
                                                open_count
                                            )
                                        });
                                    }
                                    if ui.add_enabled(
                                        !booth_urls.is_empty(),
                                        egui::Button::new(format!("未導入無料BOOTH URL一括コピー ({}件)", booth_urls.len())),
                                    )
                                    .on_disabled_hover_text("未導入の無料BOOTHプロファイルはありません。")
                                    .clicked()
                                    {
                                        ui.ctx().copy_text(booth_urls.join("\n"));
                                        self.set_status_idle(format!("未導入無料MochiFitter BOOTH URL {}件をクリップボードへコピーしました。", booth_urls.len()));
                                    }
                                });
                                ui.hyperlink_to("公開プロファイル一覧", "https://github.com/eringiriri/mochifitter_list");
                            });
                    }

                    ui.separator();
                    let actionable_issue_count = if self.catalog.issues.is_empty() {
                        self.cached_flags.open_actionable_issue_count
                    } else {
                        partition_issues(&self.catalog.issues).actionable_open.len()
                    };
                    egui::CollapsingHeader::new(format!("問題と対処（要対応 {actionable_issue_count}件）"))
                        .id_salt("Issues and resolutions")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("端末内の記録です。改変・取込エラーは前提解消後に「保存済みを実行」で再試行し、成功時に自動で解決済みになります。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            let busy = self.child.is_some() || self.retry_at.is_some();
                            let can_retry = can_retry_from_issues(self.ready, busy, &self.cached_flags);
                            if ui
                                .add_enabled(can_retry, egui::Button::new("保存済みを実行"))
                                .on_hover_text("前提条件を解消したらそのまま再試行し、成功後に自動で解決済みになります。")
                                .on_disabled_hover_text(if !self.ready || busy {
                                    "同期または処理の完了後に実行できます。"
                                } else {
                                    "再試行対象の未処理または未解決エラーはありません。"
                                })
                                .clicked()
                            {
                                let args = create_avatar_task_args(None);
                                let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                                match self.start_task("create-avatar", &args_ref) {
                                    Ok(()) => self.set_status_running("保存済みコーデを実行中"),
                                    Err(e) => self.set_status_error(e),
                                }
                            }
                            let stopped_archive_count =
                                count_archivable_stopped_uploads(&self.catalog.uploads);
                            if stopped_archive_count > 0
                                && ui
                                    .add_enabled(
                                        self.ready && !busy,
                                        egui::Button::new(format!(
                                            "停止中の古い予約を履歴へ移動 ({stopped_archive_count}件)"
                                        )),
                                    )
                                    .on_hover_text("生成前のまま失敗して残っている停止予約を取り消して履歴へ移します（失敗記録は保持します）。")
                                    .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                    .clicked()
                            {
                                match self.start_task("archive-stopped-requests", &[]) {
                                    Ok(()) => self.set_status_running("停止中の古い予約を履歴へ移動中…"),
                                    Err(e) => self.set_status_error(e),
                                }
                            }
                            let mut picked_issue_target = None;
                            {
                                let issue_groups = partition_issues(&self.catalog.issues);
                                if issue_groups.actionable_open.is_empty() {
                                    ui.label(
                                        egui::RichText::new("現在、対応が必要な未解決エラーはありません。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                } else {
                                    egui::ScrollArea::vertical()
                                        .id_salt("issues-actionable")
                                        .max_height(220.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            for row in &issue_groups.actionable_open {
                                                if let Some(target) = render_issue_card(ui, row, &self.catalog.uploads) {
                                                    picked_issue_target = Some(target);
                                                }
                                            }
                                        });
                                }
                                if !issue_groups.warnings.is_empty() {
                                    egui::CollapsingHeader::new(format!("過去の警告履歴 ({}件)", issue_groups.warnings.len()))
                                        .id_salt("issues-warning-history")
                                        .default_open(false)
                                        .show(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .id_salt("issues-warnings-scroll")
                                                .max_height(180.0)
                                                .auto_shrink([false, true])
                                                .show(ui, |ui| {
                                                    for row in &issue_groups.warnings {
                                                        if let Some(target) = render_issue_card(ui, row, &self.catalog.uploads) {
                                                            picked_issue_target = Some(target);
                                                        }
                                                    }
                                                });
                                        });
                                }
                                if !issue_groups.resolved.is_empty() {
                                    egui::CollapsingHeader::new(format!("解決済みの記録 ({}件)", issue_groups.resolved.len()))
                                        .id_salt("issues-resolved-history")
                                        .default_open(false)
                                        .show(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .id_salt("issues-resolved-scroll")
                                                .max_height(160.0)
                                                .auto_shrink([false, true])
                                                .show(ui, |ui| {
                                                    for row in &issue_groups.resolved {
                                                        let _ = render_issue_card(ui, row, &self.catalog.uploads);
                                                    }
                                                });
                                        });
                                }
                                if !issue_groups.historical.is_empty() {
                                    egui::CollapsingHeader::new(format!("過去の候補の失敗履歴 ({}件)", issue_groups.historical.len()))
                                        .id_salt("issues-historical-history")
                                        .default_open(false)
                                        .show(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .id_salt("issues-historical-scroll")
                                                .max_height(160.0)
                                                .auto_shrink([false, true])
                                                .show(ui, |ui| {
                                                    for row in &issue_groups.historical {
                                                        let _ = render_issue_card(ui, row, &self.catalog.uploads);
                                                    }
                                                });
                                        });
                                }
                            }
                            if let Some(target) = picked_issue_target {
                                self.issue_target = Some(target);
                                self.issue_cause.clear();
                                self.issue_fix.clear();
                                self.issue_evidence.clear();
                            }
                            accessible_singleline_text_edit_named(ui, &mut self.issue_note, "問題の手動メモ", "手動メモを記録…", f32::INFINITY);
                            if ui
                                .add_enabled(self.ready && !self.issue_note.trim().is_empty(), egui::Button::new("問題を記録"))
                                .clicked()
                            {
                                match self.save_issue_event(json!({
                                    "event_type": "issue",
                                    "stage": "manual",
                                    "symptom": self.issue_note.trim()
                                })) {
                                    Ok(()) => {
                                        self.issue_note.clear();
                                        self.set_status_idle("問題を記録しました。再同期します。");
                                    }
                                    Err(e) => self.set_status_error(e),
                                }
                            }
                            let target = self.issue_target.clone();
                            let target_row = target.as_ref().and_then(|(id, occurrence)| {
                                self.catalog.issues.iter().find(|row| {
                                    row["state"] == "open"
                                        && row["issue_id"].as_str() == Some(id)
                                        && row["last_event_id"].as_str() == Some(occurrence)
                                })
                            });
                            let target_is_open = target_row.is_some();
                            let target_manual_resolvable = target_row.is_some_and(issue_allows_manual_resolution);
                            egui::CollapsingHeader::new("手動メモを解決")
                                .id_salt("issue-resolution-form")
                                .default_open(false)
                                .show(ui, |ui| {
                                    ui.label(if target_manual_resolvable {
                                        "選択した手動課題の対処"
                                    } else if target_is_open {
                                        "改変・取込エラーは前提解消後に「保存済みを実行」が成功すると自動解決されます（結果入力は不要です）。"
                                    } else {
                                        "手動で記録した問題を選ぶと解決を記録できます"
                                    });
                                    ui.add_enabled_ui(target_manual_resolvable, |ui| {
                                        ui.label(egui::RichText::new("原因（省略可）").small().color(theme::MUTED_FOREGROUND));
                                        accessible_singleline_text_edit_named(ui, &mut self.issue_cause, "原因（省略可）", "", f32::INFINITY);
                                        ui.label(egui::RichText::new("対処").small().color(theme::MUTED_FOREGROUND));
                                        accessible_singleline_text_edit_named(ui, &mut self.issue_fix, "対処", "", f32::INFINITY);
                                        ui.label(egui::RichText::new("確認できた結果").small().color(theme::MUTED_FOREGROUND));
                                        accessible_singleline_text_edit_named(ui, &mut self.issue_evidence, "確認できた結果", "", f32::INFINITY);
                                    });
                                    if ui
                                        .add_enabled(
                                            self.ready
                                                && target_manual_resolvable
                                                && !self.issue_fix.trim().is_empty()
                                                && !self.issue_evidence.trim().is_empty(),
                                            egui::Button::new("解決を記録"),
                                        )
                                        .on_disabled_hover_text(if target_is_open && !target_manual_resolvable {
                                            "改変・取込エラーは実際の再実行成功後に自動で解決済みになります。"
                                        } else {
                                            "手動課題を選択し、対処と確認できた結果を入力してください。"
                                        })
                                        .clicked()
                                    {
                                        if let Some((id, occurrence)) = target.as_ref() {
                                            match self.save_issue_event(json!({
                                                "event_type": "resolution",
                                                "issue_id": id,
                                                "occurrence_event_id": occurrence,
                                                "cause": if self.issue_cause.trim().is_empty() { None } else { Some(self.issue_cause.trim()) },
                                                "resolution": self.issue_fix.trim(),
                                                "evidence": self.issue_evidence.trim(),
                                                "resolution_result": "success"
                                            })) {
                                                Ok(()) => {
                                                    self.issue_target = None;
                                                    self.set_status_idle("解決を記録しました。再同期します。");
                                                }
                                                Err(e) => self.set_status_error(e),
                                            }
                                        }
                                    }
                                    if ui.add_enabled(target.is_some(), egui::Button::new("記録を中止")).clicked() {
                                        self.issue_target = None;
                                    }
                                });
                        });

                    egui::CollapsingHeader::new(format!("公開知見・依存更新情報 ({}件)", self.catalog.public_knowledge.len()))
                        .id_salt("Public knowledge feed")
                        .default_open(false)
                        .show(ui, |ui| {
                            if let Some(err) = &self.catalog.knowledge_error {
                                ui.label(
                                    egui::RichText::new(format!("▲ 公開知見の取得警告: {err}"))
                                        .small()
                                        .color(theme::WARNING_FG),
                                );
                            }
                            ui.label(
                                egui::RichText::new("一方向取得のみ（自動更新・ローカル状態の変更なし）。外部対処は未実証候補として参考表示します。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            egui::ScrollArea::vertical()
                                .id_salt("public-knowledge-scroll")
                                .max_height(200.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for entry in &self.catalog.public_knowledge {
                                        theme::card_frame(false).show(ui, |ui| {
                                            ui.set_max_width(ui.available_width());
                                            let kind = entry["kind"].as_str().unwrap_or("remedy");
                                            let title = entry["source_title"].as_str().unwrap_or("-");
                                            let symptom = entry["symptom"].as_str().unwrap_or("-");
                                            let upd = entry["updated_at"].as_str().unwrap_or("不明");
                                            let url = entry["source_url"].as_str().unwrap_or("");
                                            ui.horizontal_wrapped(|ui| {
                                                if kind == "tool_release" {
                                                    let has_upd = entry["update_available"].as_bool() == Some(true);
                                                    theme::badge(
                                                        ui,
                                                        if has_upd { theme::Tone::Warning } else { theme::Tone::Success },
                                                        if has_upd { "更新候補(手動)" } else { "導入版最新" },
                                                    );
                                                } else {
                                                    theme::badge(ui, theme::Tone::Neutral, "未実証知見");
                                                }
                                                ui.label(egui::RichText::new(symptom).small().strong());
                                            });
                                            if url.starts_with("https://") || url.starts_with("http://") {
                                                ui.hyperlink_to(format!("{title} (更新日: {upd})"), url);
                                            } else {
                                                ui.label(egui::RichText::new(format!("{title} (更新日: {upd})")).small());
                                            }
                                            if let Some(cond) = entry["apply_condition"].as_str().filter(|s| !s.is_empty()) {
                                                ui.label(egui::RichText::new(format!("条件: {cond}")).small().color(theme::MUTED_FOREGROUND));
                                            }
                                        });
                                    }
                                });
                        });
                });
            });

        egui::SidePanel::right("product-catalog")
            .default_width(330.0)
            .min_width(260.0)
            .max_width(440.0)
            .resizable(true)
            .frame(egui::Frame::side_top_panel(&ctx.style()).fill(theme::CANVAS))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("クローゼット");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.hyperlink_to("BOOTH", "https://booth.pm/library")
                            .on_hover_text("BOOTHライブラリを開く");
                    });
                });
                ui.horizontal(|ui| {
                    accessible_singleline_text_edit_named(
                        ui,
                        &mut self.search,
                        "クローゼット検索",
                        "商品名・カテゴリを検索",
                        (ui.available_width() - 56.0).max(80.0),
                    );
                    if ui.add_enabled(!self.search.is_empty(), egui::Button::new("解除")).clicked() {
                        self.search.clear();
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (idx, (key, label)) in ROLE_FILTERS[..7].iter().enumerate() {
                        let count = self.cached_flags.role_counts[idx];
                        let selected = self.product_filter == *key;
                        if ui
                            .add_enabled(
                                count > 0 || selected,
                                egui::SelectableLabel::new(selected, format!("{label} {count}")),
                            )
                            .clicked()
                        {
                            self.product_filter = *key;
                        }
                    }
                });
                let mut closet_reserve_request: Option<(String, Option<String>)> = None;
                egui::CollapsingHeader::new("その他の分類・BOOTHリンク")
                    .id_salt("closet-extra-filters")
                    .default_open(matches!(self.product_filter, "tool" | "unknown" | "excluded"))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (offset, (key, label)) in ROLE_FILTERS[7..].iter().enumerate() {
                                let count = self.cached_flags.role_counts[7 + offset];
                                let selected = self.product_filter == *key;
                                if ui
                                    .add_enabled(
                                        count > 0 || selected,
                                        egui::SelectableLabel::new(selected, format!("{label} {count}")),
                                    )
                                    .clicked()
                                {
                                    self.product_filter = *key;
                                }
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to("BOOTHライブラリ", "https://booth.pm/library");
                            ui.hyperlink_to("無料DL履歴", "https://accounts.booth.pm/library/free_downloads");
                            ui.hyperlink_to("購入済み一括取得", "https://booth.pm/ja/items/7858580")
                                .on_hover_text("Auto DL（任意）の配布ページを開く。導入・開始は本人が行います。");
                            ui.hyperlink_to("VRCatalogue", "https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data");
                        });
                        ui.add_space(theme::SPACE_1);
                        ui.label(
                            egui::RichText::new("ダウンロード予約（BOOTH商品URL / 未DLカード）")
                                .small()
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new("予約は端末内の download-queue.json に記録するだけで、自動で通信・ブラウザ起動・ダウンロードは行いません。")
                                .small()
                                .color(theme::MUTED_FOREGROUND),
                        );
                        let input_w = (ui.available_width() - 80.0).max(120.0);
                        ui.horizontal_wrapped(|ui| {
                            accessible_singleline_text_edit_named(
                                ui,
                                &mut self.download_reserve_input,
                                "ダウンロード予約するBOOTH商品URL",
                                "https://booth.pm/ja/items/...",
                                input_w,
                            );
                            let url_ready = parse_booth_item_url(&self.download_reserve_input).is_ok();
                            if ui
                                .add_enabled(
                                    !self.download_reserve_input.trim().is_empty(),
                                    egui::Button::new("ダウンロードを予約"),
                                )
                                .on_hover_text("入力したBOOTH商品URLを、既存の download-queue.json に保留として記録します。")
                                .clicked()
                            {
                                if url_ready {
                                    let url = self.download_reserve_input.trim().to_owned();
                                    closet_reserve_request = Some((url, None));
                                } else {
                                    let bad = self.download_reserve_input.trim().to_owned();
                                    self.reserve_download(&bad, None);
                                }
                            }
                        });
                        if let Some(feedback) = &self.download_reserve_feedback {
                            ui.add_space(theme::SPACE_1);
                            theme::card_frame(false).show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        if feedback.ok { "✓" } else { "▲" },
                                        feedback.message
                                    ))
                                    .small()
                                    .color(if feedback.ok { theme::SUCCESS_FG } else { theme::DANGER_FG }),
                                );
                                ui.label(
                                    egui::RichText::new(format!("次の操作: {}", feedback.next_action))
                                        .small()
                                        .color(theme::MUTED_FOREGROUND),
                                );
                            });
                        }
                        let queue_opt = self.download_queue.clone();
                        if let Some(queue) = queue_opt {
                            let unfetched_total = queue.unfetched_registered.len();
                            let unfetched_3d = queue.summary.unfetched_registered_3d;
                            let booth_urls = unfetched_registered_booth_urls(&queue);
                            ui.add_space(theme::SPACE_1);
                            ui.horizontal_wrapped(|ui| {
                                let label = if unfetched_3d > 0 && unfetched_3d != unfetched_total {
                                    format!("BLM登録済み未DL: {unfetched_total}件（3D {unfetched_3d}件）/ 予約: {}件", queue.reserved_downloads.len())
                                } else {
                                    format!("BLM登録済み未DL: {unfetched_total}件 / 予約: {}件", queue.reserved_downloads.len())
                                };
                                ui.label(egui::RichText::new(label).small().color(theme::MUTED_FOREGROUND));
                                if ui
                                    .add_enabled(
                                        !booth_urls.is_empty(),
                                        egui::Button::new(format!("未DL BOOTH URL一括コピー ({}件)", booth_urls.len())),
                                    )
                                    .on_hover_text("BOOTH Library Manager登録済みで未ダウンロード商品のBOOTH URLをクリップボードへコピーします。")
                                    .on_disabled_hover_text("BOOTH Library Manager登録済みの未ダウンロード商品はありません。")
                                    .clicked()
                                {
                                    ui.ctx().copy_text(booth_urls.join("\n"));
                                    self.set_status_idle(format!(
                                        "BLM登録済み未DL BOOTH URL {}件をクリップボードへコピーしました。",
                                        booth_urls.len()
                                    ));
                                }
                            });
                            if !queue.reserved_downloads.is_empty() {
                                ui.add_space(theme::SPACE_1);
                                ui.label(
                                    egui::RichText::new(format!("予約済みダウンロード ({})", queue.reserved_downloads.len()))
                                        .small()
                                        .strong(),
                                );
                                for item in queue.reserved_downloads.iter().take(8) {
                                    let (tone, state_label) = match item.state.as_str() {
                                        "downloaded" => (theme::Tone::Success, "ダウンロード済み"),
                                        "needs_repair" => (theme::Tone::Warning, "要再ダウンロード"),
                                        _ => (theme::Tone::Accent, "DL待ち"),
                                    };
                                    theme::card_frame(false).show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            theme::badge(ui, tone, state_label);
                                            ui.label(egui::RichText::new(&item.title).small().strong());
                                        });
                                        if !item.reason.is_empty() {
                                            ui.label(egui::RichText::new(&item.reason).small().color(theme::MUTED_FOREGROUND));
                                        }
                                        if !item.next_action.is_empty() {
                                            ui.label(egui::RichText::new(format!("次の操作: {}", item.next_action)).small().color(theme::MUTED_FOREGROUND));
                                        }
                                        if is_safe_booth_item_url(&item.booth_url) {
                                            ui.hyperlink_to("BOOTHで確認（手動）", &item.booth_url);
                                        }
                                    });
                                }
                            }
                            if !queue.unfetched_registered.is_empty() {
                                ui.add_space(theme::SPACE_1);
                                ui.label(
                                    egui::RichText::new("未ダウンロードの登録商品（予約して進捗を管理）")
                                        .small()
                                        .strong(),
                                );
                                for item in queue.unfetched_registered.iter().take(8) {
                                    let url = item.booth_url.trim();
                                    if !is_safe_booth_item_url(url)
                                        || !url
                                            .strip_prefix("https://booth.pm/")
                                            .is_some_and(|rest| rest.starts_with("ja/items/") || rest.starts_with("en/items/"))
                                    {
                                        continue;
                                    }
                                    let reason_ja = if item.reason == "no_unitypackage" {
                                        "フォルダはありますが .unitypackage がありません（要再ダウンロード）"
                                    } else {
                                        "BOOTH保存先にまだダウンロードされていません（DL待ち）"
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        let title = if item.name.trim().is_empty() { item.product_id.as_str() } else { item.name.as_str() };
                                        ui.label(egui::RichText::new(title).small());
                                        ui.label(egui::RichText::new(reason_ja).small().color(theme::MUTED_FOREGROUND));
                                        if item.reason != "no_unitypackage" {
                                            if ui.small_button("DLを予約").clicked() {
                                                closet_reserve_request = Some((url.to_owned(), Some(title.to_owned())));
                                            }
                                        } else if ui.small_button("再DLを予約").clicked() {
                                            closet_reserve_request = Some((url.to_owned(), Some(title.to_owned())));
                                        }
                                    });
                                }
                            }
                        }
                    });
                if let Some((url, title)) = closet_reserve_request {
                    self.reserve_download(&url, title.as_deref());
                }
                if let Some(error) = &self.catalog.dictionary_error {
                    ui.label(egui::RichText::new("▲ 公開辞書未取得のためBOOTHカテゴリで分類").small().color(theme::WARNING_FG))
                        .on_hover_text(error);
                }
                let selected_avatar_id = self
                    .avatar
                    .as_ref()
                    .and_then(|key| self.catalog.products.iter().find(|p| &p.product_key == key))
                    .and_then(|p| p.product_id.clone());
                if let Some(error) = &self.catalog.compatibility_error {
                    ui.label(egui::RichText::new("▲ 公開対応表未取得：個別に確認してください").small().color(theme::WARNING_FG))
                        .on_hover_text(error);
                }
                let selected_avatar_key = self.avatar.clone();
                let relation_counts = avatar_relation_counts(
                    &self.catalog.products,
                    &self.catalog.combinations,
                    selected_avatar_key.as_deref(),
                    selected_avatar_id.as_deref(),
                );
                let total_selectable = relation_counts.iter().sum::<usize>();
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("対応:").small().color(theme::MUTED_FOREGROUND));
                    let filter_options = [
                        (
                            CompatibilityFilter::Compatible,
                            format!("{} {}", CompatibilityFilter::Compatible.label(), relation_counts[0] + relation_counts[1]),
                        ),
                        (
                            CompatibilityFilter::Normal,
                            format!("{} {}", CompatibilityFilter::Normal.label(), relation_counts[0]),
                        ),
                        (
                            CompatibilityFilter::Conversion,
                            format!("{} {}", CompatibilityFilter::Conversion.label(), relation_counts[1]),
                        ),
                        (
                            CompatibilityFilter::Unconfirmed,
                            format!("{} {}", CompatibilityFilter::Unconfirmed.label(), relation_counts[2]),
                        ),
                        (
                            CompatibilityFilter::All,
                            format!("{} {total_selectable}", CompatibilityFilter::All.label()),
                        ),
                    ];
                    for (option, label) in filter_options {
                        if ui
                            .selectable_label(self.compat_filter == option, label)
                            .clicked()
                        {
                            self.compat_filter = option;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("並び替え:").small().color(theme::MUTED_FOREGROUND));
                    egui::ComboBox::from_id_salt("closet-sort-order")
                        .selected_text(self.sort_order.label())
                        .show_ui(ui, |ui| {
                            for order in SortOrder::ALL {
                                ui.selectable_value(&mut self.sort_order, order, order.label());
                            }
                        });
                });
                ui.separator();

                self.ensure_filtered_rows(selected_avatar_id.as_deref());
                if self.filtered_rows.is_empty() {
                    let cause = empty_closet_cause(
                        &self.catalog.products,
                        self.child.is_some() || self.retry_at.is_some(),
                        self.paths.iter().any(|p| p.is_empty()),
                        self.ready,
                        &self.search,
                        self.avatar.is_some(),
                        self.compat_filter,
                        self.product_filter,
                    );
                    if let Some((message, action)) = cause {
                        ui.label(message);
                        if let Some(action_label) = action {
                            if ui.small_button(action_label).clicked() {
                                self.clear_closet_empty_cause(action_label);
                            }
                        }
                    }
                }
                let row_indices = self.filtered_rows.clone();
                let mut products_changed = false;
                let mut select_avatar: Option<String> = None;
                let mut toggle_item: Option<String> = None;
                let mut product_reserve_request: Option<(String, Option<String>)> = None;
                egui::ScrollArea::vertical()
                    .id_salt("product-catalog-scroll")
                    .show_rows(ui, 114.0, row_indices.len(), |ui, range| {
                        for index in range {
                            let p = &self.catalog.products[row_indices[index]];
                            let is_av = self.avatar.as_ref() == Some(&p.product_key);
                            let is_item = self.items.contains(&p.product_key);
                            theme::card_frame(is_av || is_item).show(ui, |ui| {
                                ui.set_min_height(96.0);
                                ui.horizontal_top(|ui| {
                                    if let Some(uri) = p.image_uri.as_deref().filter(|u| is_safe_booth_image_url(u)) {
                                        ui.add(egui::Image::new(uri.to_owned()).fit_to_exact_size(egui::vec2(82.0, 82.0)));
                                    } else {
                                        let (rect, _) = ui.allocate_exact_size(egui::vec2(82.0, 82.0), egui::Sense::hover());
                                        ui.painter().rect_filled(
                                            rect,
                                            egui::CornerRadius::same(theme::RADIUS),
                                            theme::SURFACE_ALT,
                                        );
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "No Image",
                                            egui::FontId::proportional(11.0),
                                            theme::MUTED_FOREGROUND,
                                        );
                                    }
                                    ui.vertical(|ui| {
                                        ui.add(egui::Label::new(egui::RichText::new(&p.name).strong()).truncate())
                                            .on_hover_text(&p.name);
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(p.subtitle())
                                                    .small()
                                                    .color(theme::MUTED_FOREGROUND),
                                            )
                                            .truncate(),
                                        );
                                        ui.horizontal_wrapped(|ui| {
                                            let status_tone = if is_av || is_item {
                                                theme::Tone::Success
                                            } else if p.can_select_avatar || p.can_add_item {
                                                theme::Tone::Neutral
                                            } else {
                                                theme::Tone::Warning
                                            };
                                            theme::badge(
                                                ui,
                                                status_tone,
                                                if is_av { "選択中アバター" } else if is_item { "コーデに追加済" } else { &p.selection_status },
                                            );
                                            if let Some(av_key) = selected_avatar_key.as_deref() {
                                                if p.product_key != av_key && p.can_item() {
                                                    let relation = avatar_relation_for_product(
                                                        p,
                                                        Some(av_key),
                                                        selected_avatar_id.as_deref(),
                                                        &self.catalog.combinations,
                                                    );
                                                    let tone = match relation {
                                                        AvatarRelation::Normal => theme::Tone::Success,
                                                        AvatarRelation::Conversion => theme::Tone::Accent,
                                                        AvatarRelation::Unconfirmed => theme::Tone::Warning,
                                                    };
                                                    theme::badge(ui, tone, relation.label());
                                                }
                                            }
                                        });
                                        if let Some(reason) = p.selection_block_reason.as_deref() {
                                            ui.label(egui::RichText::new(reason).small().color(theme::MUTED_FOREGROUND));
                                        }
                                        ui.add_space(2.0);
                                        let actions = closet_card_actions(p, is_av, is_item);
                                        let downloadable_item = !p.can_add_item
                                            && matches!(p.role(), "clothing" | "hair" | "accessory" | "item")
                                            && p.product_id.as_deref().is_some_and(|id| {
                                                !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
                                            });
                                        if actions.avatar_button.is_some() || actions.item_button.is_some() || downloadable_item {
                                            ui.horizontal_wrapped(|ui| {
                                                if let Some((label, enabled)) = actions.avatar_button {
                                                    if ui.add_enabled(
                                                        enabled,
                                                        egui::Button::new(label).selected(is_av),
                                                    )
                                                    .on_hover_text("このアバターをStep 1に選ぶ")
                                                    .on_disabled_hover_text("現在Step 1のアバターとして選択中です")
                                                    .clicked()
                                                    {
                                                        select_avatar = Some(p.product_key.clone());
                                                    }
                                                }
                                                if let Some((label, enabled)) = actions.item_button {
                                                    if ui.add_enabled(
                                                        enabled,
                                                        egui::Button::new(label).selected(is_item),
                                                    )
                                                    .on_hover_text("今回のコーデに衣装を追加・解除します")
                                                    .on_disabled_hover_text(
                                                        p.selection_block_reason.as_deref().unwrap_or("衣装・小物として変更できません"),
                                                    )
                                                    .clicked()
                                                    {
                                                        toggle_item = Some(p.product_key.clone());
                                                    }
                                                }
                                                if downloadable_item {
                                                    if let Some(pid) = p.product_id.as_deref() {
                                                        let url = format!("https://booth.pm/ja/items/{pid}");
                                                        if ui.small_button("DLを予約")
                                                            .on_hover_text("未ダウンロードの衣装を download-queue.json に予約します（通信・ダウンロードは自動で行いません）。")
                                                            .clicked()
                                                        {
                                                            product_reserve_request = Some((url, Some(p.name.clone())));
                                                        }
                                                    }
                                                }
                                            });
                                        }
                                    });
                                });
                            });
                            ui.add_space(theme::SPACE_1);
                        }
                    });
                if let Some(av_key) = select_avatar {
                    if let Some(p) = self.catalog.products.iter().find(|p| p.product_key == av_key).cloned() {
                        if self.avatar.as_ref() != Some(&p.product_key) {
                            products_changed = true;
                            self.update_target = None;
                            if let Some(old) = &self.avatar {
                                self.selections.remove(old);
                            }
                            self.selections.remove(&p.product_key);
                            self.compatible = false;
                            self.compat_filter = CompatibilityFilter::Compatible;
                            if let Some(default_pf) = p
                                .default_avatar_prefab
                                .as_ref()
                                .or(p.previous_avatar.as_ref())
                                .or(p.single_prefab.as_ref())
                            {
                                self.selections.insert(p.product_key.clone(), SelectedPrefab::from(default_pf));
                            }
                        }
                        self.avatar = Some(p.product_key.clone());
                        self.items.retain(|k| k != &p.product_key);
                        self.apply_routes_to_current_items();
                    }
                }
                if let Some(item_key) = toggle_item {
                    if let Some(p) = self.catalog.products.iter().find(|p| p.product_key == item_key).cloned() {
                        products_changed = true;
                        self.compatible = false;
                        if self.items.contains(&p.product_key) {
                            self.items.retain(|k| k != &p.product_key);
                            self.selections.remove(&p.product_key);
                            self.item_fits.remove(&p.product_key);
                            self.item_routes.remove(&p.product_key);
                            self.item_removals.remove(&p.product_key);
                            self.item_attach_targets.remove(&p.product_key);
                        } else {
                            self.items.push(p.product_key.clone());
                            if let Some(default_pf) = p
                                .default_item_prefab
                                .as_ref()
                                .or(p.previous_item.as_ref())
                                .or(p.single_prefab.as_ref())
                            {
                                self.selections.insert(p.product_key.clone(), SelectedPrefab::from(default_pf));
                            }
                            self.apply_route_for_item(&p.product_key);
                        }
                    }
                }
                if products_changed {
                    self.reuse_known_combination();
                }
                if let Some((url, title)) = product_reserve_request {
                    self.reserve_download(&url, title.as_deref());
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).fill(theme::CANVAS))
            .show(ctx, |ui| {
            let busy = self.child.is_some() || self.retry_at.is_some();
            let idle = self.ready && !busy;
            let has_catalog = !self.catalog.products.is_empty();
            let active_proposals: Vec<Value> = self
                .catalog
                .proposals
                .iter()
                .filter(|row| row["decision"].as_str() == Some("proposed"))
                .cloned()
                .collect();

            // Fixed 3-tab navigation bar (never changes count or position)
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut self.center_tab,
                    CenterTab::Gallery,
                    format!("4アングル試着 ({})", self.cached_flags.tryon_rendered_count),
                );
                ui.selectable_value(
                    &mut self.center_tab,
                    CenterTab::Proposals,
                    format!("おすすめコーデ ({})", active_proposals.len()),
                );
                let missing_prefab_cnt = self.avatar.as_ref().map(|k| usize::from(!self.selections.contains_key(k))).unwrap_or(0)
                    + self.items.iter().filter(|k| !self.selections.contains_key(*k)).count();
                let prefab_tab_lbl = if missing_prefab_cnt > 0 {
                    format!("Prefab調整 ({missing_prefab_cnt})")
                } else {
                    "Prefab調整".to_owned()
                };
                ui.selectable_value(&mut self.center_tab, CenterTab::Prefabs, prefab_tab_lbl);
            });
            ui.separator();

            egui::ScrollArea::vertical().id_salt("central-main-scroll").show(ui, |ui| {
                match self.center_tab {
                    CenterTab::Gallery => {
                        let mut cancel_requested = None;
                        let mut archive_stopped_requested = false;
                        let mut dismiss_requested = None;
                        let mut approve_visual_requested: Option<String> = None;
                        let mut save_combo_rule_requested: Option<String> = None;
                        let mut adopt_default_expression_requested: Option<(String, String)> = None;
                        let mut rerun_selection_requested: Option<String> = None;
                        let mut resume_unity_requested: Option<String> = None;
                        let mut propose_edit_requested: Option<(String, String)> = None;
                        let mut load_request_row: Option<(Value, Option<String>)> = None;
                        let mut next_outfit_request: Option<Value> = None;
                        let mut open_review_requested = false;
                        let mut reconcile_requested = false;
                        let mut review_selection_toggle: Option<String> = None;
                        let mut review_watch_recheck_requested = false;
                        let mut review_watch_retry_requested = false;
                        let mut comparison_zoom_requested: Option<String> = None;
                        let mut comparison_zoom_close_requested = false;
                        let mut comparison_duplicate_requested: Option<String> = None;
                        let mut comparison_adopt_requested: Option<String> = None;
                        let llm_ready = local_llm_configured();

                        // Item 188: persistent Unity (CAU) launch watch with elapsed time and safe recovery.
                        if let Some(watch) = self.review_watch.clone() {
                            let elapsed = Instant::now().saturating_duration_since(watch.started_at);
                            let (state_label, tone) = match watch.state {
                                ReviewWatchState::Launching => ("起動待ち / Package Resolver確認中", theme::Tone::Accent),
                                ReviewWatchState::PackageResolverStalled => ("Package Resolver停止の疑い", theme::Tone::Warning),
                                ReviewWatchState::Timeout => ("起動タイムアウト", theme::Tone::Danger),
                                ReviewWatchState::Ready => ("CAU設定読み込み完了", theme::Tone::Success),
                                ReviewWatchState::Exited => ("Unity起動未確認", theme::Tone::Warning),
                            };
                            theme::card_frame(false).show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    theme::badge(ui, tone, state_label);
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Unity (CAU) 起動状況 · 経過 {}",
                                            format_duration_jp(elapsed)
                                        ))
                                        .strong(),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(watch.detail.as_str())
                                        .small()
                                        .color(if matches!(watch.state, ReviewWatchState::PackageResolverStalled | ReviewWatchState::Timeout | ReviewWatchState::Exited) {
                                            theme::WARNING_FG
                                        } else {
                                            theme::MUTED_FOREGROUND
                                        }),
                                );
                                ui.label(
                                    egui::RichText::new("KaihenFactoryはUnity Editorのプロセスを強制終了しません。再試行は既存の安全確認を通して起動のみ行います。")
                                        .small()
                                        .color(theme::MUTED_FOREGROUND),
                                );
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("状態を再確認").clicked() {
                                        review_watch_recheck_requested = true;
                                    }
                                    if ui.add_enabled(idle && !watch.selection_ids.is_empty(), egui::Button::new("安全に再試行"))
                                        .on_hover_text("Unityを強制終了せず、既存のガードで開ける状態か再確認してからUnity (CAU)をもう一度起動します。")
                                        .on_disabled_hover_text("処理の完了後、または対象が選択されている場合に再試行できます。")
                                        .clicked()
                                    {
                                        review_watch_retry_requested = true;
                                    }
                                });
                            });
                            ui.add_space(theme::SPACE_1);
                        }

                        // Warm milestone banner is shown only once fitting/upload progress exists.
                        let has_tryon_progress = self.cached_flags.upload_counts[2] > 0
                            || self.cached_flags.upload_counts[3] > 0
                            || self.cached_flags.tryon_rendered_count > 0;
                        if has_tryon_progress {
                            theme::card_frame(self.cached_flags.upload_counts[2] > 0).show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if self.cached_flags.upload_counts[3] > 0 {
                                        theme::badge(ui, theme::Tone::Success, "✓ VRChat反映済みあり");
                                        ui.label("4アングル試着・アップロード準備 (CAU)・履歴を確認できます。");
                                    } else if self.cached_flags.upload_counts[2] > 0 {
                                        theme::badge(ui, theme::Tone::Success, "✓ 試着 & アップロード準備完了");
                                        ui.label("4アングル試着の確認とアップロード準備 (CAU) が完了しています。「Unity (CAU) を開く」からUnityでログインし、Uploadを押すだけでVRChatへ送信できます。");
                                    } else if self.cached_flags.tryon_rendered_count > 0 {
                                        theme::badge(ui, theme::Tone::Accent, "4アングル試着あり");
                                        ui.label("下の4アングル試着を確認し、問題なければ「外観OK（CAU準備完了へ）」を押すとアップロード準備へ進みます。");
                                    }
                                    if self.cached_flags.upload_counts[2] > 0 {
                                        if ui
                                            .add_enabled(self.ready && idle, egui::Button::new("Unity (CAU) を開く"))
                                            .on_hover_text("アップロード準備完了のアバターを確認・アップロードするため、Unity Editor を開きます。")
                                            .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                            .clicked()
                                        {
                                            open_review_requested = true;
                                        }
                                    }
                                    if ui
                                        .add_enabled(self.ready && idle, egui::Button::new("送信結果を再照合"))
                                        .on_hover_text("VRChat の送信結果と CAU の完了記録を、保存済みコーデへ再送なしで照合し直します。")
                                        .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                        .clicked()
                                    {
                                        reconcile_requested = true;
                                    }
                                });
                                if self.cached_flags.upload_counts[2] > 0 {
                                    ui.label(
                                        egui::RichText::new("VRChat SDKへ未ログインの場合: Unityで「VRChat SDK」→「Show Control Panel」を開き、「Authentication」でログインしてからSDK AutoFix/Builderを確認し、CAUのStart Uploadへ進んでください。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                }
                            });
                        }
                        // Item 204: one SetupChecklist owns all initial-state guidance and at
                        // most one primary CTA (empty config / BOOTH empty / already prepared).
                        let checklist = SetupChecklist::evaluate(
                            &self.paths,
                            &self.setup_diag,
                            self.catalog.products.len(),
                            self.cached_flags.tryon_rendered_count,
                            self.ready,
                            self.config_error,
                        );
                        if checklist.show_guide_block() {
                            ui.add_space(theme::SPACE_2);
                            let mut pick_booth_candidate: Option<PathBuf> = None;
                            let mut open_hub = false;
                            let mut install_vrc_get = false;
                            let mut run_check_setup = false;
                            let mut open_env_drawer = false;
                            let primary_action = checklist.primary_action(&self.paths);
                            let first_booth_candidate = self.setup_diag.booth_candidates.first().cloned();
                            theme::card_frame(false).show(ui, |ui| {
                                ui.label(egui::RichText::new("はじめの準備").strong());
                                ui.horizontal_wrapped(|ui| {
                                    let paths_tone = if checklist.paths_ready { theme::Tone::Success } else { theme::Tone::Warning };
                                    let paths_label = if checklist.config_error {
                                        "① 設定ファイル: 要確認"
                                    } else if checklist.paths_ready {
                                        "✓ ① 保存先設定済み"
                                    } else if self.paths[0].trim().is_empty() {
                                        "① BOOTH保存先: 未設定"
                                    } else {
                                        "① 作業フォルダ: 未設定"
                                    };
                                    theme::badge(ui, paths_tone, paths_label);
                                    let (unity_tone, unity_label) = if !checklist.unity_editor_found {
                                        (theme::Tone::Warning, "② Unity 2022.3.22f1: 未導入")
                                    } else if !checklist.unity_license_active {
                                        (theme::Tone::Warning, "② Unityライセンス: 未認証（Unity Hubで認証）")
                                    } else {
                                        (theme::Tone::Success, "✓ ② Unity 2022.3.22f1・ライセンス確認済")
                                    };
                                    theme::badge(ui, unity_tone, unity_label);
                                    theme::badge(
                                        ui,
                                        if checklist.vrc_get_available { theme::Tone::Success } else { theme::Tone::Warning },
                                        if checklist.vrc_get_available { "✓ ③ vrc-get" } else { "③ vrc-get: 未導入" },
                                    );
                                    let mf_tone = if checklist.mochifitter_installed {
                                        theme::Tone::Success
                                    } else if checklist.mochifitter_downloaded {
                                        theme::Tone::Accent
                                    } else {
                                        theme::Tone::Neutral
                                    };
                                    theme::badge(ui, mf_tone, checklist.mochifitter_label());
                                });
                                // Item 175: downloaded (BLM) and installed (Unity project) are distinct.
                                if !checklist.mochifitter_installed && checklist.mochifitter_downloaded {
                                    ui.label(
                                        egui::RichText::new("MochiFitterはBLM内にダウンロード済みです（Unityプロジェクトへは未導入）。「足りない準備を自動修復」またはUnityへのインポートで導入し、変換時は「もちふぃった～プロファイル」から変換元・変換先プロファイルを適用します。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                } else if !checklist.mochifitter_installed {
                                    ui.label(
                                        egui::RichText::new("MochiFitter本体は変換衣装を使う場合に必要です。公式BOOTH Library Managerでダウンロードし、導入後に「もちふぃった～プロファイル」から変換元・変換先プロファイルを適用します。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                } else {
                                    ui.label(
                                        egui::RichText::new("変換時は「もちふぃった～プロファイル」から変換元・変換先プロファイルを適用します。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                }
                                if checklist.needs_purchase_storage_guidance() {
                                    ui.label(
                                        egui::RichText::new("BOOTH Library Managerで商品を追加・ダウンロードし、BOOTH保存先へ保存すると自動で読み込みます。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                }
                                let next_step = if checklist.initial_setup_incomplete() {
                                    "未完了の項目を下のボタンから準備してください。詳しい設定は「環境・詳細」にまとまっています。"
                                } else if checklist.products_empty {
                                    "BOOTH Library Managerで商品を追加すると、ここから最初の試着へ進めます。"
                                } else if checklist.tryon_empty {
                                    "右のクローゼットからアバターと対応衣装を選び、下の「4アングル試着を作成」を押すと試着画像が表示されます。"
                                } else {
                                    ""
                                };
                                if !next_step.is_empty() {
                                    ui.label(
                                        egui::RichText::new(next_step)
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                }
                                ui.add_space(theme::SPACE_1);
                                ui.horizontal_wrapped(|ui| {
                                    // At most one primary CTA for this block in every state.
                                    match primary_action {
                                        SetupPrimaryAction::ChooseBoothPath => {
                                            if ui
                                                .add_enabled(!busy, theme::primary_button("BOOTH保存先を選ぶ…"))
                                                .clicked()
                                            {
                                                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                                    pick_booth_candidate = Some(p);
                                                }
                                            }
                                        }
                                        SetupPrimaryAction::OpenEnvDrawer => {
                                            if ui
                                                .add_enabled(!busy, theme::primary_button("環境・詳細を開く"))
                                                .clicked()
                                            {
                                                open_env_drawer = true;
                                            }
                                        }
                                        SetupPrimaryAction::OpenUnityHub => {
                                            let label = if self.setup_diag.unity_hub_found || checklist.unity_editor_found {
                                                "Unity Hubを開く"
                                            } else {
                                                "Unity Hub をダウンロード"
                                            };
                                            if ui
                                                .add_enabled(!busy, theme::primary_button(label))
                                                .clicked()
                                            {
                                                if self.setup_diag.unity_hub_found {
                                                    open_hub = true;
                                                } else {
                                                    ui.ctx().open_url(egui::OpenUrl::new_tab("https://unity.com/download"));
                                                }
                                            }
                                        }
                                        SetupPrimaryAction::InstallVrcGet => {
                                            if ui
                                                .add_enabled(!busy && !self.config_error, theme::primary_button("vrc-get を自動導入"))
                                                .clicked()
                                            {
                                                install_vrc_get = true;
                                            }
                                        }
                                        SetupPrimaryAction::None => {}
                                    }
                                    if !checklist.paths_ready
                                        && self.paths[0].trim().is_empty()
                                        && first_booth_candidate.is_some()
                                        && primary_action == SetupPrimaryAction::ChooseBoothPath
                                    {
                                        let cand = first_booth_candidate.clone().unwrap();
                                        let disp = cand.to_string_lossy().into_owned();
                                        if ui
                                            .add_enabled(!busy, egui::Button::new(format!("検出候補を使う: {disp}")))
                                            .clicked()
                                        {
                                            pick_booth_candidate = Some(cand);
                                        }
                                    }
                                    if primary_action != SetupPrimaryAction::OpenEnvDrawer
                                        && ui.small_button("環境・詳細").clicked()
                                    {
                                        open_env_drawer = true;
                                    }
                                    if ui
                                        .add_enabled(!busy && !self.config_error, egui::Button::new("再診断"))
                                        .clicked()
                                    {
                                        run_check_setup = true;
                                    }
                                });
                            });
                            if let Some(path) = pick_booth_candidate {
                                self.apply_configured_path(0, path);
                            }
                            if open_env_drawer {
                                self.show_env_drawer = true;
                            }
                            if open_hub {
                                if let Err(e) = kaihen_runtime::setup::open_unity_hub() {
                                    self.set_status_error(e);
                                }
                            }
                            if install_vrc_get {
                                match self.start_task("install-vrc-get", &[]) {
                                    Ok(()) => self.set_status_running("(1/2) VPM管理ツール (vrc-get) を自動導入中..."),
                                    Err(e) => self.set_status_error(e),
                                }
                            }
                            if run_check_setup {
                                match self.start_task("check-setup", &[]) {
                                    Ok(()) => self.set_status_running("環境診断を実行中..."),
                                    Err(e) => self.set_status_error(e),
                                }
                            }
                        }
                        ui.add_space(theme::SPACE_2);

                        let tray_actions = self.render_tryon_tray_panel(ui, idle, has_catalog);
                        self.apply_tray_actions(tray_actions);

                        let gallery = partition_gallery_uploads(
                            &self.catalog.uploads,
                            self.preview_loader.variant_previews_root.as_deref(),
                        );
                        let action_required_rows = gallery.action_required;
                        let rendered_rows = gallery.rendered;
                        let other_rows = gallery.other;

                        if !action_required_rows.is_empty() {
                            egui::CollapsingHeader::new(format!("▲ 要対応（{}件）", action_required_rows.len()))
                                .id_salt("gallery-action-required")
                                .default_open(rendered_rows.is_empty())
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new("4アングル試着に進めない未確認・停止中の予約があります。「このコーデで再編集」・再実行・取消で解消できます。")
                                            .small()
                                            .color(theme::WARNING_FG),
                                    );
                                    let stopped_archive_count =
                                        count_archivable_stopped_uploads(&self.catalog.uploads);
                                    if stopped_archive_count > 0
                                        && ui
                                            .add_enabled(
                                                idle,
                                                egui::Button::new(format!(
                                                    "停止中の古い予約をまとめて履歴へ移動 ({stopped_archive_count}件)"
                                                )),
                                            )
                                            .on_hover_text("古い候補の停止予約を取り消して履歴へ移します。失敗の記録と理由は残ります。")
                                            .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                            .clicked()
                                    {
                                        archive_stopped_requested = true;
                                    }
                                    ui.add_space(theme::SPACE_1);
                                    for row in &action_required_rows {
                                        let st = row["state"].as_str().unwrap_or("");
                                        theme::card_frame(false).show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(egui::RichText::new(upload_card_display_name(row, "要対応の予約")).strong());
                                                theme::badge(
                                                    ui,
                                                    upload_state_tone(Some(st)),
                                                    row["display_status_label"]
                                                        .as_str()
                                                        .or_else(|| row["progress_label"].as_str())
                                                        .unwrap_or("状態不明"),
                                                );
                                                ui.label(
                                                    egui::RichText::new(row["platform"].as_str().unwrap_or("windows").to_uppercase())
                                                        .small()
                                                        .color(theme::MUTED_FOREGROUND),
                                                );
                                                if let Some((label, tone)) = upload_confirmation_summary(row) {
                                                    theme::badge(ui, tone, &label);
                                                }
                                            });
                                            if let Some(text) = format_upload_guidance(row, true) {
                                                ui.label(
                                                    egui::RichText::new(text)
                                                        .small()
                                                        .color(if st == "stopped" { theme::DANGER_FG } else { theme::WARNING_FG }),
                                                );
                                            }
                                            render_upload_validation_warnings(ui, row);
                                            let can_dismiss = row["can_dismiss"].as_bool().unwrap_or(false);
                                            let can_cancel = row["can_cancel"].as_bool().unwrap_or(false);
                                            let sel_id = row["selection_id"].as_str();
                                            let found_req = sel_id.and_then(|id| {
                                                self.catalog.requests.iter().find(|r| r["selection_id"].as_str() == Some(id))
                                            });
                                            ui.add_space(theme::SPACE_1);
                                            ui.horizontal_wrapped(|ui| {
                                                if found_req.is_some() {
                                                    if ui.add_enabled(has_catalog, egui::Button::new("このコーデで再編集"))
                                                        .on_hover_text("この予約を左の「コーデ構成」へ読み込みます。保存すると元の未完了予約を置き換えます。")
                                                        .clicked()
                                                    {
                                                        if let Some(req) = found_req {
                                                            load_request_row = Some((req.clone(), Some(st.to_owned())));
                                                        }
                                                    }
                                                }
                                                if st == "stopped" {
                                                    if ui.add_enabled(idle && sel_id.is_some(), egui::Button::new("この予約だけ再実行"))
                                                        .on_hover_text("他の予約を巻き込まず、この選択だけを再実行します。")
                                                        .clicked()
                                                    {
                                                        if let Some(id) = sel_id {
                                                            rerun_selection_requested = Some(id.to_owned());
                                                        }
                                                    }
                                                    let can_resume_unity = row["can_resume_unity"].as_bool() == Some(true);
                                                    if can_resume_unity {
                                                        if ui.add_enabled(
                                                            idle && has_catalog && sel_id.is_some() && found_req.is_some(),
                                                            egui::Button::new("Unity Batchmodeのみ再開"),
                                                        )
                                                            .on_hover_text("インポート済み資産を再利用し、BOOTH資産の取り込みとDuckDB再取込をせずにUnity Batchmodeから再開します。")
                                                            .on_disabled_hover_text("保存済みコーデの読込と他の処理の完了後に実行できます。")
                                                            .clicked()
                                                        {
                                                            if let Some(id) = sel_id {
                                                                resume_unity_requested = Some(id.to_owned());
                                                            }
                                                        }
                                                    } else {
                                                        ui.add_enabled(false, egui::Button::new("Unity Batchmodeのみ再開"))
                                                            .on_disabled_hover_text("この予約はインポート完了前の停止、または生成結果があるため使えません。「この予約だけ再実行」または「このコーデで再編集」で取り込みからやり直してください。");
                                                    }
                                                }
                                                if can_cancel {
                                                    if ui.add_enabled(idle, egui::Button::new("予約を取り消す")).clicked() {
                                                        if let Some(id) = sel_id {
                                                            cancel_requested = Some(id.to_owned());
                                                        }
                                                    }
                                                }
                                                if can_dismiss {
                                                    if ui.add_enabled(idle, egui::Button::new("Upload対象から外す")).clicked() {
                                                        if let Some(id) = sel_id {
                                                            dismiss_requested = Some(id.to_owned());
                                                        }
                                                    }
                                                }
                                                if let Some(id) = sel_id {
                                                    if ui.button("IDコピー")
                                                        .on_hover_text("この予約の管理ID (selection_id) をクリップボードへコピーします。")
                                                        .clicked()
                                                    {
                                                        ctx.copy_text(id.to_owned());
                                                        self.status = "管理IDをコピーしました。".into();
self.status_phase = StatusPhase::Idle;
self.status_detail.clear();
                                                    }
                                                }
                                            });
                                        });
                                        ui.add_space(theme::SPACE_1);
                                    }
                                });
                            ui.add_space(theme::SPACE_2);
                        }

                        if rendered_rows.is_empty() {
                            if !checklist.show_guide_block() {
                                ui.label(
                                    egui::RichText::new("まだ4アングル試着がありません。")
                                        .color(theme::MUTED_FOREGROUND),
                                );
                            }
                        } else {
                            let img_size = ((ui.available_width() - 56.0) / 4.0).clamp(112.0, 176.0);
                            for row in &rendered_rows {
                                theme::card_frame(row["state"].as_str() == Some("cau_registered")).show(ui, |ui| {
                                    let card_title = upload_card_display_name(row, "試着アバター");
                                    ui.add(egui::Label::new(egui::RichText::new(&card_title).strong()).truncate())
                                        .on_hover_text(&card_title);
                                    ui.horizontal_wrapped(|ui| {
                                        theme::badge(
                                            ui,
                                            upload_state_tone(row["state"].as_str()),
                                            row["display_status_label"]
                                                .as_str()
                                                .or_else(|| row["progress_label"].as_str())
                                                .unwrap_or("状態不明"),
                                        );
                                        if let Some(qa) = row["visual_qa_status"].as_str().filter(|s| !s.is_empty()) {
                                            let (qa_tone, qa_lbl) = match qa {
                                                "passed" => (theme::Tone::Success, "✓ 視覚QA合格"),
                                                "review_required" => (
                                                    if row["visual_approved"].as_bool() == Some(true) { theme::Tone::Success } else { theme::Tone::Warning },
                                                    if row["visual_approved"].as_bool() == Some(true) { "✓ 視覚承認済" } else { "▲ 視覚QA要注意" },
                                                ),
                                                "failed" => (theme::Tone::Danger, "! 視覚QA停止"),
                                                _ => (theme::Tone::Neutral, "試着済み"),
                                            };
                                            theme::badge(ui, qa_tone, qa_lbl);
                                        }
                                        ui.label(
                                            egui::RichText::new(row["platform"].as_str().unwrap_or("windows").to_uppercase())
                                                .small()
                                                .color(theme::MUTED_FOREGROUND),
                                        );
                                        if let Some((label, tone)) = upload_confirmation_summary(row) {
                                            theme::badge(ui, tone, &label);
                                        }
                                    });

                                    if let Some(sel_id) = row["selection_id"].as_str() {
                                        let row_vis = ui.is_rect_visible(egui::Rect::from_min_size(
                                            ui.next_widget_position(),
                                            egui::vec2(ui.available_width(), img_size + 24.0),
                                        ));
                                        ui.add_space(theme::SPACE_1);
                                        ui.horizontal_wrapped(|ui| {
                                            for (angle, lbl) in [
                                                ("front", "正面"),
                                                ("diagonal", "斜め"),
                                                ("back", "背面"),
                                                ("feet", "足元"),
                                            ] {
                                                ui.vertical(|ui| {
                                                    match self.preview_loader.get_or_request_variant_angle(sel_id, angle, row_vis) {
                                                        PreviewLookup::Ready(tex) => {
                                                            ui.add(egui::Image::new((tex, egui::vec2(img_size, img_size))));
                                                        }
                                                        state => {
                                                            let (rect, _) = ui.allocate_exact_size(egui::vec2(img_size, img_size), egui::Sense::hover());
                                                            ui.painter().rect_filled(rect, egui::CornerRadius::same(theme::RADIUS), theme::SURFACE_ALT);
                                                            let placeholder = match state {
                                                                PreviewLookup::Loading | PreviewLookup::NotRequested => "読込中…",
                                                                _ => "画像なし",
                                                            };
                                                            ui.painter().text(
                                                                rect.center(),
                                                                egui::Align2::CENTER_CENTER,
                                                                placeholder,
                                                                egui::FontId::proportional(11.0),
                                                                theme::MUTED_FOREGROUND,
                                                            );
                                                        }
                                                    }
                                                    ui.label(egui::RichText::new(lbl).small().color(theme::MUTED_FOREGROUND));
                                                });
                                            }
                                        });
                                        // Item 212: face close-up and real Face Emo expression presets.
                                        let expression_view = parse_expression_gallery(row);
                                        let default_preset_id = self
                                            .catalog
                                            .requests
                                            .iter()
                                            .find(|r| r["selection_id"].as_str() == Some(sel_id))
                                            .and_then(request_default_expression_preset_id);
                                        if let Some(request) = render_gallery_expression_row(
                                            ui,
                                            &mut self.preview_loader,
                                            &mut self.expression_preview_selection,
                                            sel_id,
                                            &card_title,
                                            &expression_view,
                                            default_preset_id.as_deref(),
                                            idle,
                                            has_catalog,
                                        ) {
                                            adopt_default_expression_requested = Some(request);
                                        }
                                    }

                                    if row["state"].as_str() == Some("cau_registered") {
                                        if let Some(id) = row["selection_id"].as_str() {
                                            let selected = self.review_selected_ids.iter().any(|x| x == id);
                                            ui.add_space(theme::SPACE_1);
                                            ui.horizontal_wrapped(|ui| {
                                                let label = if selected { "送信対象から外す" } else { "送信対象に選択" };
                                                if ui.add_enabled(idle, egui::Button::new(label))
                                                    .on_hover_text("このコーデだけをVRChat送信対象としてUnity (CAU) へ渡す準備をします。")
                                                    .clicked()
                                                {
                                                    review_selection_toggle = Some(id.to_owned());
                                                }
                                                if selected {
                                                    theme::badge(ui, theme::Tone::Accent, "送信対象に選択中");
                                                }
                                            });
                                        }
                                    }

                                    if let Some(text) = format_upload_guidance(row, false) {
                                        ui.label(
                                            egui::RichText::new(text)
                                                .small()
                                                .color(if row["state"].as_str() == Some("stopped") {
                                                    theme::DANGER_FG
                                                } else if row["state"].as_str() == Some("upload_review_required") {
                                                    theme::WARNING_FG
                                                } else {
                                                    theme::MUTED_FOREGROUND
                                                }),
                                        );
                                    }
                                    render_upload_validation_warnings(ui, row);

                                    let can_approve_visual = row["can_approve_visual"].as_bool() == Some(true);
                                    let can_dismiss = row["can_dismiss"].as_bool().unwrap_or(false);
                                    let can_cancel = row["can_cancel"].as_bool().unwrap_or(false);
                                    let sel_id = row["selection_id"].as_str();
                                    let row_state = row["state"].as_str().map(str::to_owned);
                                    let found_req = sel_id.and_then(|id| {
                                        self.catalog.requests.iter().find(|r| r["selection_id"].as_str() == Some(id))
                                    });

                                    ui.add_space(theme::SPACE_1);
                                    ui.horizontal_wrapped(|ui| {
                                        if can_approve_visual {
                                            if ui.add_enabled(idle, theme::primary_button("外観OK（CAU準備完了へ）"))
                                                .on_hover_text("4アングル画像に問題がないことを確認し、CAU準備完了へ進めます。")
                                                .on_disabled_hover_text("他の処理が終わってから承認できます。")
                                                .clicked()
                                            {
                                                if let Some(id) = sel_id {
                                                    approve_visual_requested = Some(id.to_owned());
                                                }
                                            }
                                        }
                                        if matches!(
                                            row["state"].as_str(),
                                            Some("cau_registered" | "upload_confirmed_cau" | "upload_confirmed_manual")
                                        ) {
                                            if let Some(req) = found_req {
                                                if ui.add_enabled(idle && has_catalog, egui::Button::new("同じアバターで次の服を着る"))
                                                    .on_hover_text("同じアバターPrefabとPlatformのまま、衣装だけを空にした新しい下書きを作ります。元の履歴・生成済みPrefab・公開設定は変更しません。")
                                                    .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                                    .clicked()
                                                {
                                                    next_outfit_request = Some(req.clone());
                                                }
                                            }
                                        }
                                        if found_req.is_some() {
                                            if ui.add_enabled(has_catalog, egui::Button::new("このコーデで再編集"))
                                                .on_hover_text("このコーデを左の「コーデ構成」へ読み込みます。")
                                                .on_disabled_hover_text("カタログ読込後に読み込めます。")
                                                .clicked()
                                            {
                                                if let Some(req) = found_req {
                                                    load_request_row = Some((req.clone(), row_state.clone()));
                                                }
                                            }
                                        }
                                        if found_req.is_some_and(request_has_saveable_combination_adjustments) {
                                            if ui.add_enabled(idle, egui::Button::new("組合せルール保存"))
                                                .on_hover_text("このコーデのON/OFF・シェイプキー調整を0トークン組合せルールとして保存します。")
                                                .on_disabled_hover_text("他の処理が終わってから保存できます。")
                                                .clicked()
                                            {
                                                if let Some(id) = sel_id {
                                                    save_combo_rule_requested = Some(id.to_owned());
                                                }
                                            }
                                        }
                                        if can_dismiss {
                                            if ui.add_enabled(idle, egui::Button::new("Upload対象から外す"))
                                                .on_hover_text("生成済みアバターや履歴は残したままCAU対象から外します。")
                                                .on_disabled_hover_text("他の処理が終わってから除外できます。")
                                                .clicked()
                                            {
                                                if let Some(id) = sel_id {
                                                    dismiss_requested = Some(id.to_owned());
                                                }
                                            }
                                        }
                                        if can_cancel {
                                            if ui.add_enabled(idle, egui::Button::new("予約を取り消す"))
                                                .on_hover_text("未生成の予約を取り消します。")
                                                .clicked()
                                            {
                                                if let Some(id) = sel_id {
                                                    cancel_requested = Some(id.to_owned());
                                                }
                                            }
                                        }
                                        if let Some(id) = sel_id {
                                            if ui.button("IDコピー")
                                                .on_hover_text("この試着の管理ID (selection_id) をクリップボードへコピーします。")
                                                .clicked()
                                            {
                                                ctx.copy_text(id.to_owned());
                                                self.status = "管理IDをコピーしました。".into();
self.status_phase = StatusPhase::Idle;
self.status_detail.clear();
                                            }
                                        }
                                    });

                                    let can_ai_edit = sel_id.is_some()
                                        && found_req.is_some_and(|r| r["decision"].as_str() == Some("accepted"));
                                    if can_ai_edit && llm_ready {
                                        if let Some(id) = sel_id {
                                            ui.add_space(theme::SPACE_1);
                                            ui.horizontal_wrapped(|ui| {
                                                let entry = self.ai_edit_inputs.entry(id.to_owned()).or_default();
                                                accessible_singleline_text_edit_named(
                                                    ui,
                                                    entry,
                                                    "AI微調整の指示",
                                                    "AI微調整の指示: 例「目を少し丸くして」",
                                                    240.0,
                                                );
                                                let has_text = !entry.trim().is_empty();
                                                if ui.add_enabled(idle && has_text, egui::Button::new("AI微調整案を作成"))
                                                    .on_hover_text("ローカルOpenAI互換APIでBlendShape・表示切替・単一マテリアル色の改変案を「おすすめコーデ」へ作成します（Unity起動・Uploadなし）。")
                                                    .on_disabled_hover_text("改変指示を入力し、他の処理が終わってから実行してください。")
                                                    .clicked()
                                                {
                                                    propose_edit_requested = Some((id.to_owned(), entry.trim().to_owned()));
                                                }
                                            });
                                        }
                                    }

                                    let checks_opt = row["visual_qa_checks"].as_array().filter(|a| !a.is_empty());
                                    let auto_adj_opt = row["auto_combination_adjustments"].as_array().filter(|a| !a.is_empty());
                                    let rule_hits_opt = row["combination_rule_hits"].as_array().filter(|a| !a.is_empty());
                                    if checks_opt.is_some() || auto_adj_opt.is_some() || rule_hits_opt.is_some() {
                                        let checks_cnt = checks_opt.map(|a| a.len()).unwrap_or(0);
                                        let removed_cnt = row["mod_base_applied_removals"].as_array().map(|a| a.len()).unwrap_or(0);
                                        let auto_cnt = auto_adj_opt.map(|a| a.len()).unwrap_or(0);
                                        let title = if auto_cnt > 0 {
                                            format!("視覚QA・素体除去・自動調整の詳細（QA {} / 素体 {} / 自動 {}）", checks_cnt, removed_cnt, auto_cnt)
                                        } else {
                                            format!("視覚QA・素体除去の詳細（{}項目 / 素体除去 {}件）", checks_cnt, removed_cnt)
                                        };
                                        egui::CollapsingHeader::new(title)
                                            .id_salt(("gallery-qa-checks", row["selection_id"].as_str().unwrap_or_default(), row["platform"].as_str().unwrap_or_default()))
                                            .default_open(false)
                                            .show(ui, |ui| {
                                                if let Some(hits) = rule_hits_opt {
                                                    for hit in hits {
                                                        if let Some(s) = hit.as_str() {
                                                            ui.label(egui::RichText::new(format!("[rule] {s}")).small().color(theme::SUCCESS_FG));
                                                        }
                                                    }
                                                }
                                                if let Some(adjs) = auto_adj_opt {
                                                    for adj in adjs {
                                                        if let Some(s) = adj.as_str() {
                                                            ui.label(egui::RichText::new(format!("[auto] {s}")).small().color(theme::MUTED_FOREGROUND));
                                                        }
                                                    }
                                                }
                                                if let Some(checks) = checks_opt {
                                                    for chk in checks {
                                                        let sev = chk["severity"].as_str().unwrap_or("info");
                                                        let sum = chk["summary"].as_str().unwrap_or("");
                                                        let color = match sev {
                                                            "critical" => theme::DANGER_FG,
                                                            "warning" => theme::WARNING_FG,
                                                            _ => theme::SUCCESS_FG,
                                                        };
                                                        ui.label(egui::RichText::new(format!("[{sev}] {sum}")).small().color(color));
                                                    }
                                                }
                                            });
                                    }
                                });
                                ui.add_space(theme::SPACE_2);
                            }
                        }

                        if !other_rows.is_empty() {
                            egui::CollapsingHeader::new(format!("その他の履歴・待機中（未描画・取消・除外：{}件）", other_rows.len()))
                                .id_salt("gallery-other-history")
                                .default_open(false)
                                .show(ui, |ui| {
                                    for row in other_rows {
                                        theme::card_frame(false).show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                let card_title = upload_card_display_name(row, "履歴");
                                                ui.label(egui::RichText::new(&card_title).strong()).on_hover_text(&card_title);
                                                theme::badge(
                                                    ui,
                                                    upload_state_tone(row["state"].as_str()),
                                                    row["display_status_label"]
                                                        .as_str()
                                                        .or_else(|| row["progress_label"].as_str())
                                                        .unwrap_or("状態不明"),
                                                );
                                                if let Some((label, tone)) = upload_confirmation_summary(row) {
                                                    theme::badge(ui, tone, &label);
                                                }
                                            });
                                            if let Some(hint) = format_upload_guidance(row, false) {
                                                ui.label(egui::RichText::new(hint).small().color(theme::MUTED_FOREGROUND));
                                            }
                                            render_upload_validation_warnings(ui, row);
                                            let can_dismiss = row["can_dismiss"].as_bool().unwrap_or(false);
                                            let can_cancel = row["can_cancel"].as_bool().unwrap_or(false);
                                            let sel_id = row["selection_id"].as_str();
                                            let row_state = row["state"].as_str().map(str::to_owned);
                                            let found_req = sel_id.and_then(|id| {
                                                self.catalog.requests.iter().find(|r| r["selection_id"].as_str() == Some(id))
                                            });
                                            ui.horizontal_wrapped(|ui| {
                                                if matches!(
                                                    row["state"].as_str(),
                                                    Some("cau_registered" | "upload_confirmed_cau" | "upload_confirmed_manual")
                                                ) {
                                                    if let Some(req) = found_req {
                                                        if ui.add_enabled(idle && has_catalog, egui::Button::new("同じアバターで次の服を着る"))
                                                            .on_hover_text("同じアバターPrefabとPlatformのまま、衣装だけを空にした新しい下書きを作ります。元の履歴・生成済みPrefab・公開設定は変更しません。")
                                                            .clicked()
                                                        {
                                                            next_outfit_request = Some(req.clone());
                                                        }
                                                    }
                                                }
                                                if found_req.is_some() {
                                                    if ui.add_enabled(has_catalog, egui::Button::new("このコーデで再編集")).clicked() {
                                                        if let Some(req) = found_req {
                                                            load_request_row = Some((req.clone(), row_state.clone()));
                                                        }
                                                    }
                                                }
                                                if can_dismiss {
                                                    if ui.add_enabled(idle, egui::Button::new("Upload対象から外す")).clicked() {
                                                        if let Some(id) = sel_id {
                                                            dismiss_requested = Some(id.to_owned());
                                                        }
                                                    }
                                                }
                                                if can_cancel {
                                                    if ui.add_enabled(idle, egui::Button::new("予約を取り消す")).clicked() {
                                                        if let Some(id) = sel_id {
                                                            cancel_requested = Some(id.to_owned());
                                                        }
                                                    }
                                                }
                                                if let Some(id) = sel_id {
                                                    if ui.button("IDコピー")
                                                        .on_hover_text("管理ID (selection_id) をコピーします。")
                                                        .clicked()
                                                    {
                                                        ctx.copy_text(id.to_owned());
                                                        self.status = "管理IDをコピーしました。".into();
self.status_phase = StatusPhase::Idle;
self.status_detail.clear();
                                                    }
                                                }
                                            });
                                        });
                                        ui.add_space(theme::SPACE_1);
                                    }
                                });
                        }

                        let comparison_candidates = self.comparison_candidates(&rendered_rows);
                        if comparison_candidates.len() >= 2 {
                            let diff_fields =
                                comparison_diff_fields(&comparison_candidates, &self.catalog.products);
                            let mut local_layout = self.comparison_layout;
                            let mut local_angle = self.comparison_angle;
                            let mut local_focus = self
                                .comparison_focus
                                .clone()
                                .filter(|id| {
                                    comparison_candidates
                                        .iter()
                                        .any(|cand| &cand.selection_id == id)
                                })
                                .unwrap_or_else(|| comparison_candidates[0].selection_id.clone());
                            let zoom_id = self.comparison_zoom.clone();
                            let adopted_id = self.comparison_adopted_id.clone();
                            theme::card_frame(false).show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(egui::RichText::new("比較スタジオ").strong());
                                    ui.label(
                                        egui::RichText::new("「これを採用」で選んだ1案だけを外観OK→CAU準備へ進めます（比較しただけでは送信対象になりません）。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(
                                        &mut local_layout,
                                        ComparisonLayout::TwoUp,
                                        "2-up",
                                    );
                                    ui.selectable_value(
                                        &mut local_layout,
                                        ComparisonLayout::FourUp,
                                        "4-up",
                                    );
                                    ui.separator();
                                    for angle in TryonAngle::ALL {
                                        ui.selectable_value(&mut local_angle, angle, angle.label());
                                    }
                                    ui.separator();
                                    if ui
                                        .add_enabled(idle, egui::Button::new("拡大表示"))
                                        .on_hover_text("選択中の案を現在の角度で拡大表示します（画像クリックでも拡大できます）。")
                                        .clicked()
                                    {
                                        comparison_zoom_requested = Some(local_focus.clone());
                                    }
                                    if ui
                                        .add_enabled(
                                            idle && has_catalog,
                                            egui::Button::new("複製して別案を作る"),
                                        )
                                        .on_hover_text("選択中の案を新しい提案として複製して左のコーデ構成へ読み込みます。元の案は変更しません。")
                                        .clicked()
                                    {
                                        comparison_duplicate_requested = Some(local_focus.clone());
                                    }
                                    if ui
                                        .add_enabled(
                                            idle && has_catalog,
                                            theme::primary_button("これを採用"),
                                        )
                                        .on_hover_text("選択中の1案だけを外観OK（CAU準備完了へ）の対象として採用します。他の案は送信対象に含めません。")
                                        .clicked()
                                    {
                                        comparison_adopt_requested = Some(local_focus.clone());
                                    }
                                    let focus_title = comparison_candidates
                                        .iter()
                                        .find(|cand| cand.selection_id == local_focus)
                                        .map(|cand| cand.title.as_str())
                                        .unwrap_or("なし");
                                    ui.label(
                                        egui::RichText::new(format!("対象: {focus_title}"))
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                });
                                if let Some(zoom) = zoom_id
                                    .as_deref()
                                    .and_then(|id| {
                                        comparison_candidates
                                            .iter()
                                            .find(|cand| cand.selection_id == id)
                                    })
                                    .cloned()
                                {
                                    ui.add_space(theme::SPACE_1);
                                    theme::card_frame(true).show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!("拡大表示: {}", zoom.title))
                                                    .strong(),
                                            );
                                            theme::badge(
                                                ui,
                                                theme::Tone::Accent,
                                                local_angle.label(),
                                            );
                                            if ui.button("拡大表示を閉じる").clicked() {
                                                comparison_zoom_close_requested = true;
                                            }
                                        });
                                        let zoom_size = 320.0_f32;
                                        match self.preview_loader.get_or_request_variant_angle(
                                            &zoom.selection_id,
                                            local_angle.key(),
                                            true,
                                        ) {
                                            PreviewLookup::Ready(tex) => {
                                                let resp = ui.add(egui::Image::new((
                                                    tex,
                                                    egui::vec2(zoom_size, zoom_size),
                                                )));
                                                resp.widget_info(|| {
                                                    egui::WidgetInfo::labeled(
                                                        egui::WidgetType::Image,
                                                        true,
                                                        format!(
                                                            "拡大表示中の画像: {}（{}）",
                                                            zoom.title,
                                                            local_angle.label()
                                                        ),
                                                    )
                                                });
                                            }
                                            state => {
                                                let (rect, resp) = ui.allocate_exact_size(
                                                    egui::vec2(zoom_size, zoom_size),
                                                    egui::Sense::hover(),
                                                );
                                                resp.widget_info(|| {
                                                    egui::WidgetInfo::labeled(
                                                        egui::WidgetType::Image,
                                                        true,
                                                        format!(
                                                            "拡大表示中の画像: {}（{}）",
                                                            zoom.title,
                                                            local_angle.label()
                                                        ),
                                                    )
                                                });
                                                ui.painter().rect_filled(
                                                    rect,
                                                    egui::CornerRadius::same(theme::RADIUS),
                                                    theme::SURFACE_ALT,
                                                );
                                                let placeholder = match state {
                                                    PreviewLookup::Loading
                                                    | PreviewLookup::NotRequested => "読込中…",
                                                    _ => "画像なし",
                                                };
                                                ui.painter().text(
                                                    rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    placeholder,
                                                    egui::FontId::proportional(11.0),
                                                    theme::MUTED_FOREGROUND,
                                                );
                                            }
                                        }
                                    });
                                }
                                let specs = comparison_column_specs(
                                    &comparison_candidates,
                                    local_layout,
                                    local_angle,
                                );
                                ui.add_space(theme::SPACE_1);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "表示角度: {}（全列同期）",
                                        local_angle.label()
                                    ))
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                                );
                                let col_w = ((ui.available_width()
                                    - 16.0 * specs.len().saturating_sub(1) as f32)
                                    / specs.len().max(1) as f32)
                                    .clamp(120.0, 300.0);
                                ui.horizontal_top(|ui| {
                                    for spec in &specs {
                                        let is_focused = local_focus == spec.selection_id;
                                        let is_adopted = adopted_id.as_deref()
                                            == Some(spec.selection_id.as_str());
                                        theme::card_frame(is_focused || is_adopted).show(ui, |ui| {
                                            ui.set_width(col_w);
                                            if ui
                                                .selectable_label(
                                                    is_focused,
                                                    egui::RichText::new(&spec.title)
                                                        .strong()
                                                        .small(),
                                                )
                                                .on_hover_text("クリックでこの案を選択")
                                                .clicked()
                                            {
                                                local_focus = spec.selection_id.clone();
                                            }
                                            if is_adopted {
                                                theme::badge(ui, theme::Tone::Success, "採用中");
                                            }
                                            let img_w = (col_w - 8.0).clamp(96.0, 280.0);
                                            let clicked = match self
                                                .preview_loader
                                                .get_or_request_variant_angle(
                                                    &spec.selection_id,
                                                    spec.angle,
                                                    true,
                                                ) {
                                                PreviewLookup::Ready(tex) => {
                                                    let resp = ui
                                                        .add(
                                                            egui::Image::new((
                                                                tex,
                                                                egui::vec2(img_w, img_w),
                                                            ))
                                                            .sense(egui::Sense::click()),
                                                        )
                                                        .on_hover_text("クリックで拡大表示");
                                                    resp.widget_info(|| {
                                                        egui::WidgetInfo::labeled(
                                                            egui::WidgetType::ImageButton,
                                                            true,
                                                            format!(
                                                                "{} の{}画像を拡大表示",
                                                                spec.title,
                                                                local_angle.label()
                                                            ),
                                                        )
                                                    });
                                                    resp.clicked()
                                                }
                                                state => {
                                                    let (rect, resp) = ui.allocate_exact_size(
                                                        egui::vec2(img_w, img_w),
                                                        egui::Sense::click(),
                                                    );
                                                    resp.widget_info(|| {
                                                        egui::WidgetInfo::labeled(
                                                            egui::WidgetType::ImageButton,
                                                            true,
                                                            format!(
                                                                "{} の{}画像を拡大表示",
                                                                spec.title,
                                                                local_angle.label()
                                                            ),
                                                        )
                                                    });
                                                    ui.painter().rect_filled(
                                                        rect,
                                                        egui::CornerRadius::same(theme::RADIUS),
                                                        theme::SURFACE_ALT,
                                                    );
                                                    let placeholder = match state {
                                                        PreviewLookup::Loading
                                                        | PreviewLookup::NotRequested => "読込中…",
                                                        _ => "画像なし",
                                                    };
                                                    ui.painter().text(
                                                        rect.center(),
                                                        egui::Align2::CENTER_CENTER,
                                                        placeholder,
                                                        egui::FontId::proportional(11.0),
                                                        theme::MUTED_FOREGROUND,
                                                    );
                                                    resp.clicked()
                                                }
                                            };
                                            if clicked {
                                                local_focus = spec.selection_id.clone();
                                                comparison_zoom_requested =
                                                    Some(spec.selection_id.clone());
                                            }
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "角度: {}",
                                                    local_angle.label()
                                                ))
                                                .small()
                                                .color(theme::MUTED_FOREGROUND),
                                            );
                                        });
                                        ui.add_space(theme::SPACE_1);
                                    }
                                });
                                ui.add_space(theme::SPACE_1);
                                ui.label(egui::RichText::new("差分項目").strong());
                                for field in &diff_fields {
                                    theme::card_frame(field.differs).show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(egui::RichText::new(field.label).strong());
                                            theme::badge(
                                                ui,
                                                if field.differs {
                                                    theme::Tone::Warning
                                                } else {
                                                    theme::Tone::Neutral
                                                },
                                                if field.differs { "差分あり" } else { "一致" },
                                            );
                                        });
                                        ui.horizontal_wrapped(|ui| {
                                            for (idx, value) in field.values.iter().enumerate() {
                                                let title = comparison_candidates
                                                    .get(idx)
                                                    .map(|cand| cand.title.as_str())
                                                    .unwrap_or("");
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{title}: {value}"
                                                    ))
                                                    .small()
                                                    .color(if field.differs {
                                                        theme::FOREGROUND
                                                    } else {
                                                        theme::MUTED_FOREGROUND
                                                    }),
                                                );
                                            }
                                        });
                                    });
                                }
                            });
                            self.comparison_layout = local_layout;
                            self.comparison_angle = local_angle;
                            self.comparison_focus = Some(local_focus);
                            ui.add_space(theme::SPACE_2);
                        }

                        if let Some(id) = review_selection_toggle {
                            if let Some(pos) = self.review_selected_ids.iter().position(|x| x == &id) {
                                self.review_selected_ids.remove(pos);
                            } else {
                                self.review_selected_ids.push(id);
                            }
                        }
                        if open_review_requested {
                            self.review_confirm_open = true;
                            ctx.request_repaint();
                        }
                        if review_watch_recheck_requested {
                            if let Some(watch) = self.review_watch.as_mut() {
                                watch.last_log_len = None;
                                watch.last_log_mtime = None;
                            }
                            self.poll_review_watch(ctx);
                            self.set_status_idle("Unity (CAU) の起動状況を再確認しました。");
                        }
                        if review_watch_retry_requested {
                            if let Some(watch) = self.review_watch.clone() {
                                if !watch.selection_ids.is_empty() {
                                    let args = open_review_task_args(&watch.selection_ids);
                                    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                                    match self.start_task("open-review", &args_ref) {
                                        Ok(()) => {
                                            if let Some(current) = self.review_watch.as_mut() {
                                                let now = Instant::now();
                                                current.started_at = now;
                                                current.last_progress_at = now;
                                                current.last_log_len = None;
                                                current.last_log_mtime = None;
                                                current.log_tail.clear();
                                                current.state = ReviewWatchState::Launching;
                                                current.detail = "Unity Editorの起動を再試行しています（既存プロセスは強制終了しません）。".into();
                                            }
                                            self.set_status_running("Unity (CAU) を安全に再試行中…");
                                        }
                                        Err(e) => self.set_status_error(e),
                                    }
                                }
                            }
                        }
                        if reconcile_requested {
                            match self.start_task("reconcile-uploads", &[]) {
                                Ok(()) => self.set_status_running("VRChat送信結果を再照合中（再送なし）..."),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some(id) = comparison_zoom_requested {
                            self.comparison_focus = Some(id.clone());
                            self.comparison_zoom = Some(id);
                        }
                        if comparison_zoom_close_requested {
                            self.comparison_zoom = None;
                        }
                        if let Some(id) = comparison_duplicate_requested {
                            match self.duplicate_comparison_candidate(&id) {
                                Ok((_, message)) => self.set_status_idle(message),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some(id) = comparison_adopt_requested {
                            match self.adopt_comparison_candidate(&id) {
                                Ok((true, message)) => self.set_status_running(message),
                                Ok((false, message)) => self.set_status_idle(message),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some(id) = approve_visual_requested {
                            match self.start_task("approve-avatar-visual", &["--", id.as_str()]) {
                                Ok(()) => self.set_status_running("外観確認済みとして承認を記録中…"),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some(id) = save_combo_rule_requested {
                            match self.start_task("save-combination-rule", &["--", id.as_str()]) {
                                Ok(()) => self.set_status_running("0トークン組合せルールを保存中…"),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some((id, preset_id)) = adopt_default_expression_requested {
                            match self.adopt_default_expression(&id, &preset_id) {
                                Ok(message) => self.set_status_idle(message),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some(id) = rerun_selection_requested {
                            let args = create_avatar_task_args(Some(id.as_str()));
                            let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                            match self.start_task("create-avatar", &args_ref) {
                                Ok(()) => self.set_status_running("選択したコーデを再実行中…"),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some(id) = resume_unity_requested {
                            let args = create_avatar_unity_only_task_args(&id);
                            let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                            match self.start_task("create-avatar", &args_ref) {
                                Ok(()) => self.set_status_running("インポート済み資産を再利用してUnity Batchmodeを再開中…"),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some((id, instruction)) = propose_edit_requested {
                            self.pending_ai_edit_clear = Some(id.clone());
                            match self.start_task("propose-edit", &["--", id.as_str(), instruction.as_str()]) {
                                Ok(()) => self.set_status_running("ローカルAI微調整案を作成中…"),
                                Err(e) => {
                                    self.pending_ai_edit_clear = None;
                                    self.set_status_error(e);
                                }
                            }
                        }
                        if let Some(req) = next_outfit_request {
                            match self.prepare_next_outfit_draft(&req) {
                                Ok(msg) => self.set_status_idle(msg),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some((req, row_state)) = load_request_row {
                            match self.restore_selection_for_reedit(&req, row_state.as_deref()) {
                                Ok(msg) => self.set_status_idle(msg),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some(id) = dismiss_requested {
                            match self.start_task("dismiss-avatar-upload", &["--", id.as_str()]) {
                                Ok(()) => self.set_status_running("Upload対象から除外中（資産と履歴は保持）"),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some(id) = cancel_requested {
                            match self.start_task("cancel-avatar-request", &["--", id.as_str()]) {
                                Ok(()) => self.set_status_running("予約を取り消し中…"),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if archive_stopped_requested {
                            match self.start_task("archive-stopped-requests", &[]) {
                                    Ok(()) => self.set_status_running("停止中の古い予約を履歴へ移動中…"),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                    }

                    CenterTab::Proposals => {
                        ui.heading("手持ち衣装のおすすめコーデ（追加費用なし）");
                        let selected = active_proposals.iter().find(|row| {
                            row["selection_id"].as_str() == self.selected_proposal_id.as_deref()
                        });
                        let has_selected = selected.is_some();
                        let selected_actionable = selected
                            .and_then(|row| row["actionable_now"].as_bool())
                            .unwrap_or(false);
                        let mut apply_selected = false;
                        let mut reject_selected = false;
                        let mut proposal_tryon_requested: Option<(Value, bool)> = None;
                        let mut tray_add_requested: Option<(Value, bool)> = None;
                        let mut free_reserve_request: Option<(String, Option<String>)> = None;
                        ui.horizontal_wrapped(|ui| {
                            if ui.add_enabled(idle, egui::Button::new("提案を更新"))
                                .on_hover_text("所持済み資産と対応情報から新しいコーデ提案を0トークンで生成します。")
                                .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                .clicked()
                            {
                                match self.start_task("propose", &[]) {
                                    Ok(()) => self.set_status_running("コーデ提案を生成中（0トークン）"),
                                    Err(e) => self.set_status_error(e),
                                }
                            }
                            if ui.add_enabled(has_catalog && selected_actionable, theme::primary_button("コーデへ読み込む"))
                                .on_disabled_hover_text("提案カードを選ぶと左の「コーデ構成」へ読み込めます。")
                                .clicked()
                            {
                                apply_selected = true;
                            }
                            if ui.add_enabled(idle && has_selected, egui::Button::new("見送る"))
                                .on_disabled_hover_text("見送る提案カードを選択してください。")
                                .clicked()
                            {
                                reject_selected = true;
                            }
                            let proposal_hint = if !has_selected {
                                "提案カードをクリックして選択してください"
                            } else if !selected_actionable {
                                "必要な資産・プロファイルの準備後に読み込めます"
                            } else {
                                "「コーデへ読み込む」で左のコーデ構成へ反映できます"
                            };
                            ui.label(egui::RichText::new(proposal_hint).small().color(theme::MUTED_FOREGROUND));
                        });
                        ui.add_space(theme::SPACE_1);
                        let tray_actions = self.render_tryon_tray_panel(ui, idle, has_catalog);
                        self.apply_tray_actions(tray_actions);
                        if apply_selected {
                            if let Some(prop) = active_proposals.iter().find(|row| {
                                row["selection_id"].as_str() == self.selected_proposal_id.as_deref()
                            }).cloned() {
                                match self.apply_proposal(&prop) {
                                    Ok(msg) => self.set_status_idle(msg),
                                    Err(e) => self.set_status_error(e),
                                }
                            }
                        }
                        if reject_selected {
                            if let Some(prop) = active_proposals.iter().find(|row| {
                                row["selection_id"].as_str() == self.selected_proposal_id.as_deref()
                            }).cloned() {
                                if let Err(e) = self.reject_proposal(&prop) {
                                    self.set_status_error(e);
                                }
                            }
                        }
                        ui.add_space(theme::SPACE_1);
                        if active_proposals.is_empty() {
                            ui.label(
                                egui::RichText::new("提案はまだありません。「提案を更新」を押すと手持ちの未使用資産から自動提案します。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        } else {
                            egui::ScrollArea::horizontal().id_salt("scheduled-proposals-strip").show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for prop in &active_proposals {
                                        let prop_id = prop["selection_id"].as_str().unwrap_or_default();
                                        let selected_this = self.selected_proposal_id.as_deref() == Some(prop_id);
                                        let conv = prop["conversion_required"].as_bool().unwrap_or(false);
                                        let readiness = proposal_readiness(prop);
                                        let past_success = prop["past_success"].as_bool() == Some(true)
                                            || prop["proposal_tier"].as_str() == Some("confirmed");
                                        let title = request_card_display_name(prop, &self.catalog.products);
                                        let title = if title.trim().is_empty() { "提案コーデ".to_owned() } else { title };
                                        let reason = prop["proposal_reason"].as_str().unwrap_or("");
                                        let caveats: Vec<&str> = prop["caveats"]
                                            .as_array()
                                            .into_iter()
                                            .flatten()
                                            .filter_map(|v| v.as_str())
                                            .collect();
                                        theme::card_frame(selected_this).show(ui, |ui| {
                                            ui.set_width(256.0);
                                            ui.horizontal_top(|ui| {
                                                if let Some(u) = prop["thumbnail_uri"].as_str().filter(|u| is_safe_booth_image_url(u)) {
                                                    ui.add(egui::Image::new(u).fit_to_exact_size(egui::vec2(58.0, 58.0)));
                                                } else if let Some(u) = prop["avatar_image_uri"].as_str().filter(|u| is_safe_booth_image_url(u)) {
                                                    ui.add(egui::Image::new(u).fit_to_exact_size(egui::vec2(58.0, 58.0)));
                                                }
                                                ui.vertical(|ui| {
                                                    if ui.selectable_label(
                                                        selected_this,
                                                        egui::RichText::new(title).strong().small(),
                                                    ).on_hover_text(reason).clicked() {
                                                        self.selected_proposal_id = Some(prop_id.to_owned());
                                                    }
                                                    let (badge_tone, badge_label) = match readiness {
                                                        ProposalReadiness::Actionable if past_success => {
                                                            (theme::Tone::Success, if conv { "過去実績から変換試着" } else { "過去実績から試着" })
                                                        }
                                                        ProposalReadiness::Actionable if conv => {
                                                            (theme::Tone::Accent, "変換準備済み・すぐ試着可")
                                                        }
                                                        ProposalReadiness::Actionable => (theme::Tone::Success, "すぐ試着可"),
                                                        ProposalReadiness::NeedsConfirmation => (theme::Tone::Warning, "対応未確認"),
                                                        ProposalReadiness::MissingProfile => (theme::Tone::Warning, "プロファイル未準備"),
                                                    };
                                                    theme::badge(ui, badge_tone, badge_label);
                                                    if !caveats.is_empty() {
                                                        ui.label(egui::RichText::new(caveats[0]).small().color(theme::WARNING_FG));
                                                    }
                                                    ui.add_space(theme::SPACE_1);
                                                    match readiness {
                                                        ProposalReadiness::Actionable => {
                                                            if ui.add_enabled(idle && has_catalog, egui::Button::new("このコーデで試着する"))
                                                                .on_hover_text("提案内容を保存して4アングル試着を作成します（Unity (CAU) は自動で開きません）。")
                                                                .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                                                .clicked()
                                                            {
                                                                proposal_tryon_requested = Some((prop.clone(), false));
                                                            }
                                                            if ui.add_enabled(idle && has_catalog, egui::Button::new("トレイに追加"))
                                                                .on_hover_text("まとめてバッチ試着・比較スタジオ用にこの案を試着トレイへ追加します。")
                                                                .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                                                .clicked()
                                                            {
                                                                tray_add_requested = Some((prop.clone(), false));
                                                            }
                                                        }
                                                        ProposalReadiness::NeedsConfirmation => {
                                                            ui.label(
                                                                egui::RichText::new(proposal_confirmation_reason(prop))
                                                                    .small()
                                                                    .color(theme::WARNING_FG),
                                                            );
                                                            if ui.add_enabled(idle && has_catalog, egui::Button::new("対応を確認して試着"))
                                                                .on_hover_text("未確認の対応を明示的に確認済みとして保存し、4アングル試着を作成します（Unity (CAU) は自動で開きません）。")
                                                                .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                                                .clicked()
                                                            {
                                                                proposal_tryon_requested = Some((prop.clone(), true));
                                                            }
                                                            if ui.add_enabled(idle && has_catalog, egui::Button::new("対応を確認してトレイに追加"))
                                                                .on_hover_text("未確認の対応を確認済みとして試着トレイへ追加します。")
                                                                .on_disabled_hover_text("同期または処理の完了後に実行できます。")
                                                                .clicked()
                                                            {
                                                                tray_add_requested = Some((prop.clone(), true));
                                                            }
                                                        }
                                                        ProposalReadiness::MissingProfile => {
                                                            let missing = proposal_missing_conditions(prop);
                                                            ui.label(
                                                                egui::RichText::new(&missing)
                                                                    .small()
                                                                    .color(theme::WARNING_FG),
                                                            );
                                                            ui.add_enabled(false, egui::Button::new("このコーデで試着する"))
                                                                .on_disabled_hover_text(missing.as_str());
                                                            ui.add_enabled(false, egui::Button::new("トレイに追加"))
                                                                .on_disabled_hover_text(missing.as_str());
                                                        }
                                                    }
                                                });
                                            });
                                        });
                                    }
                                });
                            });
                        }
                        if let Some((prop, confirm_unproven)) = proposal_tryon_requested {
                            match self.start_proposal_tryon(&prop, confirm_unproven) {
                                Ok(plan) => self.set_status_running(format!("{}。4アングル試着を作成中", plan.saved_message)),
                                Err(e) => self.set_status_error(e),
                            }
                        }
                        if let Some((prop, confirm_unproven)) = tray_add_requested {
                            match self.add_to_tryon_tray(&prop, confirm_unproven) {
                                Ok(msg) => self.set_status_idle(msg),
                                Err(e) => self.set_status_error(e),
                            }
                        }

                        ui.add_space(theme::SPACE_3);
                        let av_key = self.avatar.as_deref();
                        let outfit_cards: Vec<OutfitSuggestionCard> = self
                            .catalog
                            .outfit_suggestion_cards
                            .iter()
                            .filter(|row| row["avatar_product_key"].as_str() == av_key)
                            .filter_map(|row| {
                                let key = row["item_product_key"].as_str()?;
                                let product = self.catalog.products.iter().find(|p| p.product_key == key && p.can_item())?;
                                Some(outfit_suggestion_card_from_row(row, product))
                            })
                            .collect();

                        ui.heading(format!("選択アバターに合う未使用衣装（{}件）", outfit_cards.len()));
                        if self.avatar.is_none() || outfit_cards.is_empty() {
                            ui.label(
                                egui::RichText::new(if self.avatar.is_none() {
                                    "右のクローゼットからアバターを選ぶと、対応衣装・変換候補が表示されます。"
                                } else {
                                    "このアバター向けの未使用衣装候補はありません。"
                                })
                                .small()
                                .color(theme::MUTED_FOREGROUND),
                            );
                        } else {
                            let mut add = None;
                            egui::ScrollArea::horizontal().id_salt("unused-outfits-strip").show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for (index, card) in outfit_cards.iter().enumerate() {
                                        let is_selected = self.items.iter().any(|item| item == &card.key);
                                        theme::card_frame(is_selected).show(ui, |ui| {
                                            ui.set_width(240.0);
                                            ui.horizontal_top(|ui| {
                                                if let Some(u) = card.image_uri.as_deref().filter(|u| is_safe_booth_image_url(u)) {
                                                    ui.add(egui::Image::new(u).fit_to_exact_size(egui::vec2(52.0, 52.0)));
                                                }
                                                ui.vertical(|ui| {
                                                    ui.add(egui::Label::new(egui::RichText::new(&card.name).strong().small()).truncate())
                                                        .on_hover_text(if card.evidence.is_empty() { &card.name } else { &card.evidence });
                                                    ui.horizontal_wrapped(|ui| {
                                                        let (tone, badge_txt) = match card.tier.as_str() {
                                                            "confirmed" => (theme::Tone::Success, "適合確定"),
                                                            "convertible" => (
                                                                if card.profiles_owned { theme::Tone::Accent } else { theme::Tone::Warning },
                                                                if card.profiles_owned { "変換候補 (プロファイル導入済)" }
                                                                else if card.profiles_free { "変換候補 (無料プロファイルあり)" }
                                                                else { "変換候補 (プロファイル要確認)" },
                                                            ),
                                                            _ => (theme::Tone::Accent, card.tier_label.as_str()),
                                                        };
                                                        theme::badge(ui, tone, badge_txt);
                                                    });
                                                    let disabled_reason = unused_outfit_disabled_reason(
                                                        has_catalog,
                                                        is_selected,
                                                        card.tier.as_str(),
                                                        card.conversion.is_some(),
                                                        card.profiles_owned,
                                                        card.profiles_free,
                                                    );
                                                    if let Some(reason) = disabled_reason {
                                                        ui.label(
                                                            egui::RichText::new(reason)
                                                                .small()
                                                                .color(theme::WARNING_FG),
                                                        );
                                                    }
                                                    let btn_label = if is_selected { "コーデに追加済" } else { "衣装に追加" };
                                                    if ui.add_enabled(
                                                        !is_selected && disabled_reason.is_none(),
                                                        egui::Button::new(btn_label),
                                                    )
                                                    .on_hover_text(if card.evidence.is_empty() { "コーデに追加" } else { card.evidence.as_str() })
                                                    .on_disabled_hover_text(if is_selected {
                                                        "すでにコーデに入っています"
                                                    } else {
                                                        disabled_reason.unwrap_or("現在追加できません")
                                                    })
                                                    .clicked()
                                                    {
                                                        add = Some(index);
                                                    }
                                                });
                                            });
                                        });
                                    }
                                });
                            });
                            if let Some(index) = add {
                                let chosen = outfit_cards[index].clone();
                                self.apply_outfit_suggestion_card(&chosen);
                            }
                        }

                        ui.add_space(theme::SPACE_2);
                        let av_key = self.avatar.as_deref();
                        let filtered_free: Vec<&FreeBoothCandidate> = self
                            .catalog
                            .free_booth_candidates
                            .iter()
                            .filter(|c| {
                                if self.free_show_all {
                                    true
                                } else if let Some(k) = av_key {
                                    c.matched_avatar_keys.iter().any(|mk| mk == k)
                                } else {
                                    c.discovery_class == "matched_owned_avatar" || c.discovery_class == "free_avatar"
                                }
                            })
                            .collect();
                        let free_header = if self.free_show_all {
                            format!("無料 BOOTH 対応候補（全{}件）", self.catalog.free_booth_candidates.len())
                        } else {
                            format!(
                                "無料 BOOTH 対応候補（該当 {}件 / 全{}件）",
                                filtered_free.len(),
                                self.catalog.free_booth_candidates.len()
                            )
                        };
                        egui::CollapsingHeader::new(free_header)
                            .id_salt("free-booth-discovery")
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.checkbox(&mut self.free_show_all, "すべての無料候補を表示")
                                    .on_hover_text("オフでは選択アバター対応の商品を表示します。");
                                if let Some(err) = &self.catalog.free_catalog_error {
                                    theme::badge(ui, theme::Tone::Warning, &format!("▲ {err}"));
                                }
                                let shown_free: Vec<&FreeBoothCandidate> = filtered_free.into_iter().take(24).collect();
                                if shown_free.is_empty() {
                                    ui.label(
                                        egui::RichText::new("条件に合う未所持の無料候補はありません。")
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                } else {
                                    egui::ScrollArea::horizontal().id_salt("free-booth-strip").show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            for cand in shown_free {
                                                theme::card_frame(cand.matched_count > 0).show(ui, |ui| {
                                                    ui.set_width(210.0);
                                                    ui.horizontal_top(|ui| {
                                                        if !cand.thumbnail_url.is_empty() && is_safe_booth_image_url(&cand.thumbnail_url) {
                                                            ui.add(egui::Image::new(cand.thumbnail_url.clone()).fit_to_exact_size(egui::vec2(52.0, 52.0)));
                                                        }
                                                        ui.vertical(|ui| {
                                                            ui.add(egui::Label::new(egui::RichText::new(&cand.title).strong().small()).truncate())
                                                                .on_hover_text(&cand.title);
                                                            ui.horizontal_wrapped(|ui| {
                                                                theme::badge(ui, theme::Tone::Success, "¥0");
                                                                if cand.quest_compatible {
                                                                    theme::badge(ui, theme::Tone::Accent, "Quest");
                                                                }
                                                            });
                                                            let compat_hint = if !cand.matched_avatar_names.is_empty() {
                                                                cand.matched_avatar_names.join(", ")
                                                            } else if !cand.compatible_avatars.is_empty() {
                                                                cand.compatible_avatars.iter().take(2).cloned().collect::<Vec<_>>().join(", ")
                                                            } else {
                                                                cand.author.clone()
                                                            };
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(format!("♥ {} · {compat_hint}", cand.like_count))
                                                                        .small()
                                                                        .color(theme::MUTED_FOREGROUND),
                                                                )
                                                                .truncate(),
                                                            );
                                                            if is_safe_booth_item_url(&cand.booth_url) {
                                                                ui.hyperlink_to("BOOTHで見る →", &cand.booth_url);
                                                            }
                                                            if parse_booth_item_url(&cand.booth_url).is_ok() {
                                                                if ui.small_button("DLを予約")
                                                                    .on_hover_text("この無料候補を download-queue.json に予約します（通信・ダウンロードは自動で行いません）。")
                                                                    .clicked()
                                                                {
                                                                    free_reserve_request = Some((
                                                                        cand.booth_url.clone(),
                                                                        Some(cand.title.clone()),
                                                                    ));
                                                                }
                                                            }
                                                        });
                                                    });
                                                });
                                            }
                                        });
                                    });
                                }
                            });
                        if let Some((url, title)) = free_reserve_request {
                            self.reserve_download(&url, title.as_deref());
                        }
                    }

                    CenterTab::Prefabs => {
                        ui.heading("Prefab調整");
                        if self.avatar.is_none() {
                            ui.label(
                                egui::RichText::new("右のクローゼットからアバターを選ぶと、カード形式でPrefab候補が表示されます。")
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new("候補が1件の商品や過去に使用した商品は自動で選ばれています。別バリエーションや素体専用Prefabに変えたいときだけ選択してください。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        }
                        ui.add_space(theme::SPACE_1);
                        ui.add_enabled_ui(has_catalog, |ui| {
                            if let Some(key) = self.avatar.clone() {
                                self.choose_package_prefab(ui, &key, true);
                            }
                            for key in self.items.clone() {
                                self.choose_package_prefab(ui, &key, false);
                            }
                        });
                    }
                }
            });
        });
        self.show_review_confirmation(ctx);
    }

    fn show_review_confirmation(&mut self, ctx: &egui::Context) {
        if !self.review_confirm_open {
            return;
        }
        let selected = self.review_selected_ids.clone();
        let validation = build_review_confirmation(&self.catalog, &selected);
        let busy = self.child.is_some() || self.retry_at.is_some();
        let can_launch = self.ready && !busy;
        let mut close = false;
        let mut confirm = false;
        let mut remove_id: Option<String> = None;
        let mut clear_selection = false;
        let catalog_uploads = self.catalog.uploads.clone();
        let preview_loader = &mut self.preview_loader;
        egui::Window::new("VRChat送信対象の確認")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(560.0);
                match &validation {
                    Ok(targets) => {
                        ui.label(
                            egui::RichText::new(format!("送信対象: {}件", targets.len())).strong(),
                        );
                        if targets.len() > 1 {
                            ui.label(
                                egui::RichText::new(format!(
                                    "複数件 ({}件) を明示的に選択しています。UnityのCAUで開始する前に、対象件数を確認してください。",
                                    targets.len()
                                ))
                                .color(theme::WARNING_FG),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new("選択した1件だけをUnity (CAU) へ渡します。")
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        }
                        ui.add_space(theme::SPACE_1);
                        for target in targets {
                            theme::card_frame(false).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    match preview_loader.get_or_request_variant_angle(
                                        &target.selection_id,
                                        "front",
                                        true,
                                    ) {
                                        PreviewLookup::Ready(texture) => {
                                            ui.add(egui::Image::new((
                                                texture,
                                                egui::vec2(96.0, 96.0),
                                            )));
                                        }
                                        _ => {
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(96.0, 96.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                egui::CornerRadius::same(theme::RADIUS),
                                                theme::SURFACE_ALT,
                                            );
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                "画像なし",
                                                egui::FontId::proportional(11.0),
                                                theme::MUTED_FOREGROUND,
                                            );
                                        }
                                    }
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(&target.display_name).strong(),
                                        );
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "公開範囲: {}",
                                                target.visibility
                                            ))
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                        );
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "対象Platform: {}",
                                                target.platforms
                                            ))
                                            .small()
                                            .color(theme::MUTED_FOREGROUND),
                                        );
                                        if ui.button("送信対象から外す").clicked() {
                                            remove_id = Some(target.selection_id.clone());
                                        }
                                    });
                                });
                            });
                            if let Some(row) = catalog_uploads
                                .iter()
                                .find(|row| row["selection_id"].as_str() == Some(target.selection_id.as_str()))
                            {
                                render_upload_validation_warnings(ui, row);
                            }
                            ui.add_space(theme::SPACE_1);
                        }
                        ui.label(
                            egui::RichText::new("Unityで4アングル画像・設定・公開範囲を確認し、CAUのStart Uploadはご本人が操作してください。")
                                .small()
                                .color(theme::MUTED_FOREGROUND),
                        );
                        render_vrchat_sdk_login_steps(ui);
                        ui.add_space(theme::SPACE_2);
                        let label = if targets.len() == 1 {
                            "この1件を確認してUnity (CAU) を開く".to_owned()
                        } else {
                            format!("この{}件を確認してUnity (CAU) を開く", targets.len())
                        };
                        if ui
                            .add_enabled(can_launch, theme::primary_button(&label))
                            .clicked()
                        {
                            confirm = true;
                        }
                    }
                    Err(message) => {
                        ui.label(
                            egui::RichText::new("送信対象を確認できません")
                                .strong()
                                .color(theme::DANGER_FG),
                        );
                        ui.label(egui::RichText::new(message).color(theme::DANGER_FG));
                        if !selected.is_empty() {
                            ui.label(
                                egui::RichText::new(format!("現在の選択: {}件", selected.len()))
                                    .small()
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            if ui.button("選択をクリア").clicked() {
                                clear_selection = true;
                            }
                        }
                    }
                }
                ui.add_space(theme::SPACE_1);
                if ui.button("キャンセル").clicked() {
                    close = true;
                }
            });
        if let Some(id) = remove_id {
            self.review_selected_ids.retain(|x| x != &id);
            self.set_status_idle("送信対象から外しました。");
        }
        if clear_selection {
            self.review_selected_ids.clear();
            self.set_status_idle("送信対象の選択をクリアしました。");
        }
        if close {
            self.review_confirm_open = false;
        }
        if confirm {
            // Revalidate against the latest loaded catalog immediately before launch.
            match build_review_confirmation(&self.catalog, &self.review_selected_ids) {
                Ok(targets) => {
                    let ids: Vec<String> =
                        targets.iter().map(|t| t.selection_id.clone()).collect();
                    self.last_open_review_ids = ids.clone();
                    let args = open_review_task_args(&ids);
                    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
                    match self.start_task("open-review", &args_ref) {
                        Ok(()) => {
                            self.review_confirm_open = false;
                            let msg = if ids.len() == 1 {
                                "選択した1件を確認してUnity (CAU) を起動中…".to_owned()
                            } else {
                                format!(
                                    "選択した{}件を確認してUnity (CAU) を起動中…",
                                    ids.len()
                                )
                            };
                            self.set_status_running(msg);
                        }
                        Err(e) => self.set_status_error(e),
                    }
                }
                Err(e) => self.set_status_error(e),
            }
        }
    }
}

fn install_japanese_font(ctx: &egui::Context) -> bool {
    let candidates = std::env::var_os("WINDIR")
        .into_iter()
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
    let korean = std::env::var_os("WINDIR")
        .map(|root| PathBuf::from(root).join("Fonts/malgun.ttf"))
        .into_iter()
        .chain([
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/System/Library/Fonts/AppleSDGothicNeo.ttc"),
        ]);
    for (name, path) in candidates.map(|p| ("local-japanese", p)).chain(korean.map(|p| ("local-korean", p))) {
        if fonts.font_data.contains_key(name) {
            continue;
        }
        if let Ok(bytes) = fs::read(path) {
            let name = name.to_owned();
            fonts.font_data.insert(name.clone(), egui::FontData::from_owned(bytes).into());
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(name.clone());
            }
            loaded = true;
        }
    }
    if loaded {
        ctx.set_fonts(fonts);
    }
    loaded
}

fn try_run_cli_subcommand() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    let sub = args.next()?;
    match sub.as_str() {
        "--run-dbt-pipeline" => {
            let mut data_root: Option<PathBuf> = None;
            let mut vrcatalogue_root: Option<PathBuf> = None;
            let mut vrcatalogue_ready = false;
            let mut compatibility_ready = false;
            let mut db_path: Option<PathBuf> = None;
            while let Some(flag) = args.next() {
                let Some(val) = args.next() else {
                    eprintln!("Missing value for {flag}");
                    return Some(2);
                };
                match flag.as_str() {
                    "--data-root" => data_root = Some(PathBuf::from(val)),
                    "--vrcatalogue-root" => vrcatalogue_root = Some(PathBuf::from(val)),
                    "--vrcatalogue-ready" => vrcatalogue_ready = val == "1" || val.eq_ignore_ascii_case("true"),
                    "--compatibility-ready" => compatibility_ready = val == "1" || val.eq_ignore_ascii_case("true"),
                    "--db-path" => db_path = Some(PathBuf::from(val)),
                    other => {
                        eprintln!("Unknown flag: {other}");
                        return Some(2);
                    }
                }
            }
            let Some(data_root) = data_root else {
                eprintln!("--data-root is required");
                return Some(2);
            };
            let cfg = dbt_pipeline::PipelineConfig {
                vrcatalogue_root: vrcatalogue_root.unwrap_or_else(|| data_root.join("vrcatalogue")),
                data_root,
                vrcatalogue_ready,
                compatibility_ready,
                db_path,
            };
            match dbt_pipeline::run_pipeline(&cfg) {
                Ok(report) => {
                    println!("{}", serde_json::to_string(&report).unwrap_or_default());
                    Some(0)
                }
                Err(err) => {
                    eprintln!("{err}");
                    Some(1)
                }
            }
        }
        "--task" => {
            let task_args: Vec<String> = args.collect();
            let cwd = std::env::current_dir().ok();
            let exe = std::env::current_exe().ok();
            let root = match resolve_app_root(cwd, exe) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("stopped: {e}");
                    return Some(1);
                }
            };
            Some(kaihen_runtime::run_cli_task(&root, &task_args))
        }
        "--dump-duckdb-json" => {
            let Some(db_path) = args.next().map(PathBuf::from) else {
                eprintln!("--dump-duckdb-json requires <db_path>");
                return Some(2);
            };
            match dbt_pipeline::export_table_snapshots_json(&db_path) {
                Ok(snap) => {
                    println!("{snap}");
                    Some(0)
                }
                Err(err) => {
                    eprintln!("{err}");
                    Some(1)
                }
            }
        }
        _ => None,
    }
}

fn main() -> eframe::Result<()> {
    if let Some(code) = try_run_cli_subcommand() {
        std::process::exit(code);
    }
    let root = resolve_app_root(std::env::current_dir().ok(), std::env::current_exe().ok())
        .unwrap_or_else(|msg| {
            eprintln!("{msg}");
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("KaihenFactory 起動エラー")
                .set_description(&msg)
                .show();
            std::process::exit(1);
        });
    let panic_root = root.clone();
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let report = format!(
            "KaihenFactory {} GUI panic\n{info}\n\nBacktrace:\n{bt}\n",
            env!("CARGO_PKG_VERSION")
        );
        write_panic_report(&panic_root, &report);
        prev_hook(info);
    }));
    let lock_dir = root.join(".kaihenfactory");
    if let Err(e) = fs::create_dir_all(&lock_dir) {
        eprintln!("GUIロックの保存先を作成できません: {e}");
        std::process::exit(1);
    }
    let _gui_lock = match fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_dir.join("gui.lock"))
    {
        Ok(file) => file,
        Err(e) => {
            eprintln!("GUIロックを開けません: {e}");
            std::process::exit(1);
        }
    };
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
            .with_inner_size([1320.0, 840.0])
            .with_min_inner_size([840.0, 520.0])
            .with_resizable(true),
        ..Default::default()
    };
    eframe::run_native(
        "KaihenFactory",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            let japanese = install_japanese_font(&cc.egui_ctx);
            let mut app = App::new(root, cc.egui_ctx.clone());
            if !japanese {
                eprintln!("Japanese system font not found; install Meiryo or Noto Sans CJK.");
                if app.status.is_empty() {
                    app.status = "Japanese system font not found. Install Meiryo or Noto Sans CJK.".into();
                }
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_product(key: &str, name: &str, role: &str, id: Option<&str>, listed: Vec<&str>) -> Product {
        Product {
            product_key: key.to_owned(),
            name: name.to_owned(),
            product_id: id.map(str::to_owned),
            product_type: Some("3D衣装".into()),
            selection_role: Some(role.into()),
            selection_action: match role {
                "avatar" => "select_avatar",
                "clothing" | "hair" | "accessory" | "item" => "toggle_item",
                _ => "none",
            }.into(),
            can_select_avatar: role == "avatar",
            can_add_item: matches!(role, "clothing" | "hair" | "accessory" | "item"),
            can_remove_item: true,
            selection_block_reason: None,
            selection_status: "適合未確認".into(),
            card_subtitle: "衣装・靴".into(),
            listed_outfit_count: 0,
            image_uri: None,
            packages: vec![PackageCandidate {
                source: "b1/test.unitypackage".into(),
                sha256: "a".repeat(64),
                prefabs: vec![PrefabCandidate {
                    guid: "b".repeat(32),
                    path: "Assets/Test.prefab".into(),
                    preview_png: Some(false),
                    role_hint: Some("unknown".into()),
                    ..Default::default()
                }],
                inspection_error: None,
            }],
            previous_avatar: None,
            last_avatar: None,
            previous_item: None,
            single_prefab: None,
            default_avatar_prefab: None,
            default_item_prefab: None,
            triggers_base_clothing_strip: Some(role == "clothing"),
            strip_trigger_prefab_guids: if role == "clothing" { vec!["b".repeat(32)] } else { vec![] },
            known_combinations: None,
            listed_avatar_product_ids: listed.into_iter().map(str::to_owned).collect(),
            added_at_ns: 0,
        }
    }

    #[test]
    fn workspace_validation_rejects_traversal() {
        assert_eq!(workspace(&json!({"workspace": "KaihenFactory/default"})), Some("KaihenFactory/default"));
        assert_eq!(workspace(&json!({"workspace": "../escape"})), None);
        assert_eq!(workspace(&json!({"workspace": "onlyone"})), None);
        assert_eq!(workspace(&json!({"workspace": "a/b/c"})), None);
    }

    #[test]
    fn url_safety_allowlist() {
        assert!(is_safe_booth_item_url("https://booth.pm/ja/items/12345"));
        assert!(!is_safe_booth_item_url("http://booth.pm/ja/items/12345"));
        assert!(!is_safe_booth_item_url("https://evil.example/12345"));
        assert!(is_safe_booth_image_url("https://booth.pximg.net/c/620x620/x.jpg"));
        assert!(!is_safe_booth_image_url("javascript:alert(1)"));
    }

    #[test]
    fn filter_and_search_cache_behaves_deterministically() {
        let products = vec![
            sample_product("local:b1", "Miko Avatar", "avatar", Some("1001"), vec![]),
            sample_product("local:b2", "Miko Dress", "clothing", Some("2001"), vec!["1001"]),
            sample_product("local:b3", "Other Dress", "clothing", Some("2002"), vec!["9999"]),
            sample_product("local:b4", "Hidden Misc", "excluded", Some("3001"), vec![]),
        ];
        let idx: Vec<_> = products.iter().map(ProductSearchEntry::from_product).collect();

        assert_eq!(filter_product_indices(&products, &idx, "candidates", false, None, ""), vec![0, 1, 2]);
        assert_eq!(filter_product_indices(&products, &idx, "clothing", true, Some("1001"), ""), vec![1]);
        assert_eq!(filter_product_indices(&products, &idx, "candidates", false, None, "dress"), vec![1, 2]);
        assert_eq!(filter_product_indices(&products, &idx, "excluded", false, None, ""), vec![3]);
    }

    #[test]
    fn products_without_prefabs_remain_visible_but_cannot_be_selected() {
        let mut product = sample_product("local:b4252664", "New NecoMaid", "avatar", Some("4252664"), vec![]);
        product.packages.clear();
        product.can_select_avatar = false;
        product.selection_block_reason = Some("UnityPackage未取得".into());

        assert!(!product.in_filter("candidates"));
        assert!(product.in_filter("wait"));
        assert!(!product.can_avatar());
        assert!(!product.can_item());
        assert_eq!(product.selection_block_reason.as_deref(), Some("UnityPackage未取得"));
    }

    #[test]
    fn listed_only_default_requires_available_listed_outfits() {
        let mut avatar = sample_product("local:b1", "Miko Avatar", "avatar", Some("1001"), vec![]);
        assert!(!default_listed_only(true, Some(&avatar)));
        avatar.listed_outfit_count = 1;
        assert!(default_listed_only(true, Some(&avatar)));
        assert!(!default_listed_only(false, Some(&avatar)));
        assert!(!default_listed_only(true, None));
    }

    #[test]
    fn cached_flags_counts_uploads_and_open_issues() {
        let mut catalog = Catalog::default();
        catalog.uploads = vec![
            json!({"state": "pending"}),
            json!({"state": "stopped"}),
            json!({"state": "cau_registered"}),
            json!({"state": "upload_confirmed_cau"}),
        ];
        catalog.issues = vec![
            json!({"state": "open"}),
            json!({"state": "resolved"}),
        ];
        catalog.overview = vec![
            json!({"metric": "upload_group", "category": "pending", "count": 1}),
            json!({"metric": "upload_group", "category": "attention", "count": 1}),
            json!({"metric": "upload_group", "category": "cau_registered", "count": 1}),
            json!({"metric": "upload_group", "category": "confirmed", "count": 1}),
            json!({"metric": "issue_state", "category": "open", "count": 1}),
            json!({"metric": "issue_kind", "category": "warning", "count": 0}),
            json!({"metric": "issue_kind", "category": "actionable", "count": 1}),
        ];
        let tmp = tempfile::tempdir().unwrap();
        let flags = compute_cached_flags(&catalog, tmp.path(), tmp.path(), &json!({}), false);
        assert_eq!(flags.upload_counts, [1, 1, 1, 1]);
        assert!(flags.needs_attention);
        assert_eq!(flags.open_actionable_issue_count, 1);
    }

    #[test]
    fn mochifitter_url_and_profile_pair_helpers_handle_external_and_pair_edits() {
        assert!(is_safe_https_url("https://docs.google.com/spreadsheets/d/abc"));
        assert!(!is_safe_https_url("http://docs.google.com/spreadsheets/d/abc"));
        assert!(!is_safe_https_url("https://bad host/file"));
        let profiles = [
            json!({"profile_id": "195", "reverse": true, "forward": false}),
            json!({"profile_id": "368", "reverse": false, "forward": true}),
            json!({"profile_id": "700", "reverse": true, "forward": true}),
        ];
        let choose = |existing, source, id| update_profile_pair(existing, source, id, &profiles);
        let source_first = choose("", true, "195");
        let target_first = choose("", false, "368");
        assert_eq!(source_first, "195->");
        assert_eq!(target_first, "->368");
        assert_eq!(choose(&source_first, false, "368"), "195->368");
        assert_eq!(choose(&target_first, true, "195"), "195->368");
        assert_eq!(choose(&target_first, false, "315"), "->315");
        assert_eq!(choose("195->368", true, "196"), "196->368");
        assert_eq!(choose("195->368", false, "315"), "195->315");
        assert_eq!(choose("195", false, "368"), "195->368");
        assert_eq!(choose("368", true, "195"), "195->368");
        assert_eq!(choose("700", false, "368"), "700->368");
    }

    #[test]
    fn serialize_modifications_validates_paths_and_overrides() {
        let mut bs = OverrideDraft::new(OverrideKind::BlendShape);
        bs.name = "BreastSmall".into();
        bs.value = 50.0;
        let mut mat = OverrideDraft::new(OverrideKind::MaterialColor);
        mat.target_path = "Outfit/Body".into();
        mat.color = [255, 128, 0, 255];

        let (rems, floor, ovs) = serialize_modifications("BaseDress, Shoes", true, 0.05, &[bs, mat]).unwrap();
        assert_eq!(rems, vec!["BaseDress", "Shoes"]);
        assert_eq!(floor, Some(0.05));
        assert_eq!(ovs.len(), 2);
        assert_eq!(ovs[0]["kind"], "blendshape");
        assert_eq!(ovs[1]["kind"], "material_color");

        assert!(serialize_modifications("../escape", false, 0.0, &[]).is_err());
        assert!(serialize_modifications("", true, 5.0, &[]).is_err());
        assert!(serialize_modifications("", false, 0.0, &[OverrideDraft::new(OverrideKind::BlendShape)]).is_err());
    }

    #[test]
    fn restored_prefab_hints_follow_the_selected_archive_version() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("config.json"), r#"{"paths": {}, "workspace": "KaihenFactory/default"}"#).unwrap();
        let mut app = App::new(root.path().to_path_buf(), egui::Context::default());
        let mut product = sample_product("local:b1", "Versioned Outfit", "clothing", Some("1"), vec![]);
        let older = &mut product.packages[0];
        older.prefabs[0].blendshapes = vec!["OldShape".into()];
        let mut newer = older.clone();
        newer.sha256 = "c".repeat(64);
        newer.prefabs[0].blendshapes = vec!["NewShape".into()];
        let binding = SelectedPrefab {
            guid: newer.prefabs[0].guid.clone(),
            package: Some(json!({"source": newer.source, "sha256": newer.sha256})),
        };
        app.selections.insert(product.product_key.clone(), binding);
        product.packages.push(newer);
        app.catalog.products.push(product);

        assert_eq!(app.selected_prefab_info("local:b1").unwrap().blendshapes, ["NewShape"]);
        app.catalog.products[0].packages.reverse();
        assert_eq!(app.selected_prefab_info("local:b1").unwrap().blendshapes, ["NewShape"]);
        app.selections.get_mut("local:b1").unwrap().package = None;
        assert!(app.selected_prefab_info("local:b1").is_none());
        let selected_archive = &app.catalog.products[0].packages[0];
        app.selections.get_mut("local:b1").unwrap().package =
            Some(json!({"source": selected_archive.source, "sha256": selected_archive.sha256}));
        app.catalog.products[0].packages.remove(0);
        assert!(app.selected_prefab_info("local:b1").is_none());
        app.selections.get_mut("local:b1").unwrap().package = None;
        assert_eq!(app.selected_prefab_info("local:b1").unwrap().blendshapes, ["OldShape"]);
    }

    #[test]
    fn mixed_outfit_explains_missing_conversion_characters_before_reservation() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("config.json"), r#"{"paths": {}, "workspace": "KaihenFactory/default"}"#).unwrap();
        let mut app = App::new(root.path().to_path_buf(), egui::Context::default());
        app.ready = true;
        app.avatar = Some("avatar".into());
        app.items = vec!["native".into(), "converted".into()];
        for key in ["avatar", "native", "converted"] {
            app.selections.insert(key.into(), SelectedPrefab { guid: key.into(), package: None });
        }
        app.compatible = true;
        for (source, target, missing) in [
            (" ", "", Some("変換元と変換先")),
            ("", "inaba", Some("変換元")),
            ("shinano", " ", Some("変換先")),
            ("shinano", "inaba", None),
        ] {
            let draft = ItemFitDraft {
                fit_mode: FitMode::MochiFitter,
                source_character: source.into(),
                target_character: target.into(),
                ..Default::default()
            };
            assert_eq!(draft.missing_conversion_characters(), missing);
            app.item_fits.insert("converted".into(), draft);
            assert_eq!(app.selection_source(), missing.is_none().then_some("mochifitter"));
        }
        assert_eq!(ItemFitDraft::default().missing_conversion_characters(), None);
        assert_eq!(app.effective_item_fit("native").fit_mode, FitMode::Native);
    }

    #[test]
    fn mixed_mochifitter_restore_does_not_bleed_profile_id_across_items() {
        let item_mf_with_pid = json!({
            "fit_mode": "mochifitter",
            "source_character": "shinano",
            "target_character": "inaba",
            "profile_id": "520->195"
        });
        let item_mf_no_pid = json!({
            "fit_mode": "mochifitter",
            "source_character": "manuka",
            "target_character": "inaba",
            "profile_id": ""
        });
        let item_native = json!({"fit_mode": "native"});
        let fit0 = resolve_restored_item_fit(&item_mf_with_pid, true, "mochifitter", "shinano", "inaba", "520->195");
        let fit1 = resolve_restored_item_fit(&item_mf_no_pid, true, "mochifitter", "shinano", "inaba", "520->195");
        let fit2 = resolve_restored_item_fit(&item_native, true, "mochifitter", "shinano", "inaba", "520->195");
        assert_eq!(fit0.profile_id, "520->195");
        assert_eq!(fit1.profile_id, "");
        assert_eq!(fit1.source_character, "manuka");
        assert_eq!(fit2, ItemFitDraft::default());

        let legacy_item = json!({"product_key": "local:b201"});
        let legacy_fit = resolve_restored_item_fit(&legacy_item, false, "mochifitter", "shinano", "milltina", "520->911");
        assert_eq!(legacy_fit.fit_mode, FitMode::MochiFitter);
        assert_eq!(legacy_fit.profile_id, "520->911");
    }

    #[test]
    fn lock_diagnostics_and_action_required_classification_work() {
        let diag = extract_lock_owner_diagnostics(
            "KaihenFactory 0.1.0 | task: create-avatar\nblocked: 別の処理が実行中です (pid=1234 (running), command=refresh-catalog)\n",
        );
        assert!(diag.contains("別の処理が実行中"));
        assert!(!diag.contains("pid="));
        assert!(!diag.contains("command="));
        assert!(!diag.contains("refresh-catalog"));
        // English lock diagnostics from legacy producers are sanitized but not
        // masked by translation on live paths.
        let english_diag = extract_lock_owner_diagnostics(
            "KaihenFactory 0.1.0 | task: create-avatar\nblocked: another local writer holds the lock (pid=1234 (running), command=refresh-catalog)\n",
        );
        assert!(english_diag.contains("another local writer holds the lock"));
        assert!(!english_diag.contains("別の処理が実行中"));
        assert!(!english_diag.contains("pid="));
        assert!(!english_diag.contains("command="));
        let fallback = extract_lock_owner_diagnostics("KaihenFactory 0.1.0 | task: create-avatar\n");
        assert_eq!(fallback, "別の処理が実行中です。完了してから再試行してください。");

        assert!(is_blocking_action_required_upload(&json!({"state": "compatibility_unconfirmed"})));
        assert!(is_blocking_action_required_upload(&json!({"state": "stopped"})));
        assert!(is_blocking_action_required_upload(&json!({"state": "output_missing"})));
        assert!(is_blocking_action_required_upload(&json!({
            "state": "upload_review_required",
            "display_status_label": "Unityで確認"
        })));
        assert!(!is_blocking_action_required_upload(&json!({
            "state": "upload_review_required",
            "display_status_label": "外観要確認"
        })));
        assert!(!is_blocking_action_required_upload(&json!({"state": "cau_registered"})));
        assert!(!is_blocking_action_required_upload(&json!({"state": "pending"})));
        assert!(!is_blocking_action_required_upload(&json!({"state": "cancelled"})));
        assert!(!is_blocking_action_required_upload(&json!({"state": "dismissed"})));
    }

    #[test]
    fn reedit_of_unconfirmed_request_preserves_supersedes_selection_id() {
        let root = tempfile::tempdir().unwrap();
        let workspace_parent = root.path().join("ws");
        let unity_proj = workspace_parent.join("KaihenFactory/default");
        fs::create_dir_all(unity_proj.join(".kaihenfactory/requests")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": workspace_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        let mut app = App::new(root.path().to_path_buf(), egui::Context::default());
        app.ready = true;
        let av = sample_product("local:b1", "Avatar A", "avatar", Some("1001"), vec![]);
        let cloth = sample_product("local:b2", "Outfit B", "clothing", Some("2001"), vec!["1001"]);
        app.catalog.products = vec![av, cloth];

        let old_id = "11111111-2222-3333-4444-555555555555";
        let old_req = json!({
            "selection_id": old_id,
            "avatar_product_key": "local:b1",
            "avatar_prefab_guid": "b".repeat(32),
            "avatar_package": {"source": "b1/test.unitypackage", "sha256": "a".repeat(64)},
            "items": [{
                "product_key": "local:b2",
                "prefab_guid": "b".repeat(32),
                "package": {"source": "b1/test.unitypackage", "sha256": "a".repeat(64)},
                "fit_mode": "native",
                "remove_objects": []
            }],
            "avatar_name": "Retry Me",
            "platforms": ["windows"],
            "visibility": "private",
            "upload_mode": "new",
            "fit_mode": "native"
        });

        app.restore_selection_for_reedit(&old_req, Some("cau_registered")).unwrap();
        assert_eq!(app.superseding_selection_id, None);

        app.restore_selection_for_reedit(&old_req, Some("compatibility_unconfirmed")).unwrap();
        assert_eq!(app.superseding_selection_id.as_deref(), Some(old_id));
        app.compatible = true;
        let (new_id, _) = app.save_selection().unwrap();
        let saved_raw = fs::read_to_string(
            unity_proj.join(".kaihenfactory/requests").join(format!("{new_id}.json")),
        )
        .unwrap();
        let saved_json: Value = serde_json::from_str(&saved_raw).unwrap();
        assert_eq!(saved_json["supersedes_selection_id"].as_str(), Some(old_id));
        assert_eq!(app.superseding_selection_id, None);
    }

    #[test]
    fn reopening_saved_chain_restores_outfit_step3_check_and_tryon_action() {
        let root = tempfile::tempdir().unwrap();
        let workspace_parent = root.path().join("ws");
        let unity_proj = workspace_parent.join("KaihenFactory/default");
        fs::create_dir_all(unity_proj.join(".kaihenfactory/requests")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": "",
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        let mut app = App::new(root.path().to_path_buf(), egui::Context::default());
        app.ready = true;
        app.paths = ["booth".into(), workspace_parent.to_string_lossy().into_owned()];
        let av = sample_product("local:b1", "Avatar A", "avatar", Some("1001"), vec![]);
        let cloth = sample_product("local:b2", "Outfit B", "clothing", Some("2001"), vec!["1001"]);
        app.catalog.products = vec![av, cloth];

        let old_id = "11111111-2222-3333-4444-555555555555";
        let old_req = json!({
            "selection_id": old_id,
            "avatar_product_key": "local:b1",
            "avatar_prefab_guid": "b".repeat(32),
            "avatar_package": {"source": "b1/test.unitypackage", "sha256": "a".repeat(64)},
            "items": [{
                "product_key": "local:b2",
                "prefab_guid": "b".repeat(32),
                "package": {"source": "b1/test.unitypackage", "sha256": "a".repeat(64)},
                "fit_mode": "native",
                "remove_objects": []
            }],
            "avatar_name": "Saved Chain",
            "platforms": ["windows"],
            "visibility": "private",
            "upload_mode": "new",
            "fit_mode": "native",
            "compatibility_confirmed": true,
            "compatibility_source": "manual"
        });

        app.restore_selection_for_reedit(&old_req, Some("stopped")).unwrap();
        assert_eq!(app.items, vec!["local:b2"]);
        assert!(app.compatible, "saved Step 3 confirmation must be restored");
        assert_eq!(app.selection_source(), Some("manual"));
        assert_eq!(app.action_disabled_reason(), None);
        assert_eq!(app.superseding_selection_id.as_deref(), Some(old_id));

        let (new_id, _) = app.save_selection().unwrap();
        let saved_raw = fs::read_to_string(
            unity_proj.join(".kaihenfactory/requests").join(format!("{new_id}.json")),
        )
        .unwrap();
        let saved_json: Value = serde_json::from_str(&saved_raw).unwrap();
        assert_eq!(saved_json["compatibility_confirmed"], true);
        assert_eq!(saved_json["compatibility_source"], "manual");

        let mut reopened = App::new(root.path().to_path_buf(), egui::Context::default());
        reopened.ready = true;
        reopened.paths = ["booth".into(), workspace_parent.to_string_lossy().into_owned()];
        reopened.catalog.products = app.catalog.products.clone();
        reopened.restore_selection_for_reedit(&saved_json, Some("pending")).unwrap();
        assert_eq!(reopened.avatar.as_deref(), Some("local:b1"));
        assert_eq!(reopened.items, vec!["local:b2"]);
        assert!(reopened.selections.contains_key("local:b1"));
        assert!(reopened.selections.contains_key("local:b2"));
        assert!(reopened.compatible, "reopened saved chain must keep Step 3 checked");
        assert_eq!(reopened.selection_source(), Some("manual"));
        assert_eq!(reopened.action_disabled_reason(), None);
    }

    fn relative_luminance(c: egui::Color32) -> f64 {
        let lin = |ch: u8| {
            let s = ch as f64 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast_ratio(a: egui::Color32, b: egui::Color32) -> f64 {
        let (l1, l2) = {
            let la = relative_luminance(a);
            let lb = relative_luminance(b);
            if la >= lb { (la, lb) } else { (lb, la) }
        };
        (l1 + 0.05) / (l2 + 0.05)
    }

    #[test]
    fn design_tokens_meet_wcag_aa_contrast_and_design_contract() {
        assert_eq!(theme::DESIGN_SHA.len(), 40);
        assert_eq!(theme::SHADOW_OPACITY, 0.0);
        assert!(theme::CONTROL_HEIGHT >= 24.0);
        for (name, fg, bg) in [
            ("foreground/canvas", theme::FOREGROUND, theme::CANVAS),
            ("muted/canvas", theme::MUTED_FOREGROUND, theme::CANVAS),
            ("surface/primary", theme::SURFACE, theme::PRIMARY),
            ("success", theme::SUCCESS_FG, theme::SUCCESS_BG),
            ("warning", theme::WARNING_FG, theme::WARNING_BG),
            ("danger", theme::DANGER_FG, theme::DANGER_BG),
        ] {
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= 4.5,
                "WCAG 2.2 AA contrast failed for {name}: {ratio:.2}:1 (< 4.5:1)"
            );
        }
    }

    #[test]
    fn format_check_setup_output_summarizes_json_and_unipeek() {
        let raw = r#"KaihenFactory 0.1.0 | task: check-setup
{
  "unity_editor": "C:/Unity/Editor/Unity.exe",
  "platform_support": {"windows": true, "quest": true, "ios": false},
  "vpm_missing": [],
  "vpm_ok": true,
  "mochifitter_core_installed": true,
  "unipeek": {"available": true, "source": "PATH"},
  "ok": true
}"#;
        let formatted = format_check_setup_output(raw);
        assert!(formatted.contains("準備完了"));
        assert!(formatted.contains("Windows=OK / Quest=OK / iOS=未導入"));
        assert!(formatted.contains("必要なUnityツール (VPM): OK"));
        assert!(formatted.contains("サムネイル高速化 (unipeek・任意): 利用可能 (PATH)"));
    }

    #[test]
    fn format_check_setup_output_surfaces_cau_playmode_settings() {
        let raw_warn = r#"{
  "unity_editor": "C:/Unity/Editor/Unity.exe",
  "platform_support": {"windows": true, "quest": false, "ios": false},
  "vpm_missing": [],
  "vpm_ok": true,
  "mochifitter_core_installed": true,
  "cau_playmode_settings": {
    "editor_settings_found": true,
    "enter_play_mode_options_enabled": 0,
    "enter_play_mode_options": 0,
    "reload_domain_disabled": false,
    "repaired": false,
    "ok": false
  },
  "ok": true
}"#;
        let formatted_warn = format_check_setup_output(raw_warn);
        assert!(formatted_warn.contains("Reload Domainが有効"));
        assert!(formatted_warn.contains("再同期"));

        let raw_ok = r#"{
  "unity_editor": "C:/Unity/Editor/Unity.exe",
  "platform_support": {"windows": true, "quest": false, "ios": false},
  "vpm_missing": [],
  "vpm_ok": true,
  "mochifitter_core_installed": true,
  "cau_playmode_settings": {
    "editor_settings_found": true,
    "enter_play_mode_options_enabled": 1,
    "enter_play_mode_options": 3,
    "reload_domain_disabled": true,
    "repaired": false,
    "ok": true
  },
  "ok": true
}"#;
        let formatted_ok = format_check_setup_output(raw_ok);
        assert!(formatted_ok.contains("アップロード設定 (Reload Domain無効): OK"));
    }

    #[test]
    fn strip_base_clothing_uses_authoritative_dbt_fields() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("config.json"), r#"{"paths": {}, "workspace": "KaihenFactory/default"}"#).unwrap();
        let mut app = App::new(root.path().to_path_buf(), egui::Context::default());
        let mut prop_item = sample_product("local:b10", "Mixed Item", "item", Some("10"), vec![]);
        prop_item.triggers_base_clothing_strip = Some(true);
        prop_item.strip_trigger_prefab_guids = vec!["1".repeat(32)];
        let hair = sample_product("local:b11", "Hair", "hair", Some("11"), vec![]);
        app.catalog.products = vec![prop_item, hair];

        app.items = vec!["local:b11".into()];
        assert!(!app.has_clothing_item_selected());

        app.items = vec!["local:b10".into()];
        app.selections.insert("local:b10".into(), SelectedPrefab { guid: "2".repeat(32), package: None });
        assert!(!app.has_clothing_item_selected());

        app.selections.insert("local:b10".into(), SelectedPrefab { guid: "1".repeat(32), package: None });
        assert!(app.has_clothing_item_selected());
    }

    #[test]
    fn legacy_catalog_deserializes_and_allows_draft_selection_while_syncing() {
        let root = tempfile::tempdir().unwrap();
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": ws_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        // Pre-b364ed0 catalog.json omitting default_avatar_prefab / triggers_base_clothing_strip / strip_trigger_prefab_guids.
        let legacy_catalog = json!({
            "products": [
                {
                    "product_key": "local:b1",
                    "name": "Legacy Avatar",
                    "product_id": "1001",
                    "product_type": "3Dキャラクター",
                    "selection_role": "avatar",
                    "selection_action": "select_avatar",
                    "can_select_avatar": true,
                    "can_add_item": false,
                    "can_remove_item": true,
                    "is_selectable": true,
                    "selection_block_reason": null,
                    "selection_status": "選択可",
                    "card_subtitle": "アバター",
                    "selectable_prefab_count": 1,
                    "listed_outfit_count": 1,
                    "image_uri": null,
                    "package_count": 1,
                    "packages": [{
                        "source": "b1/av.unitypackage",
                        "sha256": "a".repeat(64),
                        "prefabs": [{"guid": "1".repeat(32), "path": "Assets/Av.prefab"}],
                        "inspection_error": null
                    }],
                    "last_avatar": {"guid": "1".repeat(32), "source": "b1/av.unitypackage", "sha256": "a".repeat(64)},
                    "listed_avatar_product_ids": []
                },
                {
                    "product_key": "local:b2",
                    "name": "Legacy Dress",
                    "product_id": "2001",
                    "product_type": "3D衣装",
                    "selection_role": "clothing",
                    "selection_action": "toggle_item",
                    "can_select_avatar": false,
                    "can_add_item": true,
                    "can_remove_item": true,
                    "is_selectable": true,
                    "selection_block_reason": null,
                    "selection_status": "選択可",
                    "card_subtitle": "衣装・靴",
                    "selectable_prefab_count": 1,
                    "listed_outfit_count": 0,
                    "image_uri": null,
                    "package_count": 1,
                    "packages": [{
                        "source": "b2/dress.unitypackage",
                        "sha256": "c".repeat(64),
                        "prefabs": [{"guid": "2".repeat(32), "path": "Assets/Dress.prefab"}],
                        "inspection_error": null
                    }],
                    "listed_avatar_product_ids": ["1001"]
                }
            ]
        });
        fs::write(
            proj.join("Library/KaihenFactory/catalog.json"),
            legacy_catalog.to_string(),
        )
        .unwrap();

        let mut app = App::new(root.path().to_path_buf(), egui::Context::default());
        app.load_catalog().unwrap();
        app.restore_last_avatar();
        assert!(!app.ready);
        assert_eq!(app.avatar.as_deref(), Some("local:b1"));

        // In-memory draft selection & restore work while ready == false (refresh-catalog running).
        app.items.push("local:b2".into());
        assert!(app.has_clothing_item_selected());
        let proposal = json!({
            "selection_id": "33333333-4444-5555-6666-777777777777",
            "avatar_product_key": "local:b1",
            "avatar_prefab_guid": "1".repeat(32),
            "avatar_package": {"source": "b1/av.unitypackage", "sha256": "a".repeat(64)},
            "items": [{
                "product_key": "local:b2",
                "prefab_guid": "2".repeat(32),
                "package": {"source": "b2/dress.unitypackage", "sha256": "c".repeat(64)},
                "fit_mode": "native",
                "remove_objects": []
            }],
            "actionable_now": true,
            "origin": "scheduled"
        });
        assert!(app.apply_proposal(&proposal).is_ok());

        // Disk writes still fail closed until refresh-catalog confirms ready == true.
        assert!(app.save_selection().is_err());
        assert_eq!(app.selection_source(), None);
    }

    #[test]
    fn startup_helpers_handle_multibyte_ids_exe_root_and_panic_log() {
        assert_eq!(truncate_id_prefix("日本語の長いID文字列", 8), "日本語の長いID");
        assert_eq!(truncate_id_prefix("abcdef123456", 8), "abcdef12");

        let repo = tempfile::tempdir().unwrap();
        fs::write(repo.path().join("mise.toml"), "[tools]\n").unwrap();
        let fake_exe = repo.path().join("target/release/kaihenfactory.exe");
        fs::create_dir_all(fake_exe.parent().unwrap()).unwrap();
        let unrelated = tempfile::tempdir().unwrap();
        assert!(
            resolve_app_root(Some(unrelated.path().to_path_buf()), Some(fake_exe)).unwrap()
                == repo.path()
        );
        // Standalone exe in its own directory (even before config.json is created) is valid
        assert_eq!(
            resolve_app_root(
                Some(unrelated.path().to_path_buf()),
                Some(unrelated.path().join("kaihenfactory.exe"))
            )
            .unwrap(),
            unrelated.path()
        );
        // Unrelated cargo target dir without bundle markers must be rejected
        let broken_target = tempfile::tempdir().unwrap();
        let broken_exe = broken_target.path().join("target/release/kaihenfactory.exe");
        fs::create_dir_all(broken_exe.parent().unwrap()).unwrap();
        assert!(
            resolve_app_root(Some(unrelated.path().to_path_buf()), Some(broken_exe)).is_err(),
            "resolve_app_root must reject target binaries without bundle markers"
        );
        let bundled = tempfile::tempdir().unwrap();
        fs::create_dir_all(bundled.path().join("src/kaihenfactory")).unwrap();
        fs::write(bundled.path().join("src/kaihenfactory/kaihen.py"), "# cli").unwrap();
        assert_eq!(
            resolve_app_root(Some(unrelated.path().to_path_buf()), Some(bundled.path().join("kaihenfactory.exe"))).unwrap(),
            bundled.path()
        );

        write_panic_report(repo.path(), "synthetic panic report");
        assert_eq!(
            fs::read_to_string(repo.path().join("logs/last-gui-crash.log")).unwrap(),
            "synthetic panic report"
        );
    }

    #[test]
    fn paper_theme_forces_light_fills_and_left_panel_never_overflows() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        for variant in [egui::Theme::Light, egui::Theme::Dark] {
            let style = ctx.style_of(variant);
            assert_eq!(style.visuals.panel_fill, theme::CANVAS);
            assert_eq!(style.visuals.window_fill, theme::SURFACE);
            assert_eq!(style.visuals.extreme_bg_color, theme::SURFACE);
            assert!(!style.visuals.dark_mode);
        }

        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("config.json"),
            r#"{"paths": {}, "workspace": "KaihenFactory/default"}"#,
        )
        .unwrap();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        app.show_env_drawer = false;
        let clear = eframe::App::clear_color(&app, &ctx.style().visuals);
        assert_eq!(clear, theme::CANVAS.to_normalized_gamma_f32());

        // Populate long Japanese names and items in Step 2 + issues + public knowledge.
        let av = sample_product(
            "local:b1",
            "とても長いオリジナル3Dアバター名テストモデルVer2.5",
            "avatar",
            Some("1001"),
            vec![],
        );
        let dress = sample_product(
            "local:b2",
            "とても長い衣装商品名テストドレス＆ブーツセット対応版",
            "clothing",
            Some("2001"),
            vec!["1001"],
        );
        let ribbon = sample_product(
            "local:b3",
            "リボン",
            "clothing",
            Some("2002"),
            vec!["1001"],
        );
        app.catalog.products = vec![av, dress, ribbon];
        app.avatar = Some("local:b1".into());
        app.items = vec!["local:b2".into(), "local:b3".into()];
        app.catalog.public_knowledge = vec![json!({
            "kind": "remedy",
            "source_title": "長い公開知見タイトルのテスト記事（日本語ラップ確認用）",
            "symptom": "非常に長い症状テキストが左サイドバーの幅をはみ出さずに折り返されることを確認する",
            "updated_at": "2026-12-01",
            "source_url": "https://example.com/knowledge",
            "apply_condition": "Unity 2022.3.22f1"
        })];

        app.catalog.issues = std::iter::once(json!({
            "issue_id": "err-open-1",
            "event_type": "error",
            "state": "open",
            "stage_label": "改変処理",
            "occurrences": 2,
            "symptom_summary": "Prefabのスクリプト依存が見つかりません（長いテスト文言で折り返しを確認）",
            "symptom_detail": "missing script dependency guid 0123456789abcdef0123456789abcdef",
            "resume_condition": "必要なVPMパッケージを導入してから保存済みを実行してください",
            "last_event_id": "evt-err-1"
        }))
        .chain((0..40).map(|i| {
            json!({
                "issue_id": format!("warn-{i}"),
                "event_type": "warning",
                "state": "open",
                "stage_label": "BOOTH資産の取り込み",
                "occurrences": 1,
                "selection_id": format!("{i:08x}-1111-4111-8111-111111111111"),
                "symptom_summary": "旧SDK・非スクリプト依存の欠損を警告して取り込みました",
                "symptom_detail": "missing non-script guid",
                "last_event_id": format!("evt-warn-{i}")
            })
        }))
        .collect();
        app.refresh_cached_flags();

        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1320.0, 840.0),
            )),
            ..Default::default()
        };
        // Run two frames so PanelState settles across frames just like a live window.
        let mut nodes_by_id: std::collections::HashMap<egui::accesskit::NodeId, egui::accesskit::Node> =
            std::collections::HashMap::new();
        let mut last_shapes = Vec::new();
        for _ in 0..2 {
            let output = ctx.run(raw_input.clone(), |ctx| {
                app.draw_ui(ctx);
            });
            if let Some(update) = output.platform_output.accesskit_update {
                for (id, node) in update.nodes {
                    nodes_by_id.insert(id, node);
                }
            }
            last_shapes = output.shapes;
        }

        let left_state = egui::containers::panel::PanelState::load(&ctx, egui::Id::new("selection-tools"))
            .expect("left panel state");
        let left_max_x = left_state.rect.max.x;
        assert!(
            left_max_x <= 293.0,
            "Real App left panel overflowed default width 292.0: got {left_max_x}"
        );

        // Verify Step 2 outfit cards stay 1-row tall (never vertically stretched) and keep
        // truncated titles on the left, "外す" flush right, and Step 3 visible on screen.
        let find_all_bounds = |needle: &str| {
            let mut rects: Vec<egui::accesskit::Rect> = nodes_by_id
                .values()
                .filter_map(|node| {
                    let label = node.label().unwrap_or("");
                    if label.contains(needle) {
                        node.bounds()
                    } else {
                        None
                    }
                })
                .collect();
            rects.sort_by(|a, b| a.y0.total_cmp(&b.y0));
            assert!(!rects.is_empty(), "missing accesskit node containing {needle:?}");
            rects
        };
        let mut text_rects: Vec<(String, egui::Rect)> = Vec::new();
        fn collect_text_rects(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(ts) => {
                    out.push((ts.galley.text().to_owned(), ts.visual_bounding_rect()));
                }
                egui::epaint::Shape::Vec(shapes) => {
                    for child in shapes {
                        collect_text_rects(child, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &last_shapes {
            collect_text_rects(&clipped.shape, &mut text_rects);
        }
        let find_text_rect = |needle: &str| {
            text_rects
                .iter()
                .find(|(text, rect)| text.contains(needle) && rect.min.x < left_max_x)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("missing rendered text in left panel containing {needle:?}"))
        };

        let remove_buttons = find_all_bounds("外す");
        assert_eq!(remove_buttons.len(), 2, "expected 2 Step 2 外す buttons");
        let apply_details = find_all_bounds("適用方式・詳細");
        assert_eq!(apply_details.len(), 2, "expected 2 Step 2 適用方式・詳細 headers");
        let step3_bounds = find_all_bounds("Step 3")[0];
        let advanced_bounds = find_all_bounds("詳細オプション")[0];

        let long_title_rect = find_text_rect("とても長い衣装");
        let short_title_rect = find_text_rect("リボン");
        let normal_badge_rect = find_text_rect("通常適用");

        // Long outfit title stays 1-row tall, does not overlap 外す, and is clipped inside sidebar.
        assert!(
            long_title_rect.height() <= 24.0,
            "Step 2 long outfit title wrapped or stretched vertically: {long_title_rect:?}"
        );
        assert!(
            (long_title_rect.min.y as f64 - remove_buttons[0].y0).abs() <= 10.0,
            "Step 2 long title and 外す button not aligned on same row: title={long_title_rect:?}, remove={:?}",
            remove_buttons[0]
        );
        assert!(
            (long_title_rect.max.x as f64) <= remove_buttons[0].x0 + 1.0,
            "Step 2 long title overlapped 外す button: title={long_title_rect:?}, remove={:?}",
            remove_buttons[0]
        );
        assert!(
            (short_title_rect.min.y as f64 - remove_buttons[1].y0).abs() <= 10.0,
            "Step 2 short title and 外す button not aligned on same row: title={short_title_rect:?}, remove={:?}",
            remove_buttons[1]
        );
        assert!(
            (remove_buttons[0].x1 - remove_buttons[1].x1).abs() <= 1.0
                && remove_buttons[0].x1 <= left_max_x as f64,
            "Step 2 外す buttons should stay flush right within sidebar: {:?}",
            remove_buttons
        );
        assert!(
            (normal_badge_rect.min.y as f64) - remove_buttons[0].y1 <= 24.0
                && apply_details[0].y0 - remove_buttons[0].y1 <= 60.0,
            "Step 2 card stretched vertically: remove={:?}, badge={normal_badge_rect:?}, details={:?}",
            remove_buttons[0],
            apply_details[0]
        );
        assert!(
            step3_bounds.y1 <= 700.0 && advanced_bounds.y1 <= 760.0,
            "Step 3 / 詳細オプション pushed off viewport: step3={step3_bounds:?}, advanced={advanced_bounds:?}"
        );
        // Verify public knowledge collapsing header is closed by default.
        let pk_id = egui::Id::new("selection-tools")
            .with("selection-tools-scroll")
            .with("Public knowledge feed");
        if let Some(state) = egui::collapsing_header::CollapsingState::load(&ctx, pk_id) {
            assert!(!state.is_open(), "Public knowledge feed must start collapsed");
        }
    }

    #[test]
    fn gallery_partition_separates_rendered_visual_review_from_blocking_action_required() {
        let mut catalog = Catalog::default();
        catalog.uploads = vec![
            json!({
                "selection_id": "11111111-1111-4111-8111-111111111111",
                "state": "cau_registered",
                "has_complete_previews": true,
                "preview_status": "rendered",
                "can_approve_visual": false,
                "can_dismiss": true,
                "can_cancel": false
            }),
            json!({
                "selection_id": "22222222-2222-4222-8222-222222222222",
                "state": "upload_review_required",
                "display_status_label": "外観要確認",
                "has_complete_previews": true,
                "preview_status": "rendered",
                "can_approve_visual": true,
                "can_dismiss": true,
                "can_cancel": false,
                "stop_reason": "0-token外観QAで要注意箇所を検出しました。4アングル画像を確認して「外観OK（確認済み）」または再改変してください。"
            }),
            json!({
                "selection_id": "33333333-3333-4333-8333-333333333333",
                "state": "upload_review_required",
                "display_status_label": "外観要確認",
                "has_complete_previews": false,
                "preview_status": null,
                "can_approve_visual": false,
                "can_dismiss": true,
                "can_cancel": false,
                "stop_reason": "素体自動除去または4アングル外観QAが未検証のためアップロード対象から保留中です。編集画面から再改変するか、不要なら「除外」してください。"
            }),
            json!({
                "selection_id": "44444444-4444-4444-8444-444444444444",
                "state": "stopped",
                "has_complete_previews": false,
                "can_cancel": true,
                "can_dismiss": true
            }),
            json!({
                "selection_id": "55555555-5555-4555-8555-555555555555",
                "state": "compatibility_unconfirmed",
                "has_complete_previews": false,
                "can_cancel": true,
                "can_dismiss": false
            }),
            json!({
                "selection_id": "66666666-6666-4666-8666-666666666666",
                "state": "dismissed",
                "has_complete_previews": true,
                "preview_status": "rendered"
            }),
        ];

        let gallery = partition_gallery_uploads(&catalog.uploads, None);
        assert_eq!(gallery.rendered.len(), 2);
        // Visual review item with 4-angle images appears FIRST in the gallery!
        assert_eq!(
            gallery.rendered[0]["selection_id"].as_str(),
            Some("22222222-2222-4222-8222-222222222222")
        );
        assert_eq!(
            gallery.rendered[1]["selection_id"].as_str(),
            Some("11111111-1111-4111-8111-111111111111")
        );
        assert_eq!(gallery.rendered_review_required_count, 1);
        // Only genuinely blocked items (stopped + compatibility_unconfirmed) appear in action_required.
        assert_eq!(gallery.action_required.len(), 2);
        // Legacy unrendered upload_review_required + dismissed go into other (collapsed history).
        assert_eq!(gallery.other.len(), 2);

        // Cached flags align header counts directly with the partitioned gallery.
        let tmp = tempfile::tempdir().unwrap();
        let flags = compute_cached_flags(&catalog, tmp.path(), tmp.path(), &json!({}), true);
        assert_eq!(flags.tryon_rendered_count, 2);
        assert_eq!(flags.upload_counts[1], 3); // 2 action_required + 1 rendered visual review
        assert_eq!(flags.upload_counts[2], 1); // 1 cau_registered

        // Legacy guidance copy is aligned to actual button labels.
        let legacy_msg = format_upload_guidance(&catalog.uploads[2], true).unwrap();
        assert!(legacy_msg.contains("このコーデで再編集"));
        assert!(legacy_msg.contains("Upload対象から外す"));
        assert!(!legacy_msg.contains("編集画面から再改変"));
        let review_msg = format_upload_guidance(&catalog.uploads[1], true).unwrap();
        assert!(review_msg.contains("外観OK（CAU準備完了へ）"));
    }

    #[test]
    fn issue_partition_separates_actionable_errors_from_warnings() {
        let issues = vec![
            json!({"issue_id": "err1", "state": "open", "event_type": "error"}),
            json!({"issue_id": "warn1", "state": "open", "event_type": "warning"}),
            json!({"issue_id": "warn2", "state": "open", "event_type": "warning"}),
            json!({"issue_id": "res1", "state": "resolved", "event_type": "error"}),
            json!({"issue_id": "old1", "state": "superseded", "event_type": "error"}),
        ];
        let parts = partition_issues(&issues);
        assert_eq!(parts.actionable_open.len(), 1);
        assert_eq!(parts.warnings.len(), 2);
        assert_eq!(parts.resolved.len(), 1);
        assert_eq!(parts.historical.len(), 1);

        let mut catalog = Catalog::default();
        catalog.issues = issues;
        let tmp = tempfile::tempdir().unwrap();
        let flags = compute_cached_flags(&catalog, tmp.path(), tmp.path(), &json!({}), true);
        assert_eq!(flags.open_actionable_issue_count, 1);
    }

    #[test]
    fn archivable_stopped_uploads_exclude_generated_outputs_and_deduplicate_platforms() {
        let uploads = vec![
            json!({"selection_id": "aaaaaaaa-1111-4111-8111-111111111111", "state": "stopped", "platform": "windows"}),
            json!({"selection_id": "aaaaaaaa-1111-4111-8111-111111111111", "state": "stopped", "platform": "quest"}),
            json!({"selection_id": "bbbbbbbb-2222-4222-8222-222222222222", "state": "stopped", "platform": "windows", "output_prefab_guid": "9".repeat(32)}),
            json!({"selection_id": "cccccccc-3333-4333-8333-333333333333", "state": "pending", "platform": "windows"}),
        ];
        assert_eq!(count_archivable_stopped_uploads(&uploads), 1);
    }

    #[test]
    fn closet_card_actions_and_unused_outfit_reasons_hide_inapplicable_buttons() {
        let avatar = sample_product("local:av1", "Avatar", "avatar", Some("1001"), vec![]);
        let outfit = sample_product("local:cl1", "Dress", "clothing", Some("2001"), vec!["1001"]);
        let mut waiting = sample_product("local:w1", "Pending", "clothing", Some("2002"), vec![]);
        waiting.can_add_item = false;

        // Unselected avatar: only "アバターに選ぶ" enabled, no "衣装に追加".
        let av_unselected = closet_card_actions(&avatar, false, false);
        assert_eq!(av_unselected.avatar_button, Some(("アバターに選ぶ", true)));
        assert_eq!(av_unselected.item_button, None);

        // Selected avatar: disabled "選択中", no "衣装に追加".
        let av_selected = closet_card_actions(&avatar, true, false);
        assert_eq!(av_selected.avatar_button, Some(("選択中", false)));
        assert_eq!(av_selected.item_button, None);

        // Unselected outfit: only "衣装に追加", no "アバターに選ぶ".
        let outfit_unselected = closet_card_actions(&outfit, false, false);
        assert_eq!(outfit_unselected.avatar_button, None);
        assert_eq!(outfit_unselected.item_button, Some(("衣装に追加", true)));

        // Selected outfit: only "衣装から外す", no "アバターに選ぶ".
        let outfit_selected = closet_card_actions(&outfit, false, true);
        assert_eq!(outfit_selected.avatar_button, None);
        assert_eq!(outfit_selected.item_button, Some(("衣装から外す", true)));

        // Waiting item: neither button shown.
        let wait_actions = closet_card_actions(&waiting, false, false);
        assert_eq!(wait_actions.avatar_button, None);
        assert_eq!(wait_actions.item_button, None);

        // Unused convertible outfit without owned profile explains why button is disabled.
        assert_eq!(
            unused_outfit_disabled_reason(true, false, "convertible", false, false, false),
            Some("変換元アバター/プロファイル未導入（左の「もちふぃった～プロファイル」参照）")
        );
        assert_eq!(
            unused_outfit_disabled_reason(true, false, "convertible", false, true, true),
            None
        );
        assert_eq!(
            unused_outfit_disabled_reason(true, false, "convertible", true, false, false),
            None
        );
        assert_eq!(
            unused_outfit_disabled_reason(true, true, "convertible", false, false, false),
            None
        );
    }

    #[test]
    fn env_drawer_skips_duplicate_single_line_status_and_accesskit_sets_text_value() {
        assert!(!status_has_extra_detail("✓ 環境診断: 準備完了"));
        assert!(!status_has_extra_detail("変更なし（前回同期済み）"));
        assert!(status_has_extra_detail("エラー概要\n詳細スタックトレース"));

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut buf = String::new();
        let mut widget_id = None;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = accessible_singleline_text_edit_named(ui, &mut buf, "検索", "検索", 180.0);
                widget_id = Some(resp.id);
            });
        });
        let id = widget_id.expect("text edit id");

        let mut changed = false;
        let raw_input = egui::RawInput {
            events: vec![egui::Event::AccessKitActionRequest(
                egui::accesskit::ActionRequest {
                    action: egui::accesskit::Action::SetValue,
                    target: id.value().into(),
                    data: Some(egui::accesskit::ActionData::Value("Miko\nDress".into())),
                },
            )],
            ..Default::default()
        };
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = accessible_singleline_text_edit_named(ui, &mut buf, "検索", "検索", 180.0);
                changed = resp.changed();
            });
        });
        assert!(changed);
        assert_eq!(buf, "MikoDress");

        // Missing labels fail closed instead of receiving the generic "入力欄" fallback.
        assert_eq!(explicit_accessible_label("  クローゼット検索  "), "クローゼット検索");
        let unnamed = std::panic::catch_unwind(|| explicit_accessible_label("   "));
        assert!(unnamed.is_err(), "unnamed AccessKit text input must fail closed");
    }

    #[test]
    fn running_task_waiter_wakes_egui_context_and_completes_without_user_input() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = tempfile::tempdir().unwrap();
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::write(proj.join("Library/KaihenFactory/catalog.json"), r#"{"products": []}"#).unwrap();
        fs::create_dir_all(root.path().join("logs")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": ws_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        let ctx = egui::Context::default();
        let repaints = Arc::new(AtomicUsize::new(0));
        let repaints_cb = Arc::clone(&repaints);
        ctx.set_request_repaint_callback(move |_| {
            repaints_cb.fetch_add(1, Ordering::SeqCst);
        });

        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        let mut log = tempfile::NamedTempFile::new_in(root.path().join("logs")).unwrap();
        writeln!(log, "KAIHEN_SYNC_RESULT: synced ok").unwrap();
        writeln!(log, "KAIHEN_SYNC_COMPLETE").unwrap();
        log.as_file_mut().flush().unwrap();

        #[cfg(target_os = "windows")]
        let child = Command::new("cmd").args(["/C", "exit", "0"]).spawn().unwrap();
        #[cfg(not(target_os = "windows"))]
        let child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();

        app.child = Some(
            RunningTask::spawn(child, log, "refresh-catalog", Vec::new(), ctx.clone()).unwrap(),
        );
        app.ready = false;

        let deadline = Instant::now() + Duration::from_secs(5);
        while repaints.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            repaints.load(Ordering::SeqCst) > 0,
            "waiter thread must call ctx.request_repaint() on child completion"
        );

        // Pump draw_ui until completion is received (the child already exited before repaint).
        let drain_deadline = Instant::now() + Duration::from_secs(5);
        while app.child.is_some() && Instant::now() < drain_deadline {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.draw_ui(ctx);
            });
            if app.child.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(app.child.is_none(), "completed child task must be cleared");
        assert!(app.ready, "catalog should become ready after KAIHEN_SYNC_COMPLETE");
        assert_eq!(app.status, "synced ok");
    }

    #[test]
    fn task_completion_clears_input_watch_and_preserves_create_avatar_error() {
        let now = Instant::now();
        let mut changes = InputChanges::default();
        assert!(changes.record_change(true, now));
        assert!(changes.changed_at.is_some());

        // Clearing after task suppresses late project events within the drain window,
        // while external BOOTH changes remain active and manual saves can re-enable project events.
        changes.clear_after_task(now);
        assert!(changes.changed_at.is_none());
        assert!(!changes.record_change(true, now + Duration::from_millis(100)));
        assert!(changes.changed_at.is_none());
        assert!(changes.record_change(false, now + Duration::from_millis(100)));
        assert!(changes.changed_at.is_some());

        changes.clear_after_task(now);
        changes.allow_project_changes();
        assert!(changes.record_change(true, now + Duration::from_millis(100)));
        assert!(changes.changed_at.is_some());

        assert!(should_clear_input_watch_after_task("refresh-catalog"));
        assert!(should_clear_input_watch_after_task("reconcile-uploads"));
        assert!(should_clear_input_watch_after_task("create-avatar"));
        assert!(should_clear_input_watch_after_task("propose"));
        assert!(should_clear_input_watch_after_task("cancel-avatar-request"));
        assert!(should_clear_input_watch_after_task("dismiss-avatar-upload"));
        assert!(should_clear_input_watch_after_task("approve-avatar-visual"));
        assert!(!should_clear_input_watch_after_task("open-review"));

        // End-to-end App::draw_ui check: failed create-avatar (exit 2) clears InputWatch so
        // no redundant refresh-catalog fires and overwrites the error status.
        let root = tempfile::tempdir().unwrap();
        let booth = root.path().join("booth");
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(&booth).unwrap();
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::write(proj.join("Library/KaihenFactory/catalog.json"), r#"{"products": []}"#).unwrap();
        fs::create_dir_all(root.path().join("logs")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": ws_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        let ctx = egui::Context::default();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        let watch = InputWatch::new(&booth, &proj, &json!({}), ctx.clone()).unwrap();
        watch.changes.lock().unwrap().changed_at = Some(Instant::now() - Duration::from_secs(10));
        app.input_watch = Some(watch);

        let mut log = tempfile::NamedTempFile::new_in(root.path().join("logs")).unwrap();
        writeln!(log, "stopped: Unity Editorが開いているため処理できません。Unity Editorを閉じてから再試行してください。").unwrap();
        writeln!(log, "KAIHEN_SYNC_COMPLETE").unwrap();
        log.as_file_mut().flush().unwrap();

        #[cfg(target_os = "windows")]
        let child = Command::new("cmd").args(["/C", "exit", "2"]).spawn().unwrap();
        #[cfg(not(target_os = "windows"))]
        let child = Command::new("sh").args(["-c", "exit 2"]).spawn().unwrap();

        app.child = Some(
            RunningTask::spawn(
                child,
                log,
                "create-avatar",
                create_avatar_task_args(Some("aaaaaaaa-0000-4000-8000-000000000001")),
                ctx.clone(),
            )
            .unwrap(),
        );

        let deadline = Instant::now() + Duration::from_secs(5);
        while app.child.is_some() && Instant::now() < deadline {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.draw_ui(ctx);
            });
            if app.child.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(app.child.is_none(), "InputWatch must NOT spawn a redundant refresh-catalog");
        assert!(
            app.input_watch.as_ref().unwrap().changes.lock().unwrap().changed_at.is_none(),
            "InputWatch changed_at must be cleared after create-avatar completes"
        );
        assert!(
            app.status.contains("Unity Editorが開いているため"),
            "create-avatar error status must be preserved in Japanese, got: {}",
            app.status
        );
        assert_eq!(app.status_phase, StatusPhase::Failure);
        assert!(!app.status.contains("Close Unity Editor"));
        assert!(!app.status.contains("pid="));
        assert!(
            root.path().join("logs/last-failed-task.log").is_file(),
            "failed task log must be persisted"
        );
    }

    #[test]
    fn current_events_deduplicates_and_excludes_conflicting_event_ids() {
        let unity = tempfile::tempdir().unwrap();
        let events = unity.path().join(".kaihenfactory/events");
        fs::create_dir_all(&events).unwrap();
        let write = |name: &str, value: Value| {
            fs::write(events.join(name), value.to_string()).unwrap();
        };
        write("a.json", json!({"event_id": "dup", "event_type": "error", "symptom": "same"}));
        write("b.json", json!({"event_id": "dup", "event_type": "error", "symptom": "same"}));
        write("c.json", json!({"event_id": "conflict", "event_type": "error", "symptom": "one"}));
        write("d.json", json!({"event_id": "conflict", "event_type": "error", "symptom": "two"}));
        write("e.json", json!({"event_id": "unique", "event_type": "error", "symptom": "only"}));
        let rows = crate::kaihen_runtime::catalog_sync::current_events(unity.path(), &events).unwrap();
        let ids: Vec<&str> = rows
            .iter()
            .filter_map(|r| r.get("event_id").and_then(Value::as_str))
            .collect();
        assert_eq!(ids, vec!["dup", "unique"]);
    }

    #[test]
    fn current_events_preserves_upload_confirmations_across_control_manifest_rewrites() {
        let unity = tempfile::tempdir().unwrap();
        let root = unity.path();
        let sel_id = "11111111-1111-4111-8111-111111111111";
        let setting = format!("Assets/Uploader/KaihenFactory/{sel_id}.asset");
        let prefab_meta = format!("Assets/KaihenFactory/Prefabs/{sel_id}.prefab.meta");
        let files = [
            prefab_meta.clone(),
            setting.clone(),
            format!("{setting}.meta"),
            "Assets/Shared/Tex.png".to_owned(),
            "Packages/manifest.json".to_owned(),
            "Packages/packages-lock.json".to_owned(),
            "Packages/vpm-manifest.json".to_owned(),
            "ProjectSettings/ProjectVersion.txt".to_owned(),
        ];
        for (index, relative) in files.iter().enumerate() {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, format!("initial-{index}-{relative}")).unwrap();
        }
        let mut dependencies: Vec<Value> = files
            .iter()
            .map(|relative| {
                json!({
                    "path": relative,
                    "sha256": crate::kaihen_runtime::fs_guard::hash_file_hex(&root.join(relative)).unwrap(),
                })
            })
            .collect();
        dependencies.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        let events = root.join(".kaihenfactory/events");
        fs::create_dir_all(&events).unwrap();
        fs::write(
            events.join("upload.json"),
            json!({
                "event_id": "upload-1",
                "event_type": "upload",
                "selection_id": sel_id,
                "upload_setting_id": setting,
                "upload_result": "success",
                "platform": "windows",
                "blueprint_id": "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                "dependencies": dependencies,
            })
            .to_string(),
        )
        .unwrap();

        let rows = crate::kaihen_runtime::catalog_sync::current_events(root, &events).unwrap();
        let hashes = rows[0]["dependency_hashes"].as_array().unwrap();
        // The three mutable package-manager manifests stay required in the snapshot but are not compared.
        assert_eq!(hashes.len(), files.len() - 3);
        assert!(hashes.iter().all(|pair| pair["expected"] == pair["actual"]));

        // Relocating/restoring a workspace can rewrite these manifests without touching package assets.
        for relative in [
            "Packages/manifest.json",
            "Packages/packages-lock.json",
            "Packages/vpm-manifest.json",
        ] {
            fs::write(root.join(relative), format!("rewritten-{relative}")).unwrap();
        }
        let rows = crate::kaihen_runtime::catalog_sync::current_events(root, &events).unwrap();
        let hashes = rows[0]["dependency_hashes"].as_array().unwrap();
        assert_eq!(hashes.len(), files.len() - 3);
        assert!(hashes.iter().all(|pair| pair["expected"] == pair["actual"]));

        // A real dependency content change still invalidates the confirmation.
        fs::write(root.join("Assets/Shared/Tex.png"), b"changed").unwrap();
        let rows = crate::kaihen_runtime::catalog_sync::current_events(root, &events).unwrap();
        let hashes = rows[0]["dependency_hashes"].as_array().unwrap();
        assert!(hashes.iter().any(|pair| pair["expected"] != pair["actual"]));
    }

    #[test]
    fn gallery_upload_labels_use_rule_based_display_name_and_confirmation_state() {
        let confirmed = json!({
            "selection_id": "11111111-1111-4111-8111-111111111111",
            "display_name": "Aster / Dress A (WINDOWS)",
            "avatar_name": "Aster",
            "confirmation_status": "confirmed",
            "confirmation_label": "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "blueprint_id": "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
        });
        assert_eq!(upload_card_display_name(&confirmed, "fallback"), "Aster / Dress A (WINDOWS)");
        assert_eq!(
            upload_confirmation_summary(&confirmed),
            Some((
                "Blueprint ID: avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_owned(),
                theme::Tone::Success
            ))
        );
        let pending = json!({
            "display_name": "Aster / Dress B (WINDOWS)",
            "confirmation_status": "pending",
            "confirmation_label": "確認中",
            "blueprint_id": null
        });
        assert_eq!(
            upload_confirmation_summary(&pending),
            Some(("確認中".to_owned(), theme::Tone::Warning))
        );
        let ambiguous = json!({
            "confirmation_status": "ambiguous",
            "confirmation_label": "確認中",
            "blueprint_id": "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
        });
        assert_eq!(
            upload_confirmation_summary(&ambiguous),
            Some(("確認中".to_owned(), theme::Tone::Warning))
        );
        // Older catalog fixtures without the new columns keep the legacy display.
        let legacy = json!({"avatar_name": "Legacy Avatar"});
        assert_eq!(upload_card_display_name(&legacy, "fallback"), "Legacy Avatar");
        assert_eq!(upload_confirmation_summary(&legacy), None);
    }

    #[test]
    fn user_facing_cards_never_show_internal_uuid() {
        let uuid = "11111111-1111-4111-8111-111111111111";
        let row = json!({"selection_id": uuid, "display_name": uuid, "avatar_name": uuid});
        assert_eq!(upload_card_display_name(&row, "改変予約"), "改変予約");
        let embedded = upload_card_display_name(
            &json!({"display_name": format!("Aster {uuid}")}),
            "fallback",
        );
        assert!(!embedded.contains(uuid));

        let req = json!({
            "selection_id": uuid,
            "avatar_name": uuid,
            "avatar_display_name": uuid,
            "items": [{"display_name": uuid}]
        });
        assert_eq!(request_card_display_name(&req, &[]), "Avatar_Outfit");
        let display_req = json!({
            "avatar_display_name": "Aster",
            "items": [{"display_name": "Dress A"}]
        });
        assert_eq!(request_card_display_name(&display_req, &[]), "Aster_Dress_A");
    }

    #[test]
    fn gallery_shows_reconcile_button_and_confirmation_labels() {
        let root = tempfile::tempdir().unwrap();
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::create_dir_all(root.path().join("logs")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": ws_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        app.ready = true;
        app.center_tab = CenterTab::Gallery;
        app.catalog.uploads = vec![
            json!({
                "selection_id": "11111111-1111-4111-8111-111111111111",
                "display_name": "Aster / Dress A (WINDOWS)",
                "avatar_name": "Aster",
                "state": "upload_confirmed_cau",
                "platform": "windows",
                "has_complete_previews": true,
                "preview_status": "rendered",
                "confirmation_status": "confirmed",
                "confirmation_label": "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                "blueprint_id": "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
            }),
            json!({
                "selection_id": "33333333-3333-4333-8333-333333333333",
                "display_name": "Aster / Dress B (WINDOWS)",
                "avatar_name": "Aster",
                "state": "cau_registered",
                "platform": "windows",
                "has_complete_previews": true,
                "preview_status": "rendered",
                "confirmation_status": "pending",
                "confirmation_label": "確認中",
                "blueprint_id": null
            })
        ];
        app.refresh_cached_flags();
        fn collect_shape_texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect_shape_texts(shape, out);
                    }
                }
                _ => {}
            }
        }
        let frame = |app: &mut App, ctx: &egui::Context| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 1400.0))),
                    ..Default::default()
                },
                |ctx| app.draw_ui(ctx),
            )
        };
        let _ = frame(&mut app, &ctx);
        let output = frame(&mut app, &ctx);
        let mut labels = Vec::new();
        for clipped in &output.shapes {
            collect_shape_texts(&clipped.shape, &mut labels);
        }
        assert!(labels.iter().any(|l| l == "送信結果を再照合"), "missing reconcile button: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("Blueprint ID: avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa")), "missing blueprint label: {labels:?}");
        assert!(labels.iter().any(|l| l == "確認中"), "missing pending label: {labels:?}");
        assert!(labels.iter().any(|l| l == "Aster / Dress A (WINDOWS)"), "missing display name: {labels:?}");
    }

    #[test]
    fn gui_build_buttons_omit_review_flag_and_gallery_shows_open_review_button() {
        let args_all = create_avatar_task_args(None);
        assert!(args_all.is_empty());
        assert!(!args_all.iter().any(|a| a == "--review"));

        let args_one = create_avatar_task_args(Some("bbbbbbbb-1111-4111-8111-111111111111"));
        assert_eq!(
            args_one,
            vec![
                "--".to_owned(),
                "--selection-id".to_owned(),
                "bbbbbbbb-1111-4111-8111-111111111111".to_owned(),
            ]
        );
        assert!(!args_one.iter().any(|a| a == "--review"));
        let resume_args = create_avatar_unity_only_task_args("bbbbbbbb-1111-4111-8111-111111111111");
        assert_eq!(
            resume_args,
            vec![
                "--".to_owned(),
                "--selection-id".to_owned(),
                "bbbbbbbb-1111-4111-8111-111111111111".to_owned(),
                "--unity-only".to_owned(),
            ]
        );

        // Verify Gallery tab renders explicit "Unity (CAU) を開く" button when CAU-ready uploads exist.
        let root = tempfile::tempdir().unwrap();
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::create_dir_all(root.path().join("logs")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": ws_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        app.ready = true;
        app.center_tab = CenterTab::Gallery;
        app.catalog.uploads = vec![json!({
            "selection_id": "11111111-1111-4111-8111-111111111111",
            "avatar_name": "Ready Avatar",
            "state": "cau_registered",
            "has_complete_previews": true,
            "preview_status": "rendered"
        })];
        app.refresh_cached_flags();
        assert_eq!(app.cached_flags.upload_counts[2], 1);

        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ctx| {
                app.draw_ui(ctx);
            },
        );
        let update = output.platform_output.accesskit_update.expect("accesskit update");
        assert!(
            update.nodes.iter().any(|(_, node)| node.label() == Some("Unity (CAU) を開く")),
            "Gallery milestone banner must show explicit Unity (CAU) を開く button when CAU-ready avatars exist"
        );

        // Verify open-review task completion surfaces KAIHEN_REVIEW_NOTICE and restores ready state.
        let mut log = tempfile::NamedTempFile::new_in(root.path().join("logs")).unwrap();
        writeln!(log, "KAIHEN_REVIEW_NOTICE: 確認用にUnityを起動しました。外観と設定を確認してからCAUを開始してください。").unwrap();
        log.as_file_mut().flush().unwrap();
        #[cfg(target_os = "windows")]
        let child = Command::new("cmd").args(["/C", "exit", "0"]).spawn().unwrap();
        #[cfg(not(target_os = "windows"))]
        let child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
        app.pre_task_ready = true;
        app.ready = false;
        app.child = Some(RunningTask::spawn(child, log, "open-review", Vec::new(), ctx.clone()).unwrap());

        let deadline = Instant::now() + Duration::from_secs(5);
        while app.child.is_some() && Instant::now() < deadline {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.draw_ui(ctx);
            });
            if app.child.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(app.child.is_none());
        assert!(app.ready);
        assert_eq!(app.status, "確認用にUnityを起動しました。外観と設定を確認してからCAUを開始してください。");
    }

    #[test]
    fn review_confirmation_limits_selection_fails_closed_and_shows_preview_name_count_visibility() {
        let new_id = "11111111-1111-4111-8111-111111111111".to_owned();
        let old1 = "22222222-2222-4222-8222-222222222222".to_owned();
        let old2 = "33333333-3333-4333-8333-333333333333".to_owned();
        let upload_row = |id: &str, name: &str, guid: &str| {
            json!({
                "selection_id": id,
                "state": "cau_registered",
                "platform": "windows",
                "avatar_name": name,
                "visibility": "private",
                "upload_setting_id": format!("Assets/Uploader/KaihenFactory/{id}.asset"),
                "output_prefab_guid": guid,
                "has_complete_previews": true,
                "preview_status": "rendered",
            })
        };
        let build_catalog = || {
            let mut catalog = Catalog::default();
            catalog.products = vec![
                sample_product("local:b2", "Dress A", "clothing", Some("2001"), vec![]),
                sample_product("local:b3", "Dress B", "clothing", Some("2002"), vec![]),
            ];
            catalog.requests = vec![
                json!({"selection_id": new_id, "items": [{"product_key": "local:b2"}]}),
                json!({"selection_id": old1, "items": [{"product_key": "local:b2"}]}),
                json!({"selection_id": old2, "items": [{"product_key": "local:b3"}]}),
            ];
            catalog.uploads = vec![
                upload_row(&new_id, "Avatar New", &"a".repeat(32)),
                upload_row(&old1, "Avatar Old1", &"b".repeat(32)),
                upload_row(&old2, "Avatar Old2", &"c".repeat(32)),
            ];
            catalog
        };
        let catalog = build_catalog();

        // Single selection -> exactly the chosen one.
        let one = build_review_confirmation(&catalog, std::slice::from_ref(&new_id)).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].selection_id, new_id);
        assert_eq!(one[0].display_name, "Avatar New / Dress A (WINDOWS)");
        assert!(!one[0].display_name.contains(&new_id));
        assert_eq!(one[0].visibility, "非公開 (private)");
        assert_eq!(
            one[0].platforms,
            "WINDOWS"
        );
        assert_eq!(
            open_review_task_args(&[new_id.clone()]),
            vec!["--".to_owned(), "--selection-id".to_owned(), new_id.clone()]
        );

        // Explicit two selection -> exactly those two; deterministic disambiguator for duplicates.
        let two = build_review_confirmation(&catalog, &[new_id.clone(), old1.clone()]).unwrap();
        assert_eq!(two.len(), 2);
        assert_eq!(two.iter().map(|t| t.selection_id.as_str()).collect::<Vec<_>>(), vec![new_id.as_str(), old1.as_str()]);
        assert_eq!(two[0].display_name, "Avatar New / Dress A (WINDOWS)");
        assert_eq!(two[1].display_name, "Avatar Old1 / Dress A (WINDOWS)");
        assert_eq!(
            open_review_task_args(&[new_id.clone(), old1.clone()]),
            vec![
                "--".to_owned(),
                "--selection-id".to_owned(),
                new_id.clone(),
                "--selection-id".to_owned(),
                old1.clone(),
            ]
        );

        // Empty / missing / invalid / non-ready selections fail closed.
        assert!(build_review_confirmation(&catalog, &[]).is_err());
        assert!(build_review_confirmation(&catalog, &["not-a-uuid".into()]).is_err());
        assert!(build_review_confirmation(&catalog, &["44444444-4444-4444-8444-444444444444".into()]).is_err());
        let mut stale = build_catalog();
        stale.uploads[1]["state"] = json!("dismissed");
        assert!(build_review_confirmation(&stale, std::slice::from_ref(&old1)).is_err());
        stale.uploads[1]["state"] = json!("cau_registered");
        stale.uploads[1]["upload_setting_id"] = json!("Assets/Uploader/KaihenFactory/wrong.asset");
        assert!(build_review_confirmation(&stale, std::slice::from_ref(&old1)).is_err());

        // Confirmation modal shows preview image slot, rule-based name (not UUID primary),
        // count and visibility, and keeps the final launch action explicit.
        let root = tempfile::tempdir().unwrap();
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::create_dir_all(root.path().join("logs")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": ws_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        app.ready = true;
        app.center_tab = CenterTab::Gallery;
        app.catalog = build_catalog();
        app.refresh_cached_flags();

        app.review_selected_ids = vec![new_id.clone()];
        app.review_confirm_open = true;
        let frame = |app: &mut App, ctx: &egui::Context| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
                    ..Default::default()
                },
                |ctx| app.draw_ui(ctx),
            )
        };
        fn collect_shape_texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect_shape_texts(shape, out);
                    }
                }
                _ => {}
            }
        }
        let visible_texts = |output: &egui::FullOutput| {
            let mut texts = Vec::new();
            for clipped in &output.shapes {
                collect_shape_texts(&clipped.shape, &mut texts);
            }
            texts
        };

        let _ = frame(&mut app, &ctx);
        let output = frame(&mut app, &ctx);
        let texts = visible_texts(&output);
        assert!(texts.iter().any(|l| l == "VRChat送信対象の確認"), "{texts:?}");
        assert!(texts.iter().any(|l| l == "送信対象: 1件"), "{texts:?}");
        assert!(texts.iter().any(|l| l == "Avatar New / Dress A (WINDOWS)"), "{texts:?}");
        assert!(texts.iter().any(|l| l == "公開範囲: 非公開 (private)"), "{texts:?}");
        assert!(texts.iter().any(|l| l == "画像なし"), "preview image slot must be shown");
        assert!(texts.iter().any(|l| l == "この1件を確認してUnity (CAU) を開く"));
        assert!(!texts.iter().any(|l| l.contains(&new_id)));

        app.review_selected_ids = vec![new_id.clone(), old1.clone()];
        let output = frame(&mut app, &ctx);
        let texts = visible_texts(&output);
        assert!(texts.iter().any(|l| l == "送信対象: 2件"), "{texts:?}");
        assert!(texts.iter().any(|l| l.contains("複数件 (2件) を明示的に選択しています")), "{texts:?}");
        assert!(texts.iter().any(|l| l == "この2件を確認してUnity (CAU) を開く"));
        assert!(!texts.iter().any(|l| l.contains("Avatar Old2")));

        app.review_selected_ids.clear();
        let output = frame(&mut app, &ctx);
        let texts = visible_texts(&output);
        assert!(texts.iter().any(|l| l == "送信対象を確認できません"), "{texts:?}");
        assert!(texts.iter().any(|l| l.contains("送信対象が選択されていません")), "{texts:?}");
        assert!(!texts.iter().any(|l| l.contains("確認してUnity (CAU) を開く")));
    }

    #[test]
    fn combination_rules_hydrate_preserve_manual_edits_and_save_atomically() {
        let root = tempfile::tempdir().unwrap();
        let unity_base = root.path().join("data");
        let unity_ws = unity_base.join("KaihenFactory").join("default");
        fs::create_dir_all(unity_ws.join(".kaihenfactory")).unwrap();

        let av_guid = "a".repeat(32);
        let it_guid = "b".repeat(32);
        let catalog_json = json!({
            "products": [
                {
                    "product_key": "local:b1",
                    "name": "Milltina",
                    "product_id": "1001",
                    "selection_role": "avatar",
                    "selection_action": "select_avatar",
                    "can_select_avatar": true,
                    "can_add_item": false,
                    "selectable_prefab_count": 1,
                    "package_count": 1,
                    "packages": [{
                        "source": "b1/av.unitypackage",
                        "sha256": "1".repeat(64),
                        "prefabs": [{
                            "guid": av_guid,
                            "path": "Assets/Milltina/Milltina.prefab",
                            "blendshapes": ["MiscShape", "Shrink_Shoulder", "(Wear bra)Breasts_Big"],
                            "renderer_nodes": [
                                {"path": "Body", "name": "Body", "renderer_type": "SkinnedMeshRenderer", "active": true},
                                {"path": "Horn_L", "name": "Horn_L", "renderer_type": "SkinnedMeshRenderer", "active": true},
                                {"path": "FX_Particle", "name": "FX_Particle", "renderer_type": "ParticleSystemRenderer", "active": true}
                            ]
                        }]
                    }]
                },
                {
                    "product_key": "local:b2",
                    "name": "Denwa Outfit",
                    "product_id": "2001",
                    "selection_role": "clothing",
                    "selection_action": "toggle_item",
                    "can_select_avatar": false,
                    "can_add_item": true,
                    "selectable_prefab_count": 1,
                    "package_count": 1,
                    "triggers_base_clothing_strip": true,
                    "strip_trigger_prefab_guids": [it_guid],
                    "packages": [{
                        "source": "b2/denwa.unitypackage",
                        "sha256": "2".repeat(64),
                        "prefabs": [{
                            "guid": it_guid,
                            "path": "Assets/Denwa/Denwa_Milltina_Opaque.prefab",
                            "blendshapes": ["Collar_Wide", "Breasts_Normal"],
                            "renderer_nodes": [
                                {"path": "Dress_Main", "name": "Dress_Main", "renderer_type": "SkinnedMeshRenderer", "active": true}
                            ]
                        }]
                    }]
                }
            ],
            "combination_rules": [
                {
                    "rule_id": "prod_pair",
                    "avatar_product_key": "local:b1",
                    "avatar_prefab_guid": "",
                    "item_product_key": "local:b2",
                    "item_prefab_guid": "",
                    "strip_base_clothing": false,
                    "overrides": [
                        {"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 20.0}
                    ],
                    "source": "user_saved",
                    "updated_at": "100"
                },
                {
                    "rule_id": "guid_pair_exact",
                    "avatar_product_key": "local:b1",
                    "avatar_prefab_guid": av_guid,
                    "item_product_key": "local:b2",
                    "item_prefab_guid": it_guid,
                    "strip_base_clothing": true,
                    "overrides": [
                        {"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 45.0},
                        {"kind": "toggle", "target_path": "Horn_L", "enabled": false}
                    ],
                    "floor_adjust_offset": 0.025,
                    "source": "user_saved",
                    "updated_at": "200"
                }
            ]
        });

        let catalog: Catalog = serde_json::from_value(catalog_json).unwrap();
        assert_eq!(catalog.combination_rules.len(), 2);
        assert_eq!(catalog.products[0].packages[0].prefabs[0].renderer_nodes.len(), 3);
        let prioritized = prioritize_blendshapes(&catalog.products[0].packages[0].prefabs[0].blendshapes);
        assert_eq!(prioritized[0], "Shrink_Shoulder");
        assert_eq!(prioritized[1], "(Wear bra)Breasts_Big");
        assert!(is_helper_renderer_node(&catalog.products[0].packages[0].prefabs[0].renderer_nodes[2]));
        assert!(!is_helper_renderer_node(&catalog.products[0].packages[0].prefabs[0].renderer_nodes[1]));

        let ctx = egui::Context::default();
        let mut app = App::new(root.path().to_path_buf(), ctx);
        app.paths = [root.path().to_string_lossy().into_owned(), unity_base.to_string_lossy().into_owned()];
        app.catalog = catalog;
        app.avatar = Some("local:b1".into());
        app.items = vec!["local:b2".into()];
        app.selections.insert("local:b1".into(), SelectedPrefab { guid: av_guid.clone(), package: None });
        app.selections.insert("local:b2".into(), SelectedPrefab { guid: it_guid.clone(), package: None });

        app.sync_combination_rules_for_current_selection(false);
        assert_eq!(app.active_combination_rule_ids, vec!["prod_pair", "guid_pair_exact"]);
        assert!(app.mod_base_strip_clothing);
        assert!(app.enable_floor_adjust);
        assert!((app.floor_adjust_offset - 0.025).abs() < 1e-4);
        let shrink = app
            .overrides_draft
            .iter()
            .find(|ov| ov.kind == OverrideKind::BlendShape && ov.name == "Shrink_Shoulder")
            .unwrap();
        assert!((shrink.value - 45.0).abs() < 1e-4, "higher specificity guid pair rule must win");

        // Manual edit sets combo_rule_manual_edit and is preserved across re-syncs.
        app.upsert_toggle_override("Dress_Main", false);
        app.upsert_blendshape_override("", "Shrink_Shoulder", 60.0);
        assert!(app.combo_rule_manual_edit);
        app.sync_combination_rules_for_current_selection(true);
        let shrink_after = app
            .overrides_draft
            .iter()
            .find(|ov| ov.kind == OverrideKind::BlendShape && ov.name == "Shrink_Shoulder")
            .unwrap();
        assert!((shrink_after.value - 60.0).abs() < 1e-4);

        // Save current combination rule writes atomic JSON and updates in-memory catalog immediately.
        let saved_ids = app.save_current_combination_rule().unwrap();
        let expected_id = format!("{av_guid}__{it_guid}");
        assert_eq!(saved_ids, vec![expected_id.clone()]);
        let rules_path = unity_ws.join(".kaihenfactory/combination_rules.json");
        assert!(rules_path.is_file());
        let saved_json: Value = serde_json::from_str(&fs::read_to_string(&rules_path).unwrap()).unwrap();
        assert_eq!(saved_json[&expected_id]["source"].as_str(), Some("user_saved"));
        assert_eq!(saved_json[&expected_id]["overrides"].as_array().unwrap().len(), 3);
        assert!(app.catalog.combination_rules.iter().any(|r| r["rule_id"].as_str() == Some(expected_id.as_str())));

        // Gallery card saveable check helper.
        assert!(!request_has_saveable_combination_adjustments(&json!({"items": [], "overrides": [{"kind": "toggle"}]})));
        assert!(!request_has_saveable_combination_adjustments(&json!({"items": [{"product_key": "local:b2"}], "overrides": []})));
        assert!(request_has_saveable_combination_adjustments(&json!({
            "items": [{"product_key": "local:b2"}],
            "overrides": [{"kind": "toggle", "target_path": "Horn_L", "enabled": false}]
        })));
    }

    #[test]
    fn download_queue_loads_gracefully_and_filters_booth_urls() {
        let root = tempfile::tempdir().unwrap();
        let unity_base = root.path().join("unity_base");
        let unity_ws = unity_base.join("KaihenFactory/default");
        let lib_dir = unity_ws.join("Library/KaihenFactory");
        fs::create_dir_all(&lib_dir).unwrap();

        // Missing file yields None gracefully.
        assert!(load_download_queue(&unity_ws).is_none());

        // Invalid JSON yields None gracefully.
        let queue_path = lib_dir.join("download-queue.json");
        fs::write(&queue_path, "{broken json").unwrap();
        assert!(load_download_queue(&unity_ws).is_none());

        // Valid download-queue.json deserializes cleanly and filters unsafe URLs.
        let queue_json = json!({
            "schema_version": 1,
            "unfetched_registered": [
                {
                    "product_id": "1001",
                    "name": "Pending Outfit",
                    "category": "3D衣装",
                    "booth_url": "https://booth.pm/ja/items/1001",
                    "reason": "not_in_booth_dir"
                },
                {
                    "product_id": "1002",
                    "name": "No Package Hair",
                    "category": "3D髪型",
                    "booth_url": "https://booth.pm/ja/items/1002",
                    "reason": "no_unitypackage"
                },
                {
                    "product_id": "1003",
                    "name": "Unsafe Link",
                    "category": "TRPG",
                    "booth_url": "javascript:alert(1)",
                    "reason": "not_in_booth_dir"
                }
            ],
            "free_candidates": [
                {
                    "product_id": "2001",
                    "title": "Free Ribbon",
                    "booth_url": "https://booth.pm/ja/items/2001",
                    "discovery_class": "matched_owned_avatar",
                    "matched_avatar_names": ["SampleAvatar"]
                }
            ],
            "mochifitter_recommended": [
                {
                    "profile_id": "mf-1",
                    "avatar_name": "SampleAvatar",
                    "download_url": "https://booth.pm/ja/items/3001",
                    "priority_reason": "所持アバター"
                }
            ],
            "summary": {
                "unfetched_registered_total": 3,
                "unfetched_registered_3d": 2,
                "unfetched_registered_outfit": 1,
                "free_candidates_total": 1,
                "mochifitter_recommended_total": 1,
                "generated_at_utc": "2026-12-13T13:30:00+00:00"
            }
        });
        fs::write(&queue_path, serde_json::to_vec(&queue_json).unwrap()).unwrap();
        let queue = load_download_queue(&unity_ws).expect("valid download-queue.json should load");
        assert_eq!(queue.unfetched_registered.len(), 3);
        assert_eq!(queue.summary.unfetched_registered_3d, 2);
        assert_eq!(
            unfetched_registered_booth_urls(&queue),
            vec![
                "https://booth.pm/ja/items/1001".to_string(),
                "https://booth.pm/ja/items/1002".to_string(),
            ]
        );

        // App::load_catalog populates download_queue alongside catalog.json.
        fs::write(lib_dir.join("catalog.json"), r#"{"products": []}"#).unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(root.path().to_path_buf(), ctx);
        app.paths = [root.path().to_string_lossy().into_owned(), unity_base.to_string_lossy().into_owned()];
        app.load_catalog().unwrap();
        let app_queue = app.download_queue.as_ref().expect("App::load_catalog should load download_queue");
        assert_eq!(app_queue.unfetched_registered.len(), 3);
    }

    #[test]
    fn mochifitter_url_helpers_deduplicate_prioritize_and_filter_safe_urls() {
        let targets = vec![
            json!({
                "profile_id": "1",
                "missing_local": true,
                "free": true,
                "owned_avatar": true,
                "convertible_item_count": 3,
                "url_kind": "booth",
                "download_url": "https://booth.pm/ja/items/1001"
            }),
            // Duplicate BOOTH URL for another profile on the same item page
            json!({
                "profile_id": "2",
                "missing_local": true,
                "free": true,
                "owned_avatar": true,
                "convertible_item_count": 1,
                "url_kind": "booth",
                "download_url": "https://booth.pm/ja/items/1001"
            }),
            // Priority convertible-only BOOTH URL
            json!({
                "profile_id": "3",
                "missing_local": true,
                "free": true,
                "owned_avatar": false,
                "convertible_item_count": 2,
                "url_kind": "booth",
                "download_url": "https://booth.pm/ja/items/2002"
            }),
            // Priority convertible external HTTPS URL
            json!({
                "profile_id": "4",
                "missing_local": true,
                "free": true,
                "owned_avatar": false,
                "convertible_item_count": 1,
                "url_kind": "external",
                "download_url": "https://docs.google.com/spreadsheets/d/example"
            }),
            // Duplicate external URL
            json!({
                "profile_id": "5",
                "missing_local": true,
                "free": true,
                "owned_avatar": true,
                "convertible_item_count": 0,
                "url_kind": "external",
                "download_url": "https://docs.google.com/spreadsheets/d/example"
            }),
            // Non-priority missing free BOOTH URL (neither owned nor convertible)
            json!({
                "profile_id": "6",
                "missing_local": true,
                "free": true,
                "owned_avatar": false,
                "convertible_item_count": 0,
                "url_kind": "booth",
                "download_url": "https://booth.pm/ja/items/3003"
            }),
            // Already installed (should be excluded from all)
            json!({
                "profile_id": "7",
                "missing_local": false,
                "free": true,
                "owned_avatar": true,
                "convertible_item_count": 5,
                "url_kind": "booth",
                "download_url": "https://booth.pm/ja/items/4004"
            }),
            // Paid (should be excluded from all)
            json!({
                "profile_id": "8",
                "missing_local": true,
                "free": false,
                "owned_avatar": true,
                "convertible_item_count": 5,
                "url_kind": "booth",
                "download_url": "https://booth.pm/ja/items/5005"
            }),
            // Unsafe BOOTH URL (wrong host / http / whitespace)
            json!({
                "profile_id": "9",
                "missing_local": true,
                "free": true,
                "owned_avatar": true,
                "convertible_item_count": 1,
                "url_kind": "booth",
                "download_url": "https://evil.example/ja/items/6006"
            }),
            // Unsafe external URL (http:// and javascript:)
            json!({
                "profile_id": "10",
                "missing_local": true,
                "free": true,
                "owned_avatar": true,
                "convertible_item_count": 1,
                "url_kind": "external",
                "download_url": "http://insecure.example/item"
            }),
            json!({
                "profile_id": "11",
                "missing_local": true,
                "free": true,
                "owned_avatar": true,
                "convertible_item_count": 1,
                "url_kind": "external",
                "download_url": "javascript:alert(1)"
            }),
        ];

        assert_eq!(
            mochifitter_missing_free_booth_urls(&targets),
            vec![
                "https://booth.pm/ja/items/1001".to_string(),
                "https://booth.pm/ja/items/2002".to_string(),
                "https://booth.pm/ja/items/3003".to_string(),
            ]
        );
        assert_eq!(
            mochifitter_priority_missing_free_urls(&targets),
            vec![
                "https://booth.pm/ja/items/1001".to_string(),
                "https://booth.pm/ja/items/2002".to_string(),
                "https://docs.google.com/spreadsheets/d/example".to_string(),
            ]
        );
        assert_eq!(
            mochifitter_priority_missing_free_booth_urls(&targets),
            vec![
                "https://booth.pm/ja/items/1001".to_string(),
                "https://booth.pm/ja/items/2002".to_string(),
            ]
        );
        assert_eq!(
            mochifitter_owned_missing_free_booth_urls(&targets),
            vec!["https://booth.pm/ja/items/1001".to_string()]
        );
    }

    #[test]
    fn mochifitter_reverse_avatar_name_falls_back_to_profiles_then_id() {
        let products: Vec<Product> = serde_json::from_value(json!([
            {
                "product_key": "local:b1",
                "name": "所持アバターA",
                "product_id": "100001",
                "package_count": 0
            }
        ]))
        .unwrap();
        let profiles = vec![
            json!({
                "avatar_product_id": "100001",
                "avatar_name": "プロファイル側名称"
            }),
            json!({
                "avatar_product_id": "6106863",
                "avatar_name": "しなの"
            }),
        ];

        // Owned product name takes precedence over profile name.
        assert_eq!(
            resolve_mochifitter_avatar_name("100001", &products, &profiles),
            "所持アバターA"
        );
        // Unowned avatar ID resolves cleanly from mochifitter_profiles.
        assert_eq!(
            resolve_mochifitter_avatar_name("6106863", &products, &profiles),
            "しなの"
        );
        // Unknown ID falls back to the raw ID string.
        assert_eq!(
            resolve_mochifitter_avatar_name("9999999", &products, &profiles),
            "9999999"
        );
    }

    #[test]
    fn mochifitter_profile_row_label_includes_profile_id_prefix() {
        let p_097 = json!({
            "profile_id": "097",
            "avatar_name": "ミルティナ",
            "free": true,
            "official": true,
            "installed_locally": true
        });
        let p_232 = json!({
            "profile_id": "232",
            "avatar_name": "ミルティナ",
            "free": true,
            "official": false,
            "product_saved": true
        });
        let p_no_id = json!({
            "profile_id": "",
            "avatar_name": "ミルティナ",
            "free": false,
            "official": false
        });
        assert_eq!(
            format_mochifitter_profile_row_label(&p_097),
            "#097 ミルティナ / 無料 / 公式 / Unity導入済み"
        );
        assert_eq!(
            format_mochifitter_profile_row_label(&p_232),
            "#232 ミルティナ / 無料 / 非公式 / BOOTH保存済み"
        );
        assert_eq!(
            format_mochifitter_profile_row_label(&p_no_id),
            "ミルティナ / 有料/要確認 / 非公式 / 未導入"
        );
        assert_ne!(
            format_mochifitter_profile_row_label(&p_097),
            format_mochifitter_profile_row_label(&p_232)
        );
    }

    #[test]
    fn multi_prefab_convertible_outfit_suggestion_card_is_enabled_and_applies_default_route() {
        let product: Product = serde_json::from_value(json!({
            "product_key": "local:swim",
            "name": "Sample Multi-Prefab Outfit",
            "product_id": "555555",
            "selection_role": "clothing",
            "selection_action": "toggle_item",
            "can_select_avatar": false,
            "can_add_item": true,
            "package_count": 1
        }))
        .unwrap();
        let guid = "a".repeat(32);
        let sha = "1".repeat(64);
        let multi_owned_row = json!({
            "avatar_product_key": "local:milltina",
            "item_product_key": "local:swim",
            "compatibility_tier": "convertible",
            "compatibility_label": "変換可能",
            "profiles_owned": true,
            "profiles_free": true,
            "route_count": 10,
            "route": null,
            "default_route": {
                "fit_mode": "mochifitter",
                "source_character": "shinano",
                "target_character": "milltina",
                "profile_id": "520->232",
                "prefab": {"guid": guid, "source": "sample/multi_outfit.unitypackage", "sha256": sha},
                "profiles_owned": true,
                "profiles_free": true
            },
            "evidence": "MochiFitter変換可能 (しなの → ミルティナ, Profile #520→#232)"
        });
        let card = outfit_suggestion_card_from_row(&multi_owned_row, &product);
        assert!(card.profiles_owned);
        assert!(card.profiles_free);
        assert_eq!(card.route_count, 10);
        assert_eq!(card.evidence, "MochiFitter変換可能 (しなの → ミルティナ, Profile #520→#232)");
        assert!(card.conversion.is_some());
        assert_eq!(
            unused_outfit_disabled_reason(
                true,
                false,
                card.tier.as_str(),
                card.conversion.is_some(),
                card.profiles_owned,
                card.profiles_free,
            ),
            None
        );

        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(root.path().to_path_buf(), ctx);
        app.catalog.products = vec![product.clone()];
        app.apply_outfit_suggestion_card(&card);
        assert_eq!(app.items, vec!["local:swim".to_owned()]);
        assert_eq!(app.selections["local:swim"].guid, guid);
        let fit = app.item_fits.get("local:swim").expect("default_route conversion applied");
        assert_eq!(fit.fit_mode, FitMode::MochiFitter);
        assert_eq!(fit.source_character, "shinano");
        assert_eq!(fit.target_character, "milltina");
        assert_eq!(fit.profile_id, "520->232");
        assert!(app.status.contains("適用方式・詳細"));
        assert!(app.status.contains("Prefab調整"));

        // Multi-prefab unowned card retains evidence and explains missing profiles cleanly.
        let multi_unowned_row = json!({
            "avatar_product_key": "local:milltina",
            "item_product_key": "local:swim",
            "compatibility_tier": "convertible",
            "compatibility_label": "変換可能",
            "profiles_owned": false,
            "profiles_free": true,
            "route_count": 4,
            "route": null,
            "default_route": {
                "fit_mode": "mochifitter",
                "source_character": "kikyo",
                "target_character": "milltina",
                "profile_id": "400->232",
                "prefab": {"guid": guid, "source": "sample/multi_outfit.unitypackage", "sha256": sha},
                "profiles_owned": false,
                "profiles_free": true
            },
            "evidence": "MochiFitter変換可能 (桔梗 → ミルティナ, Profile #400→#232)"
        });
        let unowned_card = outfit_suggestion_card_from_row(&multi_unowned_row, &product);
        assert!(!unowned_card.profiles_owned);
        assert!(unowned_card.profiles_free);
        assert!(unowned_card.conversion.is_none());
        assert_eq!(unowned_card.evidence, "MochiFitter変換可能 (桔梗 → ミルティナ, Profile #400→#232)");
        assert_eq!(
            unused_outfit_disabled_reason(
                true,
                false,
                unowned_card.tier.as_str(),
                unowned_card.conversion.is_some(),
                unowned_card.profiles_owned,
                unowned_card.profiles_free,
            ),
            Some("変換元アバター/プロファイル未導入（左の「もちふぃった～プロファイル」参照）")
        );

        // Legacy catalog without top-level profiles_owned/default_route falls back to route fields.
        let legacy_row = json!({
            "avatar_product_key": "local:milltina",
            "item_product_key": "local:swim",
            "compatibility_tier": "convertible",
            "compatibility_label": "変換可能",
            "route": {
                "fit_mode": "mochifitter",
                "source_character": "shinano",
                "target_character": "milltina",
                "profile_id": "520->232",
                "prefab": {"guid": guid, "source": "sample/multi_outfit.unitypackage", "sha256": sha},
                "profiles_owned": true,
                "profiles_free": true
            },
            "evidence": "legacy evidence"
        });
        let legacy_card = outfit_suggestion_card_from_row(&legacy_row, &product);
        assert!(legacy_card.profiles_owned);
        assert!(legacy_card.profiles_free);
        assert_eq!(legacy_card.route_count, 1);
        assert!(legacy_card.conversion.is_some());
    }

    #[test]
    fn disambiguated_prefab_labels_adds_parent_folders_only_on_stem_collisions() {
        assert_eq!(
            disambiguated_prefab_labels(&[
                "Assets/Outfit/Dress_White.prefab",
                "Assets/Outfit/Dress_Black.prefab",
            ]),
            vec!["Dress_White".to_owned(), "Dress_Black".to_owned()]
        );

        assert_eq!(
            disambiguated_prefab_labels(&[
                "Assets/Sample/Blue/Outfit_Variant.prefab",
                "Assets/Sample/Pink/Outfit_Variant.prefab",
                "Assets/Sample/Unique.prefab",
            ]),
            vec![
                "Blue/Outfit_Variant".to_owned(),
                "Pink/Outfit_Variant".to_owned(),
                "Unique".to_owned(),
            ]
        );

        // Shared immediate parent folder expands to grandparent to keep labels distinct.
        assert_eq!(
            disambiguated_prefab_labels(&[
                "Assets/Sample/Blue/Prefab/Outfit_Variant.prefab",
                "Assets\\Sample\\Pink\\Prefab\\Outfit_Variant.prefab",
            ]),
            vec![
                "Blue/Prefab/Outfit_Variant".to_owned(),
                "Pink/Prefab/Outfit_Variant".to_owned(),
            ]
        );

        // Identical paths terminate cleanly without looping.
        assert_eq!(
            disambiguated_prefab_labels(&[
                "Assets/FC/Same.prefab",
                "Assets/FC/Same.prefab",
            ]),
            vec!["Assets/FC/Same".to_owned(), "Assets/FC/Same".to_owned()]
        );
    }

    #[test]
    fn background_sync_install_button_and_task_completion_preserve_ready_without_error_log() {
        assert_eq!(
            format_background_sync_install_output(
                "KaihenFactory 0.1.0 | task: background-sync-install\nRegistered Windows Task Scheduler task: KaihenFactory-BackgroundSync (at logon + every 60m, Hidden)\n"
            ),
            "Registered Windows Task Scheduler task: KaihenFactory-BackgroundSync (at logon + every 60m, Hidden)"
        );
        assert_eq!(
            format_background_sync_install_output("KaihenFactory 0.1.0 | task: background-sync-install\n"),
            "0トークン定期同期 (Task Scheduler) を登録しました。"
        );

        let root = tempfile::tempdir().unwrap();
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::create_dir_all(root.path().join("logs")).unwrap();
        let cfg = json!({
            "paths": {},
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        app.paths = [
            root.path().join("booth").to_string_lossy().into_owned(),
            ws_parent.to_string_lossy().into_owned(),
        ];
        app.ready = true;
        app.show_env_drawer = true;

        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ctx| {
                app.draw_ui(ctx);
            },
        );
        let update = output.platform_output.accesskit_update.expect("accesskit update");
        assert!(
            update.nodes.iter().any(|(_, node)| node.label() == Some("定期同期を登録")),
            "Env drawer must expose the background-sync-install button"
        );

        // Successful background-sync-install preserves ready=true, updates status from stdout, and writes no failed log.
        let mut log = tempfile::NamedTempFile::new_in(root.path().join("logs")).unwrap();
        writeln!(log, "KaihenFactory 0.1.0 | task: background-sync-install").unwrap();
        writeln!(
            log,
            "Registered Windows Task Scheduler task: KaihenFactory-BackgroundSync (at logon + every 60m, Hidden)"
        )
        .unwrap();
        log.as_file_mut().flush().unwrap();
        #[cfg(target_os = "windows")]
        let child = Command::new("cmd").args(["/C", "exit", "0"]).spawn().unwrap();
        #[cfg(not(target_os = "windows"))]
        let child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();

        app.pre_task_ready = true;
        app.ready = false;
        app.child = Some(
            RunningTask::spawn(child, log, "background-sync-install", Vec::new(), ctx.clone()).unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.child.is_some() && Instant::now() < deadline {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.draw_ui(ctx);
            });
            if app.child.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(app.child.is_none());
        assert!(app.ready, "pre_task_ready must be restored");
        assert!(app.status.contains("Registered Windows Task Scheduler task:"));
        assert!(!app.status.contains("処理の完了とカタログ更新を確認できませんでした"));
        assert!(
            !root.path().join("logs/last-failed-task.log").is_file(),
            "successful background-sync-install must not write last-failed-task.log"
        );

        // Failed background-sync-install restores ready=pre_task_ready, reports clean failure, and writes last-failed-task.log.
        let mut fail_log = tempfile::NamedTempFile::new_in(root.path().join("logs")).unwrap();
        writeln!(fail_log, "schtasks.exe /Create failed (exit 1): Access denied").unwrap();
        fail_log.as_file_mut().flush().unwrap();
        #[cfg(target_os = "windows")]
        let fail_child = Command::new("cmd").args(["/C", "exit", "1"]).spawn().unwrap();
        #[cfg(not(target_os = "windows"))]
        let fail_child = Command::new("sh").args(["-c", "exit 1"]).spawn().unwrap();

        app.pre_task_ready = true;
        app.ready = false;
        app.child = Some(
            RunningTask::spawn(fail_child, fail_log, "background-sync-install", Vec::new(), ctx.clone()).unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.child.is_some() && Instant::now() < deadline {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.draw_ui(ctx);
            });
            if app.child.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(app.child.is_none());
        assert!(app.ready);
        assert!(app.status.contains("定期同期の登録に失敗しました"));
        assert!(!app.status.contains("処理の完了とカタログ更新を確認できませんでした"));
        assert!(root.path().join("logs/last-failed-task.log").is_file());
    }

    #[test]
    fn prioritize_blendshapes_surfaces_body_deformation_skips_dividers_and_defers_vrc() {
        let raw: Vec<String> = vec![
            "vrc.v_aa",
            "vrc.blink",
            "---Breasts---",
            "-------",
            "Eye_Smile",
            "Thigh_small",
            "Panty_squeeze",
            "Sock_squeeze",
            "Shrink_Clothes_on",
            "(Wear bra)Breasts_Big",
            "Nipple_ON",
            "Belly_Big",
            "Foot_heel",
            "Thigh_small",
            "   ",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let prioritized = prioritize_blendshapes(&raw);
        assert_eq!(
            prioritized,
            vec![
                "Thigh_small",
                "Panty_squeeze",
                "Sock_squeeze",
                "Shrink_Clothes_on",
                "(Wear bra)Breasts_Big",
                "Nipple_ON",
                "Belly_Big",
                "Foot_heel",
                "Eye_Smile",
                "vrc.v_aa",
                "vrc.blink",
            ]
        );
    }

    #[test]
    fn default_blendshape_targets_avoid_face_body_and_helper_collisions() {
        let milltina = PrefabCandidate {
            renderer_nodes: vec![
                PrefabRendererNode {
                    path: "Body".into(),
                    name: "Body".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: true,
                },
                PrefabRendererNode {
                    path: "Milltina_body".into(),
                    name: "Milltina_body".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: true,
                },
                PrefabRendererNode {
                    path: "Milltina_clothes".into(),
                    name: "Milltina_clothes".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: true,
                },
                PrefabRendererNode {
                    path: "Collider_Helper".into(),
                    name: "Collider_Helper".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: true,
                },
            ],
            ..Default::default()
        };
        assert_eq!(default_avatar_blendshape_target(&milltina, "Shrink_Clothes_on"), "Milltina_body");
        assert_eq!(default_avatar_blendshape_target(&milltina, "Panty_squeeze"), "Milltina_body");
        assert_eq!(default_avatar_blendshape_target(&milltina, "(Wear bra)Breasts_Big"), "Milltina_body");
        // Non-body shapes leave target_path empty for Batch.cs ApplyOverrides disambiguation.
        assert_eq!(default_avatar_blendshape_target(&milltina, "Eye_Smile"), "");

        // Single-body avatars resolve exact "Body" for body deformation shapes.
        let combined_body = PrefabCandidate {
            renderer_nodes: vec![
                PrefabRendererNode {
                    path: "Body".into(),
                    name: "Body".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: true,
                },
                PrefabRendererNode {
                    path: "Hair".into(),
                    name: "Hair".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: true,
                },
            ],
            ..Default::default()
        };
        assert_eq!(default_avatar_blendshape_target(&combined_body, "Thigh_small"), "Body");

        // Outfit target skips helper and inactive renderers.
        let outfit = PrefabCandidate {
            renderer_nodes: vec![
                PrefabRendererNode {
                    path: "Proxy_Helper".into(),
                    name: "Proxy_Helper".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: true,
                },
                PrefabRendererNode {
                    path: "Dress_Alt".into(),
                    name: "Dress_Alt".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: false,
                },
                PrefabRendererNode {
                    path: "Dress_Main".into(),
                    name: "Dress_Main".into(),
                    renderer_type: "SkinnedMeshRenderer".into(),
                    active: true,
                },
            ],
            ..Default::default()
        };
        assert_eq!(default_outfit_blendshape_target(&outfit), "Dress_Main");
    }

    #[test]
    fn selected_prefab_info_tolerates_identical_duplicate_archives_but_rejects_version_ambiguity() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("config.json"), r#"{"paths": {}, "workspace": "KaihenFactory/default"}"#).unwrap();
        let mut app = App::new(root.path().to_path_buf(), egui::Context::default());
        let mut product = sample_product("local:dup", "Milltina", "avatar", Some("1"), vec![]);
        let shared_sha = "e".repeat(64);
        product.packages[0].source = "b/v1/Milltina.unitypackage".into();
        product.packages[0].sha256 = shared_sha.clone();
        product.packages[0].prefabs[0].path = "Assets/Milltina/Milltina_kisekae.prefab".into();
        product.packages[0].prefabs[0].inspected = true;
        product.packages[0].prefabs[0].blendshapes = vec!["Belly_Big".into(), "Thigh_small".into()];

        // Duplicate prefab inside the same package (legacy catalog row) + duplicate archive copy with identical sha256.
        let dup_pf = product.packages[0].prefabs[0].clone();
        product.packages[0].prefabs.push(dup_pf);
        let mut copy_pkg = product.packages[0].clone();
        copy_pkg.source = "b/v1 (1)/Milltina.unitypackage".into();
        product.packages.push(copy_pkg);

        let guid = product.packages[0].prefabs[0].guid.clone();
        app.catalog.products.push(product);

        // Bound to one archive copy: resolves cleanly despite legacy duplicate prefab entries.
        app.selections.insert(
            "local:dup".into(),
            SelectedPrefab {
                guid: guid.clone(),
                package: Some(json!({"source": "b/v1/Milltina.unitypackage", "sha256": shared_sha})),
            },
        );
        assert_eq!(
            app.selected_prefab_info("local:dup").unwrap().blendshapes,
            ["Belly_Big", "Thigh_small"]
        );

        // Unbound (package: None) across identical-sha256 duplicate copies: still unambiguous.
        app.selections.get_mut("local:dup").unwrap().package = None;
        assert_eq!(
            app.selected_prefab_info("local:dup").unwrap().blendshapes,
            ["Belly_Big", "Thigh_small"]
        );

        // Adding a genuinely different archive version (different sha256) makes unbound selection ambiguous -> None.
        let mut other_ver = app.catalog.products[0].packages[0].clone();
        other_ver.source = "b/v2/Milltina.unitypackage".into();
        other_ver.sha256 = "f".repeat(64);
        other_ver.prefabs.truncate(1);
        app.catalog.products[0].packages.push(other_ver);
        assert!(app.selected_prefab_info("local:dup").is_none());
    }

    #[test]
    fn buyer_ux_platform_gate_and_empty_paths_guidance() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("config.json"), r#"{"paths": {}, "workspace": "KaihenFactory/default"}"#).unwrap();
        let mut app = App::new(root.path().to_path_buf(), egui::Context::default());
        assert_eq!(app.missing_selected_platform_names(), Vec::<&str>::new());
        // Empty paths must prompt opening 環境・詳細 rather than claiming catalog sync is running.
        assert_eq!(
            app.action_disabled_reason().as_deref(),
            Some("上部の「環境・詳細」で BOOTHの保存先 と作業フォルダを指定してください")
        );

        // With paths set but not ready and idle task, prompt 再同期.
        app.paths = ["C:/dummy_booth".into(), "C:/dummy_duckdb".into()];
        assert_eq!(
            app.action_disabled_reason().as_deref(),
            Some("上部の「再同期」で商品一覧を読み込んでください")
        );

        // When ready with avatar + item and Quest selected while quest=false in environment, block submission cleanly.
        app.ready = true;
        let av = sample_product("local:av", "Milltina", "avatar", Some("1001"), vec![]);
        let dress = sample_product("local:item", "Dress", "clothing", Some("2001"), vec!["1001"]);
        let av_guid = av.packages[0].prefabs[0].guid.clone();
        let item_guid = dress.packages[0].prefabs[0].guid.clone();
        app.catalog.products = vec![av, dress];
        app.catalog.platform_support.insert("windows".into(), true);
        app.catalog.platform_support.insert("quest".into(), false);
        app.catalog.platform_support.insert("ios".into(), false);
        app.avatar = Some("local:av".into());
        app.items = vec!["local:item".into()];
        app.selections.insert("local:av".into(), SelectedPrefab { guid: av_guid, package: None });
        app.selections.insert("local:item".into(), SelectedPrefab { guid: item_guid, package: None });
        app.compatible = true;
        app.platforms[1] = true; // Quest
        assert_eq!(app.missing_selected_platform_names(), vec!["Quest"]);
        let reason = app.action_disabled_reason().expect("missing Quest Build Support should block");
        assert!(reason.contains("Build Support"));
        assert!(reason.contains("Quest"));
        assert!(app.selection_source().is_none());

        // Unchecking Quest unblocks once platform_support matches.
        app.platforms[1] = false;
        assert!(app.missing_selected_platform_names().is_empty());
        assert!(app.action_disabled_reason().is_none());
        assert!(app.selection_source().is_some());

        // A populated support map missing a platform key is unconfirmed, never assumed.
        app.catalog.platform_support.remove("windows");
        assert_eq!(app.missing_selected_platform_names(), vec!["Windows"]);
        assert!(app.action_disabled_reason().unwrap().contains("Windows"));
        app.catalog.platform_support.insert("windows".into(), true);
        assert!(app.missing_selected_platform_names().is_empty());
    }

    #[test]
    fn deduplicated_packages_and_runtime_launcher_helpers() {
        let mut p1 = sample_product("local:p", "Milltina", "avatar", Some("1"), vec![]).packages.pop().unwrap();
        p1.source = "b/copy1/Milltina.unitypackage".into();
        p1.sha256 = "a".repeat(64);
        let mut p2 = p1.clone();
        p2.source = "b/copy2/Milltina.unitypackage".into();
        let mut p3 = p1.clone();
        p3.source = "b/v2/Milltina.unitypackage".into();
        p3.sha256 = "b".repeat(64);

        let sel = SelectedPrefab {
            guid: p1.prefabs[0].guid.clone(),
            package: Some(json!({"source": "b/copy2/Milltina.unitypackage", "sha256": "a".repeat(64)})),
        };
        let pkgs = [p1, p2, p3];
        let deduped = deduplicated_packages_for_display(&pkgs, Some(&sel));
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].0.source, "b/copy2/Milltina.unitypackage");
        assert_eq!(deduped[0].1, 2);
        assert_eq!(deduped[1].0.source, "b/v2/Milltina.unitypackage");
        assert_eq!(deduped[1].1, 1);

        let fake_deps_exe = PathBuf::from("M:/tmp/target/debug/deps/kaihenfactory-test.exe");
        assert!(current_app_exe_for_child(Some(&fake_deps_exe)).is_none());
    }

    #[test]
    fn headless_min_window_layout_and_item_hide_targets_skip_bones() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);

        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("config.json"), r#"{"paths": {}, "workspace": "KaihenFactory/default"}"#).unwrap();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        app.show_env_drawer = false;
        app.ready = true;

        let av = sample_product("local:av", "テスト素体アバター", "avatar", Some("1001"), vec![]);
        let mut dress = sample_product("local:dress", "テスト衣装", "clothing", Some("2001"), vec!["1001"]);
        dress.packages[0].prefabs[0].attachable_paths = vec![
            "Armature.1".into(),
            "Armature.1/Hips".into(),
            "Armature.1/Hips/Spine".into(),
        ];
        dress.packages[0].prefabs[0].renderer_nodes = vec![
            PrefabRendererNode {
                path: "Dress_Skirt".into(),
                name: "Dress_Skirt".into(),
                renderer_type: "SkinnedMeshRenderer".into(),
                active: true,
            },
            PrefabRendererNode {
                path: "Proxy_Helper".into(),
                name: "Proxy_Helper".into(),
                renderer_type: "SkinnedMeshRenderer".into(),
                active: true,
            },
        ];
        let av_guid = av.packages[0].prefabs[0].guid.clone();
        let dress_guid = dress.packages[0].prefabs[0].guid.clone();
        app.catalog.products = vec![av, dress];
        app.avatar = Some("local:av".into());
        app.items = vec!["local:dress".into()];
        app.selections.insert("local:av".into(), SelectedPrefab { guid: av_guid, package: None });
        app.selections.insert("local:dress".into(), SelectedPrefab { guid: dress_guid, package: None });
        app.item_fits.insert(
            "local:dress".into(),
            ItemFitDraft {
                fit_mode: FitMode::MochiFitter,
                ..Default::default()
            },
        );

        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(840.0, 520.0))),
            ..Default::default()
        };
        let mut found_skirt_hide = false;
        let mut found_bone_hide = false;
        for _ in 0..2 {
            let output = ctx.run(raw_input.clone(), |ctx| {
                let mut frame = eframe::Frame::_new_kittest();
                eframe::App::update(&mut app, ctx, &mut frame);
            });
            if let Some(acc) = output.platform_output.accesskit_update {
                for (_, node) in &acc.nodes {
                    if let Some(name) = node.value().or_else(|| node.label()) {
                        if name == "- Dress_Skirt" {
                            found_skirt_hide = true;
                        }
                        if name == "- Armature.1" || name == "- Hips" {
                            found_bone_hide = true;
                        }
                    }
                }
            }
        }
        assert!(found_skirt_hide, "expected renderer hide target button `- Dress_Skirt`");
        assert!(!found_bone_hide, "armature bones must not appear as item hide targets");
    }

    #[test]
    fn beginner_progress_humanize_and_recovery_helpers_work() {
        assert_eq!(
            parse_progress_step("(2/5) BOOTHの購入商品と対応情報を読み込み中..."),
            Some((2, 5, "BOOTHの購入商品と対応情報を読み込み中...".to_owned()))
        );
        assert!(parse_progress_step("通常の状態テキスト").is_none());

        let humanized = humanize_legacy_history_message("Close Unity Editor first");
        assert!(humanized.contains("Unity Editorが開いているため"));
        assert!(!humanized.contains("Close Unity"));

        // Live runtime messages must not be silently translated from English;
        // new runtime paths are expected to emit Japanese causes directly.
        let live_english = sanitize_user_message("Close Unity Editor first");
        assert_eq!(live_english, "Close Unity Editor first");
        let live_ids = sanitize_user_message(
            "処理を完了できませんでした：pid=1234 command=create-avatar avtr_11111111-2222-3333-4444-555555555555",
        );
        assert!(live_ids.contains("Unity") || !live_ids.is_empty());
        assert!(!live_ids.contains("pid="));
        assert!(!live_ids.contains("command="));
        assert!(!live_ids.contains("avtr_"));
        assert!(!live_ids.contains("11111111-2222"));

        let conflict = sanitize_user_message(
            "stopped: 11111111-1111-4111-8111-111111111111 依存アセットの候補が複数あり、同じGUIDの内容が異なるため上書きせず停止しました（候補: b12345/a.unitypackage、b12345/b.unitypackage）。このままでは衣装の依存関係を確定できないため改変を開始できません。対象パッケージの版を整理するか、Unityへ目的の依存アセットを手動導入して再同期してください。",
        );
        assert!(conflict.contains("依存アセットの候補が複数あり"));
        assert!(!conflict.contains("11111111-2222"));
        assert!(conflict.contains("b12345/a.unitypackage"));
        assert!(conflict.contains("再同期してください"));
        let cli_stripped = sanitize_user_message("check-setup --fix を実行するか mise run open-app");
        assert!(!cli_stripped.contains("check-setup --fix"));
        assert!(!cli_stripped.contains("mise run"));
        assert!(cli_stripped.contains("足りない準備を自動修復"));

        let mut diag = SetupDiagnostics::default();
        update_setup_diagnostics_from_output(
            &mut diag,
            r#"{"unity_editor":"C:/Unity.exe","platform_support":{"windows":true,"quest":true,"ios":false},"vrc_get_available":true,"unity_hub_available":true,"unity_license_likely_active":true,"booth_manager_available":true,"workspace_initialized":true,"vpm_ok":true,"cau_playmode_settings":{"reload_domain_disabled":true},"mochifitter_core_installed":false,"unipeek":{"available":false}}"#,
        );
        assert!(diag.unity_editor_found);
        assert!(diag.quest_support);
        assert!(diag.vrc_get_available);
        assert_eq!(diag.vpm_ok, Some(true));
        assert_eq!(diag.cau_playmode_ok, Some(true));

        let cat = Catalog::default();
        assert!(!catalog_has_public_warning(&cat));
        let mut warned = Catalog::default();
        warned.compatibility_error = Some("公開対応表を取得できません".into());
        assert!(catalog_has_public_warning(&warned));
        assert!(StatusPhase::Failure.is_failure());
        assert!(StatusPhase::NetworkFailure.is_failure());
        assert!(StatusPhase::LockBlocked.is_failure());
        assert!(!StatusPhase::Success.is_failure());
        assert!(!StatusPhase::Idle.is_failure());
        assert_eq!(classify_task_failure_phase("HTTP timeout while fetching"), StatusPhase::NetworkFailure);
        assert_eq!(classify_task_failure_phase("stopped: 処理に失敗しました"), StatusPhase::Failure);
        assert_eq!(
            extract_stopped_or_last_reason("KAIHEN_PROGRESS: (1/5)\nstopped: VPM管理ツール (vrc-get) が見つかりません"),
            Some("VPM管理ツール (vrc-get) が見つかりません".to_owned())
        );
        let cause = issue_card_cause_summary(&json!({
            "symptom_summary": "外観QAで描画できないマテリアルを検出しました",
            "symptom_detail": "renderer=Body/Mesh material=Hair shader=Missing/Error pid=1234 command=create-avatar guid 11111111-2222-3333-4444-555555555555"
        }));
        assert!(cause.contains("外観QAで描画できないマテリアルを検出しました"));
        assert!(cause.contains("renderer=Body/Mesh"));
        assert!(!cause.contains("11111111-2222-3333-4444-555555555555"));
        assert!(!cause.contains("pid="));
        assert!(!cause.contains("command="));
    }

    #[test]
    fn success_with_public_catalog_warning_and_error_word_in_log_has_no_recovery_actions() {
        let root = tempfile::tempdir().unwrap();
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::write(
            proj.join("Library/KaihenFactory/catalog.json"),
            r#"{"products": [], "compatibility_error": "公開対応表を取得できません"}"#,
        )
        .unwrap();
        fs::create_dir_all(root.path().join("logs")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": ws_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        let ctx = egui::Context::default();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        app.ready = true;
        let mut log = tempfile::NamedTempFile::new_in(root.path().join("logs")).unwrap();
        writeln!(log, "error: raw log line contains the word error").unwrap();
        writeln!(log, "KAIHEN_SYNC_RESULT: 同期完了：商品 0件").unwrap();
        writeln!(log, "KAIHEN_SYNC_COMPLETE").unwrap();
        log.as_file_mut().flush().unwrap();

        #[cfg(target_os = "windows")]
        let child = Command::new("cmd").args(["/C", "exit", "0"]).spawn().unwrap();
        #[cfg(not(target_os = "windows"))]
        let child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
        app.child = Some(
            RunningTask::spawn(child, log, "refresh-catalog", Vec::new(), ctx.clone()).unwrap(),
        );

        let deadline = Instant::now() + Duration::from_secs(5);
        while app.child.is_some() && Instant::now() < deadline {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.draw_ui(ctx);
            });
            if app.child.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(app.child.is_none());
        assert_eq!(app.status_phase, StatusPhase::Success, "status was: {}", app.status);
        assert!(app.status.contains("同期完了"));
        assert!(catalog_has_public_warning(&app.catalog));

        let mut nodes: Vec<(String, String)> = Vec::new();
        for _ in 0..2 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                app.draw_ui(ctx);
            });
            if let Some(update) = output.platform_output.accesskit_update {
                for (_, node) in update.nodes {
                    let label = node.label().unwrap_or("").to_owned();
                    let value = node.value().unwrap_or("").to_owned();
                    nodes.push((label, value));
                }
            }
        }
        let recovery_labels = [
            "再診断して修復",
            "安全に中断を取り消して再開",
            "通信設定を確認して再試行",
            "再開条件:",
        ];
        for (label, value) in &nodes {
            for needle in recovery_labels {
                assert!(
                    !label.contains(needle) && !value.contains(needle),
                    "success with public-catalog warning must not show recovery action {needle:?}: {label:?} / {value:?}"
                );
            }
        }
    }

    #[test]
    fn running_task_shows_non_stage_progress_elapsed_and_history_estimate() {
        let root = tempfile::tempdir().unwrap();
        let ws_parent = root.path().join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::create_dir_all(proj.join(".kaihenfactory/requests")).unwrap();
        fs::create_dir_all(proj.join(".kaihenfactory/results")).unwrap();
        fs::write(proj.join("Library/KaihenFactory/catalog.json"), r#"{"products": []}"#).unwrap();
        fs::create_dir_all(root.path().join("logs")).unwrap();
        let cfg = json!({
            "paths": {
                "BOOTH_ROOT": "",
                "UNITY_PROJECT_ROOT": ws_parent.to_string_lossy().to_string(),
            },
            "workspace": "KaihenFactory/default"
        });
        fs::write(root.path().join("config.json"), cfg.to_string()).unwrap();

        // Create one request/result pair so the history-based estimate is available.
        let sid = "aaaaaaaa-0000-4000-8000-000000000001";
        let req = proj.join(".kaihenfactory/requests").join(format!("{sid}.json"));
        let res = proj.join(".kaihenfactory/results").join(format!("{sid}.json"));
        fs::write(&req, "{}").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        fs::write(&res, "{}").unwrap();

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::new(root.path().to_path_buf(), ctx.clone());
        let mut log = tempfile::NamedTempFile::new_in(root.path().join("logs")).unwrap();
        writeln!(log, "KAIHEN_PROGRESS: Unity Batchmode / 4アングル試着生成中").unwrap();
        log.as_file_mut().flush().unwrap();
        let (_tx, rx) = mpsc::channel();
        app.child = Some(RunningTask {
            rx,
            log,
            task: "create-avatar",
            args: Vec::new(),
            started_at: Instant::now() - Duration::from_secs(65),
        });
        app.ready = false;
        app.last_log_poll = Instant::now() - Duration::from_secs(1);

        let mut labels: Vec<String> = Vec::new();
        for _ in 0..2 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                app.draw_ui(ctx);
            });
            if let Some(update) = output.platform_output.accesskit_update {
                for (_, node) in update.nodes {
                    if let Some(label) = node.label() {
                        labels.push(label.to_owned());
                    }
                    if let Some(value) = node.value() {
                        labels.push(value.to_owned());
                    }
                }
            }
        }
        let joined = labels.join("\n");
        assert!(
            joined.contains("Unity Batchmode / 4アングル試着生成中"),
            "4-angle generation progress must be visible for non-stage tasks: {joined}"
        );
        assert!(
            joined.contains("経過 1分5秒") && joined.contains("あなたの操作は不要です"),
            "elapsed time and no-action guidance must be visible: {joined}"
        );
        assert!(
            joined.contains("目安"),
            "history estimate must be shown when request/result history exists: {joined}"
        );
        assert!(parse_progress_step("(3/5) Unityと改変ツールを準備中...").is_some());
    }

    // ---- 初回起動〜1着目試着 UX integration regression tests (Items 204/175/206/207/176/208) ----

    fn ux_batch_app_with_ctx(root: &Path, ctx: egui::Context) -> App {
        let ws_parent = root.join("ws");
        let proj = ws_parent.join("KaihenFactory/default");
        fs::create_dir_all(proj.join(".kaihenfactory/requests")).unwrap();
        fs::create_dir_all(proj.join("Library/KaihenFactory")).unwrap();
        fs::create_dir_all(root.join("logs")).unwrap();
        fs::write(
            root.join("config.json"),
            json!({"paths": {}, "workspace": "KaihenFactory/default"}).to_string(),
        )
        .unwrap();
        let mut app = App::new(root.to_path_buf(), ctx);
        app.paths = [
            "booth".to_owned(),
            ws_parent.to_string_lossy().into_owned(),
        ];
        app
    }

    fn ux_batch_app(root: &Path) -> App {
        ux_batch_app_with_ctx(root, egui::Context::default())
    }

    fn ux_batch_prefab_product(
        key: &str,
        name: &str,
        role: &str,
        id: &str,
        guid: &str,
        source: &str,
        sha: &str,
        added_at_ns: i64,
    ) -> Product {
        let mut p = sample_product(key, name, role, Some(id), vec![]);
        p.packages[0].source = source.to_owned();
        p.packages[0].sha256 = sha.to_owned();
        p.packages[0].prefabs[0].guid = guid.to_owned();
        let prev = PreviousPrefab {
            guid: guid.to_owned(),
            source: source.to_owned(),
            sha256: sha.to_owned(),
        };
        if role == "avatar" {
            p.default_avatar_prefab = Some(prev);
        } else {
            p.default_item_prefab = Some(prev);
        }
        p.added_at_ns = added_at_ns;
        p
    }

    fn ux_batch_combo_row(
        avatar_key: &str,
        item_key: &str,
        tier: &str,
        fit_mode: &str,
        prepared: bool,
        used_before: bool,
    ) -> Value {
        let conv = fit_mode == "mochifitter";
        json!({
            "avatar_product_key": avatar_key,
            "item_product_key": item_key,
            "compatibility_tier": tier,
            "compatibility_label": tier,
            "fit_mode": fit_mode,
            "source_character": if conv { "shinano" } else { "" },
            "target_character": if conv { "milltina" } else { "" },
            "profile_id": if conv { "520->232" } else { "" },
            "source_avatar_product_id": if conv { "9001" } else { "" },
            "source_profile_id": if conv { "520" } else { "" },
            "target_profile_id": if conv { "232" } else { "" },
            "source_profile_owned": prepared,
            "target_profile_owned": prepared,
            "source_profile_free": prepared,
            "target_profile_free": prepared,
            "mochifitter_profiles_owned": prepared,
            "evidence": format!("evidence: {tier}"),
            "evidence_source": "test",
            "used_before": used_before,
            "item_package_source": "item/pkg.unitypackage",
            "item_package_sha256": "c".repeat(64),
            "item_prefab_guid": "2".repeat(32),
            "item_prefab_path": "Assets/Item.prefab",
            "avatar_prefab_guid": null,
        })
    }

    fn ux_batch_route_app(combinations: Vec<Value>) -> (tempfile::TempDir, App) {
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_app(root.path());
        let avatar = ux_batch_prefab_product(
            "local:av",
            "Avatar A",
            "avatar",
            "1001",
            &"1".repeat(32),
            "av/pkg.unitypackage",
            &"a".repeat(64),
            0,
        );
        let item = ux_batch_prefab_product(
            "local:item",
            "Dress B",
            "clothing",
            "2001",
            &"2".repeat(32),
            "item/pkg.unitypackage",
            &"c".repeat(64),
            0,
        );
        app.selections.insert(
            "local:av".into(),
            SelectedPrefab::from(avatar.default_avatar_prefab.as_ref().unwrap()),
        );
        app.avatar = Some("local:av".into());
        app.catalog.products = vec![avatar, item];
        app.catalog.combinations = combinations;
        app.ready = true;
        (root, app)
    }

    fn ux_batch_draw_accesskit_labels(app: &mut App) -> Vec<String> {
        let ctx = app.ctx.clone();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1320.0, 840.0),
            )),
            ..Default::default()
        };
        let mut labels = Vec::new();
        for _ in 0..1 {
            let output = ctx.run(raw_input.clone(), |ctx| {
                app.draw_ui(ctx);
            });
            if let Some(update) = output.platform_output.accesskit_update {
                // Each frame emits a fresh tree; keep only the latest frame to avoid
                // double-counting nodes whose accesskit IDs change between frames.
                labels = update
                    .nodes
                    .into_iter()
                    .flat_map(|(_, node)| {
                        let mut values = Vec::new();
                        if let Some(label) = node.label() {
                            values.push(label.to_owned());
                        }
                        if let Some(value) = node.value() {
                            values.push(value.to_owned());
                        }
                        values
                    })
                    .collect();
            }
        }
        // AccessKit exposes the same visible text on more than one node (for example
        // widget label plus static-text/value mirror), so count distinct visible labels.
        labels.sort();
        labels.dedup();
        labels
    }

    #[test]
    fn item204_setup_checklist_owns_state_license_and_single_primary_action() {
        let paths_empty = ["".to_owned(), "".to_owned()];
        let paths_booth_only = ["booth".to_owned(), "".to_owned()];
        let paths_ok = ["booth".to_owned(), "work".to_owned()];
        let diag_missing = SetupDiagnostics::default();
        let mut diag = SetupDiagnostics::default();
        diag.unity_editor_found = true;
        diag.unity_license_active = false;
        diag.vrc_get_available = false;
        let diag_license_missing = diag.clone();
        diag.unity_license_active = true;
        let diag_vrc_missing = diag.clone();
        diag.vrc_get_available = true;
        let diag_ok = diag;

        let empty = SetupChecklist::evaluate(&paths_empty, &diag_missing, 0, 0, false, false);
        assert!(empty.show_guide_block());
        assert!(empty.initial_setup_incomplete());
        assert_eq!(empty.primary_action(&paths_empty), SetupPrimaryAction::ChooseBoothPath);
        assert!(!empty.needs_purchase_storage_guidance());

        let partial = SetupChecklist::evaluate(&paths_booth_only, &diag_missing, 0, 0, false, false);
        assert_eq!(partial.primary_action(&paths_booth_only), SetupPrimaryAction::OpenEnvDrawer);

        let config_err = SetupChecklist::evaluate(&paths_ok, &diag_ok, 5, 0, true, true);
        assert!(config_err.initial_setup_incomplete());
        assert_eq!(config_err.primary_action(&paths_ok), SetupPrimaryAction::OpenEnvDrawer);

        let no_editor = SetupChecklist::evaluate(&paths_ok, &diag_missing, 5, 0, true, false);
        assert_eq!(no_editor.primary_action(&paths_ok), SetupPrimaryAction::OpenUnityHub);

        // Item 204: an unauthenticated Unity license counts as unfinished.
        let no_license = SetupChecklist::evaluate(&paths_ok, &diag_license_missing, 5, 0, true, false);
        assert!(no_license.initial_setup_incomplete());
        assert!(no_license.show_guide_block());
        assert_eq!(no_license.primary_action(&paths_ok), SetupPrimaryAction::OpenUnityHub);

        let no_vrc = SetupChecklist::evaluate(&paths_ok, &diag_vrc_missing, 5, 0, true, false);
        assert_eq!(no_vrc.primary_action(&paths_ok), SetupPrimaryAction::InstallVrcGet);

        let prepared_ready = SetupChecklist::evaluate(&paths_ok, &diag_ok, 5, 1, true, false);
        assert!(!prepared_ready.show_guide_block());
        assert!(!prepared_ready.initial_setup_incomplete());
        assert_eq!(prepared_ready.primary_action(&paths_ok), SetupPrimaryAction::None);

        // Normal sync with 0 products: purchase/storage guidance, no recovery/primary CTA.
        let empty_booth = SetupChecklist::evaluate(&paths_ok, &diag_ok, 0, 0, true, false);
        assert!(empty_booth.show_guide_block());
        assert!(empty_booth.needs_purchase_storage_guidance());
        assert_eq!(empty_booth.primary_action(&paths_ok), SetupPrimaryAction::None);
    }

    #[test]
    fn item204_ui_merges_setup_and_empty_state_without_duplicate_guidance_or_recovery_buttons() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_batch_app_with_ctx(root.path(), ctx);
        app.paths = [String::new(), String::new()];
        app.show_env_drawer = false;
        app.setup_diag = SetupDiagnostics::default();
        let labels = ux_batch_draw_accesskit_labels(&mut app);
        assert_eq!(
            labels.iter().filter(|l| l.as_str() == "はじめの準備").count(),
            1,
            "duplicate setup label: {labels:?}"
        );
        assert_eq!(
            labels.iter().filter(|l| l.as_str() == "BOOTH保存先を選ぶ…").count(),
            1,
            "empty config should show exactly one primary CTA: {labels:?}"
        );
        for absent in [
            "環境・詳細を開く",
            "Unity Hubを開く",
            "Unity Hub をダウンロード",
            "vrc-get を自動導入",
            "はじめに：かんたん初期設定",
            "最初のアバター改変の進め方",
            "はじめての試着ガイド",
            "再診断して修復",
        ] {
            assert!(
                !labels.iter().any(|l| l == absent),
                "unexpected label {absent:?} in empty-config setup UI: {labels:?}"
            );
        }

        // Already-prepared, normal sync with 0 products: one purchase/storage guidance,
        // no purchase-recovery button, no duplicate guide block.
        let root2 = tempfile::tempdir().unwrap();
        let ctx2 = egui::Context::default();
        ctx2.enable_accesskit();
        theme::apply(&ctx2);
        let _ = install_japanese_font(&ctx2);
        let mut app2 = ux_batch_app_with_ctx(root2.path(), ctx2);
        app2.show_env_drawer = false;
        app2.ready = true;
        app2.paths = ["booth".into(), root2.path().join("ws").to_string_lossy().into_owned()];
        app2.setup_diag = SetupDiagnostics {
            unity_editor_found: true,
            unity_license_active: true,
            vrc_get_available: true,
            mochifitter_installed: true,
            ..Default::default()
        };
        app2.catalog.products.clear();
        let labels = ux_batch_draw_accesskit_labels(&mut app2);
        assert_eq!(labels.iter().filter(|l| l.as_str() == "はじめの準備").count(), 1);
        assert_eq!(
            labels
                .iter()
                .filter(|l| l.contains("BOOTH Library Managerで商品を追加・ダウンロード"))
                .count(),
            1,
            "purchase/storage guidance must appear exactly once: {labels:?}"
        );
        for absent in [
            "はじめに：かんたん初期設定",
            "最初のアバター改変の進め方",
            "はじめての試着ガイド",
            "再診断して修復",
            "安全に中断を取り消して再開",
            "通信設定を確認して再試行",
            "BOOTH保存先を選ぶ…",
            "環境・詳細を開く",
            "Unity Hubを開く",
            "vrc-get を自動導入",
        ] {
            assert!(
                !labels.iter().any(|l| l == absent),
                "unexpected duplicate/recovery/primary label {absent:?}: {labels:?}"
            );
        }
    }

    #[test]
    fn item175_mochifitter_downloaded_is_distinct_from_installed_and_explains_next_step() {
        let formatted_downloaded = format_check_setup_output(
            r#"{"ok": false, "unity_editor": "C:/Unity/Unity.exe", "platform_support": {"windows": true, "quest": true, "ios": false}, "vpm_ok": true, "vpm_missing": [], "mochifitter_core_installed": false, "mochifitter_core_downloaded": true, "mochifitter_status": "downloaded"}"#,
        );
        assert!(formatted_downloaded.contains("MochiFitter本体: ダウンロード済み（BLM内・Unityプロジェクトへは未導入）"));
        assert!(formatted_downloaded.contains("次の操作:"));
        assert!(formatted_downloaded.contains("もちふぃった～プロファイル"));

        let formatted_installed = format_check_setup_output(
            r#"{"ok": true, "mochifitter_core_installed": true, "mochifitter_core_downloaded": true, "mochifitter_status": "installed"}"#,
        );
        assert!(formatted_installed.contains("MochiFitter本体: 導入済み"));
        assert!(!formatted_installed.contains("ダウンロード済み（BLM内"));

        let mut diag = SetupDiagnostics::default();
        let paths = ["booth".to_owned(), "work".to_owned()];
        diag.mochifitter_downloaded = true;
        let downloaded = SetupChecklist::evaluate(&paths, &diag, 1, 0, true, false);
        assert!(downloaded.mochifitter_label().contains("ダウンロード済み"));
        assert!(downloaded.mochifitter_label().contains("BLM内"));
        assert!(downloaded.mochifitter_label().contains("Unityプロジェクトへ未導入"));
        diag.mochifitter_installed = true;
        let installed = SetupChecklist::evaluate(&paths, &diag, 1, 0, true, false);
        assert!(installed.mochifitter_label().contains("導入済み"));
        diag.mochifitter_installed = false;
        diag.mochifitter_downloaded = false;
        let missing = SetupChecklist::evaluate(&paths, &diag, 1, 0, true, false);
        assert!(missing.mochifitter_label().contains("未導入"));

        let root = tempfile::tempdir().unwrap();
        let booth = root.path().join("booth");
        fs::create_dir_all(&booth).unwrap();
        fs::write(
            root.path().join("config.json"),
            json!({
                "paths": {"BOOTH_ROOT": booth.to_string_lossy()},
                "booth_library_db": root.path().join("missing-booth-metadata.db").to_string_lossy()
            })
            .to_string(),
        )
        .unwrap();
        assert!(!kaihen_runtime::setup::mochifitter_package_downloaded(root.path(), None));
        fs::write(booth.join("MochiFitter_v2.zip"), b"pkg").unwrap();
        assert!(kaihen_runtime::setup::mochifitter_package_downloaded(root.path(), None));

        let root2 = tempfile::tempdir().unwrap();
        fs::write(
            root2.path().join("config.json"),
            json!({"paths": {}, "booth_library_db": root2.path().join("missing-booth-metadata.db").to_string_lossy()}).to_string(),
        )
        .unwrap();
        let data = root2.path().join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(
            data.join("catalog.json"),
            json!({"products": [{"product_key": "local:mf", "name": "もちふぃった～", "saved": true}]}).to_string(),
        )
        .unwrap();
        assert!(kaihen_runtime::setup::mochifitter_package_downloaded(root2.path(), Some(&data)));
    }

    #[test]
    fn item206_route_determination_auto_confirm_missing_block_and_mixed_outfits() {
        // Pure matrix: confirmed > listed > convertible prepared > convertible missing > unconfirmed.
        let confirmed = ux_batch_combo_row("local:av", "local:item", "confirmed", "mochifitter", false, true);
        let listed = ux_batch_combo_row("local:av", "local:item", "listed", "native", false, false);
        let prepared = ux_batch_combo_row("local:av", "local:item", "convertible", "mochifitter", true, false);
        let missing = ux_batch_combo_row("local:av", "local:item", "convertible", "mochifitter", false, false);

        let r = route_for_pair(&[confirmed.clone()], "local:av", "local:item", None, false);
        assert_eq!(r.tier, RouteTier::Confirmed);
        assert!(r.auto_confirmed());
        assert_eq!(r.fit_mode, FitMode::MochiFitter);
        assert_eq!((r.source_character.as_str(), r.target_character.as_str(), r.profile_id.as_str()), ("shinano", "milltina", "520->232"));

        let r = route_for_pair(&[listed.clone()], "local:av", "local:item", None, false);
        assert_eq!(r.tier, RouteTier::Listed);
        assert!(!r.auto_confirmed());

        let r = route_for_pair(&[prepared.clone()], "local:av", "local:item", None, false);
        assert_eq!(r.tier, RouteTier::ConvertiblePrepared);
        assert!(r.auto_confirmed());

        let r = route_for_pair(&[missing.clone()], "local:av", "local:item", None, false);
        assert_eq!(r.tier, RouteTier::ConvertibleMissing);
        assert!(r.missing_profile());
        assert!(!r.auto_confirmed());

        let r = route_for_pair(&[], "local:av", "local:item", None, false);
        assert_eq!(r.tier, RouteTier::Unconfirmed);
        assert!(!r.auto_confirmed());

        let r = route_for_pair(&[missing, listed, prepared, confirmed], "local:av", "local:item", None, false);
        assert_eq!(r.tier, RouteTier::Confirmed, "confirmed evidence must win over shorter routes");

        // Confirmed (past success) -> auto normal route, no explicit Step 3 checkbox required.
        let (_root, mut app) = ux_batch_route_app(vec![ux_batch_combo_row(
            "local:av", "local:item", "confirmed", "native", false, true,
        )]);
        app.add_item("local:item", false);
        assert_eq!(app.item_routes["local:item"].tier, RouteTier::Confirmed);
        assert!(app.item_needs_explicit_confirmation("local:item") == false);
        assert_eq!(app.effective_item_fit("local:item").fit_mode, FitMode::Native);
        assert_eq!(app.selection_source(), Some("previous_upload"));
        assert_eq!(app.action_disabled_reason(), None);

        // Listed only -> shown as normal candidate but requires explicit confirmation.
        let (_root, mut app) = ux_batch_route_app(vec![ux_batch_combo_row(
            "local:av", "local:item", "listed", "native", false, false,
        )]);
        app.add_item("local:item", false);
        assert_eq!(app.item_routes["local:item"].tier, RouteTier::Listed);
        assert!(app.item_needs_explicit_confirmation("local:item"));
        assert_eq!(app.effective_item_fit("local:item").fit_mode, FitMode::Native);
        assert_eq!(app.selection_source(), None);
        assert!(app.action_disabled_reason().unwrap().contains("Step 3"));
        assert!(app.save_selection().is_err());

        // Convertible with profile prepared -> automatic MochiFitter route with source/target/profile.
        let (_root, mut app) = ux_batch_route_app(vec![ux_batch_combo_row(
            "local:av", "local:item", "convertible", "mochifitter", true, false,
        )]);
        app.add_item("local:item", false);
        let route = app.item_routes["local:item"].clone();
        assert_eq!(route.tier, RouteTier::ConvertiblePrepared);
        assert!(route.auto_confirmed());
        assert!(route.profile_guidance.contains("shinano → milltina"));
        assert!(route.profile_guidance.contains("Profile 520->232"));
        let fit = app.effective_item_fit("local:item");
        assert_eq!(fit.fit_mode, FitMode::MochiFitter);
        assert_eq!((fit.source_character.as_str(), fit.target_character.as_str(), fit.profile_id.as_str()), ("shinano", "milltina", "520->232"));
        assert_eq!(app.item_needs_explicit_confirmation("local:item"), false);
        assert_eq!(app.selection_source(), Some("mochifitter"));
        assert_eq!(app.action_disabled_reason(), None);

        // Convertible with missing profile -> never falls back to Native; save/generate stays blocked.
        let (_root, mut app) = ux_batch_route_app(vec![ux_batch_combo_row(
            "local:av", "local:item", "convertible", "mochifitter", false, false,
        )]);
        app.add_item("local:item", false);
        let route = app.item_routes["local:item"].clone();
        assert_eq!(route.tier, RouteTier::ConvertibleMissing);
        assert!(route.missing_profile());
        assert_eq!(app.effective_item_fit("local:item").fit_mode, FitMode::MochiFitter);
        let missing_reason = app.item_route_missing_reason("local:item").expect("missing profile reason");
        assert!(missing_reason.contains("変換元プロファイルが未導入"));
        assert!(missing_reason.contains("フォールバックできません"));
        assert!(app.action_disabled_reason().unwrap().contains("フォールバックできません"));
        assert_eq!(app.selection_source(), None);
        assert!(app.save_selection().is_err());
        // Even ticking the generic confirmation checkbox cannot bypass a missing profile.
        app.compatible = true;
        assert_eq!(app.selection_source(), None);
        assert!(app.action_disabled_reason().unwrap().contains("変換元プロファイルが未導入"));

        // Mixed outfit keeps each item's own route (confirmed native + prepared conversion).
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_app(root.path());
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        let item1 = ux_batch_prefab_product(
            "local:hair", "Hair C", "clothing", "2001", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        let item2 = ux_batch_prefab_product(
            "local:dress", "Dress D", "clothing", "2002", &"3".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        app.selections.insert(
            "local:av".into(),
            SelectedPrefab::from(avatar.default_avatar_prefab.as_ref().unwrap()),
        );
        app.avatar = Some("local:av".into());
        app.catalog.products = vec![avatar.clone(), item1, item2];
        app.catalog.combinations = vec![
            ux_batch_combo_row("local:av", "local:hair", "confirmed", "native", false, true),
            ux_batch_combo_row("local:av", "local:dress", "convertible", "mochifitter", true, false),
        ];
        app.ready = true;
        app.add_item("local:hair", false);
        app.add_item("local:dress", false);
        assert_eq!(app.item_routes["local:hair"].tier, RouteTier::Confirmed);
        assert_eq!(app.item_routes["local:dress"].tier, RouteTier::ConvertiblePrepared);
        assert_eq!(app.effective_item_fit("local:hair").fit_mode, FitMode::Native);
        assert_eq!(app.effective_item_fit("local:dress").fit_mode, FitMode::MochiFitter);
        assert_eq!(app.selection_source(), Some("mochifitter"));
        assert_eq!(app.action_disabled_reason(), None);

        // Past-success re-target restores the same route/settings from saved request + combinations.
        let old_req = json!({
            "selection_id": "11111111-2222-4333-8444-555555555555",
            "avatar_product_key": "local:av",
            "avatar_prefab_guid": "1".repeat(32),
            "avatar_package": {"source": "av/pkg.unitypackage", "sha256": "a".repeat(64)},
            "items": [{
                "product_key": "local:dress",
                "prefab_guid": "3".repeat(32),
                "package": {"source": "item/pkg.unitypackage", "sha256": "c".repeat(64)},
                "fit_mode": "mochifitter",
                "source_character": "shinano",
                "target_character": "milltina",
                "profile_id": "520->232",
                "remove_objects": []
            }],
            "avatar_name": "Past Success",
            "platforms": ["windows"],
            "visibility": "private",
            "upload_mode": "new",
            "fit_mode": "mochifitter",
            "compatibility_confirmed": true,
            "compatibility_source": "manual"
        });
        app.restore_selection_for_reedit(&old_req, None).unwrap();
        let restored_fit = app.effective_item_fit("local:dress");
        assert_eq!(restored_fit.fit_mode, FitMode::MochiFitter);
        assert_eq!((restored_fit.source_character.as_str(), restored_fit.target_character.as_str(), restored_fit.profile_id.as_str()), ("shinano", "milltina", "520->232"));
        let route = app.item_routes["local:dress"].clone();
        assert_eq!(route.tier, RouteTier::ConvertiblePrepared);
        assert_eq!(app.selection_source(), Some("mochifitter"));
        assert_eq!(app.action_disabled_reason(), None);
    }

    #[test]
    fn item206_default_ui_folds_manual_conversion_fields_into_collapsed_settings() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_batch_app_with_ctx(root.path(), ctx);
        app.ready = true;
        app.show_env_drawer = false;
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        let item = ux_batch_prefab_product(
            "local:item", "Dress B", "clothing", "2001", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        app.selections.insert("local:av".into(), SelectedPrefab::from(avatar.default_avatar_prefab.as_ref().unwrap()));
        app.selections.insert("local:item".into(), SelectedPrefab::from(item.default_item_prefab.as_ref().unwrap()));
        app.avatar = Some("local:av".into());
        app.items = vec!["local:item".into()];
        app.item_fits.insert(
            "local:item".into(),
            ItemFitDraft {
                fit_mode: FitMode::MochiFitter,
                source_character: String::new(),
                target_character: String::new(),
                profile_id: String::new(),
            },
        );
        app.catalog.products = vec![avatar, item];
        let labels = ux_batch_draw_accesskit_labels(&mut app);
        assert!(labels.iter().any(|l| l == "適用方式・詳細"), "outer details header missing: {labels:?}");
        assert!(labels.iter().any(|l| l == "変換設定を変更"), "nested conversion settings header missing: {labels:?}");
        assert!(
            !labels.iter().any(|l| l == "変換元キャラ" || l == "変換先キャラ" || l.contains("Profile ID")),
            "manual conversion fields must be folded/collapsed by default: {labels:?}"
        );
    }

    #[test]
    fn item207_relation_counts_default_filter_badges_and_zero_cause_clear_actions() {
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        let normal = ux_batch_prefab_product(
            "local:normal", "Conversion C", "clothing", "2001", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        let conversion = ux_batch_prefab_product(
            "local:conv", "Normal B", "clothing", "2002", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        let unconfirmed = ux_batch_prefab_product(
            "local:unconf", "Unconfirmed D", "clothing", "2003", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        let excluded = sample_product("local:misc", "Misc E", "excluded", Some("3001"), vec![]);
        let products = vec![avatar.clone(), normal, conversion, unconfirmed, excluded];
        let combinations = vec![
            ux_batch_combo_row("local:av", "local:normal", "listed", "native", false, false),
            ux_batch_combo_row("local:av", "local:conv", "convertible", "mochifitter", true, false),
        ];
        let idx: Vec<_> = products.iter().map(ProductSearchEntry::from_product).collect();
        let counts = avatar_relation_counts(&products, &combinations, Some("local:av"), Some("1001"));
        assert_eq!(counts, [1, 1, 1]);
        let selectable_total = products.iter().filter(|p| p.can_item()).count();
        assert_eq!(counts.iter().sum::<usize>(), selectable_total);

        assert_eq!(CompatibilityFilter::default(), CompatibilityFilter::Compatible);
        // Names were chosen so alphabetical index order is [0,2,1,3].
        assert_eq!(
            filter_product_indices_advanced(&products, &idx, "candidates", CompatibilityFilter::Compatible, Some("local:av"), Some("1001"), &combinations, "", SortOrder::NameAsc),
            vec![0, 1, 2]
        );
        assert_eq!(
            filter_product_indices_advanced(&products, &idx, "candidates", CompatibilityFilter::Normal, Some("local:av"), Some("1001"), &combinations, "", SortOrder::NameAsc),
            vec![0, 1]
        );
        assert_eq!(
            filter_product_indices_advanced(&products, &idx, "candidates", CompatibilityFilter::Conversion, Some("local:av"), Some("1001"), &combinations, "", SortOrder::NameAsc),
            vec![0, 2]
        );
        assert_eq!(
            filter_product_indices_advanced(&products, &idx, "candidates", CompatibilityFilter::Unconfirmed, Some("local:av"), Some("1001"), &combinations, "", SortOrder::NameAsc),
            vec![0, 3]
        );
        assert_eq!(
            filter_product_indices_advanced(&products, &idx, "candidates", CompatibilityFilter::All, Some("local:av"), Some("1001"), &combinations, "", SortOrder::NameAsc),
            vec![0, 1, 2, 3]
        );

        assert_eq!(
            avatar_relation_for_product(&products[1], Some("local:av"), Some("1001"), &combinations),
            AvatarRelation::Normal
        );
        assert_eq!(
            avatar_relation_for_product(&products[2], Some("local:av"), Some("1001"), &combinations),
            AvatarRelation::Conversion
        );
        assert_eq!(
            avatar_relation_for_product(&products[3], Some("local:av"), Some("1001"), &combinations),
            AvatarRelation::Unconfirmed
        );
        let legacy = sample_product("local:legacy", "Legacy", "clothing", Some("2004"), vec!["1001"]);
        assert_eq!(
            avatar_relation_for_product(&legacy, Some("local:av"), Some("1001"), &[]),
            AvatarRelation::Normal
        );

        // Empty causes + one-action clear.
        let cause = empty_closet_cause(&products, false, false, true, "zzz", true, CompatibilityFilter::Compatible, "candidates").unwrap();
        assert!(cause.0.contains("検索条件に一致する商品がありません"));
        assert_eq!(cause.1, Some("検索をクリア"));

        let subset = vec![avatar.clone(), sample_product("local:u", "Only Unconfirmed", "clothing", Some("2009"), vec![])];
        let cause = empty_closet_cause(&subset, false, false, true, "", true, CompatibilityFilter::Compatible, "candidates").unwrap();
        assert!(cause.0.contains("通常対応・変換対応の衣装がありません"));
        assert_eq!(cause.1, Some("対応フィルターを解除"));
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_app(root.path());
        app.avatar = Some("local:av".into());
        app.catalog.products = subset;
        app.setup_diag = SetupDiagnostics::default();
        app.repair_for_empty_cause_test();
        app.compat_filter = CompatibilityFilter::Compatible;
        app.ensure_filtered_rows(Some("1001"));
        assert!(!app.filtered_rows.is_empty());
        app.clear_closet_empty_cause("対応フィルターを解除");
        assert_eq!(app.compat_filter, CompatibilityFilter::All);
        app.ensure_filtered_rows(Some("1001"));
        assert!(app.filtered_rows.len() >= 2, "clearing compatibility filter must reveal unconfirmed outfit");

        let cause = empty_closet_cause(&products, false, false, true, "", false, CompatibilityFilter::Compatible, "wait").unwrap();
        assert!(cause.0.contains("準備中の商品はありません"));
        assert_eq!(cause.1, Some("分類をすべてに戻す"));
        app.product_filter = "wait";
        app.clear_closet_empty_cause("分類をすべてに戻す");
        assert_eq!(app.product_filter, "candidates");
        app.search = "zzz".into();
        app.clear_closet_empty_cause("検索をクリア");
        assert!(app.search.is_empty());

        let cause = empty_closet_cause(&[], false, false, true, "", false, CompatibilityFilter::Compatible, "candidates").unwrap();
        assert_eq!(cause, ("商品がありません。", None));

        // Selecting/restoring an avatar defaults to normal+conversion compatible outfits.
        let root2 = tempfile::tempdir().unwrap();
        let mut app2 = ux_batch_app(root2.path());
        let mut av_last = avatar.clone();
        av_last.last_avatar = av_last.default_avatar_prefab.clone();
        app2.catalog.products = vec![av_last, products[1].clone(), products[2].clone(), products[3].clone()];
        app2.catalog.combinations = combinations;
        app2.restore_avatar = true;
        app2.compat_filter = CompatibilityFilter::All;
        app2.repair_for_empty_cause_test();
        app2.restore_last_avatar();
        assert_eq!(app2.avatar.as_deref(), Some("local:av"));
        assert_eq!(app2.compat_filter, CompatibilityFilter::Compatible);
        app2.ensure_filtered_rows(Some("1001"));
        assert_eq!(app2.filtered_rows, vec![0, 1, 2]);
    }

    impl App {
        fn repair_for_empty_cause_test(&mut self) {
            self.ready = true;
            self.catalog_gen = self.catalog_gen.wrapping_add(1);
            self.search_index = self.catalog.products.iter().map(ProductSearchEntry::from_product).collect();
            self.filter_cache_key = FilterCacheKey::default();
        }
    }

    #[test]
    fn item176_sort_orders_combine_with_search_and_preserve_selection_state() {
        let p0 = ux_batch_prefab_product("local:k2", "Outfit Beta", "clothing", "2002", &"2".repeat(32), "item/pkg.unitypackage", &"c".repeat(64), 300);
        let p1 = ux_batch_prefab_product("local:k1", "outfit alpha", "clothing", "2001", &"2".repeat(32), "item/pkg.unitypackage", &"c".repeat(64), 100);
        let p2 = ux_batch_prefab_product("local:k3", "Outfit Alpha", "clothing", "2003", &"2".repeat(32), "item/pkg.unitypackage", &"c".repeat(64), 200);
        let p3 = ux_batch_prefab_product("local:k4", "Co-op Dress", "clothing", "2004", &"2".repeat(32), "item/pkg.unitypackage", &"c".repeat(64), 400);
        let products = vec![p0, p1, p2, p3];
        let idx: Vec<_> = products.iter().map(ProductSearchEntry::from_product).collect();
        let sort = |order: SortOrder, term: &str| {
            filter_product_indices_advanced(
                &products,
                &idx,
                "clothing",
                CompatibilityFilter::All,
                None,
                None,
                &[],
                term,
                order,
            )
        };
        assert_eq!(sort(SortOrder::NameAsc, ""), vec![3, 1, 2, 0]);
        assert_eq!(sort(SortOrder::NameDesc, ""), vec![0, 1, 2, 3]);
        assert_eq!(sort(SortOrder::RecentlyAdded, ""), vec![3, 0, 2, 1]);
        assert_eq!(sort(SortOrder::OldestAdded, ""), vec![1, 2, 0, 3]);
        // Item 203 sanitized display-name key + product_key tie-break.
        assert_eq!(display_name_sort_key("11111111-2222-4333-8444-555555555555 Outfit"), "outfit");
        assert_eq!(display_name_sort_key("Outfit"), "outfit");
        // Sorting composes with search and classification filters.
        assert_eq!(sort(SortOrder::RecentlyAdded, "outfit"), vec![0, 2, 1]);
        assert_eq!(sort(SortOrder::NameDesc, "alpha"), vec![1, 2]);

        // Changing sort/filter recomputes rows without dropping current selection state.
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_app(root.path());
        app.catalog.products = products;
        app.product_filter = "clothing";
        app.compat_filter = CompatibilityFilter::All;
        app.search = "outfit".into();
        app.avatar = Some("local:av".into());
        app.items = vec!["local:k2".into()];
        app.selections.insert(
            "local:k2".into(),
            SelectedPrefab { guid: "2".repeat(32), package: None },
        );
        app.repair_for_empty_cause_test();
        app.sort_order = SortOrder::RecentlyAdded;
        app.ensure_filtered_rows(Some("1001"));
        assert_eq!(app.filtered_rows, vec![0, 2, 1]);
        assert_eq!(app.avatar.as_deref(), Some("local:av"));
        assert_eq!(app.items, vec!["local:k2".to_owned()]);
        assert!(app.selections.contains_key("local:k2"));
        app.sort_order = SortOrder::OldestAdded;
        app.ensure_filtered_rows(Some("1001"));
        assert_eq!(app.filtered_rows, vec![1, 2, 0]);
        assert_eq!(app.items, vec!["local:k2".to_owned()]);
        assert_eq!(app.sort_order, SortOrder::OldestAdded);
    }

    fn ux_batch_proposal_payload(
        selection_id: &str,
        tier: &str,
        actionable_now: bool,
        past_success: bool,
        conversion_prepared: bool,
        conversion_required: bool,
        fit_mode: &str,
    ) -> Value {
        let mut item = json!({
            "product_key": "local:item",
            "prefab_guid": "2".repeat(32),
            "package": {"source": "item/pkg.unitypackage", "sha256": "c".repeat(64)},
            "display_name": "Dress B",
            "fit_mode": fit_mode,
            "remove_objects": []
        });
        if conversion_required {
            item["source_character"] = json!("shinano");
            item["target_character"] = json!("milltina");
            item["profile_id"] = json!("520->232");
        }
        json!({
            "selection_id": selection_id,
            "origin": "scheduled",
            "decision": "proposed",
            "avatar_product_key": "local:av",
            "avatar_prefab_guid": "1".repeat(32),
            "avatar_package": {"source": "av/pkg.unitypackage", "sha256": "a".repeat(64)},
            "items": [item],
            "avatar_name": "Avatar A + Dress B",
            "avatar_display_name": "Avatar A",
            "platforms": ["windows"],
            "visibility": "private",
            "upload_mode": "new",
            "fit_mode": fit_mode,
            "source_character": if conversion_required { json!("shinano") } else { Value::Null },
            "target_character": if conversion_required { json!("milltina") } else { Value::Null },
            "profile_id": if conversion_required { json!("520->232") } else { Value::Null },
            "overrides": [],
            "compatibility_confirmed": false,
            "compatibility_source": "proposal",
            "proposal_key": "local:av::local:item::test",
            "conversion_required": conversion_required,
            "proposal_tier": tier,
            "past_success": past_success,
            "conversion_prepared": conversion_prepared,
            "actionable_now": actionable_now,
            "caveats": if tier == "listed" { vec!["対応実績が未確認です。対応を確認してから試着してください"] } else { vec!["見た目は再確認してください"] },
            "proposal_reason": "test proposal",
            "condition_hash": "deadbeef",
        })
    }

    fn ux_batch_proposal_app(root: &Path) -> App {
        let mut app = ux_batch_app(root);
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        let item = ux_batch_prefab_product(
            "local:item", "Dress B", "clothing", "2001", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        app.catalog.products = vec![avatar, item];
        app.ready = true;
        app
    }

    #[test]
    fn item208_proposal_readiness_and_tryon_boundaries_start_create_avatar_without_cau_auto() {
        let actionable = ux_batch_proposal_payload("11111111-1111-4111-8111-111111111111", "confirmed", true, true, false, false, "native");
        assert_eq!(proposal_readiness(&actionable), ProposalReadiness::Actionable);
        let prepared = ux_batch_proposal_payload("22222222-2222-4222-8222-222222222222", "convertible", true, false, true, true, "mochifitter");
        assert_eq!(proposal_readiness(&prepared), ProposalReadiness::Actionable);
        let unproven = ux_batch_proposal_payload("33333333-3333-4333-8333-333333333333", "listed", false, false, false, false, "native");
        assert_eq!(proposal_readiness(&unproven), ProposalReadiness::NeedsConfirmation);
        let missing = ux_batch_proposal_payload("44444444-4444-4444-8444-444444444444", "convertible", false, false, false, true, "mochifitter");
        assert_eq!(proposal_readiness(&missing), ProposalReadiness::MissingProfile);

        // Actionable past-success proposal: 1 click saves and prepares create-avatar with selection_id.
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_proposal_app(root.path());
        let plan = app.plan_proposal_tryon(&actionable, false).unwrap();
        assert_eq!(plan.task, "create-avatar");
        assert_eq!(plan.args, create_avatar_task_args(Some(plan.selection_id.as_str())));
        assert!(!plan.args.iter().any(|a| a == "--review" || a == "--unity-only"));
        assert_eq!(plan.center_tab, "gallery");
        assert!(!plan.opens_unity_review, "try-on start must not auto-open Unity review/CAU");
        assert!(!plan.registers_cau_selection, "try-on start must not auto-register CAU selection");
        assert!(app.child.is_none(), "planning helper must not spawn a task");
        assert!(app.review_selected_ids.is_empty());
        let req_path = Path::new(&app.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{}.json", plan.selection_id));
        let saved: Value = serde_json::from_str(&fs::read_to_string(&req_path).unwrap()).unwrap();
        assert_eq!(saved["compatibility_confirmed"], true);
        assert_eq!(saved["compatibility_source"], "previous_upload");
        assert_eq!(saved["fit_mode"], "native");
        assert_eq!(saved["supersedes_selection_id"], actionable["selection_id"]);
        assert_eq!(saved["items"][0]["product_key"], "local:item");
        for dir in [
            Path::new(&app.project_root()).to_path_buf(),
            Path::new(&app.project_root()).join("Library/KaihenFactory"),
        ] {
            assert!(
                !dir.join("review-selection.json").exists(),
                "try-on start must not write review-selection.json under {}",
                dir.display()
            );
        }

        // Actionable prepared-conversion proposal preserves conversion route/settings.
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_proposal_app(root.path());
        let plan = app.plan_proposal_tryon(&prepared, false).unwrap();
        assert!(!plan.opens_unity_review && !plan.registers_cau_selection);
        let req_path = Path::new(&app.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{}.json", plan.selection_id));
        let saved: Value = serde_json::from_str(&fs::read_to_string(&req_path).unwrap()).unwrap();
        assert_eq!(saved["compatibility_confirmed"], true);
        assert_eq!(saved["compatibility_source"], "mochifitter");
        assert_eq!(saved["fit_mode"], "mochifitter");
        assert_eq!(saved["items"][0]["fit_mode"], "mochifitter");
        assert_eq!(saved["items"][0]["source_character"], "shinano");
        assert_eq!(saved["items"][0]["target_character"], "milltina");
        assert_eq!(saved["items"][0]["profile_id"], "520->232");

        // Unproven card: no auto-start; explicit confirmation saves compatibility_confirmed evidence.
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_proposal_app(root.path());
        let before = fs::read_dir(Path::new(&app.project_root()).join(".kaihenfactory/requests")).unwrap().count();
        let err = app.plan_proposal_tryon(&unproven, false).unwrap_err();
        assert!(err.contains("対応"), "unproven reason must be shown: {err}");
        assert_eq!(app.items.len(), 0, "failed unproven click must not load the draft");
        assert_eq!(fs::read_dir(Path::new(&app.project_root()).join(".kaihenfactory/requests")).unwrap().count(), before);
        let plan = app.plan_proposal_tryon(&unproven, true).unwrap();
        assert!(!plan.opens_unity_review && !plan.registers_cau_selection);
        let req_path = Path::new(&app.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{}.json", plan.selection_id));
        let saved: Value = serde_json::from_str(&fs::read_to_string(&req_path).unwrap()).unwrap();
        assert_eq!(saved["compatibility_confirmed"], true);
        assert_eq!(saved["compatibility_source"], "manual");
        assert_eq!(saved["items"][0]["fit_mode"], "native");

        // Missing profile card: never starts (even with explicit confirm) and explains missing conditions.
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_proposal_app(root.path());
        let err = app.plan_proposal_tryon(&missing, false).unwrap_err();
        assert!(err.contains("プロファイル") && err.contains("未導入"), "missing condition explanation: {err}");
        assert!(err.contains("shinano") || err.contains("変換元"), "missing condition names the pair: {err}");
        let err_confirm = app.plan_proposal_tryon(&missing, true).unwrap_err();
        assert!(err_confirm.contains("プロファイル"));
        assert_eq!(app.items.len(), 0);
        assert_eq!(
            fs::read_dir(Path::new(&app.project_root()).join(".kaihenfactory/requests")).unwrap().count(),
            0
        );

        // Existing edit route ("コーデへ読み込む" -> apply_proposal) still works without starting a task.
        let root = tempfile::tempdir().unwrap();
        let mut app = ux_batch_proposal_app(root.path());
        assert!(app.apply_proposal(&actionable).is_ok());
        assert!(app.child.is_none());
        assert_eq!(app.items, vec!["local:item".to_owned()]);
    }

    // ---- Item 209/211/177/179/188 regression helpers & tests ----

    fn ux_accesskit_run(app: &mut App, events: Vec<egui::Event>) -> egui::accesskit::TreeUpdate {
        let ctx = app.ctx.clone();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1320.0, 900.0),
            )),
            events,
            ..Default::default()
        };
        let output = ctx.run(raw_input, |ctx| {
            app.draw_ui(ctx);
        });
        output
            .platform_output
            .accesskit_update
            .expect("accesskit update")
    }

    fn ux_accesskit_action(
        app: &mut App,
        action: egui::accesskit::Action,
        target: egui::accesskit::NodeId,
        data: Option<egui::accesskit::ActionData>,
    ) -> egui::accesskit::TreeUpdate {
        ux_accesskit_run(
            app,
            vec![egui::Event::AccessKitActionRequest(
                egui::accesskit::ActionRequest {
                    action,
                    target,
                    data,
                },
            )],
        )
    }

    fn ux_tree_labels(update: &egui::accesskit::TreeUpdate) -> Vec<String> {
        let mut labels: Vec<String> = update
            .nodes
            .iter()
            .flat_map(|(_, node)| {
                let mut values = Vec::new();
                if let Some(label) = node.label() {
                    values.push(label.to_owned());
                }
                if let Some(value) = node.value() {
                    values.push(value.to_owned());
                }
                values
            })
            .collect();
        labels.sort();
        labels.dedup();
        labels
    }

    fn ux_find_clickable(update: &egui::accesskit::TreeUpdate, label: &str) -> egui::accesskit::NodeId {
        update
            .nodes
            .iter()
            .find(|(_, node)| {
                node.label() == Some(label)
                    && node.supports_action(egui::accesskit::Action::Click)
            })
            .map(|(id, _)| *id)
            .unwrap_or_else(|| {
                panic!(
                    "missing clickable AccessKit node {label:?}; labels={:?}",
                    ux_tree_labels(update)
                )
            })
    }

    fn ux_find_text_input(update: &egui::accesskit::TreeUpdate, label: &str) -> egui::accesskit::NodeId {
        update
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == egui::accesskit::Role::TextInput && node.label() == Some(label)
            })
            .map(|(id, _)| *id)
            .unwrap_or_else(|| {
                panic!(
                    "missing AccessKit TextInput {label:?}; labels={:?}",
                    ux_tree_labels(update)
                )
            })
    }

    fn ux_answer_upload_row() -> Value {
        json!({
            "selection_id": "11111111-2222-4333-8444-555555555555",
            "avatar_name": "Avatar A",
            "display_name": "Avatar A",
            "state": "upload_review_required",
            "display_status_label": "外観要確認",
            "platform": "windows",
            "visibility": "private",
            "has_complete_previews": true,
            "preview_status": "rendered",
            "can_approve_visual": true,
            "can_dismiss": true,
            "can_cancel": false,
            "action_hint": "問題なければ「外観OK」でCAU準備完了へ進めます。"
        })
    }

    fn ux_ready_gallery_app(root: &Path, ctx: egui::Context) -> App {
        let mut app = ux_batch_app_with_ctx(root, ctx);
        app.show_env_drawer = false;
        app.catalog.products.clear();
        app.ready = true;
        app.center_tab = CenterTab::Gallery;
        app
    }

    #[test]
    fn item209_update_target_labels_conflicts_default_and_next_outfit_draft() {
        // Descriptive Blueprint label and explicit conflict/block reasons.
        assert_eq!(
            update_target_option_label(&json!({"avatar_name": "Aster"})),
            "この VRChat アバターを更新（Blueprint 確認済み）: Aster"
        );
        assert_eq!(
            update_target_option_label(&json!({"avatar_name": "   "})),
            "この VRChat アバターを更新（Blueprint 確認済み）: 確認済みアバター"
        );
        let ok_row = json!({
            "selection_id": "11111111-1111-4111-8111-111111111111",
            "avatar_product_key": "local:av",
            "avatar_name": "Aster",
            "platforms": ["windows"],
            "blueprint_id": "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "pending_updates": 0
        });
        assert_eq!(update_target_block_reason(&ok_row, None), None);
        let missing_bp = json!({
            "selection_id": "22222222-2222-4222-8222-222222222222",
            "avatar_product_key": "local:av",
            "avatar_name": "NoBlueprint",
            "platforms": ["windows"],
            "blueprint_id": " ",
            "pending_updates": 0
        });
        let bp_reason = update_target_block_reason(&missing_bp, None).expect("missing blueprint must block");
        assert!(bp_reason.contains("Blueprintが未確認"), "reason: {bp_reason}");
        assert!(bp_reason.contains("再同期"), "reason: {bp_reason}");
        let busy = json!({
            "selection_id": "33333333-3333-4333-8333-333333333333",
            "avatar_product_key": "local:av",
            "avatar_name": "Busy",
            "platforms": ["windows"],
            "blueprint_id": "avtr_bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            "pending_updates": 2
        });
        let busy_reason = update_target_block_reason(&busy, None).expect("unfinished update must conflict");
        assert!(busy_reason.contains("未完了の更新予約が2件"), "reason: {busy_reason}");
        assert!(busy_reason.contains("競合"), "reason: {busy_reason}");
        // The currently restored/selected target stays selectable for re-edit.
        assert_eq!(
            update_target_block_reason(&busy, Some("33333333-3333-4333-8333-333333333333")),
            None
        );

        // Blocked update target is rejected by selection_source even if restored state is stale.
        let (_root, mut app) = ux_batch_route_app(vec![ux_batch_combo_row(
            "local:av", "local:item", "confirmed", "native", false, true,
        )]);
        app.add_item("local:item", false);
        app.catalog.update_targets = vec![busy.clone(), ok_row.clone()];
        app.update_target = Some(busy["selection_id"].as_str().unwrap().to_owned());
        assert_eq!(app.selection_source(), Some("previous_upload"));
        app.update_target = Some("44444444-4444-4444-8444-444444444444".into());
        assert_eq!(app.selection_source(), None, "unknown update target id must fail closed");

        // UI: default private-new option, Blueprint-labelled candidates, disabled conflict rows
        // with concrete reasons, and no-candidate note.
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_ready_gallery_app(root.path(), ctx);
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        app.selections.insert(
            "local:av".into(),
            SelectedPrefab::from(avatar.default_avatar_prefab.as_ref().unwrap()),
        );
        app.avatar = Some("local:av".into());
        app.catalog.products = vec![avatar];
        app.catalog.update_targets = vec![ok_row.clone(), busy.clone(), missing_bp.clone()];
        app.refresh_cached_flags();
        let update = ux_accesskit_run(&mut app, Vec::new());
        let header = ux_find_clickable(&update, "詳細オプション");
        let update = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, header, None);
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "新しいアバターとして保存（非公開）"), "missing default option: {labels:?}");
        assert!(
            labels.iter().any(|l| l == "この VRChat アバターを更新（Blueprint 確認済み）: Aster"),
            "missing Blueprint label: {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l.contains("未完了の更新予約が2件あるため競合します")),
            "missing unfinished-update conflict reason: {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l.contains("Blueprintが未確認のため更新先に選べません")),
            "missing missing-blueprint reason: {labels:?}"
        );
        let disabled_states: Vec<(String, bool)> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| {
                let label = node.label()?;
                if label.contains("Blueprint 確認済み）: ") {
                    Some((label.to_owned(), node.is_disabled()))
                } else {
                    None
                }
            })
            .collect();
        assert!(
            disabled_states.iter().any(|(label, disabled)| label.ends_with(": Aster") && !*disabled),
            "confirmed Blueprint target should be enabled: {disabled_states:?}"
        );
        assert!(
            disabled_states.iter().any(|(label, disabled)| label.ends_with(": Busy") && *disabled),
            "conflicting unfinished update target should be disabled: {disabled_states:?}"
        );
        assert!(
            disabled_states.iter().any(|(label, disabled)| label.ends_with(": NoBlueprint") && *disabled),
            "missing Blueprint target should be disabled: {disabled_states:?}"
        );

        let root_nc = tempfile::tempdir().unwrap();
        let ctx_nc = egui::Context::default();
        ctx_nc.enable_accesskit();
        theme::apply(&ctx_nc);
        let _ = install_japanese_font(&ctx_nc);
        let mut no_candidates = ux_ready_gallery_app(root_nc.path(), ctx_nc);
        let avatar_nc = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        no_candidates.selections.insert(
            "local:av".into(),
            SelectedPrefab::from(avatar_nc.default_avatar_prefab.as_ref().unwrap()),
        );
        no_candidates.avatar = Some("local:av".into());
        no_candidates.catalog.products = vec![avatar_nc];
        no_candidates.catalog.update_targets.clear();
        no_candidates.refresh_cached_flags();
        let update_nc = ux_accesskit_run(&mut no_candidates, Vec::new());
        let header_nc = ux_find_clickable(&update_nc, "詳細オプション");
        let update_nc = ux_accesskit_action(&mut no_candidates, egui::accesskit::Action::Click, header_nc, None);
        let labels_nc = ux_tree_labels(&update_nc);
        assert!(labels_nc.iter().any(|l| l == "新しいアバターとして保存（非公開）"), "missing default option: {labels_nc:?}");
        assert!(
            labels_nc.iter().any(|l| l.contains("更新できる確認済みVRChatアバターがありません")
                && l.contains("「新しいアバターとして保存（非公開）」が既定です")),
            "missing explicit no-candidates default note: {labels_nc:?}"
        );

        // prepare_next_outfit_draft preserves avatar Prefab/Platform, clears outfit & options,
        // forces private, creates no request/task and leaves history/generated files untouched.
        let root2 = tempfile::tempdir().unwrap();
        let mut app = ux_batch_app(root2.path());
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        let item = ux_batch_prefab_product(
            "local:item", "Dress B", "clothing", "2001", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        app.catalog.products = vec![avatar, item.clone()];
        let req = json!({
            "selection_id": "11111111-2222-4333-8444-555555555555",
            "avatar_product_key": "local:av",
            "avatar_prefab_guid": "1".repeat(32),
            "avatar_package": {"source": "av/pkg.unitypackage", "sha256": "a".repeat(64)},
            "platforms": ["windows", "quest"],
            "visibility": "public",
            "items": [{"product_key": "local:item"}]
        });
        let proj = Path::new(&app.project_root()).to_path_buf();
        let old_req = proj.join(".kaihenfactory/requests/old-history.json");
        fs::create_dir_all(old_req.parent().unwrap()).unwrap();
        fs::write(&old_req, "{\"history\":true}").unwrap();
        let old_prefab = proj.join("Library/KaihenFactory/generated.prefab");
        fs::create_dir_all(old_prefab.parent().unwrap()).unwrap();
        fs::write(&old_prefab, "generated-prefab").unwrap();
        let before_req = fs::read(&old_req).unwrap();
        let before_prefab = fs::read(&old_prefab).unwrap();
        let before_files: Vec<_> = fs::read_dir(proj.join(".kaihenfactory/requests"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        app.avatar = Some("local:av".into());
        app.selections.insert(
            "local:av".into(),
            SelectedPrefab { guid: "9".repeat(32), package: None },
        );
        app.selections.insert(
            "local:item".into(),
            SelectedPrefab::from(item.default_item_prefab.as_ref().unwrap()),
        );
        app.items = vec!["local:item".into()];
        app.item_fits.insert(
            "local:item".into(),
            ItemFitDraft { fit_mode: FitMode::MochiFitter, ..Default::default() },
        );
        app.item_routes.insert("local:item".into(), ItemRouteInfo::default());
        app.item_removals.insert("local:item".into(), "Old".into());
        app.item_attach_targets.insert("local:item".into(), "Arm".into());
        app.platforms = [false, false, true];
        app.visibility_mode = VisibilityMode::Preserve;
        app.public_confirmed = true;
        app.update_target = Some("old-target".into());
        app.name = "Old Draft".into();
        app.active_proposal_id = Some("old-proposal".into());
        app.remove_objects_input = "Armature.Old".into();
        app.enable_floor_adjust = true;
        app.floor_adjust_offset = 0.1;
        app.compatible = true;
        app.restore_avatar = true;
        let msg = app.prepare_next_outfit_draft(&req).expect("next outfit draft");
        assert!(msg.contains("Avatar A"), "message should name avatar: {msg}");
        assert!(msg.contains("次の服"), "message should explain next outfit: {msg}");
        assert_eq!(app.avatar.as_deref(), Some("local:av"));
        assert_eq!(app.selections.len(), 1);
        let av_sel = app.selections.get("local:av").expect("avatar selection preserved");
        assert_eq!(av_sel.guid, "1".repeat(32));
        assert_eq!(
            av_sel.package.as_ref().and_then(|p| p["source"].as_str()),
            Some("av/pkg.unitypackage")
        );
        assert_eq!(app.platforms, [true, true, false]);
        assert!(matches!(app.visibility_mode, VisibilityMode::Private));
        assert!(!app.public_confirmed);
        assert_eq!(app.update_target, None);
        assert!(app.name.is_empty());
        assert!(app.items.is_empty());
        assert!(app.item_fits.is_empty());
        assert!(app.item_routes.is_empty());
        assert!(app.item_removals.is_empty());
        assert!(app.item_attach_targets.is_empty());
        assert!(app.active_proposal_id.is_none());
        assert!(app.overrides_draft.is_empty());
        assert!(app.remove_objects_input.is_empty());
        assert!(!app.enable_floor_adjust);
        assert!(!app.compatible);
        assert!(!app.restore_avatar);
        assert!(app.child.is_none());
        assert_eq!(fs::read(&old_req).unwrap(), before_req);
        assert_eq!(fs::read(&old_prefab).unwrap(), before_prefab);
        let after_files: Vec<_> = fs::read_dir(proj.join(".kaihenfactory/requests"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(after_files, before_files, "next outfit draft must not create/delete requests");

        // Invalid/unknown avatar input fails without mutating the current draft.
        let mut bad_req = req.clone();
        bad_req["avatar_prefab_guid"] = json!("not-a-guid");
        let before_avatar = app.avatar.clone();
        let before_plats = app.platforms;
        assert!(app.prepare_next_outfit_draft(&bad_req).is_err());
        assert_eq!(app.avatar, before_avatar);
        assert_eq!(app.platforms, before_plats);
        let mut missing_avatar = req.clone();
        missing_avatar["avatar_product_key"] = json!("local:missing");
        assert!(app.prepare_next_outfit_draft(&missing_avatar).is_err());
    }

    #[test]
    fn item211_all_text_inputs_named_and_accesskit_route_reaches_visual_approval_with_visible_focus() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);

        // Theme: visible 2px primary focus stroke on focused widgets/selection, no contrast regression.
        let style = ctx.style_of(egui::Theme::Light);
        assert_eq!(style.visuals.selection.stroke.width, 2.0);
        assert_eq!(style.visuals.selection.stroke.color, theme::PRIMARY);
        assert_eq!(style.visuals.widgets.active.bg_stroke.width, 2.0);
        assert_eq!(style.visuals.widgets.active.bg_stroke.color, theme::PRIMARY);

        let mut app = ux_batch_app_with_ctx(root.path(), ctx.clone());
        app.show_env_drawer = true;
        let update = ux_accesskit_run(&mut app, Vec::new());
        let mut checked = 0usize;
        for (_, node) in &update.nodes {
            if node.role() == egui::accesskit::Role::TextInput {
                checked += 1;
                let label = node.label().unwrap_or("");
                assert!(
                    !label.trim().is_empty() && label.trim() != "入力欄",
                    "TextInput node must expose a descriptive non-empty AccessKit label: {label:?}"
                );
            }
        }
        assert!(checked > 0, "setup drawer should expose text inputs");

        // Route setup: one avatar and one outfit; search input is reached only through AccessKit.
        app.show_env_drawer = false;
        app.ready = true;
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        let item = ux_batch_prefab_product(
            "local:item", "Dress B", "clothing", "2001", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        app.selections.insert(
            "local:av".into(),
            SelectedPrefab::from(avatar.default_avatar_prefab.as_ref().unwrap()),
        );
        app.avatar = Some("local:av".into());
        app.catalog.products = vec![avatar, item];
        app.search_index = app
            .catalog
            .products
            .iter()
            .map(ProductSearchEntry::from_product)
            .collect();
        app.catalog_gen = app.catalog_gen.wrapping_add(1);
        app.catalog.combinations = vec![ux_batch_combo_row(
            "local:av", "local:item", "confirmed", "native", false, true,
        )];
        app.catalog.uploads = vec![ux_answer_upload_row()];
        app.capture_tasks = true;
        app.refresh_cached_flags();

        // Open sections so every text input in those panels is part of the checked tree.
        let update = ux_accesskit_run(&mut app, Vec::new());
        if let Some(id) = update.nodes.iter().find(|(_, node)| {
            node.label() == Some("その他の分類・BOOTHリンク")
                && node.supports_action(egui::accesskit::Action::Click)
        }).map(|(id, _)| *id) {
            let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, id, None);
        }
        let update = ux_accesskit_run(&mut app, Vec::new());
        if let Some(id) = update.nodes.iter().find(|(_, node)| {
            node.label() == Some("詳細オプション")
                && node.supports_action(egui::accesskit::Action::Click)
        }).map(|(id, _)| *id) {
            let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, id, None);
        }
        let update = ux_accesskit_run(&mut app, Vec::new());
        let mut named = Vec::new();
        for (_, node) in &update.nodes {
            if node.role() == egui::accesskit::Role::TextInput {
                let label = node.label().unwrap_or("").trim().to_owned();
                assert!(
                    !label.is_empty() && label != "入力欄",
                    "TextInput node must expose a descriptive non-empty AccessKit label: {label:?}"
                );
                named.push(label);
            }
        }
        assert!(named.iter().any(|l| l == "クローゼット検索"), "missing search TextInput label: {named:?}");
        assert!(named.iter().any(|l| l == "アバター名（省略可）"), "missing name TextInput label: {named:?}");
        assert!(named.iter().any(|l| l == "ダウンロード予約するBOOTH商品URL"), "missing reservation URL label: {named:?}");

        // Focus the search input via AccessKit and verify visible focus state + Value update.
        let search_id = ux_find_text_input(&update, "クローゼット検索");
        let update = ux_accesskit_action(&mut app, egui::accesskit::Action::Focus, search_id, None);
        assert!(ctx.memory(|m| m.focused().is_some()), "AccessKit focus must focus the search input");
        assert_eq!(update.focus, search_id, "AccessKit tree must report the focused search input");
        assert_eq!(ctx.style().visuals.selection.stroke.width, 2.0);
        assert_eq!(ctx.style().visuals.selection.stroke.color, theme::PRIMARY);

        let update = ux_accesskit_action(
            &mut app,
            egui::accesskit::Action::SetValue,
            search_id,
            Some(egui::accesskit::ActionData::Value("Dress B".into())),
        );
        assert_eq!(app.search, "Dress B");
        let _ = update;

        // Click 衣装に追加 via AccessKit (keyboard/AccessKit-only route).
        let update = ux_accesskit_run(&mut app, Vec::new());
        let add_id = ux_find_clickable(&update, "衣装に追加");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, add_id, None);
        assert_eq!(app.items, vec!["local:item".to_owned()], "衣装に追加 must add the filtered outfit");
        assert!(app.selection_source().is_some(), "confirmed route should enable try-on");

        // Click 4アングル試着を作成 -> saves request and starts create-avatar only.
        let update = ux_accesskit_run(&mut app, Vec::new());
        let create_id = ux_find_clickable(&update, "4アングル試着を作成");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, create_id, None);
        assert_eq!(app.captured_tasks.len(), 1, "expected one create-avatar task: {:?}", app.captured_tasks);
        assert_eq!(app.captured_tasks[0].0, "create-avatar");
        let create_args = &app.captured_tasks[0].1;
        assert_eq!(create_args.first().map(String::as_str), Some("--"));
        let saved_id = create_args
            .windows(2)
            .find(|w| w[0] == "--selection-id")
            .map(|w| w[1].clone())
            .expect("create-avatar args must include --selection-id");
        assert!(!create_args.iter().any(|a| a == "--review" || a == "--unity-only"));
        let saved_path = Path::new(&app.project_root())
            .join(".kaihenfactory/requests")
            .join(format!("{saved_id}.json"));
        let saved: Value = serde_json::from_str(&fs::read_to_string(&saved_path).unwrap()).unwrap();
        assert_eq!(saved["avatar_product_key"], "local:av");
        assert_eq!(saved["items"][0]["product_key"], "local:item");
        assert_eq!(app.center_tab, CenterTab::Gallery);

        // Click 外観OK（CAU準備完了へ） -> approve-avatar-visual only, no auto upload/review.
        let update = ux_accesskit_run(&mut app, Vec::new());
        let approve_id = ux_find_clickable(&update, "外観OK（CAU準備完了へ）");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, approve_id, None);
        assert_eq!(app.captured_tasks.len(), 2, "expected approve task: {:?}", app.captured_tasks);
        assert_eq!(app.captured_tasks[1].0, "approve-avatar-visual");
        assert_eq!(
            app.captured_tasks[1].1,
            vec![
                "--".to_owned(),
                "11111111-2222-4333-8444-555555555555".to_owned()
            ]
        );
        assert!(app.child.is_none(), "captured tasks must not spawn real Unity processes");
    }

    #[test]
    fn item177_reservation_parser_queue_preservation_and_local_only_ui() {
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
            assert!(err.contains("BOOTHの商品URLではありません"), "unexpected error for {bad:?}: {err}");
        }
        let (w_state, w_reason, w_next) = reserved_download_progress("waiting_for_download");
        assert_eq!(w_state, "waiting_for_download");
        assert!(w_reason.contains("まだダウンロード"));
        assert!(w_next.contains("再同期"));
        let (r_state, r_reason, _) = reserved_download_progress("needs_repair");
        assert_eq!(r_state, "needs_repair");
        assert!(r_reason.contains(".unitypackage"));
        let (d_state, d_reason, d_next) = reserved_download_progress("downloaded");
        assert_eq!(d_state, "downloaded");
        assert!(d_reason.contains("ダウンロード済み"));
        assert!(d_next.contains("再同期"));

        let root = tempfile::tempdir().unwrap();
        let queue_path = root.path().join("Library/KaihenFactory/download-queue.json");
        fs::create_dir_all(queue_path.parent().unwrap()).unwrap();
        fs::write(
            &queue_path,
            json!({
                "schema_version": 1,
                "unfetched_registered": [{"product_id": "777", "name": "Keep Me", "booth_url": "https://booth.pm/ja/items/777", "reason": "not_in_booth_dir"}],
                "free_candidates": [{"product_id": "888"}],
                "summary": {"unfetched_registered_total": 1, "unfetched_registered_3d": 0}
            })
            .to_string(),
        )
        .unwrap();
        let first = reserve_download_in_queue(
            &queue_path,
            "https://booth.pm/en/items/12345/",
            None,
            "waiting_for_download",
        )
        .unwrap();
        assert_eq!(first.product_id, "12345");
        assert_eq!(first.title, "BOOTH商品 12345");
        assert_eq!(first.booth_url, "https://booth.pm/ja/items/12345");
        assert_eq!(first.state, "waiting_for_download");
        assert!(first.reason.contains("まだダウンロード"));
        assert!(first.next_action.contains("再同期"));
        let loaded: Value = serde_json::from_slice(&fs::read(&queue_path).unwrap()).unwrap();
        assert_eq!(loaded["unfetched_registered"][0]["name"], "Keep Me", "existing queue fields must be preserved");
        assert_eq!(loaded["free_candidates"][0]["product_id"], "888");
        assert_eq!(loaded["summary"]["unfetched_registered_total"], 1);
        assert_eq!(loaded["summary"]["reserved_downloads_total"], 1);
        assert_eq!(loaded["summary"]["reserved_downloads_waiting"], 1);
        assert_eq!(loaded["summary"]["reserved_downloads_needs_repair"], 0);
        assert_eq!(loaded["summary"]["reserved_downloads_downloaded"], 0);

        // Same product replaced (not duplicated), title preserved when omitted, sorted numerically.
        let _ = reserve_download_in_queue(&queue_path, "https://booth.pm/ja/items/12345", Some("Dress 12345"), "waiting_for_download").unwrap();
        let second = reserve_download_in_queue(&queue_path, "https://booth.pm/ja/items/999", Some("Fetched"), "downloaded").unwrap();
        assert_eq!(second.state, "downloaded");
        let updated = reserve_download_in_queue(&queue_path, "https://booth.pm/ja/items/12345/", None, "needs_repair").unwrap();
        assert_eq!(updated.title, "Dress 12345");
        assert_eq!(updated.state, "needs_repair");
        let loaded: Value = serde_json::from_slice(&fs::read(&queue_path).unwrap()).unwrap();
        let reserved = loaded["reserved_downloads"].as_array().unwrap();
        assert_eq!(reserved.len(), 2);
        assert_eq!(reserved[0]["product_id"], "999");
        assert_eq!(reserved[0]["state"], "downloaded");
        assert_eq!(reserved[1]["product_id"], "12345");
        assert_eq!(reserved[1]["state"], "needs_repair");
        assert_eq!(loaded["summary"]["reserved_downloads_total"], 2);
        assert_eq!(loaded["summary"]["reserved_downloads_waiting"], 0);
        assert_eq!(loaded["summary"]["reserved_downloads_needs_repair"], 1);
        assert_eq!(loaded["summary"]["reserved_downloads_downloaded"], 1);

        // Invalid URL never rewrites the existing queue.
        let before = fs::read(&queue_path).unwrap();
        assert!(reserve_download_in_queue(&queue_path, "https://example.com/item/1", None, "waiting_for_download").is_err());
        assert_eq!(fs::read(&queue_path).unwrap(), before);
        let missing_path = root.path().join("missing/download-queue.json");
        assert!(reserve_download_in_queue(&missing_path, "not a url", None, "waiting_for_download").is_err());
        assert!(!missing_path.exists());

        // GUI reserve_download writes only the existing local queue and reports progress/result/next action.
        let root2 = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_batch_app_with_ctx(root2.path(), ctx);
        app.show_env_drawer = false;
        app.ready = true;
        app.download_reserve_input = "https://booth.pm/en/items/555/".into();
        app.reserve_download("https://booth.pm/en/items/555/", Some("Local Dress"));
        let feedback = app.download_reserve_feedback.clone().expect("reservation feedback");
        assert!(feedback.ok, "feedback: {}", feedback.message);
        assert!(feedback.message.contains("Local Dress"));
        assert!(feedback.message.contains("DL待ち"));
        assert!(feedback.next_action.contains("再同期"));
        assert!(app.download_reserve_input.is_empty());
        assert!(app.status.contains("Local Dress"));
        let queue_path = Path::new(&app.project_root()).join("Library/KaihenFactory/download-queue.json");
        assert!(queue_path.is_file(), "reservation must reuse download-queue.json");
        let queue = app.download_queue.as_ref().expect("download queue reloaded");
        assert_eq!(queue.reserved_downloads.len(), 1);
        assert_eq!(queue.reserved_downloads[0].product_id, "555");
        assert_eq!(queue.reserved_downloads[0].title, "Local Dress");
        assert_eq!(queue.reserved_downloads[0].state, "waiting_for_download");
        assert!(app.child.is_none());

        app.reserve_download("https://booth.pm/ja/items/abc", None);
        let bad = app.download_reserve_feedback.clone().expect("invalid feedback");
        assert!(!bad.ok);
        assert!(bad.message.contains("BOOTHの商品URLではありません"));
        assert!(bad.next_action.contains("URL"));

        // Reserved-summary/list + URL input + reserve buttons in the extra BOOTH panel.
        app.product_filter = "tool";
        app.download_queue = Some(DownloadQueue {
            unfetched_registered: vec![DownloadQueueRegisteredItem {
                product_id: "700".into(),
                name: "Unfetched Dress".into(),
                category: Some("3D衣装".into()),
                reason: "not_in_booth_dir".into(),
                booth_url: "https://booth.pm/ja/items/700".into(),
            }],
            reserved_downloads: vec![ReservedDownloadItem {
                product_id: "555".into(),
                title: "Local Dress".into(),
                booth_url: "https://booth.pm/ja/items/555".into(),
                state: "waiting_for_download".into(),
                reason: RESERVED_DOWNLOAD_WAITING_REASON.into(),
                next_action: RESERVED_DOWNLOAD_WAITING_NEXT.into(),
                reserved_at_utc: "1".into(),
            }],
            summary: DownloadQueueSummary::default(),
        });
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "ダウンロード予約（BOOTH商品URL / 未DLカード）"), "missing reservation panel: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("自動で通信・ブラウザ起動・ダウンロードは行いません")), "missing no-network note: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("予約済みダウンロード (1)")), "missing reserved list header: {labels:?}");
        assert!(labels.iter().any(|l| l == "DL待ち"), "missing reserved progress badge: {labels:?}");
        assert!(labels.iter().any(|l| l == "Local Dress"), "missing reserved title: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("次の操作:")), "missing next action: {labels:?}");
        assert!(labels.iter().any(|l| l == "DLを予約"), "missing unfetched reserve button: {labels:?}");
        assert!(labels.iter().any(|l| l == "ダウンロードを予約"), "missing URL reserve button: {labels:?}");
        let _ = ux_find_text_input(&update, "ダウンロード予約するBOOTH商品URL");
    }

    #[test]
    fn item179_validation_warnings_are_translated_with_suggestions_and_sdk_login_steps() {
        assert_eq!(upload_validation_warning_texts(&json!({})), Vec::<String>::new());
        assert_eq!(
            upload_validation_warning_texts(&json!({"validation_warnings": ["  warn one  ", "", "warn two"]})),
            vec!["warn one".to_owned(), "warn two".to_owned()]
        );
        assert_eq!(
            upload_validation_warning_texts(&json!({"validation_warnings": "  single warn  "})),
            vec!["single warn".to_owned()]
        );
        let cases: [(&str, &str, &str); 9] = [
            ("Overall=VeryPoor (pc)", "VeryPoor", "PhysBone"),
            ("Phys Bone Transform Count is too high", "Transform", "128"),
            ("Phys Bone Component Count exceeds limit", "コンポーネント", "256"),
            ("Phys Bone Collider Count too high", "コライダー", "コライダー"),
            ("Physics Collider Count too high", "コライダー", "8"),
            ("GUI-only texture AutoFix skipped: not logged in", "未ログイン", "Authentication"),
            ("GUI-only texture AutoFix skipped", "AutoFix", "AutoFix"),
            ("VRChat SDK is not logged in", "ログイン", "Authentication"),
            ("Avatar does not contain an Animator", "Animator", "Humanoid"),
        ];
        for (raw, expect_ja, expect_suggestion) in cases {
            let (ja, suggestion) = upload_validation_warning_guidance(raw);
            assert!(ja.contains(expect_ja), "raw={raw:?} ja={ja:?}");
            assert!(!suggestion.trim().is_empty());
            assert!(
                suggestion.contains(expect_suggestion),
                "raw={raw:?} suggestion={suggestion:?}"
            );
        }
        let (ja, suggestion) = upload_validation_warning_guidance("Feet are beneath the origin");
        assert!(ja.contains("足元"), "ja={ja:?}");
        assert!(suggestion.contains("floor_adjust_offset"), "suggestion={suggestion:?}");
        let (ja, suggestion) = upload_validation_warning_guidance("Some new SDK warning");
        assert!(ja.contains("VRChat SDKの警告があります"));
        assert!(suggestion.contains("VRChat SDK Control Panel"));

        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_ready_gallery_app(root.path(), ctx);
        let mut row = ux_answer_upload_row();
        row["validation_warnings"] = json!([
            "Overall=VeryPoor (pc)",
            "GUI-only texture AutoFix skipped: not logged in"
        ]);
        app.catalog.uploads = vec![row];
        app.refresh_cached_flags();
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "アップロード前のVRChat SDK警告と改善提案（2件）"), "missing warning header: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("VeryPoor（非常に重い）")), "missing VeryPoor translation: {labels:?}");
        assert!(labels.iter().any(|l| l.starts_with("改善案:") && l.contains("PhysBone")), "missing VeryPoor suggestion: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("未ログイン") && l.contains("AutoFix")), "missing not-logged-in translation: {labels:?}");
        assert!(labels.iter().any(|l| l == "VRChat SDKへ未ログインの場合の手順"), "missing SDK login steps header: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("Show Control Panel")), "missing SDK login step: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("Authentication")), "missing SDK auth step: {labels:?}");
        assert!(labels.iter().any(|l| l == "外観OK（CAU準備完了へ）"), "missing visual approval CTA: {labels:?}");

        // CAU-ready compact banner also explains SDK login steps without opening Unity.
        app.catalog.uploads = vec![json!({
            "selection_id": "11111111-2222-4333-8444-555555555555",
            "state": "cau_registered",
            "has_complete_previews": true,
            "preview_status": "rendered",
            "can_approve_visual": false
        })];
        app.refresh_cached_flags();
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(
            labels.iter().any(|l| l.contains("VRChat SDKへ未ログインの場合") && l.contains("Show Control Panel") && l.contains("Authentication")),
            "missing CAU-ready SDK login banner: {labels:?}"
        );
    }

    #[test]
    fn item188_watch_detects_package_resolver_stall_timeout_ready_and_retries_safely() {
        let (state, detail) = detect_review_watch_state(
            Duration::from_secs(2),
            Duration::from_secs(2),
            "",
            false,
        );
        assert_eq!(state, ReviewWatchState::Launching);
        assert!(detail.contains("起動を待っています"), "detail: {detail}");

        let (state, detail) = detect_review_watch_state(
            Duration::from_secs(20),
            Duration::from_secs(5),
            "Resolving packages...\n",
            true,
        );
        assert_eq!(state, ReviewWatchState::Launching);
        assert!(detail.contains("Package Resolver"), "detail: {detail}");

        let (state, detail) = detect_review_watch_state(
            Duration::from_secs(60),
            Duration::from_secs(REVIEW_WATCH_STALL_SECS),
            "Package Manager resolving packages...\n",
            true,
        );
        assert_eq!(state, ReviewWatchState::PackageResolverStalled);
        assert!(detail.contains("Package Resolver"), "detail: {detail}");
        assert!(detail.contains("45秒以上止まっています"), "detail: {detail}");

        let (state, detail) = detect_review_watch_state(
            Duration::from_secs(REVIEW_WATCH_TIMEOUT_SECS),
            Duration::from_secs(REVIEW_WATCH_TIMEOUT_SECS),
            "",
            true,
        );
        assert_eq!(state, ReviewWatchState::Timeout);
        assert!(detail.contains("180"), "detail: {detail}");

        let (state, detail) = detect_review_watch_state(
            Duration::from_secs(12),
            Duration::from_secs(12),
            "KaihenFactory: Loaded 1 selected cau_registered setting(s)\n",
            true,
        );
        assert_eq!(state, ReviewWatchState::Ready);
        assert!(detail.contains("CAU"), "detail: {detail}");

        let (state, detail) = detect_review_watch_state(
            Duration::from_secs(11),
            Duration::from_secs(11),
            "",
            false,
        );
        assert_eq!(state, ReviewWatchState::Exited);
        assert!(detail.contains("起動を確認できません"), "detail: {detail}");

        // Watch UI shows elapsed/status, recheck, and safe retry that only reuses open-review args.
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_ready_gallery_app(root.path(), ctx);
        app.capture_tasks = true;
        app.review_watch_frozen = true;
        let now = Instant::now();
        let sel_id = "11111111-2222-4333-8444-555555555555".to_owned();
        app.review_watch = Some(ReviewWatch {
            selection_ids: vec![sel_id.clone()],
            started_at: now - Duration::from_secs(55),
            last_progress_at: now - Duration::from_secs(50),
            last_log_len: Some(10),
            last_log_mtime: None,
            log_tail: "Resolving packages...\n".into(),
            state: ReviewWatchState::Launching,
            detail: "Unity Editorの起動を待っています。".into(),
        });
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "Package Resolver停止の疑い"), "missing stalled badge: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("Unity (CAU) 起動状況") && l.contains("経過")), "missing elapsed status: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("強制終了しません")), "missing no-kill note: {labels:?}");
        assert!(labels.iter().any(|l| l == "状態を再確認"), "missing recheck button: {labels:?}");
        let retry_id = ux_find_clickable(&update, "安全に再試行");
        let update = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, retry_id, None);
        assert_eq!(
            app.captured_tasks,
            vec![(
                "open-review".to_owned(),
                vec!["--".to_owned(), "--selection-id".to_owned(), sel_id.clone()]
            )]
        );
        assert_eq!(
            app.review_watch.as_ref().expect("watch retained").state,
            ReviewWatchState::Launching
        );
        assert!(app.status.contains("安全に再試行"));
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l.contains("起動状況")), "watch UI must remain visible after retry: {labels:?}");

        let recheck_id = ux_find_clickable(&update, "状態を再確認");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, recheck_id, None);
        assert_eq!(app.status, "Unity (CAU) の起動状況を再確認しました。");
        assert_eq!(app.captured_tasks.len(), 1, "recheck must not spawn any task");

        // Completing open-review with launch notice starts the watch with the requested ids.
        let root2 = tempfile::tempdir().unwrap();
        let ctx2 = egui::Context::default();
        ctx2.enable_accesskit();
        theme::apply(&ctx2);
        let _ = install_japanese_font(&ctx2);
        let mut app2 = ux_ready_gallery_app(root2.path(), ctx2.clone());
        app2.review_watch_frozen = true;
        let mut log = tempfile::NamedTempFile::new_in(root2.path().join("logs")).unwrap();
        writeln!(log, "KAIHEN_REVIEW_NOTICE: 確認用にUnityを起動しました。外観と設定を確認してからCAUを開始してください。").unwrap();
        log.as_file_mut().flush().unwrap();
        #[cfg(target_os = "windows")]
        let child = Command::new("cmd").args(["/C", "exit", "0"]).spawn().unwrap();
        #[cfg(not(target_os = "windows"))]
        let child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
        app2.pre_task_ready = true;
        app2.ready = false;
        app2.child = Some(
            RunningTask::spawn(
                child,
                log,
                "open-review",
                vec!["--".into(), "--selection-id".into(), sel_id.clone()],
                ctx2.clone(),
            )
            .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while app2.child.is_some() && Instant::now() < deadline {
            let _ = ctx2.run(egui::RawInput::default(), |ctx| {
                app2.draw_ui(ctx);
            });
            if app2.child.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(app2.child.is_none());
        let watch = app2.review_watch.as_ref().expect("open-review launch must start watch");
        assert_eq!(watch.selection_ids, vec![sel_id]);
        assert_eq!(watch.state, ReviewWatchState::Launching);
    }

    // ---- Item 210 try-on tray and comparison studio regressions ----

    fn ux_clickable_count(update: &egui::accesskit::TreeUpdate, label: &str) -> usize {
        update
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.label() == Some(label)
                    && node.supports_action(egui::accesskit::Action::Click)
            })
            .count()
    }

    fn ux_label_count(update: &egui::accesskit::TreeUpdate, label: &str) -> usize {
        update
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == egui::accesskit::Role::Label
                    && (node.label() == Some(label) || node.value() == Some(label))
            })
            .count()
    }

    fn ux_selection_ids_from_args(args: &[String]) -> Vec<String> {
        let mut ids = Vec::new();
        let mut idx = 0;
        while idx < args.len() {
            if args[idx] == "--selection-id" && idx + 1 < args.len() {
                ids.push(args[idx + 1].clone());
                idx += 2;
            } else {
                idx += 1;
            }
        }
        ids
    }

    fn ux_item210_app(root: &Path, ctx: egui::Context) -> App {
        let mut app = ux_batch_app_with_ctx(root, ctx);
        app.show_env_drawer = false;
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        let item = ux_batch_prefab_product(
            "local:item", "Dress B", "clothing", "2001", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        let item2 = ux_batch_prefab_product(
            "local:item2", "Coat C", "clothing", "2002", &"3".repeat(32),
            "item2/pkg.unitypackage", &"d".repeat(64), 0,
        );
        app.catalog.products = vec![avatar, item, item2];
        app.ready = true;
        app.capture_tasks = true;
        app.center_tab = CenterTab::Gallery;
        app
    }

    fn ux_assert_no_cau_submission_artifacts(project_root: &Path) {
        for dir in [
            project_root.to_path_buf(),
            project_root.join("Library/KaihenFactory"),
        ] {
            assert!(
                !dir.join("review-selection.json").exists(),
                "comparison/tray actions must not write review-selection.json under {}",
                dir.display()
            );
        }
        assert!(
            !project_root.join("Assets/Uploader").exists(),
            "comparison/tray actions must not create CAU upload targets"
        );
        assert!(
            !project_root.join("Assets/Uploader/KaihenFactory").exists(),
            "comparison/tray actions must not create Assets/Uploader/KaihenFactory"
        );
    }

    #[test]
    fn item210_tryon_tray_batches_three_proposals_and_isolates_failure_with_single_retry() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_item210_app(root.path(), ctx);

        let mut proposals = Vec::new();
        for (idx, sid) in [
            "aaaaaaaa-1111-4111-8111-111111111111",
            "bbbbbbbb-2222-4222-8222-222222222222",
            "cccccccc-3333-4333-8333-333333333333",
        ]
        .iter()
        .enumerate()
        {
            let mut proposal = ux_batch_proposal_payload(
                sid, "confirmed", true, true, false, false, "native",
            );
            proposal["avatar_name"] = json!(format!("Look {}", idx + 1));
            proposal["avatar_display_name"] = json!(format!("Look {}", idx + 1));
            proposal["items"][0]["display_name"] = json!(format!("Dress {}", idx + 1));
            proposal["proposal_key"] = json!(format!("local:av::local:item::test{idx}"));
            proposals.push(proposal);
        }
        app.catalog.proposals = proposals.clone();

        // Proposals cards add a proposal to the tray without starting anything.
        app.center_tab = CenterTab::Proposals;
        app.refresh_cached_flags();
        let update = ux_accesskit_run(&mut app, Vec::new());
        let add_id = ux_find_clickable(&update, "トレイに追加");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, add_id, None);
        assert_eq!(app.tryon_tray.len(), 1, "Proposals card must add to the try-on tray");
        let added_id = app.tryon_tray[0].proposal["selection_id"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        assert!(
            proposals.iter().any(|row| row["selection_id"].as_str() == Some(added_id.as_str())),
            "clicked proposal card must be the one added: {added_id}"
        );
        assert!(app.captured_tasks.is_empty(), "adding to tray must not start a task");

        for proposal in &proposals {
            if proposal["selection_id"].as_str() != Some(added_id.as_str()) {
                assert!(app.add_to_tryon_tray(proposal, false).is_ok());
            }
        }
        assert_eq!(app.tryon_tray.len(), 3);
        assert!(
            app.add_to_tryon_tray(&proposals[0], false).unwrap().contains("すでに"),
            "duplicate proposal must not add a second tray row"
        );
        assert_eq!(app.tryon_tray.len(), 3);

        // One batch action saves each proposal independently and launches ONE batch task.
        app.center_tab = CenterTab::Gallery;
        app.refresh_cached_flags();
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "試着トレイ"));
        for idx in 1..=3 {
            assert!(
                labels.iter().any(|l| l.contains(&format!("Look_{idx}"))),
                "tray must list proposal {idx}: {labels:?}"
            );
        }
        let batch_id = ux_find_clickable(&update, "まとめてバッチ試着を開始");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, batch_id, None);
        assert_eq!(
            app.captured_tasks.len(),
            1,
            "batch try-on must launch exactly one task: {:?}",
            app.captured_tasks
        );
        let (task, args) = &app.captured_tasks[0];
        assert_eq!(task, "create-avatar");
        assert_eq!(args.first().map(String::as_str), Some("--"));
        assert!(!args.iter().any(|a| a == "--review" || a == "--unity-only"));
        let batch_ids = ux_selection_ids_from_args(args);
        assert_eq!(batch_ids.len(), 3, "each tray proposal must get its own selection_id: {args:?}");
        let mut parsed_args = vec!["create-avatar".to_owned()];
        parsed_args.extend(args.iter().filter(|arg| arg.as_str() != "--").cloned());
        let (review_flag, parsed_ids, unity_only_flag) =
            kaihen_runtime::actions::parse_create_avatar_request_args(&parsed_args).unwrap();
        assert!(!review_flag && !unity_only_flag);
        assert_eq!(parsed_ids, batch_ids);
        assert_eq!(
            args.iter().filter(|a| a.as_str() == "--selection-id").count(),
            3
        );
        for id in &batch_ids {
            uuid::Uuid::parse_str(id).expect("saved selection_id must be a UUID");
            let request_path = Path::new(&app.project_root())
                .join(".kaihenfactory/requests")
                .join(format!("{id}.json"));
            let saved: Value =
                serde_json::from_str(&fs::read_to_string(&request_path).unwrap()).unwrap();
            assert_eq!(saved["decision"], "accepted");
            assert_eq!(saved["selection_id"], id.as_str());
            assert_eq!(saved["items"][0]["product_key"], "local:item");
        }
        let unique_ids: HashSet<&String> = batch_ids.iter().collect();
        assert_eq!(unique_ids.len(), 3, "selection_ids must be distinct");
        for (idx, entry) in app.tryon_tray.iter().enumerate() {
            assert_eq!(
                entry.selection_id.as_deref(),
                Some(batch_ids[idx].as_str()),
                "tray entry {idx} must keep its own selection_id"
            );
        }
        ux_assert_no_cau_submission_artifacts(Path::new(&app.project_root()));

        // Simulate results: entry 2 failed (stopped + Japanese issue cause), others succeeded.
        let failed_id = batch_ids[1].clone();
        app.catalog.uploads = vec![
            json!({
                "selection_id": batch_ids[0],
                "avatar_name": "Look 1",
                "display_name": "Look 1",
                "state": "upload_review_required",
                "display_status_label": "外観要確認",
                "can_approve_visual": true,
                "has_complete_previews": true,
                "preview_status": "rendered",
                "platform": "windows",
                "visibility": "private"
            }),
            json!({
                "selection_id": failed_id,
                "avatar_name": "Look 2",
                "display_name": "Look 2",
                "state": "stopped",
                "display_status_label": "作成停止",
                "stop_reason": "衣装のPrefabが見つかりません。衣装を追加し直してください。",
                "can_approve_visual": false,
                "has_complete_previews": false,
                "platform": "windows",
                "visibility": "private"
            }),
            json!({
                "selection_id": batch_ids[2],
                "avatar_name": "Look 3",
                "display_name": "Look 3",
                "state": "cau_registered",
                "display_status_label": "CAU準備完了",
                "can_approve_visual": false,
                "has_complete_previews": true,
                "preview_status": "rendered",
                "platform": "windows",
                "visibility": "private"
            }),
        ];
        app.catalog.issues = vec![json!({
            "issue_id": "issue-failed",
            "state": "open",
            "selection_id": failed_id,
            "stage": "BOOTH資産の取り込み",
            "symptom_summary": "衣装の読み込みに失敗しました。対応を確認してください。",
            "symptom": "衣装の読み込みに失敗しました。対応を確認してください。"
        })];
        let views: Vec<TrayEntryView> = app
            .tryon_tray
            .iter()
            .map(|entry| app.tray_entry_view(entry))
            .collect();
        assert!(!views[0].failed);
        assert!(views[1].failed, "stopped entry must be treated as failed");
        assert!(
            views[1].cause.as_deref().is_some_and(|c| c.contains("衣装")),
            "failed entry must show a Japanese cause: {:?}",
            views[1].cause
        );
        assert!(!views[2].failed);

        app.refresh_cached_flags();
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        for idx in 1..=3 {
            assert!(
                labels.iter().any(|l| l.contains(&format!("Look_{idx}"))),
                "all tray cases must remain visible after one failure: {labels:?}"
            );
        }
        assert!(
            labels.iter().any(|l| l.contains("原因:") && l.contains("衣装")),
            "Japanese cause must be visible in the tray: {labels:?}"
        );
        assert_eq!(
            ux_clickable_count(&update, "この案だけ再試行"),
            1,
            "only the failed tray entry may show a retry button: {labels:?}"
        );
        assert_eq!(
            app.tray_entry_view(&app.tryon_tray[0]).status_label,
            "外観要確認"
        );
        assert_eq!(
            app.tray_entry_view(&app.tryon_tray[2]).status_label,
            "CAU準備完了"
        );

        let retry_id = ux_find_clickable(&update, "この案だけ再試行");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, retry_id, None);
        assert_eq!(
            app.captured_tasks.len(),
            2,
            "retry must launch one more task: {:?}",
            app.captured_tasks
        );
        assert_eq!(app.captured_tasks[1].0, "create-avatar");
        assert_eq!(
            app.captured_tasks[1].1,
            vec![
                "--".to_owned(),
                "--selection-id".to_owned(),
                failed_id.clone()
            ],
            "retry must target only the failed case"
        );
        assert_eq!(
            app.tryon_tray[0].selection_id.as_deref(),
            Some(batch_ids[0].as_str())
        );
        assert_eq!(
            app.tryon_tray[2].selection_id.as_deref(),
            Some(batch_ids[2].as_str())
        );
        ux_assert_no_cau_submission_artifacts(Path::new(&app.project_root()));
    }

    fn ux_item210_request(
        selection_id: &str,
        title: &str,
        item_key: &str,
        item_guid: &str,
        item_pkg_source: &str,
        item_pkg_sha: &str,
        fit_mode: &str,
        platforms: Vec<&str>,
        visibility: &str,
        overrides: Vec<Value>,
    ) -> Value {
        let conv = fit_mode == "mochifitter";
        json!({
            "selection_id": selection_id,
            "origin": "manual",
            "decision": "accepted",
            "avatar_product_key": "local:av",
            "avatar_prefab_guid": "1".repeat(32),
            "avatar_package": {"source": "av/pkg.unitypackage", "sha256": "a".repeat(64)},
            "items": [{
                "product_key": item_key,
                "prefab_guid": item_guid,
                "package": {"source": item_pkg_source, "sha256": item_pkg_sha},
                "display_name": if item_key == "local:item2" { "Coat C" } else { "Dress B" },
                "fit_mode": fit_mode,
                "source_character": if conv { json!("shinano") } else { Value::Null },
                "target_character": if conv { json!("milltina") } else { Value::Null },
                "profile_id": if conv { json!("520->232") } else { Value::Null },
                "remove_objects": []
            }],
            "avatar_name": title,
            "avatar_display_name": title,
            "platforms": platforms,
            "visibility": visibility,
            "public_confirmed": visibility == "public",
            "upload_mode": "new",
            "fit_mode": fit_mode,
            "source_character": if conv { json!("shinano") } else { Value::Null },
            "target_character": if conv { json!("milltina") } else { Value::Null },
            "profile_id": if conv { json!("520->232") } else { Value::Null },
            "overrides": overrides,
            "remove_objects": [],
            "compatibility_confirmed": true,
            "compatibility_source": "manual"
        })
    }

    #[test]
    fn item210_comparison_studio_layout_angle_zoom_diff_duplicate_and_single_adopt() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_item210_app(root.path(), ctx);

        let id1 = "dddddddd-1111-4111-8111-111111111111";
        let id2 = "eeeeeeee-2222-4222-8222-222222222222";
        let id3 = "ffffffff-3333-4333-8333-333333333333";
        let req1 = ux_item210_request(
            id1, "Look One", "local:item", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), "native",
            vec!["windows"], "private", vec![],
        );
        let req2 = ux_item210_request(
            id2, "Look Two", "local:item2", &"3".repeat(32),
            "item2/pkg.unitypackage", &"d".repeat(64), "mochifitter",
            vec!["windows", "quest"], "public",
            vec![json!({"kind": "blendshape", "target_path": "", "name": "Eye", "value": 50.0})],
        );
        let req3 = ux_item210_request(
            id3, "Look Three", "local:item", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), "native",
            vec!["windows"], "private", vec![],
        );
        let requests_dir = Path::new(&app.project_root()).join(".kaihenfactory/requests");
        for (id, row) in [(id1, &req1), (id2, &req2), (id3, &req3)] {
            fs::write(
                requests_dir.join(format!("{id}.json")),
                serde_json::to_string_pretty(row).unwrap(),
            )
            .unwrap();
        }
        let original_req2_bytes = fs::read(requests_dir.join(format!("{id2}.json"))).unwrap();

        app.catalog.uploads = vec![
            json!({
                "selection_id": id1,
                "avatar_name": "Look One",
                "display_name": "Look One",
                "state": "upload_review_required",
                "display_status_label": "外観要確認",
                "can_approve_visual": true,
                "has_complete_previews": true,
                "preview_status": "rendered",
                "platform": "windows",
                "visibility": "private"
            }),
            json!({
                "selection_id": id2,
                "avatar_name": "Look Two",
                "display_name": "Look Two",
                "state": "cau_registered",
                "display_status_label": "CAU準備完了",
                "can_approve_visual": false,
                "has_complete_previews": true,
                "preview_status": "rendered",
                "platform": "windows",
                "visibility": "public"
            }),
            json!({
                "selection_id": id3,
                "avatar_name": "Look Three",
                "display_name": "Look Three",
                "state": "upload_review_required",
                "display_status_label": "外観要確認",
                "can_approve_visual": true,
                "has_complete_previews": true,
                "preview_status": "rendered",
                "platform": "windows",
                "visibility": "private"
            }),
        ];
        app.catalog.requests = vec![req1.clone(), req2.clone(), req3.clone()];
        app.center_tab = CenterTab::Gallery;
        app.refresh_cached_flags();

        // Pure comparison helpers: pool >=2, layout caps, shared-angle sync, diff fields.
        let gallery = partition_gallery_uploads(&app.catalog.uploads, None);
        let candidates = app.comparison_candidates(&gallery.rendered);
        assert_eq!(candidates.len(), 3);
        assert_eq!(
            comparison_column_specs(&candidates, ComparisonLayout::TwoUp, TryonAngle::Front)
                .iter()
                .map(|spec| spec.selection_id.as_str())
                .collect::<Vec<_>>()
                .len(),
            2
        );
        let four_up =
            comparison_column_specs(&candidates, ComparisonLayout::FourUp, TryonAngle::Diagonal);
        assert_eq!(four_up.len(), 3);
        assert!(four_up.iter().all(|spec| spec.angle == "diagonal"));
        let diff_fields = comparison_diff_fields(&candidates, &app.catalog.products);
        let diff_map: HashMap<&str, &ComparisonDiffField> =
            diff_fields.iter().map(|field| (field.label, field)).collect();
        for label in [
            "衣装",
            "適用方式",
            "対象Platform",
            "公開設定",
            "調整",
            "状態",
        ] {
            let field = diff_map.get(label).unwrap_or_else(|| panic!("missing diff field {label}"));
            assert!(field.differs, "field {label} must be marked as differing: {field:?}");
        }
        assert!(diff_map["衣装"].values.iter().any(|v| v == "Dress B"));
        assert!(diff_map["衣装"].values.iter().any(|v| v == "Coat C"));
        assert!(diff_map["適用方式"].values.iter().any(|v| v.contains("MochiFitter")));
        assert!(diff_map["調整"].values.iter().any(|v| v.contains("シェイプキー")));

        // UI: studio labels + 2-up default.
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        for expected in [
            "比較スタジオ",
            "2-up",
            "4-up",
            "正面",
            "斜め",
            "背面",
            "足元",
            "拡大表示",
            "複製して別案を作る",
            "これを採用",
            "差分項目",
            "衣装",
            "適用方式",
            "対象Platform",
            "公開設定",
            "調整",
            "状態",
        ] {
            assert!(
                labels.iter().any(|l| l == expected),
                "missing comparison studio label {expected:?}: {labels:?}"
            );
        }
        assert!(app.captured_tasks.is_empty(), "rendering comparison studio must not start tasks");
        let two_up_labels = ux_label_count(&update, "角度: 正面");
        assert_eq!(two_up_labels, 2, "2-up must show two synchronized columns");

        // Switch to 4-up: three candidates render as three columns.
        let four_up_id = ux_find_clickable(&update, "4-up");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, four_up_id, None);
        assert_eq!(app.comparison_layout, ComparisonLayout::FourUp);
        let update = ux_accesskit_run(&mut app, Vec::new());
        let four_up_labels = ux_label_count(&update, "角度: 正面");
        assert_eq!(four_up_labels, 3, "4-up must show all three candidate columns");

        // Angle tab click synchronizes all columns.
        let diagonal_id = ux_find_clickable(&update, "斜め");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, diagonal_id, None);
        assert_eq!(app.comparison_angle, TryonAngle::Diagonal);
        let update = ux_accesskit_run(&mut app, Vec::new());
        assert_eq!(ux_label_count(&update, "角度: 斜め"), 3);
        assert_eq!(ux_label_count(&update, "角度: 正面"), 0);
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l.contains("表示角度: 斜め（全列同期）")));
        assert!(labels.iter().any(|l| l.contains("差分あり")));

        // Click-to-zoom on a column image opens the zoom card; close restores normal columns.
        let zoom_image = ux_find_clickable(&update, "Look Two の斜め画像を拡大表示");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, zoom_image, None);
        assert_eq!(app.comparison_focus.as_deref(), Some(id2));
        assert_eq!(app.comparison_zoom.as_deref(), Some(id2));
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "拡大表示: Look Two"));
        assert!(labels.iter().any(|l| l == "拡大表示中の画像: Look Two（斜め）"));
        let close_zoom = ux_find_clickable(&update, "拡大表示を閉じる");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, close_zoom, None);
        assert!(app.comparison_zoom.is_none());
        let update = ux_accesskit_run(&mut app, Vec::new());
        assert!(!ux_tree_labels(&update).iter().any(|l| l == "拡大表示: Look Two"));

        // Duplicate creates a new proposed request/draft without mutating the original.
        let request_count_before = fs::read_dir(&requests_dir).unwrap().count();
        let duplicate_id = ux_find_clickable(&update, "複製して別案を作る");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, duplicate_id, None);
        assert!(app.captured_tasks.is_empty(), "duplicate must not start a generation task");
        assert_eq!(app.catalog.proposals.len(), 1);
        let duplicated = app.catalog.proposals[0].clone();
        let new_id = duplicated["selection_id"].as_str().unwrap().to_owned();
        assert_ne!(new_id, id2);
        uuid::Uuid::parse_str(&new_id).expect("duplicate selection_id must be a UUID");
        assert_eq!(duplicated["decision"], "proposed");
        assert_eq!(duplicated["items"][0]["product_key"], "local:item2");
        assert!(
            duplicated["proposal_reason"].as_str().unwrap_or("").contains("複製"),
            "duplicate request must explain it is an alternative"
        );
        assert!(duplicated.get("supersedes_selection_id").is_none());
        assert_eq!(fs::read_dir(&requests_dir).unwrap().count(), request_count_before + 1);
        let new_request: Value = serde_json::from_str(
            &fs::read_to_string(requests_dir.join(format!("{new_id}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(new_request["selection_id"], new_id.as_str());
        assert_eq!(new_request["decision"], "proposed");
        assert_eq!(new_request["items"][0]["product_key"], "local:item2");
        assert_eq!(
            fs::read(requests_dir.join(format!("{id2}.json"))).unwrap(),
            original_req2_bytes,
            "original accepted request must not be mutated"
        );
        let original_req2: Value = serde_json::from_slice(&original_req2_bytes).unwrap();
        assert_eq!(original_req2["decision"], "accepted");
        assert_eq!(app.avatar.as_deref(), Some("local:av"));
        assert_eq!(app.items, vec!["local:item2".to_owned()]);
        assert_eq!(app.active_proposal_id.as_deref(), Some(new_id.as_str()));
        assert_eq!(app.overrides_draft.len(), 1);
        assert_eq!(app.platforms, [true, true, false]);
        ux_assert_no_cau_submission_artifacts(Path::new(&app.project_root()));

        // Adopt exactly one candidate -> one approve-avatar-visual task and exclusive target.
        let update = ux_accesskit_run(&mut app, Vec::new());
        let focus_one = ux_find_clickable(&update, "Look One");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, focus_one, None);
        assert_eq!(app.comparison_focus.as_deref(), Some(id1));
        let update = ux_accesskit_run(&mut app, Vec::new());
        let adopt_id = ux_find_clickable(&update, "これを採用");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, adopt_id, None);
        assert_eq!(
            app.captured_tasks.len(),
            1,
            "adopt must start exactly the visual approval task: {:?}",
            app.captured_tasks
        );
        assert_eq!(app.captured_tasks[0].0, "approve-avatar-visual");
        assert_eq!(
            app.captured_tasks[0].1,
            vec!["--".to_owned(), id1.to_owned()]
        );
        assert_eq!(app.review_selected_ids, vec![id1.to_owned()]);
        assert_eq!(app.comparison_adopted_id.as_deref(), Some(id1));
        assert!(!app.review_selected_ids.iter().any(|id| id == id2 || id == id3));
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "採用中"));
        ux_assert_no_cau_submission_artifacts(Path::new(&app.project_root()));

        // Fewer than two rendered candidates hides the studio; normal 4-angle UI stays.
        app.catalog.uploads.truncate(1);
        app.refresh_cached_flags();
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(
            !labels.iter().any(|l| l == "比較スタジオ"),
            "comparison studio must hide with fewer than two rendered candidates: {labels:?}"
        );
        assert!(labels.iter().any(|l| l == "外観OK（CAU準備完了へ）"));
        assert_eq!(app.captured_tasks.len(), 1);
    }

    // ---- Item 212 face close-up and Face Emo expression preset regressions ----

    fn item212_expression_row(selection_id: &str) -> Value {
        json!({
            "selection_id": selection_id,
            "avatar_name": "Avatar A",
            "display_name": "Avatar A",
            "state": "upload_review_required",
            "display_status_label": "外観要確認",
            "platform": "windows",
            "visibility": "private",
            "has_complete_previews": true,
            "preview_status": "rendered",
            "can_approve_visual": true,
            "can_dismiss": true,
            "can_cancel": false,
            "face_preview_path": format!(".kaihenfactory/previews/{selection_id}/face.png"),
            "expression_status": "rendered",
            "expression_reason": "",
            "expression_skipped_reasons": [],
            "expression_presets": [
                {
                    "id": "mode_smile",
                    "display_name": "Smile 11111111-1111-4111-8111-111111111111",
                    "preview_path": format!(".kaihenfactory/previews/{selection_id}/expression_1.png"),
                    "overrides": [
                        {"kind": "blendshape", "target_path": "Body", "name": "Fcl_ALL_Joy", "value": 80.0, "enabled": true}
                    ]
                },
                {
                    "id": "mode_wink",
                    "display_name": "Wink",
                    "preview_path": format!(".kaihenfactory/previews/{selection_id}/expression_2.png"),
                    "overrides": [
                        {"kind": "blendshape", "target_path": "Body", "name": "Fcl_ALL_Joy", "value": 0.0, "enabled": true},
                        {"kind": "toggle", "target_path": "Face/Wink", "enabled": true}
                    ]
                }
            ]
        })
    }

    fn item212_request(selection_id: &str, overrides: Value) -> Value {
        json!({
            "selection_id": selection_id,
            "decision": "accepted",
            "origin": "manual",
            "avatar_product_key": "local:av",
            "avatar_prefab_guid": "1".repeat(32),
            "avatar_package": {"source": "av/pkg.unitypackage", "sha256": "a".repeat(64)},
            "items": [{
                "product_key": "local:item",
                "prefab_guid": "2".repeat(32),
                "display_name": "Dress B",
                "package": {"source": "item/pkg.unitypackage", "sha256": "c".repeat(64)}
            }],
            "avatar_name": "Avatar A",
            "platforms": ["windows"],
            "visibility": "private",
            "upload_mode": "new",
            "fit_mode": "native",
            "overrides": overrides,
            "compatibility_confirmed": true,
            "compatibility_source": "manual"
        })
    }

    #[test]
    fn item212_expression_parser_keeps_real_presets_and_hides_unavailable_fake_rows() {
        let sid = "aaaaaaaa-1111-4111-8111-111111111111";
        let row = item212_expression_row(sid);
        let view = parse_expression_gallery(&row);
        assert!(view.available, "valid rendered expressions must be available: {:?}", view.reason);
        assert_eq!(view.presets.len(), 2);
        assert_eq!(view.face_stem.as_deref(), Some("face"));
        assert_eq!(view.presets[0].preview_stem, "expression_1");
        assert_eq!(view.presets[0].display_name, "Smile （ID省略）");
        assert!(
            !view.presets[0].display_name.contains("11111111-1111-4111-8111-111111111111"),
            "display names must scrub raw UUIDs: {}",
            view.presets[0].display_name
        );
        assert_eq!(view.presets[0].overrides.len(), 1);
        assert_eq!(view.presets[0].overrides[0]["kind"], "blendshape");
        assert_eq!(view.presets[0].overrides[0]["target_path"], "Body");
        assert_eq!(view.presets[0].overrides[0]["name"], "Fcl_ALL_Joy");
        assert_eq!(view.presets[0].overrides[0]["value"].as_f64(), Some(80.0));
        assert!(view.presets[0].overrides[0].get("enabled").is_none());
        assert_eq!(view.presets[1].overrides.len(), 2);
        assert_eq!(
            view.presets[1].overrides[1],
            json!({"kind": "toggle", "target_path": "Face/Wink", "enabled": true})
        );

        // Invalid path / out-of-range / empty-target presets are skipped fail-closed.
        let mut mixed = row.clone();
        mixed["expression_presets"].as_array_mut().unwrap().extend(vec![
            json!({
                "id": "bad_path",
                "display_name": "BadPath",
                "preview_path": format!(".kaihenfactory/previews/{sid}/../escape.png"),
                "overrides": [{"kind": "blendshape", "target_path": "Body", "name": "X", "value": 10.0}]
            }),
            json!({
                "id": "bad_shape",
                "display_name": "BadShape",
                "preview_path": format!(".kaihenfactory/previews/{sid}/expression_3.png"),
                "overrides": [{"kind": "blendshape", "target_path": "Body", "name": "X", "value": 150.0}]
            }),
            json!({
                "id": "bad_toggle",
                "display_name": "BadToggle",
                "preview_path": format!(".kaihenfactory/previews/{sid}/expression_4.png"),
                "overrides": [{"kind": "toggle", "target_path": "", "enabled": true}]
            }),
            json!({
                "id": "no_overrides",
                "display_name": "NoOverrides",
                "preview_path": format!(".kaihenfactory/previews/{sid}/expression_5.png"),
                "overrides": []
            }),
        ]);
        let mixed_view = parse_expression_gallery(&mixed);
        assert!(mixed_view.available);
        assert_eq!(mixed_view.presets.len(), 2, "only valid presets may be exposed");
        assert!(mixed_view.skipped_reasons.len() >= 4, "{:?}", mixed_view.skipped_reasons);
        assert!(mixed_view
            .skipped_reasons
            .iter()
            .any(|r| r.contains("BadShape") && r.contains("0〜100")));

        // Capture impossible / Face Emo uninitialized: reason only, even if stale
        // or fabricated preset data is present in the row.
        let mut unavailable = row.clone();
        unavailable["expression_status"] = json!("unavailable");
        unavailable["expression_reason"] =
            json!("Face Emoが初期化されていないため表情プリセットを取得できません");
        unavailable["expression_presets"] = json!([{
            "id": "fake",
            "display_name": "偽の表情",
            "preview_path": format!(".kaihenfactory/previews/{sid}/expression_1.png"),
            "overrides": [{"kind": "blendshape", "target_path": "Body", "name": "Fake", "value": 10.0}]
        }]);
        let unavailable_view = parse_expression_gallery(&unavailable);
        assert!(!unavailable_view.available);
        assert!(unavailable_view.presets.is_empty());
        assert!(unavailable_view.face_stem.is_none());
        assert!(unavailable_view.reason.contains("Face Emoが初期化されていない"));

        let mut empty_rendered = row.clone();
        empty_rendered["expression_presets"] = json!([]);
        let empty_view = parse_expression_gallery(&empty_rendered);
        assert!(!empty_view.available);
        assert!(empty_view.presets.is_empty());
        assert!(!empty_view.reason.trim().is_empty());

        let mut no_status = row.clone();
        no_status.as_object_mut().unwrap().remove("expression_status");
        no_status.as_object_mut().unwrap().remove("expression_reason");
        let no_status_view = parse_expression_gallery(&no_status);
        assert!(!no_status_view.available);
        assert!(!no_status_view.reason.trim().is_empty());
        assert!(no_status_view.presets.is_empty());
    }

    #[test]
    fn item212_default_expression_save_restore_uses_overrides_without_mutating_outputs_or_history() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = ux_batch_app_with_ctx(root.path(), ctx);
        let avatar = ux_batch_prefab_product(
            "local:av", "Avatar A", "avatar", "1001", &"1".repeat(32),
            "av/pkg.unitypackage", &"a".repeat(64), 0,
        );
        let item = ux_batch_prefab_product(
            "local:item", "Dress B", "clothing", "2001", &"2".repeat(32),
            "item/pkg.unitypackage", &"c".repeat(64), 0,
        );
        app.catalog.products = vec![avatar, item];
        app.ready = true;
        app.capture_tasks = true;

        let sid = "aaaaaaaa-1111-4111-8111-111111111111";
        let project = PathBuf::from(app.project_root());
        let mut row = item212_expression_row(sid);
        row["expression_presets"][0]["overrides"].as_array_mut().unwrap().push(json!({
            "kind": "blendshape", "target_path": "Body", "name": "Brow_Raise", "value": 60.0, "enabled": true
        }));
        app.catalog.uploads = vec![row.clone()];
        let existing_overrides = json!([
            {"kind": "blendshape", "target_path": "Body", "name": "Eye_Size", "value": 25.0},
            {"kind": "material_color", "target_path": "Body", "name": "_Color", "rgba": [1.0, 0.5, 0.25, 1.0]}
        ]);
        let request = item212_request(sid, existing_overrides);
        let requests_dir = project.join(".kaihenfactory/requests");
        fs::create_dir_all(&requests_dir).unwrap();
        let request_path = requests_dir.join(format!("{sid}.json"));
        fs::write(&request_path, serde_json::to_vec_pretty(&request).unwrap()).unwrap();
        app.catalog.requests = vec![json!({
            "selection_id": sid,
            "state": "upload_review_required",
            "display_status_label": "外観要確認",
            "decision": "accepted",
            "overrides": request["overrides"],
        })];

        // Artifacts that must never be changed by choosing a default expression.
        let protected_files = [
            (project.join(format!(".kaihenfactory/results/{sid}.json")), b"result-sentinel".to_vec()),
            (project.join(format!(".kaihenfactory/previews/{sid}/expression_1.png")), b"expr-sentinel".to_vec()),
            (project.join(format!(".kaihenfactory/previews/{sid}/face.png")), b"face-sentinel".to_vec()),
            (project.join("Assets/KaihenFactory/Generated/output.prefab"), b"prefab-sentinel".to_vec()),
            (project.join(format!("Assets/Uploader/KaihenFactory/{sid}.asset")), b"cau-sentinel".to_vec()),
            (project.join(".kaihenfactory/events/events.ndjson"), b"history-sentinel".to_vec()),
        ];
        for (path, bytes) in &protected_files {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let uploads_snapshot = app.catalog.uploads.clone();

        let msg = app.adopt_default_expression(sid, "mode_smile").expect("adopt smile");
        assert!(msg.contains("Smile"), "{msg}");
        assert!(app.captured_tasks.is_empty(), "adopting an expression must not start a task");
        let saved: Value = serde_json::from_slice(&fs::read(&request_path).unwrap()).unwrap();
        assert_eq!(saved["default_expression_preset_id"], "mode_smile");
        assert!(saved["default_expression_display_name"]
            .as_str()
            .unwrap_or("")
            .starts_with("Smile"));
        let overrides = saved["overrides"].as_array().unwrap();
        assert!(overrides.iter().any(|ov| ov["name"] == "Eye_Size" && ov["value"] == 25.0));
        assert!(overrides.iter().any(|ov| ov["kind"] == "material_color"));
        assert!(overrides.iter().any(|ov| ov["name"] == "Fcl_ALL_Joy" && ov["value"] == 80.0));
        assert!(overrides.iter().any(|ov| ov["name"] == "Brow_Raise" && ov["value"] == 60.0));
        assert_eq!(app.catalog.uploads, uploads_snapshot, "gallery uploads/result row must not change");
        assert_eq!(app.catalog.requests[0]["state"], "upload_review_required");
        assert_eq!(app.catalog.requests[0]["default_expression_preset_id"], "mode_smile");
        for (path, bytes) in &protected_files {
            assert_eq!(&fs::read(path).unwrap(), bytes, "protected artifact changed: {}", path.display());
        }

        // Choosing another preset replaces the previous expression override keys
        // while preserving unrelated user adjustments.
        let msg2 = app.adopt_default_expression(sid, "mode_wink").expect("adopt wink");
        assert!(msg2.contains("Wink"), "{msg2}");
        let saved2: Value = serde_json::from_slice(&fs::read(&request_path).unwrap()).unwrap();
        assert_eq!(saved2["default_expression_preset_id"], "mode_wink");
        let overrides2 = saved2["overrides"].as_array().unwrap();
        assert!(overrides2.iter().any(|ov| ov["name"] == "Eye_Size" && ov["value"] == 25.0));
        assert!(overrides2.iter().any(|ov| ov["kind"] == "material_color"));
        assert!(overrides2.iter().any(|ov| ov["name"] == "Fcl_ALL_Joy" && ov["value"] == 0.0));
        assert!(overrides2.iter().any(|ov| ov["kind"] == "toggle" && ov["target_path"] == "Face/Wink" && ov["enabled"] == true));
        assert!(!overrides2.iter().any(|ov| ov["name"] == "Brow_Raise"), "old expression-only override must be replaced");
        assert_eq!(
            overrides2.iter().filter(|ov| ov["name"] == "Fcl_ALL_Joy").count(),
            1,
            "expression keys must not duplicate"
        );
        assert_eq!(app.catalog.uploads, uploads_snapshot);

        // Existing restore pipeline loads the persisted default expression and
        // keeps unrelated overrides.
        app.restore_selection_from_request(&saved2, true, false, false).expect("restore saved request");
        assert_eq!(app.avatar.as_deref(), Some("local:av"));
        assert_eq!(app.items, vec!["local:item".to_owned()]);
        assert!(app.overrides_draft.iter().any(|ov| ov.kind == OverrideKind::BlendShape && ov.name == "Eye_Size" && (ov.value - 25.0).abs() < 0.01));
        assert!(app.overrides_draft.iter().any(|ov| ov.kind == OverrideKind::BlendShape && ov.name == "Fcl_ALL_Joy" && ov.value.abs() < 0.01));
        assert!(app.overrides_draft.iter().any(|ov| ov.kind == OverrideKind::Toggle && ov.target_path == "Face/Wink" && ov.enabled));
        assert!(app.overrides_draft.iter().any(|ov| ov.kind == OverrideKind::MaterialColor));
        assert!(!app.overrides_draft.iter().any(|ov| ov.name == "Brow_Raise"));
    }

    #[test]
    fn item212_gallery_ui_switches_preview_without_mutation_and_adopt_persists_chosen_default() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_item210_app(root.path(), ctx);
        let sid = "aaaaaaaa-1111-4111-8111-111111111111";
        app.catalog.uploads = vec![item212_expression_row(sid)];
        let existing_overrides = json!([
            {"kind": "blendshape", "target_path": "Body", "name": "Eye_Size", "value": 25.0},
            {"kind": "material_color", "target_path": "Body", "name": "_Color", "rgba": [1.0, 0.5, 0.25, 1.0]}
        ]);
        let request = item212_request(sid, existing_overrides);
        let project = PathBuf::from(app.project_root());
        let requests_dir = project.join(".kaihenfactory/requests");
        fs::create_dir_all(&requests_dir).unwrap();
        let request_path = requests_dir.join(format!("{sid}.json"));
        fs::write(&request_path, serde_json::to_vec_pretty(&request).unwrap()).unwrap();
        app.catalog.requests = vec![json!({
            "selection_id": sid,
            "decision": "accepted",
            "state": "upload_review_required",
            "overrides": request["overrides"],
        })];
        let result_path = project.join(format!(".kaihenfactory/results/{sid}.json"));
        let history_path = project.join(".kaihenfactory/events/events.ndjson");
        fs::create_dir_all(result_path.parent().unwrap()).unwrap();
        fs::create_dir_all(history_path.parent().unwrap()).unwrap();
        fs::write(&result_path, b"result-sentinel").unwrap();
        fs::write(&history_path, b"history-sentinel").unwrap();
        let request_bytes = fs::read(&request_path).unwrap();
        let uploads_snapshot = app.catalog.uploads.clone();
        app.refresh_cached_flags();

        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(ux_label_count(&update, "表情") >= 1, "missing 表情 label: {labels:?}");
        assert!(labels.iter().any(|l| l == "Smile （ID省略）"), "missing sanitized real preset name: {labels:?}");
        assert!(labels.iter().any(|l| l == "Wink"), "missing real preset name: {labels:?}");
        assert!(!labels.iter().any(|l| l.contains("11111111-1111-4111-8111-111111111111")), "raw UUID leaked into UI: {labels:?}");
        assert!(labels.iter().any(|l| l.contains("表情「Smile （ID省略）」のプレビュー")), "expression image must have AccessKit name: {labels:?}");
        assert!(labels.iter().any(|l| l == "選択中の表情: Smile （ID省略）"));
        assert!(labels.iter().any(|l| l == "この表情を既定にする"));

        // Preview switching alone changes only in-memory selection; no files or tasks change.
        let wink_id = ux_find_clickable(&update, "Wink");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, wink_id, None);
        assert_eq!(app.expression_preview_selection.get(sid).map(String::as_str), Some("mode_wink"));
        assert!(app.captured_tasks.is_empty());
        assert_eq!(fs::read(&request_path).unwrap(), request_bytes, "preview switch must not write request");
        assert_eq!(fs::read(&result_path).unwrap(), b"result-sentinel");
        assert_eq!(fs::read(&history_path).unwrap(), b"history-sentinel");
        assert_eq!(app.catalog.uploads, uploads_snapshot);

        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "選択中の表情: Wink"), "selected preview text must follow switch: {labels:?}");
        let adopt_id = ux_find_clickable(&update, "この表情を既定にする");
        let _ = ux_accesskit_action(&mut app, egui::accesskit::Action::Click, adopt_id, None);
        assert!(app.captured_tasks.is_empty(), "choosing default expression must not launch Unity/CAU/history tasks");
        let saved: Value = serde_json::from_slice(&fs::read(&request_path).unwrap()).unwrap();
        assert_eq!(saved["default_expression_preset_id"], "mode_wink");
        assert_eq!(saved["default_expression_display_name"], "Wink");
        let overrides = saved["overrides"].as_array().unwrap();
        assert!(overrides.iter().any(|ov| ov["name"] == "Eye_Size" && ov["value"] == 25.0));
        assert!(overrides.iter().any(|ov| ov["kind"] == "material_color"));
        assert!(overrides.iter().any(|ov| ov["kind"] == "toggle" && ov["target_path"] == "Face/Wink" && ov["enabled"] == true));
        assert_eq!(app.catalog.uploads, uploads_snapshot, "default expression must not alter result/preview rows");
        assert_eq!(app.catalog.requests[0]["state"], "upload_review_required");
        assert_eq!(app.catalog.requests[0]["default_expression_preset_id"], "mode_wink");
        assert_eq!(fs::read(&result_path).unwrap(), b"result-sentinel");
        assert_eq!(fs::read(&history_path).unwrap(), b"history-sentinel");
        ux_assert_no_cau_submission_artifacts(Path::new(&app.project_root()));

        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(labels.iter().any(|l| l == "✓ 既定の表情"), "default expression badge missing: {labels:?}");
    }

    #[test]
    fn item212_gallery_unavailable_expression_shows_reason_and_hides_fake_rows() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let _ = install_japanese_font(&ctx);
        let mut app = ux_item210_app(root.path(), ctx);
        let sid = "aaaaaaaa-1111-4111-8111-111111111111";
        let mut row = item212_expression_row(sid);
        row["expression_status"] = json!("unavailable");
        row["expression_reason"] = json!("Face Emoが初期化されていないため表情プリセットを取得できません");
        row["expression_presets"] = json!([{
            "id": "fake",
            "display_name": "偽の表情",
            "preview_path": format!(".kaihenfactory/previews/{sid}/expression_1.png"),
            "overrides": [{"kind": "blendshape", "target_path": "Body", "name": "Fake", "value": 10.0}]
        }]);
        app.catalog.uploads = vec![row];
        app.refresh_cached_flags();
        let update = ux_accesskit_run(&mut app, Vec::new());
        let labels = ux_tree_labels(&update);
        assert!(ux_label_count(&update, "表情") >= 1, "missing 表情 label: {labels:?}");
        assert!(
            labels.iter().any(|l| l.contains("Face Emoが初期化されていないため表情プリセットを取得できません")),
            "unavailable reason must be visible: {labels:?}"
        );
        assert!(!labels.iter().any(|l| l.contains("偽の表情")), "fake preset row must be hidden: {labels:?}");
        assert_eq!(ux_clickable_count(&update, "この表情を既定にする"), 0);
        assert_eq!(ux_clickable_count(&update, "偽の表情"), 0);
    }
}
