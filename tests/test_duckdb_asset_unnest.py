import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

import duckdb  # noqa: E402

# SQL under test (fixed alias: unnest output column is `a`, so `a.path`/`a.guid` bind).
FIXED_QUERY_SOURCES = """
select distinct pkg.source as source
from main.mart_products p, unnest(p.packages) as u(pkg), unnest(pkg.assets) as a(a)
where a.guid = ? and lower(a.path) = lower(?) and pkg.inspection_error is null
order by pkg.source
"""

FIXED_QUERY_PATHS = """
select distinct a.path as path
from main.mart_products p, unnest(coalesce(p.packages, [])) as u(pkg), unnest(coalesce(pkg.assets, [])) as a(a)
where p.product_key = ?
"""

# Pre-fix pattern: `as a(asset)` makes the column `asset`, so `a.path`/`a.guid` do not resolve.
BUGGY_QUERY_SOURCES = """
select distinct pkg.source as source
from main.mart_products p, unnest(p.packages) as u(pkg), unnest(pkg.assets) as a(asset)
where a.guid = ? and lower(a.path) = lower(?) and pkg.inspection_error is null
order by pkg.source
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

    def tearDown(self):
        self.conn.close()

    def test_fixed_alias_resolves_without_bind_error(self):
        # The fixed alias `as a(a)` makes the unnest column `a`, so `a.path`/`a.guid` bind.
        rows = self.conn.execute(FIXED_QUERY_SOURCES, ("guid1", "Assets/OutfitRetargetingSystem/Editor/config.json")).fetchall()
        self.assertEqual(rows, [("b1/pkg.unitypackage",)])
        rows2 = self.conn.execute(FIXED_QUERY_SOURCES, ("guid2", "Assets/Other/config.json")).fetchall()
        self.assertEqual(rows2, [("b2/pkg.unitypackage",)])
        rows3 = self.conn.execute(FIXED_QUERY_PATHS, ("local:b1",)).fetchall()
        self.assertEqual(rows3, [("Assets/OutfitRetargetingSystem/Editor/config.json",)])
        rows4 = self.conn.execute(FIXED_QUERY_PATHS, ("local:b2",)).fetchall()
        self.assertEqual(rows4, [("Assets/Other/config.json",)])

    def test_buggy_alias_raises_bind_error(self):
        # Regression guard: the pre-fix `as a(asset)` pattern must fail to bind
        # (table `a` has no column `path`/`guid`; candidate binding is `asset`).
        with self.assertRaises(duckdb.BinderException):
            self.conn.execute(BUGGY_QUERY_SOURCES, ("guid1", "Assets/OutfitRetargetingSystem/Editor/config.json")).fetchall()
        with self.assertRaises(duckdb.BinderException):
            self.conn.execute(BUGGY_QUERY_PATHS, ("local:b1",)).fetchall()


if __name__ == "__main__":
    unittest.main()
