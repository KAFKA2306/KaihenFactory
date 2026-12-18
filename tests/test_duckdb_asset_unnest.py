import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "src" / "kaihenfactory"))

import duckdb  # noqa: E402
import kaihen  # noqa: E402

# Reproduce both observed failures: an undeclared table alias and treating the
# unnest output STRUCT column as the table alias.
BUGGY_QUERY_SOURCES = """
select distinct pkg.source as source
from main.mart_products p, unnest(p.packages) as u(pkg), unnest(pkg.assets) as a(a)
where asset.guid = ? and pkg.inspection_error is null
"""

BUGGY_QUERY_PATHS = """
select distinct a.path as path
from main.mart_products p, unnest(coalesce(p.packages, [])) as u(pkg), unnest(coalesce(pkg.assets, [])) as a(asset)
where p.product_key = ?
"""

SCHEMA = """
create table main.mart_products (
    product_key varchar,
    product_id varchar,
    saved boolean,
    packages struct(source varchar, sha256 varchar, inspection_error varchar, assets struct(guid varchar, path varchar)[])[]
)
"""

DATA = """
insert into main.mart_products values
('local:b1', 'b1', true, [
    {'source': 'b1/pkg.unitypackage', 'sha256': '111', 'inspection_error': null,
     'assets': [{'guid': 'guid1', 'path': 'Assets/OutfitRetargetingSystem/Editor/config.json'}]}
]),
('local:b2', 'b2', true, [
    {'source': 'b2/pkg.unitypackage', 'sha256': '222', 'inspection_error': null,
     'assets': [{'guid': 'guid2', 'path': 'Assets/Other/config.json'}]}
])
"""


class DuckDBAssetUnnestTests(unittest.TestCase):
    def setUp(self):
        self.conn = duckdb.connect(":memory:")
        self.conn.execute(SCHEMA)
        self.conn.execute(DATA)
        self.conn.execute("""
            create table main.mart_assets (
                asset_guid varchar,
                provenance_summary varchar
            )
        """)

    def tearDown(self):
        self.conn.close()

    def test_production_queries_resolve_nested_guid_and_product_paths(self):
        self.assertEqual(
            kaihen._db_lookup_dependencies(self.conn, "guid1"),
            [("b1/pkg.unitypackage", "111")],
        )
        self.assertEqual(
            kaihen._db_lookup_existing_provenance(
                self.conn,
                "guid1",
                "Assets/OutfitRetargetingSystem/Editor/config.json",
            ),
            "b1/pkg.unitypackage",
        )
        self.assertEqual(
            kaihen._db_lookup_product_asset_paths(self.conn, "local:b1"),
            ["Assets/OutfitRetargetingSystem/Editor/config.json"],
        )
        self.assertEqual(
            kaihen._db_lookup_product_asset_paths(self.conn, "local:b2"),
            ["Assets/Other/config.json"],
        )

    def test_buggy_alias_raises_bind_error(self):
        with self.assertRaises(duckdb.BinderException):
            self.conn.execute(BUGGY_QUERY_SOURCES, ("guid1",)).fetchall()
        with self.assertRaises(duckdb.BinderException):
            self.conn.execute(BUGGY_QUERY_PATHS, ("local:b1",)).fetchall()


if __name__ == "__main__":
    unittest.main()
