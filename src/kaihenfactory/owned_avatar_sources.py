"""Source extracts for the owned-avatar x existing-profile model (dbt).

Each function returns plain rows; ``write_ndjson`` publishes them atomically.
Network access goes through injectable fetchers so the parsers stay testable.

Trust boundary: everything fetched here (sheets, BOOTH pages) is untrusted
data. Only parsed fields are kept; nothing is executed. The BOOTH Library
database is copied before reading so the original file is never opened for
writing.
"""

from __future__ import annotations

import csv
import hashlib
import io
import json
import os
import re
import shutil
import sqlite3
import tempfile
import urllib.parse
import urllib.request
from datetime import date
from pathlib import Path
from typing import Callable, Iterable

USER_AGENT = "KaihenFactory-owned-avatar-sources/1 (+public-data-only)"
COMMUNITY_SHEET_ID = "1TD6dmhaX0phnp0ASIxu4zsl_ySf3m6JD81QquI_I5Mw"
COMMUNITY_SHEET_TABS = ("Compatible Avatars", "Unofficial Profiles", "Possible Conversions", "Upcoming Avatars")
BOOTH_HOSTS = ("booth.pm",)
AVATAR_SUB_CATEGORY_ID = 208  # 3Dモデル > 3Dキャラクター (BOOTH category)

_ITEM_ID = re.compile(r"/items/([0-9]+)")


def default_booth_library_db() -> Path | None:
    """Return the BOOTH Library Manager database path if it exists on this machine."""
    appdata = os.environ.get("APPDATA")
    if not appdata:
        return None
    candidate = Path(appdata) / "pm.booth.library-manager" / "data.db"
    return candidate if candidate.is_file() else None


_last_request_at = 0.0
REQUEST_INTERVAL_SECONDS = 1.5
RETRY_DELAYS_SECONDS = (5, 15, 45)


def _fetch_bytes(url: str, *, timeout: int = 15, max_bytes: int = 4_000_000) -> bytes:
    """Fetch one public URL politely: spaced requests, bounded size, retry on 429/503."""
    import time
    import urllib.error

    parts = urllib.parse.urlsplit(url)
    host = (parts.hostname or "").lower()
    allowed = ("docs.google.com", "booth.pm")
    if parts.scheme != "https" or not any(host == h or host.endswith("." + h) for h in allowed):
        raise ValueError(f"Disallowed host for public source: {url}")
    global _last_request_at
    for attempt, delay in enumerate((0,) + RETRY_DELAYS_SECONDS):
        wait = REQUEST_INTERVAL_SECONDS - (time.monotonic() - _last_request_at)
        if wait > 0:
            time.sleep(wait)
        if delay:
            time.sleep(delay)
        request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
        _last_request_at = time.monotonic()
        try:
            with urllib.request.urlopen(request, timeout=timeout) as response:
                data = response.read(max_bytes + 1)
        except urllib.error.HTTPError as exc:
            if exc.code in (429, 503) and attempt < len(RETRY_DELAYS_SECONDS):
                continue
            raise
        if len(data) > max_bytes:
            raise ValueError(f"Public source exceeds {max_bytes} bytes: {url}")
        return data
    raise RuntimeError(f"unreachable retry state for {url}")


def write_ndjson(path: Path, rows: Iterable[dict]) -> str:
    """Write rows as ndjson atomically and return the SHA-256 of the content."""
    path.parent.mkdir(parents=True, exist_ok=True)
    digest = hashlib.sha256()
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=".owned-")
    try:
        with os.fdopen(fd, "wb") as stream:
            for row in rows:
                line = (json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n").encode("utf-8")
                digest.update(line)
                stream.write(line)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(tmp, path)
    finally:
        Path(tmp).unlink(missing_ok=True)
    return digest.hexdigest()


# ---------------------------------------------------------------- BOOTH Library (owned)

def booth_library_rows(data_db: Path) -> list[dict]:
    """Registered BOOTH Library items with category and tags (read-only copy)."""
    if not data_db.is_file():
        raise FileNotFoundError("BOOTH Library Manager data.db not found")
    with tempfile.TemporaryDirectory(prefix="kaihen-booth-lib-") as tmp:
        copy = Path(tmp) / "data.db"
        shutil.copy2(data_db, copy)
        for suffix in ("-wal", "-shm"):
            side = Path(str(data_db) + suffix)
            if side.is_file():
                shutil.copy2(side, Path(str(copy) + suffix))
        conn = sqlite3.connect(f"file:{copy.as_posix()}?mode=ro", uri=True)
        try:
            tags: dict[int, list[str]] = {}
            for item_id, tag in conn.execute("select booth_item_id, tag from effective_booth_item_tags"):
                tags.setdefault(int(item_id), []).append(tag)
            query = """
                select b.id, coalesce(o.name, b.name), b.shop_subdomain, s.name,
                       case when o.category_overridden then o.sub_category else b.sub_category end,
                       sc.name, pc.name, b.published_at, coalesce(o.adult, b.adult)
                from registered_items r
                join booth_items b on b.id = r.booth_item_id
                left join overwritten_booth_items o on o.booth_item_id = b.id
                left join shops s on s.subdomain = b.shop_subdomain
                left join sub_categories sc on sc.id = case when o.category_overridden then o.sub_category else b.sub_category end
                left join parent_categories pc on pc.id = sc.parent_category_id
                where r.booth_item_id is not null
                order by b.id
            """
            rows = []
            for item_id, name, shop_sub, shop_name, sub_id, sub_name, parent_name, published, adult in conn.execute(query):
                rows.append({
                    "booth_item_id": str(item_id),
                    "name": name or "",
                    "shop_subdomain": shop_sub or "",
                    "shop_name": shop_name or "",
                    "sub_category_id": sub_id,
                    "sub_category": sub_name or "",
                    "parent_category": parent_name or "",
                    "published_at": published or "",
                    "adult": bool(adult),
                    "tags": sorted(set(tags.get(int(item_id), []))),
                })
            return rows
        finally:
            conn.close()


# ---------------------------------------------------------------- community sheet (external)

def _sheet_csv_url(tab: str) -> str:
    quoted = urllib.parse.quote(tab)
    return (f"https://docs.google.com/spreadsheets/d/{COMMUNITY_SHEET_ID}/gviz/tq"
            f"?tqx=out:csv&sheet={quoted}")


def parse_community_sheet_csv(text: str, tab: str, retrieved_on: str, source_url: str) -> list[dict]:
    """Parse one gviz CSV tab into normalized rows, keyed by header names."""
    rows = list(csv.reader(io.StringIO(text)))
    header_index = next((i for i, r in enumerate(rows) if len(r) > 2 and r[2].strip() == "Avatar Name"), None)
    if header_index is None:
        raise ValueError(f"Avatar Name header not found in tab {tab!r}")
    header = [cell.strip() for cell in rows[header_index]]

    def pick(row: list[str], *names: str) -> str:
        for name in names:
            if name in header:
                idx = header.index(name)
                if idx < len(row):
                    return row[idx].strip()
        return ""

    out = []
    for offset, row in enumerate(rows[header_index + 1:], start=1):
        name = pick(row, "Avatar Name")
        if not name:
            continue
        out.append({
            "tab": tab,
            "row_no": offset,
            "avatar_name": name,
            "shop_name": pick(row, "Shop Name"),
            "status": pick(row, "Compatibility Status", "Status"),
            "creator_name": pick(row, "Creator Name"),
            "provider_name": pick(row, "Provider Name"),
            "distribution": pick(row, "Distribution Method", "Distribution", "What you Need"),
            "conversion_method": pick(row, "Conversion Method"),
            "profile_url": pick(row, "Profile URL", "Profile Link"),
            "notes": pick(row, "Notes"),
            "source_url": source_url,
            "retrieved_on": retrieved_on,
        })
    return out


def community_sheet_rows(retrieved_on: str | None = None,
                         fetch: Callable[[str], bytes] = _fetch_bytes) -> list[dict]:
    retrieved = retrieved_on or date.today().isoformat()
    rows: list[dict] = []
    for tab in COMMUNITY_SHEET_TABS:
        url = _sheet_csv_url(tab)
        text = fetch(url).decode("utf-8")
        rows.extend(parse_community_sheet_csv(text, tab, retrieved, url))
    return rows


# ---------------------------------------------------------------- BOOTH item demand (public)

def booth_item_json_url(item_id: str) -> str:
    return f"https://booth.pm/ja/items/{item_id}.json"


def booth_item_demand_row(payload: dict, item_id: str, retrieved_on: str) -> dict:
    shop = urllib.parse.urlsplit(str(payload.get("url") or "")).hostname or ""
    shop_subdomain = shop.split(".")[0] if shop.endswith(".booth.pm") else ""
    price_text = str(payload.get("price") or "")
    digits = re.sub(r"[^0-9]", "", price_text)
    return {
        "booth_item_id": str(item_id),
        "name": str(payload.get("name") or ""),
        "shop_subdomain": shop_subdomain,
        "price_jpy": int(digits) if digits else None,
        "published_at": str(payload.get("published_at") or ""),
        "wish_lists_count": int(payload.get("wish_lists_count") or 0),
        "past_purchase_count": int(payload.get("past_purchase_count") or 0),
        "source_url": f"https://booth.pm/ja/items/{item_id}",
        "retrieved_on": retrieved_on,
    }


def booth_item_demand_rows(item_ids: Iterable[str], retrieved_on: str | None = None,
                           fetch: Callable[[str], bytes] = _fetch_bytes) -> list[dict]:
    retrieved = retrieved_on or date.today().isoformat()
    rows = []
    for item_id in sorted({str(i) for i in item_ids if str(i).isdigit()}, key=int):
        payload = json.loads(fetch(booth_item_json_url(item_id)).decode("utf-8"))
        rows.append(booth_item_demand_row(payload, item_id, retrieved))
    return rows


# ---------------------------------------------------------------- BOOTH search (public)

_CARD = re.compile(r'<li class="item-card[^"]*"([^>]*)>')
_ATTR = re.compile(r'data-product-(id|name|brand|category|price)="([^"]*)"')


def parse_booth_search_html(html_text: str) -> list[dict]:
    """Return item cards from a BOOTH search results page (position order)."""
    import html as html_lib

    found = []
    for match in _CARD.finditer(html_text):
        attrs = {k: html_lib.unescape(v) for k, v in _ATTR.findall(match.group(1))}
        if not attrs.get("id"):
            continue
        found.append({
            "booth_item_id": attrs["id"],
            "title_truncated": attrs.get("name", ""),
            "shop_brand": attrs.get("brand", ""),
            "category_id": attrs.get("category", ""),
            "price_jpy_text": attrs.get("price", ""),
        })
    return found


def search_term_for_title(title: str) -> str:
    """Avatar search term from a BOOTH title.

    Rule, shared with dbt (int_owned_avatars): the text inside 「」 or 『』 when present;
    otherwise the title without 【…】 segments and without the " / " suffix, reduced to its
    last whitespace-separated token. Derived from the owner's library at runtime, so no
    avatar list is committed.
    """
    match = re.search(r"[「『]([^」』]+)[」』]", title)
    if match:
        return match.group(1).strip()
    cleaned = re.sub(r"【[^】]*】", " ", title).split(" / ")[0].strip()
    tokens = cleaned.split()
    return tokens[-1] if tokens else title.strip()


def booth_search_rows(terms: Iterable[str], retrieved_on: str | None = None,
                      fetch: Callable[[str], bytes] = _fetch_bytes) -> list[dict]:
    retrieved = retrieved_on or date.today().isoformat()
    rows = []
    for term in terms:
        keyword = f"{term} もちふぃった"
        url = f"https://booth.pm/ja/search/{urllib.parse.quote(keyword)}"
        html_text = fetch(url).decode("utf-8", errors="replace")
        for position, card in enumerate(parse_booth_search_html(html_text), start=1):
            rows.append({
                "search_term": term,
                "query": keyword,
                "position": position,
                **card,
                "source_url": url,
                "retrieved_on": retrieved,
            })
    return rows


# ---------------------------------------------------------------- orchestration

def _status(name: str, ready: bool, error: str, rows: int) -> dict:
    return {"source": name, "ready": ready, "error": error[:300], "row_count": rows}


def _guarded(name: str, build: Callable[[], list[dict]]) -> tuple[list[dict], dict]:
    """Run one source build. A failure yields no rows and a structured cause, never a guess."""
    try:
        rows = build()
    except Exception as exc:  # noqa: BLE001 - recorded as a structured cause, not hidden
        return [], _status(name, False, f"{type(exc).__name__}: {exc}", 0)
    return rows, _status(name, True, "", len(rows))


def refresh_owned_avatar_sources(sources_dir: Path, booth_db: Path | None,
                                 retrieved_on: str | None = None) -> tuple[list[dict], list[str]]:
    """Write the owned-avatar source files; return (per-source status rows, sha256 of each file).

    Each source is independent. A source that cannot be read is written empty and its status
    row says ``ready: false`` with the cause; the dbt model then reports the check as not
    evaluable instead of "no profile". Demand and search need the owned library and are
    skipped (ready false, cause recorded) when the library is not ready.
    """
    retrieved = retrieved_on or date.today().isoformat()
    statuses: list[dict] = []

    def library_build() -> list[dict]:
        if booth_db is None:
            raise FileNotFoundError("BOOTH Library Manager data.db not found")
        return booth_library_rows(booth_db)

    library, status = _guarded("booth_library_items", library_build)
    statuses.append(status)
    hashes = [write_ndjson(sources_dir / "booth_library_items.ndjson", library)]

    avatars = [r for r in library if r["sub_category_id"] == AVATAR_SUB_CATEGORY_ID] if status["ready"] else []
    avatar_ids = [r["booth_item_id"] for r in avatars]
    search_terms = sorted({search_term_for_title(r["name"]) for r in avatars})

    sheet, status = _guarded("mochifitter_community_sheet", lambda: community_sheet_rows(retrieved))
    statuses.append(status)
    hashes.append(write_ndjson(sources_dir / "mochifitter_community_sheet.ndjson", sheet))

    not_ready = "owned library not ready"
    if statuses[0]["ready"]:
        demand, status = _guarded("booth_item_demand", lambda: booth_item_demand_rows(avatar_ids, retrieved))
    else:
        demand, status = [], _status("booth_item_demand", False, not_ready, 0)
    statuses.append(status)
    hashes.append(write_ndjson(sources_dir / "booth_item_demand.ndjson", demand))

    if statuses[0]["ready"]:
        search, status = _guarded("booth_profile_search", lambda: booth_search_rows(search_terms, retrieved))
    else:
        search, status = [], _status("booth_profile_search", False, not_ready, 0)
    statuses.append(status)
    hashes.append(write_ndjson(sources_dir / "booth_profile_search.ndjson", search))

    for row in statuses:
        row["checked_on"] = retrieved
    hashes.append(write_ndjson(sources_dir / "owned_source_status.ndjson", statuses))
    return statuses, hashes
