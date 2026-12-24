use duckdb::{AccessMode, Config, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Instant;

const COMPILED_PIPELINE_JSON: &str = include_str!("../dbt/compiled/pipeline.json");

#[derive(Debug, Deserialize)]
struct CompiledPipeline {
    schema_version: u32,
    dbt_source_sha256: String,
    data_root_placeholder: String,
    vrcatalogue_root_placeholder: String,
    models: Vec<CompiledModel>,
}

#[derive(Debug, Deserialize)]
struct CompiledModel {
    name: String,
    materialized: String,
    #[allow(dead_code)]
    depends_on: Vec<String>,
    variants: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct PipelineConfig {
    pub data_root: PathBuf,
    pub vrcatalogue_root: PathBuf,
    pub vrcatalogue_ready: bool,
    pub compatibility_ready: bool,
    pub db_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PipelineReport {
    pub db_path: PathBuf,
    pub dbt_source_sha256: String,
    pub models_executed: usize,
    pub elapsed_ms: u128,
    pub tables: BTreeMap<String, usize>,
}

fn load_pipeline() -> Result<CompiledPipeline, String> {
    let parsed: CompiledPipeline = serde_json::from_str(COMPILED_PIPELINE_JSON)
        .map_err(|e| format!("Invalid compiled dbt pipeline JSON: {e}"))?;
    if parsed.schema_version != 1 {
        return Err(format!(
            "Unsupported compiled dbt pipeline schema_version: {}",
            parsed.schema_version
        ));
    }
    Ok(parsed)
}

#[allow(dead_code)]
pub fn dbt_source_sha256() -> Result<String, String> {
    Ok(load_pipeline()?.dbt_source_sha256)
}

fn escape_duckdb_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "''")
}

fn select_variant_sql<'a>(
    model: &'a CompiledModel,
    vrcatalogue_ready: bool,
    compatibility_ready: bool,
) -> Result<&'a str, String> {
    let v_bit = if vrcatalogue_ready { '1' } else { '0' };
    let c_bit = if compatibility_ready { '1' } else { '0' };
    let combo_key = format!("{v_bit}{c_bit}");
    let v_key = format!("v{v_bit}");
    let c_key = format!("c{c_bit}");

    for key in ["*", &combo_key, &v_key, &c_key] {
        if let Some(sql) = model.variants.get(key) {
            return Ok(sql.as_str());
        }
    }
    Err(format!(
        "No compiled SQL variant for model `{}` at flags ({v_bit}, {c_bit})",
        model.name
    ))
}

fn validate_sql_identifier(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(format!("Unsafe SQL identifier: {name}"));
    }
    Ok(())
}

pub fn run_pipeline(cfg: &PipelineConfig) -> Result<PipelineReport, String> {
    let started = Instant::now();
    let pipeline = load_pipeline()?;
    let db_path = cfg
        .db_path
        .clone()
        .unwrap_or_else(|| cfg.data_root.join("kaihen.duckdb"));
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create DuckDB directory {}: {e}", parent.display()))?;
    }

    let conn = Connection::open(&db_path)
        .map_err(|e| format!("Failed to open DuckDB {}: {e}", db_path.display()))?;
    // Match dbt/profiles.yml `threads: 1` to keep peak buffer pool memory bounded.
    conn.execute_batch("SET threads=1;")
        .map_err(|e| format!("Failed to configure DuckDB threads: {e}"))?;

    let mut existing_types: HashMap<String, String> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT table_name, table_type FROM information_schema.tables WHERE table_schema = 'main'",
            )
            .map_err(|e| format!("Failed to inspect DuckDB catalog: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| format!("Failed to query DuckDB catalog: {e}"))?;
        for r in rows {
            let (name, kind) = r.map_err(|e| format!("Catalog row error: {e}"))?;
            existing_types.insert(name, kind);
        }
    }

    let data_root_escaped = escape_duckdb_path(&cfg.data_root);
    let vrcat_root_escaped = escape_duckdb_path(&cfg.vrcatalogue_root);

    let mut tables = BTreeMap::new();
    for model in &pipeline.models {
        validate_sql_identifier(&model.name)?;
        let raw_sql = select_variant_sql(model, cfg.vrcatalogue_ready, cfg.compatibility_ready)?;
        let sql = raw_sql
            .replace(&pipeline.data_root_placeholder, &data_root_escaped)
            .replace(&pipeline.vrcatalogue_root_placeholder, &vrcat_root_escaped);

        let target_type = match model.materialized.as_str() {
            "table" => "BASE TABLE",
            "view" => "VIEW",
            other => {
                return Err(format!(
                    "Unsupported materialization `{other}` for model `{}`",
                    model.name
                ))
            }
        };
        if let Some(prev_type) = existing_types.get(&model.name) {
            if prev_type != target_type {
                let drop_stmt = if prev_type == "VIEW" {
                    format!(r#"DROP VIEW IF EXISTS "main"."{}""#, model.name)
                } else {
                    format!(r#"DROP TABLE IF EXISTS "main"."{}""#, model.name)
                };
                conn.execute_batch(&drop_stmt)
                    .map_err(|e| format!("Failed to drop stale relation `{}`: {e}", model.name))?;
            }
        }

        let ddl = match model.materialized.as_str() {
            "table" => format!(
                "CREATE OR REPLACE TABLE \"main\".\"{}\" AS (\n{}\n);",
                model.name, sql
            ),
            "view" => format!(
                "CREATE OR REPLACE VIEW \"main\".\"{}\" AS (\n{}\n);",
                model.name, sql
            ),
            _ => unreachable!(),
        };
        conn.execute_batch(&ddl)
            .map_err(|e| format!("DuckDB model `{}` failed: {e}", model.name))?;
        existing_types.insert(model.name.clone(), target_type.to_owned());

        let count: i64 = conn
            .query_row(
                &format!(r#"SELECT count(*) FROM "main"."{}""#, model.name),
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("Row count query failed for `{}`: {e}", model.name))?;
        tables.insert(model.name.clone(), count.max(0) as usize);
    }

    conn.execute_batch("CHECKPOINT;")
        .map_err(|e| format!("DuckDB CHECKPOINT failed: {e}"))?;

    Ok(PipelineReport {
        db_path,
        dbt_source_sha256: pipeline.dbt_source_sha256,
        models_executed: pipeline.models.len(),
        elapsed_ms: started.elapsed().as_millis(),
        tables,
    })
}

pub fn open_read_only(db_path: &Path) -> Result<Connection, String> {
    let config = Config::default()
        .access_mode(AccessMode::ReadOnly)
        .map_err(|e| format!("DuckDB read-only config error: {e}"))?;
    Connection::open_with_flags(db_path, config)
        .map_err(|e| format!("Failed to open DuckDB read-only {}: {e}", db_path.display()))
}

#[allow(dead_code)]
pub fn read_overview_from_duckdb(db_path: &Path) -> Result<Vec<(String, String, i64)>, String> {
    let conn = open_read_only(db_path)?;
    let mut stmt = conn
        .prepare("SELECT metric, category, count FROM main.mart_overview ORDER BY metric, category")
        .map_err(|e| format!("Failed to prepare mart_overview query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|e| format!("Failed to query mart_overview: {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("mart_overview row error: {e}"))?);
    }
    Ok(out)
}

#[allow(dead_code)]
pub fn read_vault_files_from_conn(conn: &Connection) -> Result<Vec<(String, String)>, String> {
    let mut stmt = conn
        .prepare("SELECT path, content FROM main.mart_vault_files ORDER BY path")
        .map_err(|e| format!("Failed to prepare mart_vault_files query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| format!("Failed to query mart_vault_files: {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("mart_vault_files row error: {e}"))?);
    }
    Ok(out)
}

#[allow(dead_code)]
pub fn read_vault_files_from_duckdb(db_path: &Path) -> Result<Vec<(String, String)>, String> {
    let conn = open_read_only(db_path)?;
    read_vault_files_from_conn(&conn)
}

pub fn export_table_snapshots_json(db_path: &Path) -> Result<String, String> {
    let conn = open_read_only(db_path)?;
    let mut rel_stmt = conn
        .prepare(
            "SELECT table_name, table_type FROM information_schema.tables WHERE table_schema = 'main' ORDER BY table_name",
        )
        .map_err(|e| format!("Failed to list tables: {e}"))?;
    let rels: Vec<(String, String)> = rel_stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|e| format!("Failed to read table list: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Table list row error: {e}"))?;

    let mut json_buf = String::from("{");
    for (idx, (name, table_type)) in rels.iter().enumerate() {
        validate_sql_identifier(name)?;
        let mut col_stmt = conn
            .prepare(
                "SELECT column_name, data_type FROM information_schema.columns WHERE table_schema = 'main' AND table_name = ? ORDER BY ordinal_position",
            )
            .map_err(|e| format!("Failed to query columns for {name}: {e}"))?;
        let cols: Vec<Value> = col_stmt
            .query_map([name], |row| {
                Ok(serde_json::json!({
                    "name": row.get::<_, String>(0)?,
                    "type": row.get::<_, String>(1)?,
                }))
            })
            .map_err(|e| format!("Column query failed for {name}: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Column row error for {name}: {e}"))?;

        let count: i64 = conn
            .query_row(
                &format!(r#"SELECT count(*) FROM "main"."{name}""#),
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("Count query failed for {name}: {e}"))?;

        let mut row_stmt = conn
            .prepare(&format!(
                r#"SELECT to_json(t)::varchar FROM (SELECT * FROM "main"."{name}" ORDER BY ALL) t"#
            ))
            .map_err(|e| format!("Row snapshot query failed for {name}: {e}"))?;
        let raw_rows: Vec<String> = row_stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Row snapshot map failed for {name}: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Row read error for {name}: {e}"))?;

        if idx > 0 {
            json_buf.push(',');
        }
        let name_json = serde_json::to_string(name).map_err(|e| e.to_string())?;
        let type_json = serde_json::to_string(table_type).map_err(|e| e.to_string())?;
        let cols_json = serde_json::to_string(&cols).map_err(|e| e.to_string())?;
        json_buf.push_str(&format!(
            "{name_json}:{{\"table_type\":{type_json},\"row_count\":{count},\"columns\":{cols_json},\"rows\":[{}]}}",
            raw_rows.join(",")
        ));
    }
    json_buf.push('}');
    Ok(json_buf)
}

#[cfg(test)]
pub fn export_table_snapshots(db_path: &Path) -> Result<Value, String> {
    let raw = export_table_snapshots_json(db_path)?;
    serde_json::from_str(&raw).map_err(|e| format!("Snapshot JSON parse error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn compiled_pipeline_loads_and_executes_on_empty_sources() {
        let pipeline = load_pipeline().expect("compiled pipeline must load");
        assert_eq!(pipeline.models.len(), 30);
        assert!(!pipeline.dbt_source_sha256.is_empty());

        let tmp = tempfile::tempdir().unwrap();
        let sources = tmp.path().join("sources");
        fs::create_dir_all(&sources).unwrap();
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
            "mochifitter_profiles",
            "free_candidates",
            "public_knowledge",
            "booth_library_items",
            "mochifitter_community_sheet",
            "booth_item_demand",
            "booth_profile_search",
        ] {
            fs::write(sources.join(format!("{name}.ndjson")), b"").unwrap();
        }
        fs::write(
            sources.join("owned_source_status.ndjson"),
            b"{\"source\":\"booth_library_items\",\"ready\":false,\"error\":\"test\",\"row_count\":0,\"checked_on\":\"\"}\n",
        )
        .unwrap();

        let cfg = PipelineConfig {
            data_root: tmp.path().to_path_buf(),
            vrcatalogue_root: tmp.path().join("vrcat"),
            vrcatalogue_ready: false,
            compatibility_ready: false,
            db_path: None,
        };
        let report = run_pipeline(&cfg).expect("rust duckdb-rs pipeline should succeed on empty sources");
        assert_eq!(report.models_executed, 30);
        assert!(report.db_path.is_file());
        assert_eq!(report.tables.get("mart_products"), Some(&0));
        assert!(report.tables.get("mart_vault_files").copied().unwrap_or(0) > 0);
        assert!(report.tables.get("mart_overview").copied().unwrap_or(0) > 0);

        let overview = read_overview_from_duckdb(&report.db_path).expect("overview read");
        assert!(!overview.is_empty());
        let vault_files = read_vault_files_from_duckdb(&report.db_path).expect("vault read");
        assert!(vault_files.iter().any(|(p, _)| p == "index.md"));

        let snap = export_table_snapshots(&report.db_path).expect("snapshot export");
        assert_eq!(snap.as_object().map(|m| m.len()), Some(30));

        let db = open_read_only(&report.db_path).expect("read-only dictionary connection");
        let rows = crate::kaihen_runtime::compatibility_dictionary::query_rows(&db)
            .expect("dictionary rows should be readable");
        assert!(rows.is_empty());
        let catalog_rows = crate::kaihen_runtime::compatibility_dictionary::query_catalog_rows(&db)
            .expect("catalog dictionary projection should be readable");
        assert!(catalog_rows.is_empty());
    }
}
