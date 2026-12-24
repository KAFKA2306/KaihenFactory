import json
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SRC_PKG = ROOT / "src" / "kaihenfactory"
if str(SRC_PKG) not in sys.path:
    sys.path.insert(0, str(SRC_PKG))

import owned_avatar_sources as oas  # noqa: E402


SHEET_CSV = (
    "Some title,,,,\n"
    ",,Avatar Name,Shop Name,Compatibility Status,Distribution Method,Profile URL,Notes\n"
    ",,Alpha,ShopA,Official,BOOTH,https://booth.pm/ja/items/1,\n"
    ",,Beta,ShopB,Unofficial,Drive,https://example.com/beta,memo\n"
)


class SheetParsingTests(unittest.TestCase):
    def test_parses_rows_keyed_by_header_and_keeps_source(self):
        rows = oas.parse_community_sheet_csv(SHEET_CSV, "Compatible Avatars", "2026-12-24", "https://src")
        self.assertEqual([r["avatar_name"] for r in rows], ["Alpha", "Beta"])
        self.assertEqual(rows[0]["status"], "Official")
        self.assertEqual(rows[1]["profile_url"], "https://example.com/beta")
        self.assertEqual(rows[1]["source_url"], "https://src")
        self.assertEqual(rows[1]["retrieved_on"], "2026-12-24")

    def test_missing_header_fails_closed(self):
        with self.assertRaises(ValueError):
            oas.parse_community_sheet_csv("a,b,c\n1,2,3\n", "Compatible Avatars", "2026-12-24", "https://src")


class SearchParsingTests(unittest.TestCase):
    def test_search_term_prefers_bracketed_name(self):
        self.assertEqual(oas.search_term_for_title("オリジナル3Dモデル「フェリス」"), "フェリス")
        self.assertEqual(oas.search_term_for_title("【無料】Julius ユリウス【VRChatアバター】").lower(), "ユリウス")

    def test_search_term_drops_bracketed_prefix_and_slash_suffix(self):
        term = oas.search_term_for_title("幸せのしろい～ぬ / オリジナル3Dモデル")
        self.assertNotIn("/", term)
        self.assertTrue(term)

    def test_parse_search_html_reads_item_cards(self):
        html = (
            '<ul><li class="item-card l-card" data-product-id="123" '
            'data-product-name="テスト【もちふぃった】" data-product-brand="shop" '
            'data-product-category="Tool" data-product-price="500"></li></ul>'
        )
        items = oas.parse_booth_search_html(html)
        self.assertEqual(len(items), 1)
        self.assertEqual(items[0]["booth_item_id"], "123")
        self.assertEqual(items[0]["title_truncated"], "テスト【もちふぃった】")
        self.assertEqual(items[0]["shop_brand"], "shop")


class DemandRowTests(unittest.TestCase):
    def test_demand_row_keeps_wish_count_with_source_and_date(self):
        payload = {
            "name": "アバター", "url": "https://yamirin.booth.pm/items/1",
            "price": "¥ 5,500", "published_at": "2023-07-15", "wish_lists_count": 7172,
        }
        row = oas.booth_item_demand_row(payload, "4930259", "2026-12-24")
        self.assertEqual(row["wish_lists_count"], 7172)
        self.assertEqual(row["price_jpy"], 5500)
        self.assertEqual(row["shop_subdomain"], "yamirin")
        self.assertEqual(row["source_url"], "https://booth.pm/ja/items/4930259")
        self.assertEqual(row["retrieved_on"], "2026-12-24")


class LibraryReaderTests(unittest.TestCase):
    def _make_db(self, path: Path) -> None:
        conn = sqlite3.connect(path)
        conn.executescript("""
            create table booth_items (id integer primary key, name text, shop_subdomain text,
                sub_category integer, published_at text, adult integer);
            create table registered_items (booth_item_id integer);
            create table overwritten_booth_items (booth_item_id integer, name text, sub_category integer,
                category_overridden integer, adult integer);
            create table shops (subdomain text primary key, name text);
            create table sub_categories (id integer primary key, name text, parent_category_id integer);
            create table parent_categories (id integer primary key, name text);
            create view effective_booth_item_tags as select 1 as booth_item_id, 'Tag' as tag where 0;
            insert into parent_categories values (1, '3Dモデル');
            insert into sub_categories values (208, '3Dキャラクター', 1), (50, 'その他', 1);
            insert into shops values ('yamirin', 'Nine Gates');
            insert into booth_items values (10, 'テスト【アバター】', 'yamirin', 208, '2025-01-01', 0),
                                           (11, '衣装', 'yamirin', 50, '2025-01-02', 0);
            insert into registered_items values (10), (11);
        """)
        conn.commit()
        conn.close()

    def test_reads_registered_items_read_only_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp) / "data.db"
            self._make_db(db)
            rows = oas.booth_library_rows(db)
            self.assertEqual([r["booth_item_id"] for r in rows], ["10", "11"])
            avatar = rows[0]
            self.assertEqual(avatar["sub_category_id"], 208)
            self.assertEqual(avatar["shop_name"], "Nine Gates")
            self.assertEqual(avatar["tags"], [])

    def test_missing_library_is_recorded_not_guessed(self):
        with tempfile.TemporaryDirectory() as tmp:
            sources = Path(tmp) / "sources"
            sources.mkdir()
            with mock.patch.object(oas, "community_sheet_rows", return_value=[]):
                statuses, hashes = oas.refresh_owned_avatar_sources(sources, None, "2026-12-24")
            by_name = {s["source"]: s for s in statuses}
            self.assertFalse(by_name["booth_library_items"]["ready"])
            self.assertIn("not found", by_name["booth_library_items"]["error"])
            # Demand and search need the library; they must not be read as zero.
            self.assertFalse(by_name["booth_item_demand"]["ready"])
            self.assertFalse(by_name["booth_profile_search"]["ready"])
            self.assertEqual(len(hashes), 5)
            status_lines = [json.loads(line) for line in (sources / "owned_source_status.ndjson").read_text(encoding="utf-8").splitlines()]
            self.assertEqual({s["source"] for s in status_lines}, set(by_name))
            self.assertTrue(all(s["checked_on"] == "2026-12-24" for s in status_lines))


if __name__ == "__main__":
    unittest.main()
