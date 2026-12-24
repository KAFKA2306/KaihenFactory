import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC_PKG = ROOT / "src" / "kaihenfactory"
if str(SRC_PKG) not in sys.path:
    sys.path.insert(0, str(SRC_PKG))

DICTIONARY_REQUIRED_COLUMNS = {
    "dict_version",
    "avatar_product_id",
    "item_product_id",
    "avatar_name",
    "item_name",
    "compatibility_tier",
    "match_route",
    "cost_class",
    "profile_id",
    "source_character",
    "target_character",
    "profile_cost_class",
    "booth_url_item",
    "booth_url_profile",
    "is_confirmed",
    "reason_code",
    "reason_label_ja",
    "source_refs",
    "observed_at",
}

FORBIDDEN_COLUMN_FRAGMENTS = (
    "saved",
    "purchase",
    "owned",
    "installed_locally",
    "product_saved",
    "mochifitter_profiles_owned",
    "used_before",
    "selection_id",
    "product_key",
    "credential",
    "cookie",
    "token",
    "avtr_",
    "usr_",
    "local_path",
    "guid",
    "path",
    "binary",
)


def _product_row(product_key, product_id, name, product_type):
    return {
        "product_key": product_key,
        "booth_folder": product_key,
        "product_id": product_id,
        "name": name,
        "product_type": product_type,
        # Public dictionary must not depend on local ownership/history flags.
        "purchased": product_key.endswith("7"),
        "saved": product_key.endswith("7"),
        "image_uri": None,
        "source": "synthetic-public-metadata",
        "packages": [],
    }


def _profile(profile_id, avatar_product_id, avatar_name, avatar_key, *, free, pricing, price, forward=True, reverse=True):
    return {
        "avatar_product_id": avatar_product_id,
        "avatar_name": avatar_name,
        "avatar_name_key": avatar_key,
        "profile_id": profile_id,
        "profile_version": "1",
        "download_product_id": "77" + profile_id,
        "download_url": f"https://booth.pm/ja/items/77{profile_id}",
        "download_host": "booth.pm",
        "url_kind": "booth",
        "free": free,
        "pricing": pricing,
        "price": price,
        "official": True,
        "forward": forward,
        "reverse": reverse,
        "source": "public-mochifitter",
    }


def build_dictionary_fixture(root: Path):
    db_dir = root / "db"
    sources = db_dir / "sources"
    public = db_dir / "public"
    sources.mkdir(parents=True)
    # Owned-avatar sources written by sync; empty and not ready so the dbt project resolves them.
    owned = ("booth_library_items", "mochifitter_community_sheet", "booth_item_demand", "booth_profile_search")
    for name in owned:
        (sources / f"{name}.ndjson").write_text("", encoding="utf-8")
    (sources / "owned_source_status.ndjson").write_text("\n".join(
        json.dumps({"source": name, "ready": False, "error": "test fixture", "row_count": 0,
                    "checked_on": "2026-01-01"}, sort_keys=True) for name in owned) + "\n", encoding="utf-8")
    public.mkdir(parents=True)

    products = [
        _product_row("local:b100001", "100001", "INABA", "3Dキャラクター"),
        _product_row("local:b100002", "100002", "TargetFree", "3Dキャラクター"),
        _product_row("local:b100003", "100003", "TargetPaid", "3Dキャラクター"),
        _product_row("local:b100004", "100004", "TargetUnknown", "3Dキャラクター"),
        _product_row("local:b100005", "100005", "NoProfile", "3Dキャラクター"),
        _product_row("local:b100006", "100006", "PublicNoSupport", "3Dキャラクター"),
        _product_row("local:b100007", "100007", "LocalUnknown", "3Dキャラクター"),
        _product_row("local:b200001", "200001", "Outfit One", "3D衣装"),
        _product_row("local:b200002", "200002", "Outfit Paid", "3D衣装"),
        _product_row("local:b200003", "200003", "Outfit Unknown", "3D衣装"),
        _product_row("local:b200098", "200098", "Local Unknown Outfit", "3D衣装"),
        _product_row("local:b200099", "200099", "Public Unsupported Outfit", "3D衣装"),
    ]
    (sources / "products.ndjson").write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in products) + "\n",
        encoding="utf-8",
    )
    for empty_name in (
        "assets",
        "requests",
        "results",
        "events",
        "prefab_inspections",
        "local_mochifitter_configs",
        "mod_base_overrides",
        "combination_rules",
        "public_knowledge",
    ):
        (sources / f"{empty_name}.ndjson").write_text("", encoding="utf-8")

    free_candidates = [
        {
            "product_id": "200001", "title": "Outfit One", "category": "OUTFIT",
            "selection_role": "clothing", "price": 0, "like_count": 10,
            "compatible_avatars": ["INABA"], "tags": [], "quest_compatible": False,
            "author": "PublicAuthor", "thumbnail_url": "",
            "booth_url": "https://booth.pm/ja/items/200001",
        },
        {
            # This synthetic public row tests confirmed paid classification.
            "product_id": "200002", "title": "Outfit Paid", "category": "OUTFIT",
            "selection_role": "clothing", "price": 1500, "like_count": 5,
            "compatible_avatars": ["INABA"], "tags": [], "quest_compatible": False,
            "author": "PublicAuthor", "thumbnail_url": "",
            "booth_url": "https://booth.pm/ja/items/200002",
        },
    ]
    (sources / "free_candidates.ndjson").write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in free_candidates) + "\n",
        encoding="utf-8",
    )

    profiles = [
        _profile("501", "100001", "INABA", "inaba", free=True, pricing="無料", price="0"),
        _profile("502", "100002", "TargetFree", "targetfree", free=True, pricing="無料", price="0"),
        _profile("503", "100003", "TargetPaid", "targetpaid", free=False, pricing="有料", price="1500"),
        _profile("504", "100004", "TargetUnknown", "targetunknown", free=False, pricing="", price=""),
    ]
    (sources / "mochifitter_profiles.ndjson").write_text(
        "\n".join(json.dumps(row, ensure_ascii=False) for row in profiles) + "\n",
        encoding="utf-8",
    )

    import duckdb

    with duckdb.connect(":memory:") as pq:
        pq.execute(
            "COPY (SELECT 1::INT AS avatar_id, '100001'::VARCHAR AS booth_item_id, 'inaba'::VARCHAR AS slug, "
            "'INABA'::VARCHAR AS name_en, 'イナバ'::VARCHAR AS name_ja "
            "UNION ALL SELECT 2, '100002', 'targetfree', 'TargetFree', 'TargetFree' "
            "UNION ALL SELECT 3, '100003', 'targetpaid', 'TargetPaid', 'TargetPaid' "
            "UNION ALL SELECT 4, '100006', 'publicnosupport', 'PublicNoSupport', 'PublicNoSupport') "
            "TO ?",
            [str(public / "avatars.parquet")],
        )
        pq.execute(
            "COPY (SELECT 1::INT AS category_id, 'clothing'::VARCHAR AS slug) TO ?",
            [str(public / "categories.parquet")],
        )
        pq.execute(
            "COPY (SELECT * FROM (VALUES ('200001'), ('200002'), ('200003'), ('200099')) "
            "t(item_id) CROSS JOIN (SELECT 1 AS category_id, true AS is_primary)) TO ?",
            [str(public / "item_categories.parquet")],
        )
        pq.execute(
            "COPY (SELECT * FROM (VALUES ('200001', 1, true), ('200002', 1, true), ('200003', 1, true)) "
            "t(item_id, avatar_id, verified)) TO ?",
            [str(public / "item_avatar_compatibility.parquet")],
        )
    return db_dir, sources, public


def run_dbt(db_dir: Path, public: Path, *, vrcatalog_ready: str, compat_ready: str):
    try:
        from dbt.cli.main import dbtRunner
        from dbt.adapters.factory import reset_adapters
    except ImportError:
        raise unittest.SkipTest("duckdb/dbt-duckdb not installed in current test python")
    old_env = os.environ.copy()
    try:
        os.environ.update({
            "KAIHEN_DATA_ROOT": db_dir.as_posix(),
            "KAIHEN_VRCATALOGUE_ROOT": public.as_posix(),
            "KAIHEN_VRCATALOGUE_READY": vrcatalog_ready,
            "KAIHEN_COMPATIBILITY_READY": compat_ready,
            "DBT_SEND_ANONYMOUS_USAGE_STATS": "false",
            "DBT_USE_COLORS": "false",
            "DBT_TARGET_PATH": str(db_dir / "target"),
            "DBT_LOG_PATH": str(db_dir / "logs"),
        })
        res = dbtRunner().invoke([
            "run", "--project-dir", str(ROOT / "dbt"), "--profiles-dir", str(ROOT / "dbt"),
        ])
        reset_adapters()
    finally:
        os.environ.clear()
        os.environ.update(old_env)
    if not res.success:
        raise AssertionError(f"dbt run failed: {res.exception}")


class CompatibilityDictionaryTests(unittest.TestCase):
    def test_public_metadata_dictionary_tiers_reasons_and_fail_closed_rules(self):
        import duckdb

        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            db_dir, sources, public = build_dictionary_fixture(root)
            run_dbt(db_dir, public, vrcatalog_ready="1", compat_ready="1")

            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                columns = [row[0] for row in con.execute(
                    "select column_name from information_schema.columns "
                    "where table_schema = 'main' and table_name = 'mart_compatibility_dictionary' "
                    "order by ordinal_position"
                ).fetchall()]
                self.assertEqual(set(columns), DICTIONARY_REQUIRED_COLUMNS)
                for column in columns:
                    low = column.lower()
                    for forbidden in FORBIDDEN_COLUMN_FRAGMENTS:
                        self.assertNotIn(forbidden, low, f"forbidden column {column}")

                cur = con.execute("select * from main.mart_compatibility_dictionary")
                names = [c[0] for c in cur.description]
                rows = [dict(zip(names, r)) for r in cur.fetchall()]
                by_pair = {(r["avatar_product_id"], r["item_product_id"]): r for r in rows}
                self.assertEqual(len(rows), len(by_pair), "dictionary key (avatar,item) must be unique")

                allowed_tiers = {"ready_free", "ready_paid", "adapt_free", "adapt_paid", "unsupported_with_reason"}
                allowed_routes = {"direct", "mochifitter", "unsupported", "unverified"}
                allowed_costs = {"free", "paid", "unknown"}
                allowed_reasons = {
                    "not_supported", "unknown_price", "unknown_compatibility",
                    "profile_unresolved", "source_unavailable",
                }
                for row in rows:
                    self.assertEqual(row["dict_version"], "kaihen-compat-dict/v1")
                    self.assertIn(row["compatibility_tier"], allowed_tiers)
                    self.assertIn(row["match_route"], allowed_routes)
                    self.assertIn(row["cost_class"], allowed_costs)
                    self.assertIn(row["profile_cost_class"], allowed_costs | {None})
                    self.assertIn(row["reason_code"], allowed_reasons | {None})
                    self.assertIsNotNone(row["source_refs"])
                    self.assertIsNotNone(row["observed_at"])
                    serialized = json.dumps(row, ensure_ascii=False, default=str)
                    self.assertNotIn("avtr_", serialized)
                    self.assertNotIn("usr_", serialized)
                    self.assertNotIn("local:b", serialized)
                    self.assertNotIn("selection_id", serialized)
                    if row["compatibility_tier"] in {"ready_free", "ready_paid", "adapt_free", "adapt_paid"}:
                        self.assertIs(row["is_confirmed"], True)
                        self.assertIsNone(row["reason_code"])
                        self.assertIsNone(row["reason_label_ja"])
                    else:
                        self.assertIs(row["is_confirmed"], False)
                        self.assertIsNotNone(row["reason_code"])
                        self.assertTrue(row["reason_label_ja"])

                # Direct free/paid and unknown price.
                ready_free = by_pair[("100001", "200001")]
                self.assertEqual(ready_free["compatibility_tier"], "ready_free")
                self.assertEqual(ready_free["match_route"], "direct")
                self.assertEqual(ready_free["cost_class"], "free")
                self.assertEqual(ready_free["item_name"], "Outfit One")
                self.assertEqual(ready_free["booth_url_item"], "https://booth.pm/ja/items/200001")

                ready_paid = by_pair[("100001", "200002")]
                self.assertEqual(ready_paid["compatibility_tier"], "ready_paid")
                self.assertEqual(ready_paid["cost_class"], "paid")

                unknown_price_direct = by_pair[("100001", "200003")]
                self.assertEqual(unknown_price_direct["compatibility_tier"], "unsupported_with_reason")
                self.assertEqual(unknown_price_direct["reason_code"], "unknown_price")
                self.assertEqual(unknown_price_direct["cost_class"], "unknown")
                self.assertIs(unknown_price_direct["is_confirmed"], False)

                # MochiFitter free/paid/unknown profile and unresolved/unsupported fallbacks.
                adapt_free = by_pair[("100002", "200001")]
                self.assertEqual(adapt_free["compatibility_tier"], "adapt_free")
                self.assertEqual(adapt_free["match_route"], "mochifitter")
                self.assertEqual(adapt_free["profile_id"], "501->502")
                self.assertEqual(adapt_free["source_character"], "inaba")
                self.assertEqual(adapt_free["target_character"], "targetfree")
                self.assertEqual(adapt_free["profile_cost_class"], "free")
                self.assertEqual(adapt_free["booth_url_profile"], "https://booth.pm/ja/items/77502")

                adapt_paid = by_pair[("100003", "200001")]
                self.assertEqual(adapt_paid["compatibility_tier"], "adapt_paid")
                self.assertEqual(adapt_paid["profile_id"], "501->503")
                self.assertEqual(adapt_paid["profile_cost_class"], "paid")

                adapt_unknown = by_pair[("100004", "200001")]
                self.assertEqual(adapt_unknown["compatibility_tier"], "unsupported_with_reason")
                self.assertEqual(adapt_unknown["match_route"], "mochifitter")
                self.assertEqual(adapt_unknown["profile_cost_class"], "unknown")
                self.assertEqual(adapt_unknown["reason_code"], "unknown_price")
                self.assertIs(adapt_unknown["is_confirmed"], False)

                unresolved = by_pair[("100005", "200001")]
                self.assertEqual(unresolved["compatibility_tier"], "unsupported_with_reason")
                self.assertEqual(unresolved["reason_code"], "profile_unresolved")

                unsupported = by_pair[("100006", "200099")]
                self.assertEqual(unsupported["compatibility_tier"], "unsupported_with_reason")
                self.assertEqual(unsupported["reason_code"], "not_supported")
                self.assertEqual(unsupported["match_route"], "unsupported")

                unknown_compat = by_pair[("100007", "200098")]
                self.assertEqual(unknown_compat["compatibility_tier"], "unsupported_with_reason")
                self.assertEqual(unknown_compat["reason_code"], "unknown_compatibility")

                # Unknown/missing prices never become ready_free, and unconfirmed rows never auto-run.
                self.assertEqual(con.execute(
                    "select count(*) from main.mart_compatibility_dictionary "
                    "where cost_class <> 'free' and compatibility_tier = 'ready_free'"
                ).fetchone()[0], 0)
                self.assertEqual(con.execute(
                    "select count(*) from main.mart_compatibility_dictionary "
                    "where coalesce(profile_cost_class, 'unknown') <> 'free' and compatibility_tier = 'adapt_free'"
                ).fetchone()[0], 0)
                self.assertEqual(con.execute(
                    "select count(*) from main.mart_compatibility_dictionary "
                    "where is_confirmed is not true and compatibility_tier in "
                    "('ready_free', 'ready_paid', 'adapt_free', 'adapt_paid')"
                ).fetchone()[0], 0)

            # Fetch/source unavailable: compatibility source variant disabled yields explicit stops,
            # never ready/adapt and never free.
            unavailable_dir = root / "unavailable"
            unavailable_dir.mkdir()
            (unavailable_dir / "sources").mkdir()
            for path in sources.iterdir():
                (unavailable_dir / "sources" / path.name).write_bytes(path.read_bytes())
            run_dbt(unavailable_dir, public, vrcatalog_ready="0", compat_ready="0")
            with duckdb.connect(str(unavailable_dir / "kaihen.duckdb")) as con:
                rows = con.execute(
                    "select avatar_product_id, item_product_id, compatibility_tier, match_route, "
                    "reason_code, is_confirmed from main.mart_compatibility_dictionary"
                ).fetchall()
                self.assertTrue(rows)
                self.assertTrue(all(r[2] == "unsupported_with_reason" for r in rows))
                self.assertTrue(all(r[3] == "unverified" for r in rows))
                self.assertTrue(all(r[4] == "source_unavailable" for r in rows))
                self.assertTrue(all(r[5] is False for r in rows))

    def test_dictionary_source_refs_are_pinned_public_revisions(self):
        import duckdb

        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            db_dir, _sources, public = build_dictionary_fixture(root)
            run_dbt(db_dir, public, vrcatalog_ready="1", compat_ready="1")
            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                refs = con.execute(
                    "select distinct source_refs from main.mart_compatibility_dictionary"
                ).fetchall()
            self.assertTrue(refs)
            text = json.dumps(refs, ensure_ascii=False)
            self.assertIn("vrcatalogue_open_data", text)
            self.assertIn("11b210d032985195b43ada47d728df3c3d97a21c", text)
            self.assertIn("mochifitter_list", text)
            self.assertIn("18a1a389398b122855059f692bd910cf55e652df", text)
            self.assertIn("fff8b8855cae8f5d61891f3262f092db91af13b84f1e07c3b8b0f09ed8da041f", text)


if __name__ == "__main__":
    unittest.main()
