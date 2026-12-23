use serde_json::Value;
use std::env;
use std::fs;
use std::path::Path;

fn parse_hex_rgb(token: &Value, name: &str) -> [u8; 3] {
    let hex = token
        .pointer("/$value/hex")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("Missing hex value for token `{name}`"));
    let stripped = hex
        .strip_prefix('#')
        .unwrap_or_else(|| panic!("Token `{name}` hex must start with #: {hex}"));
    assert_eq!(
        stripped.len(),
        6,
        "Token `{name}` hex must be 6 hex digits: {hex}"
    );
    let r = u8::from_str_radix(&stripped[0..2], 16).expect("invalid red hex");
    let g = u8::from_str_radix(&stripped[2..4], 16).expect("invalid green hex");
    let b = u8::from_str_radix(&stripped[4..6], 16).expect("invalid blue hex");
    [r, g, b]
}

fn parse_dimension_px(token: &Value, name: &str) -> f32 {
    let unit = token
        .pointer("/$value/unit")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("Missing unit for dimension `{name}`"));
    assert_eq!(unit, "px", "Dimension `{name}` must use px unit, got {unit}");
    token
        .pointer("/$value/value")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("Missing numeric value for dimension `{name}`")) as f32
}

fn parse_number(token: &Value, name: &str) -> f32 {
    token
        .pointer("/$value")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("Missing numeric value for `{name}`")) as f32
}

fn collect_editor_files(dir: &Path, rel_prefix: &str, out: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("Failed to read {}: {e}", dir.display()))
        .map(|entry| entry.expect("Failed to read unity/Editor entry").path())
        .collect();
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .expect("unity/Editor entry must have a file name")
            .to_string_lossy();
        let rel = format!("{rel_prefix}/{name}");
        if path.is_dir() {
            collect_editor_files(&path, &rel, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("cs" | "asmdef")
        ) {
            out.push(rel);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=design.config.json");
    println!("cargo:rerun-if-changed=design/foundation.tokens.json");

    let editor_dir = Path::new("unity/Editor");
    let mut editor_files = Vec::new();
    collect_editor_files(editor_dir, "Editor", &mut editor_files);
    editor_files.sort();
    assert!(
        editor_files.iter().any(|rel| rel.ends_with(".cs")),
        "unity/Editor must contain at least one C# script"
    );
    println!("cargo:rerun-if-changed=unity/Editor");
    let mut embedded_editor = String::from(
        "// Generated from unity/Editor by build.rs. Every Editor script ships inside the portable exe.\n\
         pub(crate) const EMBEDDED_EDITOR_FILES: &[(&str, &[u8])] = &[\n",
    );
    for rel in &editor_files {
        println!("cargo:rerun-if-changed=unity/{rel}");
        embedded_editor.push_str(&format!(
            "    ({rel:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/unity/{rel}\"))),\n"
        ));
    }
    embedded_editor.push_str("];\n");

    let cfg_raw = fs::read_to_string("design.config.json")
        .expect("design.config.json is required at repository root");
    let cfg: Value =
        serde_json::from_str(&cfg_raw).expect("design.config.json must be valid JSON");
    assert_eq!(
        cfg.get("schemaVersion").and_then(Value::as_u64),
        Some(1),
        "design.config.json schemaVersion must be 1"
    );
    let design_sha = cfg
        .get("designSha")
        .and_then(Value::as_str)
        .expect("design.config.json must specify designSha");
    assert!(
        design_sha.len() == 40 && design_sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "design.config.json designSha must be a 40-char lowercase hex SHA"
    );

    let tokens_raw = fs::read_to_string("design/foundation.tokens.json")
        .expect("design/foundation.tokens.json is required (sync from KAFKA2306/design)");
    let tokens: Value =
        serde_json::from_str(&tokens_raw).expect("design/foundation.tokens.json must be valid JSON");

    let theme = tokens
        .pointer("/color/ramune")
        .expect("foundation.tokens.json must define color.ramune");
    let colors = [
        ("CANVAS", "canvas"),
        ("SURFACE", "surface"),
        ("FOREGROUND", "foreground"),
        ("MUTED_FOREGROUND", "mutedForeground"),
        ("BORDER", "border"),
        ("PRIMARY", "primary"),
        ("ACCENT", "accent"),
        ("FOCUS", "focus"),
        ("SUCCESS_TOKEN", "success"),
        ("WARNING_TOKEN", "warning"),
        ("DANGER_TOKEN", "danger"),
    ];

    let mut out = String::new();
    out.push_str("// Generated from design/foundation.tokens.json (KAFKA2306/design `ramune` theme).\n");
    out.push_str(&format!("#[allow(dead_code)]\npub const DESIGN_SHA: &str = {design_sha:?};\n"));
    for (const_name, key) in colors {
        let [r, g, b] = parse_hex_rgb(
            theme
                .get(key)
                .unwrap_or_else(|| panic!("Missing color.ramune.{key}")),
            key,
        );
        out.push_str(&format!(
            "pub const {const_name}: egui::Color32 = egui::Color32::from_rgb({r}, {g}, {b});\n"
        ));
    }

    let dim = tokens
        .get("dimension")
        .expect("foundation.tokens.json must define dimension");
    let radius = parse_dimension_px(dim.get("radius").expect("dimension.radius"), "dimension.radius");
    let space1 = parse_dimension_px(dim.get("space1").expect("dimension.space1"), "dimension.space1");
    let space2 = parse_dimension_px(dim.get("space2").expect("dimension.space2"), "dimension.space2");
    let space3 = parse_dimension_px(dim.get("space3").expect("dimension.space3"), "dimension.space3");
    let space4 = parse_dimension_px(dim.get("space4").expect("dimension.space4"), "dimension.space4");
    let control_height = parse_dimension_px(
        dim.get("controlHeight").expect("dimension.controlHeight"),
        "dimension.controlHeight",
    );

    let num = tokens
        .get("number")
        .expect("foundation.tokens.json must define number");
    let shadow_opacity = parse_number(
        num.get("shadowOpacity").expect("number.shadowOpacity"),
        "number.shadowOpacity",
    );
    assert_eq!(
        shadow_opacity, 0.0,
        "KAFKA2306/design contract requires shadowOpacity == 0"
    );

    let font_size = tokens
        .pointer("/font/size")
        .expect("foundation.tokens.json must define font.size");
    let font_body = parse_dimension_px(font_size.get("body").expect("font.size.body"), "font.size.body");
    let font_small = parse_dimension_px(font_size.get("small").expect("font.size.small"), "font.size.small");
    let font_title = parse_dimension_px(font_size.get("title").expect("font.size.title"), "font.size.title");

    out.push_str(&format!("pub const RADIUS: u8 = {};\n", radius.round() as u8));
    out.push_str(&format!("pub const SPACE_1: f32 = {space1:.1}_f32;\n"));
    out.push_str(&format!("pub const SPACE_2: f32 = {space2:.1}_f32;\n"));
    out.push_str(&format!("pub const SPACE_3: f32 = {space3:.1}_f32;\n"));
    out.push_str(&format!("pub const SPACE_4: f32 = {space4:.1}_f32;\n"));
    out.push_str(&format!("#[allow(dead_code)]\npub const CONTROL_HEIGHT: f32 = {control_height:.1}_f32;\n"));
    out.push_str(&format!("#[allow(dead_code)]\npub const SHADOW_OPACITY: f32 = {shadow_opacity:.1}_f32;\n"));
    out.push_str(&format!("pub const FONT_SIZE_BODY: f32 = {font_body:.1}_f32;\n"));
    out.push_str(&format!("pub const FONT_SIZE_SMALL: f32 = {font_small:.1}_f32;\n"));
    out.push_str(&format!("pub const FONT_SIZE_TITLE: f32 = {font_title:.1}_f32;\n"));

    let out_dir = env::var("OUT_DIR").expect("OUT_DIR must be set by Cargo");
    fs::write(Path::new(&out_dir).join("design_tokens.rs"), out)
        .expect("Failed to write generated design_tokens.rs");
    fs::write(Path::new(&out_dir).join("embedded_unity_editor.rs"), embedded_editor)
        .expect("Failed to write generated embedded_unity_editor.rs");
}
