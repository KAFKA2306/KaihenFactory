use duckdb::Connection;
use serde_json::{json, Value};

pub const DICTIONARY_VERSION: &str = "kaihen-compat-dict/v1";
pub const SOURCE_UNAVAILABLE_CODE: &str = "source_unavailable";
pub const SOURCE_UNAVAILABLE_LABEL_JA: &str = "公開情報を取得できないため停止しています";

/// Explicit fail-closed marker for public source fetch/checksum failures.
/// The read-only dictionary rows stay in the catalog, but Step B must not
/// auto-start any route while this marker is present.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionaryFailClosed {
    pub reason_code: &'static str,
    pub reason_label_ja: &'static str,
    pub errors: Vec<String>,
}

impl DictionaryFailClosed {
    pub fn to_json(&self) -> Value {
        json!({
            "dictionary_version": DICTIONARY_VERSION,
            "reason_code": self.reason_code,
            "reason_label_ja": self.reason_label_ja,
            "errors": self.errors,
            "unknown_behavior": "explicit_stop",
        })
    }
}

pub fn source_fail_closed(
    dictionary_error: Option<&str>,
    compatibility_error: Option<&str>,
    profile_error: Option<&str>,
    free_catalog_error: Option<&str>,
) -> Option<DictionaryFailClosed> {
    let mut errors = Vec::new();
    for (name, value) in [
        ("dictionary_error", dictionary_error),
        ("compatibility_error", compatibility_error),
        ("profile_error", profile_error),
        ("free_catalog_error", free_catalog_error),
    ] {
        if let Some(msg) = value.map(str::trim).filter(|s| !s.is_empty()) {
            errors.push(format!("{name}: {msg}"));
        }
    }
    if errors.is_empty() {
        None
    } else {
        Some(DictionaryFailClosed {
            reason_code: SOURCE_UNAVAILABLE_CODE,
            reason_label_ja: SOURCE_UNAVAILABLE_LABEL_JA,
            errors,
        })
    }
}

const DICTIONARY_COLUMNS: &str = "dict_version, avatar_product_id, item_product_id, avatar_name, item_name, \
    compatibility_tier, match_route, cost_class, profile_id, source_character, \
    target_character, profile_cost_class, booth_url_item, booth_url_profile, \
    is_confirmed, reason_code, reason_label_ja, source_refs, observed_at";

/// Read-only access to the full generated public-metadata dictionary.
#[allow(dead_code)]
pub fn query_rows(conn: &Connection) -> Result<Vec<Value>, String> {
    run_dictionary_query(conn, DICTIONARY_COLUMNS, "")
}

/// Bounded catalog projection containing public dictionary rows for local public
/// avatar product IDs. Unowned public outfit rows are kept so Step B can show all
/// four compatibility tiers while unconfirmed/unknown rows remain fail-closed.
pub fn query_catalog_rows(conn: &Connection) -> Result<Vec<Value>, String> {
    let local_avatars = "select distinct cast(product_id as varchar) as product_id \
        from main.mart_products \
        where starts_with(product_key, 'local:') \
          and selection_role = 'avatar' \
          and regexp_full_match(coalesce(cast(product_id as varchar), ''), '[0-9]+')";
    let filter = format!("where d.avatar_product_id in ({local_avatars})");
    let columns = DICTIONARY_COLUMNS
        .split(", ")
        .map(|c| format!("d.{c}"))
        .collect::<Vec<_>>()
        .join(", ");
    run_dictionary_query(conn, &columns, &filter)
}

fn run_dictionary_query(
    conn: &Connection,
    columns: &str,
    filter: &str,
) -> Result<Vec<Value>, String> {
    let sql = format!(
        "select {columns} from main.mart_compatibility_dictionary d \
         {filter} order by d.avatar_product_id, d.item_product_id"
    );
    let wrapped = format!("SELECT to_json(t)::varchar FROM ({sql}) t");
    let mut stmt = conn
        .prepare(&wrapped)
        .map_err(|e| format!("DuckDB prepare error for compatibility dictionary: {e}"))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| format!("DuckDB query error for compatibility dictionary: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        let raw = row.map_err(|e| format!("DuckDB row error for compatibility dictionary: {e}"))?;
        let parsed: Value = serde_json::from_str(&raw)
            .map_err(|e| format!("DuckDB row JSON parse error for compatibility dictionary: {e}"))?;
        out.push(parsed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_source_errors_fail_closed_with_source_unavailable() {
        assert_eq!(
            source_fail_closed(None, None, None, None),
            None
        );
        let marker = source_fail_closed(
            Some("vrcatalogue checksum mismatch"),
            None,
            Some("mochifitter fetch failed"),
            Some("free catalog offline"),
        )
        .expect("errors must fail closed");
        assert_eq!(marker.reason_code, "source_unavailable");
        assert!(marker.reason_label_ja.contains("停止"));
        assert_eq!(marker.errors.len(), 3);
        let payload = marker.to_json();
        assert_eq!(payload["unknown_behavior"], "explicit_stop");
        assert_eq!(payload["reason_code"], "source_unavailable");
    }

    #[test]
    fn catalog_projection_is_bounded_to_local_public_avatar_ids_and_unowned_items() {
        let conn = Connection::open_in_memory().expect("in-memory DuckDB");
        conn.execute_batch(
            "create table main.mart_products(product_key varchar, product_id varchar, selection_role varchar);
             insert into main.mart_products values
                 ('local:b1', '100001', 'avatar'),
                 ('local:b2', '200001', 'clothing'),
                 ('local:b3', '300001', 'clothing');
             create table main.mart_compatibility_dictionary(
                 dict_version varchar, avatar_product_id varchar, item_product_id varchar,
                 avatar_name varchar, item_name varchar, compatibility_tier varchar,
                 match_route varchar, cost_class varchar, profile_id varchar,
                 source_character varchar, target_character varchar, profile_cost_class varchar,
                 booth_url_item varchar, booth_url_profile varchar, is_confirmed boolean,
                 reason_code varchar, reason_label_ja varchar,
                 source_refs struct(source varchar, revision varchar, sha256 varchar)[],
                 observed_at timestamp
             );
             insert into main.mart_compatibility_dictionary values
                 ('kaihen-compat-dict/v1', '100001', '200001', 'A', 'I', 'ready_free', 'direct',
                  'free', null, null, null, null, 'https://booth.pm/ja/items/200001', null, true,
                  null, null, [], timestamp '2026-10-31 00:00:00'),
                 ('kaihen-compat-dict/v1', '100001', '200002', 'A', 'Unowned', 'ready_paid', 'direct',
                  'paid', null, null, null, null, 'https://booth.pm/ja/items/200002', null, true,
                  null, null, [], timestamp '2026-10-31 00:00:00'),
                 ('kaihen-compat-dict/v1', '300001', '200001', 'NotAvatar', 'I', 'ready_free', 'direct',
                  'free', null, null, null, null, 'https://booth.pm/ja/items/200001', null, true,
                  null, null, [], timestamp '2026-10-31 00:00:00'),
                 ('kaihen-compat-dict/v1', '999001', '999002', 'X', 'Y', 'ready_free', 'direct',
                  'free', null, null, null, null, 'https://booth.pm/ja/items/999002', null, true,
                  null, null, [], timestamp '2026-10-31 00:00:00');",
        )
        .expect("fixture tables");
        let all = query_rows(&conn).expect("full dictionary rows");
        assert_eq!(all.len(), 4);
        let local = query_catalog_rows(&conn).expect("local catalog rows");
        assert_eq!(local.len(), 2);
        assert_eq!(local[0]["dict_version"], "kaihen-compat-dict/v1");
        assert_eq!(local[0]["avatar_product_id"], "100001");
        assert_eq!(local[0]["item_product_id"], "200001");
        assert_eq!(local[0]["is_confirmed"], true);
        assert_eq!(local[1]["avatar_product_id"], "100001");
        assert_eq!(local[1]["item_product_id"], "200002");
        assert_eq!(local[1]["compatibility_tier"], "ready_paid");
    }
}
