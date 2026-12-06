"""Local catalog, selection execution and Vault publication. Upload starts in CAU."""
import errno
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import uuid
from contextlib import closing, contextmanager
from pathlib import Path

from unitypackage import (
    ImportDependencyError,
    MissingDependencies,
    fail_walk,
    hash_file,
    import_mochifitter_packages,
    import_prefabs,
    installed,
    is_mochifitter_package,
    list_prefabs,
    no_links,
    safe,
    scan_unity_assets,
    stage_prefab_inspection_closures,
)

ROOT = Path(__file__).resolve().parents[2]
KEYS = ("BOOTH_ROOT", "UNITY_PROJECT_ROOT")


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def write_atomic(path, data):
    """Publish bytes or chunks; return the streamed content's SHA-256."""
    checksum = None
    if isinstance(data, bytes):
        if (path.is_file() and path.stat().st_size == len(data)
            and hash_file(path) == hashlib.sha256(data).digest()):
            return
        chunks = (data,)
    else:
        chunks = data
        checksum = hashlib.sha256()
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(dir=path.parent, prefix=".kaihen-")
    try:
        with os.fdopen(fd, "wb") as stream:
            for chunk in chunks:
                stream.write(chunk)
                if checksum is not None:
                    checksum.update(chunk)
            stream.flush()
            if checksum is not None:
                content_hash = checksum.digest()
                if (path.is_file() and path.stat().st_size == stream.tell()
                    and hash_file(path) == content_hash):
                    return content_hash.hex()
            os.fsync(stream.fileno())
        os.replace(name, path)
        return content_hash.hex() if checksum is not None else None
    finally:
        Path(name).unlink(missing_ok=True)


def ndjson(path, rows):
    return write_atomic(path, ((json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n").encode()
                               for row in rows))


TEMPLATE_URL = "https://github.com/vrchat-community/template-avatar.git"
TEMPLATE_REV = "c3a3010067148a2cbfe045688330e988c1f18c25"


def initialize_unity(unity):
    import tarfile
    if unity.exists() and (not unity.is_dir() or any(unity.iterdir())):
        raise ValueError("Workspace project is not empty; preserve its contents")
    unity.parent.mkdir(parents=True, exist_ok=True)
    print("Creating Unity project from official Avatar template...", flush=True)
    with tempfile.TemporaryDirectory(prefix=".kaihen-init-", dir=unity.parent) as tmp:
        work = Path(tmp)
        repository = work / "template"
        project = work / "project"
        project.mkdir()
        subprocess.run(["git", "init", "--quiet", str(repository)], check=True)
        subprocess.run(["git", "-C", str(repository), "fetch", "--depth", "1",
                        TEMPLATE_URL, TEMPLATE_REV], check=True)
        archive = work / "template.tar"
        with archive.open("wb") as stream:
            subprocess.run(["git", "-C", str(repository), "archive", "FETCH_HEAD",
                            "Assets", "Packages", "ProjectSettings"], stdout=stream, check=True)
        with tarfile.open(archive) as source:
            source.extractall(project, filter="data")
        save(project / ".kaihenfactory/project.json", {"template": TEMPLATE_REV})
        if unity.exists():
            unity.rmdir()  # Only an empty directory can be removed.
        project.rename(unity)
    print("Created Unity workspace", flush=True)


def paths(create=False):
    config = read_json(ROOT / "config.json")
    values = []
    for key in KEYS:
        raw = config.get("paths", {}).get(key)
        if not isinstance(raw, str) or not Path(raw).is_absolute():
            raise ValueError(f"{key}: 絶対パスの保存先を指定してください。現在値: {raw!r}")
        path = Path(raw).resolve(strict=True)
        if not path.is_dir():
            raise ValueError(f"{key}: not a directory")
        values.append(path)
    for i, left in enumerate([ROOT, *values]):
        for right in [ROOT, *values][i + 1:]:
            if left == right or left in right.parents or right in left.parents:
                raise ValueError(f"保存先が重複しています。ソース・BOOTH・作業先は分離してください: {left} / {right}")
    workspace = config.get("workspace")
    if not isinstance(workspace, str) or not re.fullmatch(r"[A-Za-z0-9_-]+/[A-Za-z0-9_-]+", workspace):
        raise ValueError("workspace must be group/project (letters, numbers, _ or -)")
    booth, unity_parent = values
    if (unity_parent / "ProjectSettings/ProjectVersion.txt").is_file():
        raise ValueError(f"Unityプロジェクト自体ではなく親フォルダを指定してください: {unity_parent}")
    unity = safe(unity_parent, workspace)
    db_dir = safe(unity_parent, unity.with_name(unity.name + "-db"))
    target = safe(unity_parent, unity.with_name(unity.name + "-vault"))
    if create and (not unity.exists() or (unity.is_dir() and not any(unity.iterdir()))):
        initialize_unity(unity)
    if not (unity / "Assets").is_dir() or not (unity / "ProjectSettings/ProjectVersion.txt").is_file():
        raise ValueError("Workspace has no Unity project; use Refresh catalog with an empty workspace")
    if not (unity / "Packages/vpm-manifest.json").is_file():
        raise ValueError("Workspace has no VRChat VPM manifest")
    return booth, unity, db_dir, target


class WriterBusy(Exception):
    pass


@contextmanager
def writer_lock(path):
    with path.open("a+b") as stream:
        if os.name == "nt":
            import msvcrt
            if path.stat().st_size == 0:
                stream.write(b"\0")
                stream.flush()
            stream.seek(0)
            try:
                msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
            except OSError as exc:
                if exc.errno in (errno.EACCES, errno.EAGAIN, errno.EDEADLK):
                    raise WriterBusy from exc
                raise
        else:
            import fcntl
            try:
                fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError as exc:
                raise WriterBusy from exc
        try:
            yield
        finally:
            if os.name == "nt":
                stream.seek(0)
                msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                fcntl.flock(stream, fcntl.LOCK_UN)


def request_hash(row):
    return hashlib.sha256(json.dumps(row, ensure_ascii=False, sort_keys=True,
        separators=(",", ":")).encode()).hexdigest()


def booth_metadata():
    """Read only Library Manager's known registered-product metadata."""
    import sqlite3
    from contextlib import closing
    config = read_json(ROOT / "config.json")
    explicit = config.get("booth_library_db")
    appdata = os.environ.get("APPDATA")
    if explicit is not None:
        if not isinstance(explicit, str) or not Path(explicit).is_absolute():
            raise ValueError("booth_library_db must be an absolute data.db path")
        path = Path(explicit)
        if not path.is_file():
            raise ValueError("Configured BOOTH Library Manager data.db is missing")
    elif appdata and Path(appdata).is_absolute():
        path = Path(appdata) / "pm.booth.library-manager" / "data.db"
        if not path.is_file():
            return {}
    else:
        return {}
    if not no_links(path):
        raise ValueError("Linked BOOTH Library Manager database")
    # Known schema from BLM_importer. Registration is not purchase evidence.
    try:
        with closing(sqlite3.connect(path.resolve(strict=True).as_uri() + "?mode=ro", uri=True)) as db:
            db.execute("PRAGMA query_only = ON")
            rows = db.execute("""
                select r.id, b.id, b.name, c.name, b.thumbnail_url
                from registered_items r
                join booth_items b on b.id = r.booth_item_id
                left join sub_categories c on c.id = b.sub_category
            """).fetchall()
    except sqlite3.Error as exc:
        raise ValueError("Cannot read BOOTH Library Manager metadata; check database location or schema: " + str(exc)) from exc
    result = {}
    for folder, product_id, name, category, thumbnail in rows:
        if not isinstance(folder, str) or not re.fullmatch(r"b[0-9]+", folder):
            continue
        product_id = str(product_id)
        if not re.fullmatch(r"[0-9]+", product_id):
            continue
        # Same source as BOOTH Item Manager: the public product's first image.
        # Do not rewrite extensions, fetch authenticated pages, or expose local paths.
        cover = thumbnail if isinstance(thumbnail, str) and re.fullmatch(
            r"https://booth\.pximg\.net/[A-Za-z0-9_/-]+/i/" + product_id
            + r"/[A-Za-z0-9_.-]+\.(?:jpg|jpeg|png|webp|gif)", thumbnail
        ) else None
        record = {"product_id": product_id, "name": name if isinstance(name, str) and name.strip() else folder,
                  "product_type": category if isinstance(category, str) else None,
                  "image_uri": cover}
        if folder in result and result[folder] != record:
            raise ValueError("Conflicting BOOTH Library Manager registration")
        result[folder] = record
    return result


def product_rows(booth, sources):
    import tarfile
    metadata = booth_metadata()
    previous = safe(sources, "products.ndjson")
    old, by_hash = {}, {}
    if previous.exists():
        with previous.open(encoding="utf-8") as stream:
            for line in stream:
                row = json.loads(line)
                for package in row.get("packages") or []:
                    old[(row["product_key"], package["package_path"])] = (
                        package.get("identity"), package.get("sha256"))
                    digest = package.get("sha256")
                    prefabs = package.get("prefabs")
                    if (isinstance(digest, str) and re.fullmatch(r"[0-9a-f]{64}", digest)
                            and isinstance(prefabs, list) and isinstance(package.get("assets"), list) and not package.get("inspection_error")
                            and all(isinstance(p.get("guid"), str) and re.fullmatch(r"[0-9a-f]{32}", p["guid"])
                                    and "preview_png" in p and "role_hint" in p
                                    and "has_mesh_hint" in p and "has_ma_or_vf_hint" in p
                                    and (not p["preview_png"] or safe(sources, f"previews/{digest}/{p['guid']}.png").is_file())
                                    for p in prefabs)):
                        by_hash[digest] = (prefabs, package["assets"])
    for folder in sorted(booth.iterdir()):
        if not re.fullmatch(r"b[0-9]+", folder.name) or not no_links(folder) or not folder.is_dir():
            continue
        archives, saved = [], False
        for directory, dirs, names in os.walk(folder, onerror=fail_walk):
            root = Path(directory)
            dirs[:] = sorted(d for d in dirs if no_links(root / d))
            for name in sorted(names):
                package = name.lower().endswith(".unitypackage")
                if saved and not package:
                    continue
                path = root / name
                if no_links(path) and path.is_file():
                    saved = True
                    if package:
                        archives.append(path)
        key = f"local:{folder.name}"
        packages = []
        product = {
            "packages": packages,
            "product_key": key, "booth_folder": folder.name,
            "product_id": None, "name": folder.name, "product_type": None,
            "image_uri": None,
            **metadata.get(folder.name, {}),
            "purchased": None, "saved": saved,
            "source": "BLM:registered_items/booth_items/sub_categories" if folder.name in metadata else folder.name,
        }
        for file in archives:
            relative = file.relative_to(folder).as_posix()
            stat = file.stat()
            old_identity, old_digest = old.get((key, relative), (None, None))
            identity = [stat.st_size, stat.st_mtime_ns, stat.st_ino]
            digest = old_digest if old_identity == identity else None
            if not digest:
                print(f"KAIHEN_PROGRESS: 新規・変更パッケージの解析: {file.name}", flush=True)
                digest = hash_file(file).hex()
                after = file.stat()
                if [after.st_size, after.st_mtime_ns, after.st_ino] != identity:
                    raise RuntimeError("A package changed during extraction; retry")
            if digest in by_hash:
                (prefabs, assets), error = by_hash[digest], None
            else:
                try:
                    assets = []
                    prefabs, error = list_prefabs(file, safe(sources, "previews/" + digest), assets), None
                    by_hash[digest] = (prefabs, assets)
                except (tarfile.TarError, OSError, ValueError, UnicodeError) as exc:
                    prefabs, assets, error = [], [], str(exc)
            after = file.stat()
            if [after.st_size, after.st_mtime_ns, after.st_ino] != identity:
                raise RuntimeError("A package changed during inspection; retry")
            packages.append({
                "prefabs": prefabs, "assets": assets, "inspection_error": error,
                "package_path": relative, "sha256": digest,
                "source": file.relative_to(booth).as_posix(), "identity": identity,
            })
        yield product


def history_rows(directory, *, request_source=False):
    if not directory.exists():
        return
    if not no_links(directory) or not directory.is_dir():
        raise ValueError("Unsafe history directory")
    for path in sorted(directory.glob("*.json")):
        if not no_links(path) or not path.is_file():
            raise ValueError("Unsafe history file")
        row = read_json(path)
        if request_source:
            row = {**row, "request_hash": request_hash(row), "saved_at_ns": path.stat().st_mtime_ns}
        yield row


def output_paths(id_):
    return (f"Assets/KaihenFactory/Prefabs/{id_}.prefab",
            f"Assets/Uploader/KaihenFactory/{id_}.asset")


def current_cau_present(unity, row):
    _, expected = output_paths(identity(row))
    if row.get("upload_setting_id") != expected:
        return False
    setting = safe(unity, expected)
    meta = safe(unity, expected + ".meta")
    return setting.is_file() and meta.is_file()


def current_results(unity, directory):
    for row in history_rows(directory):
        relative, _ = output_paths(identity(row))
        path = unity / relative
        meta = Path(str(path) + ".meta")
        sha = None
        for candidate in (path, meta):
            safe(unity, candidate)
        if row.get("output_prefab_path") == relative and path.is_file() and meta.is_file():
            match = re.search(r"^guid:\s*([0-9a-fA-F]{32})\s*$", meta.read_text(encoding="utf-8"), re.M)
            if match and match.group(1).lower() == str(row.get("output_prefab_guid", "")).lower():
                sha = hash_file(path).hex()
        yield {**row, "current_prefab_sha256": sha, "current_cau_present": current_cau_present(unity, row)}


def current_events(unity, directory):
    # Share content reads between uploads that depend on the same assets. Do not
    # trust the old prefab hash to represent changed materials or base prefabs.
    hashes = {}

    def current_hash(relative):
        if (not isinstance(relative, str) or "\\" in relative
            or any(part in ("", ".", "..") for part in relative.split("/"))
            or not (relative.startswith(("Assets/", "Packages/", "Library/PackageCache/"))
                    or relative == "ProjectSettings/ProjectVersion.txt")):
            raise ValueError("Invalid dependency path")
        if relative not in hashes:
            path = safe(unity, relative)
            if not path.exists():
                hashes[relative] = ""
            else:
                with path.open("rb") as stream:
                    before = os.fstat(stream.fileno())
                    value = hashlib.file_digest(stream, "sha256").hexdigest()
                    after = path.stat()
                if (before.st_size, before.st_mtime_ns, before.st_ino) != (after.st_size, after.st_mtime_ns, after.st_ino):
                    raise ValueError("Dependency changed during refresh")
                hashes[relative] = value
        return hashes[relative]

    for row in history_rows(directory):
        snapshot = row.pop("dependencies", None)
        if row.get("event_type") != "upload" or row.get("upload_result") != "success":
            yield row
            continue
        comparisons = None
        if isinstance(snapshot, list) and snapshot:
            try:
                recorded = {entry["path"]: entry["sha256"] for entry in snapshot}
                required = {"Packages/manifest.json", "Packages/packages-lock.json",
                            "Packages/vpm-manifest.json", "ProjectSettings/ProjectVersion.txt",
                            output_paths(row["selection_id"])[0] + ".meta",
                            row["upload_setting_id"], row["upload_setting_id"] + ".meta"}
                if (len(recorded) != len(snapshot) or not required <= recorded.keys()
                    or any(not isinstance(v, str) or (v and not re.fullmatch(r"[0-9a-f]{64}", v))
                           for v in recorded.values())):
                    raise ValueError("Incomplete dependency snapshot")
                comparisons = [{"expected": h, "actual": current_hash(p)} for p, h in recorded.items()]
            except (OSError, ValueError, TypeError, KeyError):
                comparisons = None
        row["dependency_hashes"] = comparisons
        yield row


# VRCatalogue Open Data (CC BY 4.0), 2026-10-31.
# https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data
VRCATALOGUE_REV = "11b210d032985195b43ada47d728df3c3d97a21c"
VRCATALOGUE_FILES = {
    "avatars.parquet": "29fe0ef356b337ce01d773a40a402b4a4cfca534066edb491c8f1af199911299",
    "categories.parquet": "4602f56bae0f8c22d218d9febd27c016d41c92001be5bf2417f7cf7f44743c11",
    "item_categories.parquet": "cec030f8073fcaaa59708e4f66b8b8d415572bb8139a7b8c56931f3060fa861e",
    "item_avatar_compatibility.parquet": "fff8b8855cae8f5d61891f3262f092db91af13b84f1e07c3b8b0f09ed8da041f",
}


def public_dictionary(data):
    import urllib.request
    from concurrent.futures import ThreadPoolExecutor
    cache = safe(data, "vrcatalogue")
    cache.mkdir(exist_ok=True)

    def fetch(entry):
        name, expected = entry
        path = safe(cache, name)
        if path.is_file() and hash_file(path).hex() == expected:
            return
        url = f"https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data/resolve/{VRCATALOGUE_REV}/data/{name}"
        request = urllib.request.Request(url, headers={"User-Agent": "KaihenFactory/0.1"})
        with urllib.request.urlopen(request, timeout=4) as response:
            payload = response.read(2_000_001)
        if len(payload) > 2_000_000 or hashlib.sha256(payload).hexdigest() != expected:
            raise ValueError("Public dictionary checksum or size mismatch: " + name)
        write_atomic(path, payload)

    def fetch_status(entry):
        try:
            fetch(entry)
            return entry[0], None
        except (OSError, ValueError) as exc:
            return entry[0], f"{entry[0]}: {exc}"

    with ThreadPoolExecutor(max_workers=len(VRCATALOGUE_FILES)) as pool:
        errors = dict(pool.map(fetch_status, VRCATALOGUE_FILES.items()))

    def error_for(names):
        return "; ".join(errors[name] for name in names if errors[name]) or None

    return (cache,
            error_for(("avatars.parquet", "categories.parquet", "item_categories.parquet")),
            error_for(("avatars.parquet", "item_avatar_compatibility.parquet")))


MOCHIFITTER_REV = "18a1a389398b122855059f692bd910cf55e652df"
MOCHIFITTER_BLOB = "22dc97c3af6918398e2f773687998b90a0a8a5e0"


def mochifitter_rows(db_dir):
    """Read the public profile directory; no local identifiers leave the device."""
    import urllib.request
    from urllib.parse import urlsplit
    path = safe(db_dir, "mochifitter-profiles.json")

    def matches(raw):
        return hashlib.sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest() == MOCHIFITTER_BLOB

    def booth_id(value):
        if not isinstance(value, str):
            return None
        parsed = urlsplit(value)
        host = parsed.hostname or ""
        match = re.fullmatch(r"/(?:(?:ja|en)/)?items/([0-9]+)/?", parsed.path)
        if (parsed.scheme != "https" or parsed.username or parsed.password
                or not (host == "booth.pm" or host.endswith(".booth.pm")) or not match):
            return None
        return match.group(1)

    raw = path.read_bytes() if path.is_file() else b""
    if not matches(raw):
        url = f"https://raw.githubusercontent.com/eringiriri/mochifitter_list/{MOCHIFITTER_REV}/data/profiles.json"
        try:
            with urllib.request.urlopen(url, timeout=6) as response:
                raw = response.read(8_000_001)
            if len(raw) > 8_000_000 or not matches(raw):
                raise ValueError("Public MochiFitter directory content does not match its pinned revision")
            write_atomic(path, raw)
        except (OSError, ValueError) as exc:
            return [], str(exc)
    profiles = json.loads(raw)["profiles"]
    rows = []
    for profile in profiles:
        avatar_id = booth_id(profile.get("avatarNameUrl"))
        download_id = booth_id(profile.get("downloadLocation"))
        if avatar_id is None or not (profile.get("forwardSupport") is True or profile.get("reverseSupport") is True):
            continue
        rows.append({
            "avatar_product_id": avatar_id,
            "avatar_name": str(profile.get("avatarName") or ""),
            "profile_id": str(profile["id"]),
            "profile_version": str(profile.get("profileVersion") or ""),
            "download_product_id": download_id,
            "download_url": f"https://booth.pm/ja/items/{download_id}" if download_id else None,
            "free": profile.get("pricing") == "無料" and str(profile.get("price")) == "0",
            "official": profile.get("official") is True,
            "forward": profile.get("forwardSupport") is True,
            "reverse": profile.get("reverseSupport") is True,
            "source": f"https://github.com/eringiriri/mochifitter_list/blob/{MOCHIFITTER_REV}/data/profiles.json",
        })
    return rows, None


BOOTHITEMMANAGER_MANIFEST_URL = "https://boothitemmanager.pages.dev/api/v1/manifest.json"
BOOTHITEMMANAGER_HOST = "boothitemmanager.pages.dev"
BOOTHITEMMANAGER_USER_AGENT = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) KaihenFactory/0.1"
BOOTHITEMMANAGER_ROLE_MAP = {
    "AVATAR": "avatar",
    "OUTFIT": "clothing",
    "HAIRSTYLE": "hair",
    "ACCESSORY": "accessory",
    "GIMMICK_TOOL": "tool",
}


def _normalize_free_item(item):
    if not isinstance(item, dict) or item.get("price") != 0:
        return None
    category = str(item.get("category") or "").strip().upper()
    role = BOOTHITEMMANAGER_ROLE_MAP.get(category)
    pid = str(item.get("id") or "").strip()
    title = str(item.get("title") or "").strip()
    if role is None or not re.fullmatch(r"[0-9]+", pid) or not title:
        return None
    avail = str(item.get("availability") or "")
    if avail and avail.endswith(("OutOfStock", "Discontinued")):
        return None
    booth_url = str(item.get("booth_url") or "").strip()
    if not (booth_url.startswith("https://booth.pm/") or booth_url.startswith("http://booth.pm/")):
        booth_url = f"https://booth.pm/ja/items/{pid}"
    compat = [str(v).strip() for v in (item.get("compatible_avatars") or []) if isinstance(v, str) and v.strip()]
    tags = [str(v).strip() for v in (item.get("tags") or [])[:10] if isinstance(v, str) and v.strip()]
    try:
        likes = int(item.get("like_count") or 0)
    except (TypeError, ValueError):
        likes = 0
    return {
        "product_id": pid,
        "title": title,
        "category": category,
        "selection_role": role,
        "price": 0,
        "like_count": max(0, likes),
        "compatible_avatars": compat,
        "tags": tags,
        "quest_compatible": bool(item.get("quest_compatible")),
        "author": str(item.get("author") or "").strip(),
        "thumbnail_url": str(item.get("thumbnail") or "").strip(),
        "booth_url": booth_url,
    }


def boothitemmanager_free_rows(db_dir):
    import urllib.error
    import urllib.request
    from concurrent.futures import ThreadPoolExecutor
    from urllib.parse import urljoin, urlsplit

    cache_dir = safe(db_dir, "boothitemmanager")
    shards_dir = safe(cache_dir, "shards")
    manifest_cache = safe(cache_dir, "manifest.json")
    if not no_links(cache_dir) or not no_links(shards_dir):
        raise ValueError("Unsafe boothitemmanager cache directory")

    def fetch_json_bytes(url, max_bytes, timeout=8):
        parsed = urlsplit(url)
        if parsed.scheme != "https" or parsed.netloc != BOOTHITEMMANAGER_HOST:
            raise ValueError(f"Disallowed boothitemmanager URL: {url}")
        req = urllib.request.Request(
            url, headers={"User-Agent": BOOTHITEMMANAGER_USER_AGENT, "Accept": "application/json"},
        )
        with urllib.request.urlopen(req, timeout=timeout) as response:
            payload = response.read(max_bytes + 1)
        if len(payload) > max_bytes:
            raise ValueError(f"Payload exceeds limit ({max_bytes} bytes): {url}")
        return payload

    manifest_err = None
    manifest = None
    try:
        raw_manifest = fetch_json_bytes(BOOTHITEMMANAGER_MANIFEST_URL, 1_000_000)
        parsed = json.loads(raw_manifest.decode("utf-8"))
        if not isinstance(parsed, dict) or parsed.get("schema_version") != 1 or not isinstance(parsed.get("source_shards"), list):
            raise ValueError("Unexpected boothitemmanager manifest schema")
        cache_dir.mkdir(parents=True, exist_ok=True)
        write_atomic(manifest_cache, raw_manifest)
        manifest = parsed
    except (OSError, urllib.error.URLError, json.JSONDecodeError, ValueError) as exc:
        manifest_err = str(exc)
        if manifest_cache.is_file():
            try:
                cached_manifest = read_json(manifest_cache)
                if isinstance(cached_manifest, dict) and isinstance(cached_manifest.get("source_shards"), list):
                    manifest = cached_manifest
            except (OSError, json.JSONDecodeError):
                manifest = None
        if manifest is None:
            return [], manifest_err

    shards_dir.mkdir(parents=True, exist_ok=True)
    shard_errors = []
    source_shards = manifest.get("source_shards") or []
    valid_parts = {s.get("part") for s in source_shards if isinstance(s, dict) and isinstance(s.get("part"), int)}
    def load_shard(shard):
        part = shard.get("part")
        sha = str(shard.get("sha256") or "").lower()
        rel = shard.get("url") or shard.get("path") or ""
        if not isinstance(part, int) or part < 1 or not re.fullmatch(r"[0-9a-f]{64}", sha):
            return [], "invalid shard descriptor"
        shard_file = safe(shards_dir, f"part{part}.free.json")
        cached_items = None
        if shard_file.is_file():
            try:
                cached = read_json(shard_file)
                if isinstance(cached, dict) and isinstance(cached.get("items"), list):
                    cached_items = cached["items"]
                    if cached.get("sha256") == sha:
                        return cached_items, None
            except (OSError, json.JSONDecodeError):
                cached_items = None
        if manifest_err is not None:
            if cached_items is not None:
                return cached_items, None
            return [], f"part{part} uncached offline"
        shard_url = urljoin(BOOTHITEMMANAGER_MANIFEST_URL, str(rel))
        try:
            payload = fetch_json_bytes(shard_url, 20_000_000)
            if digest(payload) != sha:
                raise ValueError(f"sha256 mismatch for part{part}")
            entries = json.loads(payload.decode("utf-8"))
            if not isinstance(entries, list):
                raise ValueError(f"part{part} is not a JSON list")
            filtered = [norm for norm in (_normalize_free_item(it) for it in entries) if norm is not None]
            save(shard_file, {"sha256": sha, "items": filtered})
            return filtered, None
        except (OSError, urllib.error.URLError, json.JSONDecodeError, ValueError) as exc:
            if cached_items is not None:
                return cached_items, f"part{part} cache fallback: {exc}"
            return [], f"part{part}: {exc}"

    with ThreadPoolExecutor(max_workers=4) as pool:
        results = list(pool.map(load_shard, source_shards))

    dedup = {}
    for items, err in results:
        if err:
            shard_errors.append(err)
        for item in items:
            pid = item["product_id"]
            if pid not in dedup:
                dedup[pid] = item

    for old_file in shards_dir.glob("part*.free.json"):
        m = re.fullmatch(r"part([0-9]+)\.free\.json", old_file.name)
        if m and int(m.group(1)) not in valid_parts:
            old_file.unlink(missing_ok=True)

    rows = [dedup[pid] for pid in sorted(dedup)]
    if manifest_err and shard_errors:
        err_msg = f"キャッシュを使用中（取得失敗: {manifest_err}; {', '.join(shard_errors[:2])}）"
    elif manifest_err:
        err_msg = f"キャッシュを使用中（取得失敗: {manifest_err}）"
    elif shard_errors:
        err_msg = "; ".join(shard_errors[:3])
    else:
        err_msg = None
    return rows, err_msg


def sync_fingerprint(booth, unity, target, source_hashes, dictionary_error, compatibility_error, profile_error,
                     free_catalog_error=None, *, platform_support=None):
    from importlib.metadata import version
    files = [Path(__file__), Path(__file__).with_name("unitypackage.py"),
              ROOT / "dbt/dbt_project.yml", ROOT / "dbt/profiles.yml"]
    for directory in ("models", "macros"):
        files.extend(sorted(p for p in (ROOT / "dbt" / directory).rglob("*")
                            if p.is_file() and p.suffix in (".sql", ".yml", ".yaml")))
    return digest(json.dumps({
        "roots": [str(booth), str(unity), str(target)],
        "versions": [version(name) for name in ("dbt-core", "dbt-duckdb", "duckdb")],
        "public": [VRCATALOGUE_REV, dictionary_error, compatibility_error, MOCHIFITTER_REV, profile_error, free_catalog_error],
        "platform_support": platform_support or {},
        "inputs": [*source_hashes, *((str(p), hash_file(p).hex()) for p in files)],
    }, sort_keys=True).encode())


def database_stamp(path):
    stat = path.stat()
    return [stat.st_size, stat.st_mtime_ns, stat.st_ino, stat.st_dev]


def unchanged_publication(catalog_path, db_path, unity, target, fingerprint):
    if not catalog_path.is_file() or not db_path.is_file() or Path(str(db_path) + ".wal").exists():
        return None
    catalog = read_json(catalog_path)
    if (catalog.get("sync_fingerprint") != fingerprint
        or catalog.get("database_stamp") != database_stamp(db_path)
        or catalog.get("duckdb_path") != str(db_path) or catalog.get("vault_path") != str(target)):
        return None
    owner = safe(target, ".kaihenfactory-vault.json")
    if not owner.is_file():
        return None
    manifest = read_json(owner)
    if manifest.get("unity_project_root") != str(unity):
        return None
    files = manifest.get("files", {})
    if not files or "index.md" not in files:
        return None
    for relative, expected in files.items():
        path = safe(target, relative)
        if not path.is_file() or hash_file(path).hex() != expected:
            return None
    return len(catalog["products"]), len(files)


INSPECTOR_VERSION = 1


def _unity_output_dir_files(unity, selection_id):
    short_id = selection_id[:8]
    roots = [safe(unity, f"Assets/KaihenFactory/Materials/{selection_id}")]
    for base_rel in ("Assets/OutfitRetargetingSystem", "Assets/OutfitRetargetingSystem/Outputs"):
        mf_out = safe(unity, base_rel)
        if mf_out.is_dir() and no_links(mf_out):
            for entry in mf_out.iterdir():
                if entry.is_dir() and (entry.name == f"Kaihen_{short_id}" or entry.name.startswith(f"Kaihen_{short_id}_")):
                    roots.append(entry)
    rels = []
    for root_dir in roots:
        if not root_dir.is_dir() or not no_links(root_dir):
            continue
        for directory, dirs, names in os.walk(root_dir, onerror=fail_walk):
            parent = Path(directory)
            for name in dirs + names:
                p = parent / name
                if not no_links(p):
                    raise ValueError("Link in derived output path: " + str(p))
                rels.append(p.relative_to(unity).as_posix())
        rels.append(root_dir.relative_to(unity).as_posix())
        meta_file = Path(str(root_dir) + ".meta")
        if meta_file.is_file() and no_links(meta_file):
            rels.append(meta_file.relative_to(unity).as_posix())
    return rels


def sync_prefab_inspections(booth, unity, data, db_dir, sources, product_rows_list, asset_rows_list):
    """Incrementally inspect BOOTH package and local project prefabs in Unity Batchmode."""
    cache_path = safe(sources, "prefab_inspection_cache.json")
    ndjson_path = safe(sources, "prefab_inspections.ndjson")
    cached_entries = {}
    if cache_path.is_file():
        try:
            cached_obj = read_json(cache_path)
            if isinstance(cached_obj, dict) and cached_obj.get("inspector_version") == INSPECTOR_VERSION:
                raw_entries = cached_obj.get("entries")
                if isinstance(raw_entries, dict):
                    cached_entries = dict(raw_entries)
        except (OSError, json.JSONDecodeError, ValueError):
            cached_entries = {}

    targets = {}
    for row in product_rows_list:
        ptype = row.get("product_type") or ""
        high_prio = ptype in ("3Dモデル（その他）", "3D小道具")
        for pkg in row.get("packages") or []:
            if pkg.get("inspection_error"):
                continue
            sha = pkg.get("sha256")
            src = pkg.get("source")
            if not isinstance(sha, str) or not isinstance(src, str):
                continue
            for pf in pkg.get("prefabs") or []:
                guid = str(pf.get("guid") or "").lower()
                if not re.fullmatch(r"[0-9a-f]{32}", guid):
                    continue
                ck = f"pkg:{sha}:{guid}"
                prev_file = safe(sources, f"previews/{sha}/{guid}.png")
                need_prev = not prev_file.is_file()
                existing = targets.get(ck)
                if existing is None:
                    targets[ck] = {
                        "cache_key": ck,
                        "source_kind": "package",
                        "source": src,
                        "sha256": sha,
                        "package_sha256": sha,
                        "prefab_guid": guid,
                        "prefab_path": pf.get("path") or "",
                        "need_preview": need_prev,
                        "preview_output_path": str(prev_file),
                        "priority": 0 if (need_prev or high_prio) else 1,
                    }
                elif high_prio and existing["priority"] > 0:
                    existing["priority"] = 0

    for arow in asset_rows_list:
        if arow.get("source_scope") != "assets":
            continue
        apath = str(arow.get("asset_path") or "")
        if not apath.lower().endswith(".prefab") or apath.startswith("Assets/__KaihenInspect__/"):
            continue
        guid = str(arow.get("guid") or "").lower()
        if not re.fullmatch(r"[0-9a-f]{32}", guid):
            continue
        asha = str(arow.get("asset_sha256") or "")
        ck = f"asset:{guid}:{asha}"
        prev_file = safe(sources, f"previews/assets/{guid}.png")
        targets[ck] = {
            "cache_key": ck,
            "source_kind": "asset",
            "source": "assets",
            "sha256": "",
            "package_sha256": "",
            "prefab_guid": guid,
            "prefab_path": apath,
            "need_preview": not prev_file.is_file(),
            "preview_output_path": str(prev_file),
            "priority": 0,
        }

    pending = []
    for ck, item in targets.items():
        cached = cached_entries.get(ck)
        if not isinstance(cached, dict):
            pending.append(item)
            continue
        err_str = cached.get("error") or ""
        if err_str and not err_str.startswith("Prefab not found"):
            pending.append(item)
            continue
        if item["need_preview"] and not cached.get("preview_png") and cached.get("preview_source") == "none" and not cached.get("preview_reason"):
            pending.append(item)
            continue
        if cached.get("preview_png") and not Path(item["preview_output_path"]).is_file():
            pending.append(item)
            continue

    if pending:
        if (unity / "Temp/UnityLockfile").exists():
            print("KAIHEN_PROGRESS: Unity起動中のため未検査PrefabのUnity解析をスキップします", flush=True)
        else:
            deploy(unity, data)
            exe = editor(unity)
            asset_pending = [t for t in pending if t["source_kind"] == "asset"]
            pkg_pending = [t for t in pending if t["source_kind"] == "package"]
            by_pkg = {}
            for t in pkg_pending:
                by_pkg.setdefault((t["priority"], t["source"], t["sha256"]), []).append(t)

            batches = []
            if asset_pending:
                batches.append((list(asset_pending), []))
            cur_pkgs = []
            cur_prefab_cnt = 0
            cur_pkg_cnt = 0
            for key in sorted(by_pkg):
                group = by_pkg[key]
                if cur_pkgs and (cur_pkg_cnt >= 15 or cur_prefab_cnt + len(group) > 100):
                    batches.append(([], cur_pkgs))
                    cur_pkgs = []
                    cur_prefab_cnt = 0
                    cur_pkg_cnt = 0
                cur_pkgs.extend(group)
                cur_pkg_cnt += 1
                cur_prefab_cnt += len(group)
            if cur_pkgs:
                batches.append(([], cur_pkgs))

            inspect_req_path = safe(data, "inspect-request.json")
            inspect_res_path = safe(data, "inspect-result.json")
            inspect_logs = safe(db_dir, "logs")
            inspect_logs.mkdir(parents=True, exist_ok=True)
            total = len(batches)
            abort_batches = False
            for b_idx, (b_assets, b_pkgs) in enumerate(batches, 1):
                if abort_batches:
                    break
                print(
                    f"KAIHEN_PROGRESS: UnityでPrefab構造・サムネイルを検査中 ({b_idx}/{total}: "
                    f"Assets {len(b_assets)}件 / BOOTH {len(b_pkgs)}件)",
                    flush=True,
                )
                try:
                    with stage_prefab_inspection_closures(booth, unity, b_pkgs) as staged_map:
                        send_targets = []
                        missing_stage = []
                        for item in b_assets:
                            send_targets.append({
                                "cache_key": item["cache_key"],
                                "source_kind": "asset",
                                "package_sha256": "",
                                "prefab_guid": item["prefab_guid"],
                                "prefab_path": item["prefab_path"],
                                "asset_path": item["prefab_path"],
                                "preview_output_path": item["preview_output_path"],
                                "need_preview": item["need_preview"],
                            })
                        for item in b_pkgs:
                            staged_rel = staged_map.get(item["cache_key"])
                            if not staged_rel:
                                missing_stage.append(item)
                                continue
                            send_targets.append({
                                "cache_key": item["cache_key"],
                                "source_kind": "package",
                                "package_sha256": item["package_sha256"],
                                "prefab_guid": item["prefab_guid"],
                                "prefab_path": item["prefab_path"],
                                "asset_path": staged_rel,
                                "preview_output_path": item["preview_output_path"],
                                "need_preview": item["need_preview"],
                            })
                        for item in missing_stage:
                            cached_entries[item["cache_key"]] = {
                                "cache_key": item["cache_key"],
                                "source_kind": "package",
                                "package_sha256": item["package_sha256"],
                                "prefab_guid": item["prefab_guid"],
                                "prefab_path": item["prefab_path"],
                                "prefab_asset_type": "",
                                "has_avatar_descriptor": False,
                                "has_pipeline_manager": False,
                                "has_animator": False,
                                "is_humanoid": False,
                                "has_skinned_mesh": False,
                                "has_mesh_renderer": False,
                                "has_modular_avatar": False,
                                "has_vrcfury": False,
                                "preview_png": False,
                                "missing_scripts": 0,
                                "preview_source": "none",
                                "preview_reason": "検査用ステージング対象外のPrefabです",
                                "error": "staging_skipped",
                                "source_prefab_chain": [],
                                "nested_prefabs": [],
                                "blendshapes": [],
                                "materials": [],
                                "attachable_paths": [],
                            }
                        if send_targets:
                            need_gpu = any(t["need_preview"] for t in send_targets)
                            save(inspect_req_path, {"targets": send_targets})
                            inspect_res_path.unlink(missing_ok=True)
                            inspect_log = safe(inspect_logs, "unity-inspect.log")
                            cmd = [str(exe), "-batchmode"]
                            if not need_gpu:
                                cmd.append("-nographics")
                            cmd.extend([
                                "-projectPath", str(unity),
                                "-executeMethod", "KaihenFactory.Batch.InspectPrefabs",
                                "-quit",
                                "-logFile", str(inspect_log),
                            ])
                            proc = subprocess.run(
                                cmd,
                                stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT,
                                encoding="utf-8",
                                errors="replace",
                                timeout=600,
                            )
                            if proc.returncode == 0 and inspect_res_path.is_file():
                                res_obj = read_json(inspect_res_path)
                                for entry in res_obj.get("items") or []:
                                    ck = entry.get("cache_key")
                                    if ck:
                                        cached_entries[ck] = entry
                                save(cache_path, {"inspector_version": INSPECTOR_VERSION, "entries": cached_entries})
                            else:
                                log_text = inspect_log.read_text(encoding="utf-8", errors="replace") if inspect_log.is_file() else ""
                                if "Scripts have compiler errors." in log_text or "No valid Unity Editor license" in log_text:
                                    abort_batches = True
                                print(
                                    f"Prefab詳細検査バッチ {b_idx}/{total} が終了コード {proc.returncode} で停止しました（ログ: {inspect_log}）",
                                    file=sys.stderr,
                                    flush=True,
                                )
                except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
                    print(f"Prefab詳細検査バッチ {b_idx}/{total} エラー: {exc}", file=sys.stderr, flush=True)
            save(cache_path, {"inspector_version": INSPECTOR_VERSION, "entries": cached_entries})

    active_rows = [
        cached_entries[ck]
        for ck in sorted(targets)
        if ck in cached_entries
    ]
    return str(ndjson_path), ndjson(ndjson_path, active_rows)


def refresh_locked(booth, unity, data, db_dir, target, public_inputs=None):
        from concurrent.futures import ThreadPoolExecutor
        platform_support = check_platform_support_for_unity(unity)
        print(f"KAIHEN_PROGRESS: DB保存先を準備中: {db_dir}", flush=True)
        owner = safe(db_dir, ".kaihenfactory-db.json")
        if owner.is_file():
            if read_json(owner).get("unity_project_root") != str(unity):
                raise ValueError(f"DB保存先が別プロジェクトに属します: {db_dir}")
        elif db_dir.exists() and (not db_dir.is_dir() or any(db_dir.iterdir())):
            raise ValueError(f"未管理のDB保存先を保護して停止しました: {db_dir}")
        else:
            db_dir.mkdir(parents=True, exist_ok=True)
            save(owner, {"unity_project_root": str(unity)})
        db_path = safe(db_dir, "kaihen.duckdb")
        sources = safe(db_dir, "sources")
        for name in ("products", "assets", "requests", "results", "events", "prefab_inspections"):
            safe(sources, name + ".ndjson")
        print(f"Unity: {unity}\nDuckDB: {db_path}\nVault: {target}", flush=True)
        local = unity / ".kaihenfactory"
        if not no_links(local):
            raise ValueError("Unsafe history root")
        print("KAIHEN_PROGRESS: BOOTH資産・公開辞書を読み込み中", flush=True)
        # Independent inputs, distinct output paths. Join before invoking dbt.
        def extract(name, rows):
            path = safe(sources, name + ".ndjson")
            return str(path), ndjson(path, rows)

        def extract_history():
            return [
                extract("requests", history_rows(local / "requests", request_source=True)),
                extract("results", current_results(unity, local / "results")),
                extract("events", current_events(unity, local / "events")),
            ]

        # A create-avatar invocation uses one public snapshot for planning and publication.
        # The local inputs still need refreshing because Unity and the user can change them.
        with ThreadPoolExecutor(max_workers=5 if public_inputs is None else 3) as pool:
            if public_inputs is None:
                dictionary_job = pool.submit(public_dictionary, db_dir)
                profile_job = pool.submit(mochifitter_rows, db_dir)
                free_job = pool.submit(boothitemmanager_free_rows, db_dir)
            history_job = pool.submit(extract_history)
            asset_job = pool.submit(
                lambda: list(scan_unity_assets(unity, safe(sources, "assets.ndjson")))
            )
            product_rows_list = list(product_rows(booth, sources))
            asset_rows_list = asset_job.result()
            product_hash = extract("products", product_rows_list)
            asset_hash = extract("assets", asset_rows_list)
            source_hashes = [product_hash, asset_hash, *history_job.result()]
            if public_inputs is None:
                print("KAIHEN_PROGRESS: 公開辞書とローカル入力を合流中", flush=True)
                dictionary, dictionary_error, compatibility_error = dictionary_job.result()
                profiles, profile_error = profile_job.result()
                free_rows, free_catalog_error = free_job.result()
                public_inputs = (dictionary, dictionary_error, compatibility_error,
                                 profile_error, free_catalog_error,
                                 [extract("mochifitter_profiles", profiles),
                                  extract("free_candidates", free_rows)])
        inspection_hash = sync_prefab_inspections(
            booth, unity, data, db_dir, sources, product_rows_list, asset_rows_list
        )
        source_hashes.append(inspection_hash)
        dictionary, dictionary_error, compatibility_error, profile_error, free_catalog_error, public_hashes = public_inputs
        source_hashes.extend(public_hashes)
        if profile_error:
            print("MochiFitter公開一覧の取得失敗: " + profile_error, file=sys.stderr)
        if free_catalog_error:
            print("無料BOOTH公開カタログの取得警告: " + free_catalog_error, file=sys.stderr)
        os.environ["KAIHEN_VRCATALOGUE_ROOT"] = dictionary.as_posix()
        os.environ["KAIHEN_VRCATALOGUE_READY"] = "1" if dictionary_error is None else "0"
        if dictionary_error is not None:
            print("Public dictionary unavailable; using local BOOTH categories: " + dictionary_error, file=sys.stderr)
        os.environ["KAIHEN_COMPATIBILITY_READY"] = "1" if compatibility_error is None else "0"
        if compatibility_error is not None:
            print("Public compatibility unavailable: " + compatibility_error, file=sys.stderr)
        os.environ["KAIHEN_DATA_ROOT"] = db_dir.as_posix()
        os.environ["DBT_SEND_ANONYMOUS_USAGE_STATS"] = "false"
        os.environ["DBT_USE_COLORS"] = "false"
        os.environ["DBT_TARGET_PATH"] = str(safe(db_dir, "target"))
        os.environ["DBT_LOG_PATH"] = str(safe(db_dir, "logs"))
        catalog_path = safe(data, "catalog.json")
        fingerprint = sync_fingerprint(
            booth, unity, target, source_hashes, dictionary_error, compatibility_error, profile_error,
            free_catalog_error=free_catalog_error, platform_support=platform_support,
        )
        cached = unchanged_publication(catalog_path, db_path, unity, target, fingerprint)
        if cached is not None:
            products, documents = cached
            print(f"DuckDB: {db_path}\nObsidian Vault: {target}", flush=True)
            print(f"KAIHEN_SYNC_RESULT: 変更なし：商品 {products}件・Vault {documents}ファイル（dbt再構築なし）", flush=True)
            return public_inputs
        print("KAIHEN_PROGRESS: dbtで商品・履歴・Vault文書を生成中", flush=True)
        from dbt.cli.main import dbtRunner
        from dbt.adapters.factory import reset_adapters
        result = dbtRunner().invoke([
            "run", "--project-dir", str(ROOT / "dbt"),
            "--profiles-dir", str(ROOT / "dbt"),
            "--no-send-anonymous-usage-stats",
        ])
        reset_adapters()
        if not result.success:
            raise RuntimeError(f"dbt stopped: {result.exception or 'model execution failed'}")
        import duckdb
        with closing(duckdb.connect(str(db_path))) as db:
            catalog = {"schema_version": 1, "dictionary_error": dictionary_error,
                       "compatibility_error": compatibility_error, "profile_error": profile_error,
                       "free_catalog_error": free_catalog_error,
                       "platform_support": platform_support,
                       "duckdb_path": str(db_path), "vault_path": str(target)}
            for name, sql in (
                ("products", """select product_key, name, product_id, product_type, selection_role,
                    selection_action, can_select_avatar, can_add_item, can_remove_item, selection_block_reason,
                    selection_status, selectable_prefab_count, listed_outfit_count,
                    image_uri, package_count,
                    [struct_pack(
                        package_path := pkg.package_path, source := pkg.source, sha256 := pkg.sha256,
                        prefabs := pkg.prefabs, inspection_error := pkg.inspection_error)
                     for pkg in coalesce(packages, [])] as packages,
                    previous_avatar, last_avatar, previous_item,
                    single_prefab, known_combinations, listed_avatar_product_ids
                    from main.mart_products order by product_key"""),
                ("overview", "select metric, category, count from main.mart_overview order by metric, category"),
                ("mochifitter_profiles", """select m.*, exists (
                    select 1 from main.mart_products p
                    where p.product_id = m.download_product_id and p.saved is true
                      and starts_with(p.product_key, 'local:')) as product_saved
                    from main.stg_mochifitter__profiles m
                    order by m.avatar_product_id, m.free desc, m.official desc, m.profile_id"""),
                ("outfit_suggestions", """select avatar_product_key, item_product_key,
                    bool_or(used_before) as used_before, count(*) as prefab_count,
                    min(case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 when 'convertible' then 2 else 3 end) as tier_rank,
                    arg_min(compatibility_tier, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 when 'convertible' then 2 else 3 end) as compatibility_tier,
                    arg_min(compatibility_label, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 when 'convertible' then 2 else 3 end) as compatibility_label,
                    arg_min(fit_mode, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 when 'convertible' then 2 else 3 end) as fit_mode,
                    arg_min(source_character, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 when 'convertible' then 2 else 3 end) as source_character,
                    arg_min(target_character, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 when 'convertible' then 2 else 3 end) as target_character,
                    arg_min(profile_id, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 when 'convertible' then 2 else 3 end) as profile_id,
                    arg_min(evidence, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 when 'convertible' then 2 else 3 end) as evidence,
                    bool_or(coalesce(mochifitter_profiles_owned, false)) as mochifitter_profiles_owned,
                    bool_or(coalesce(source_profile_free, false) and coalesce(target_profile_free, false)) as mochifitter_profiles_free
                    from main.mart_combinations group by avatar_product_key, item_product_key
                    order by avatar_product_key, tier_rank, used_before desc, item_product_key"""),
                ("free_booth_candidates", """select product_id, title, category, selection_role,
                    discovery_class, like_count, quest_compatible, compatible_avatars, author, thumbnail_url, booth_url,
                    matched_avatar_keys, matched_avatar_names, matched_count
                    from main.mart_free_candidates
                    order by discovery_priority, matched_count desc, like_count desc, product_id asc
                    limit 120"""),
                ("update_targets", """select selection_id, avatar_product_key, avatar_name, platforms
                    from main.mart_update_targets where pending_updates = 0
                    order by saved_at_ns desc nulls last, selection_id"""),
                ("uploads", "select * exclude (blueprint_id) from main.mart_uploads order by selection_id, platform"),
                ("proposals", "select * from main.mart_proposals order by (decision = 'proposed') desc, proposal_score desc, selection_id"),
                ("issues", """select issue_id, event_type, state, selection_id, stage, stage_label,
                    error_code, target_guid, symptom, symptom_summary, symptom_detail,
                    occurrences, resolution, last_event_id, occurrence_source,
                    missing_guids, referenced_by, missing_prerequisites,
                    resume_condition, condition_hash
                    from main.mart_issues order by (state = 'open') desc, occurrences desc, issue_id"""),
            ):
                cursor = db.execute(sql)
                columns = [column[0] for column in cursor.description]
                catalog[name] = [dict(zip(columns, row)) for row in cursor.fetchall()]
            documents = dict(db.execute("select path, content from main.mart_vault_files").fetchall())
            db.execute("CHECKPOINT")
        catalog["sync_fingerprint"] = fingerprint
        catalog["database_stamp"] = database_stamp(db_path)
        payload = json.dumps(
            catalog, ensure_ascii=False, sort_keys=True, separators=(",", ":"), default=str,
        ).encode()
        # Preserve the last published GUI catalog if Vault ownership or publication fails.
        print(f"KAIHEN_PROGRESS: Obsidian Vaultへ書き込み中: {target}", flush=True)
        vault(unity, target, documents)
        print("KAIHEN_PROGRESS: GUIカタログを更新中", flush=True)
        write_atomic(catalog_path, payload)
        print(f"DuckDB: {db_path}", flush=True)
        print(f"Obsidian Vault: {target}", flush=True)
        print(f"GUI catalog: {data / 'catalog.json'}", flush=True)
        print(f"KAIHEN_SYNC_RESULT: 同期完了：商品 {len(catalog['products'])}件・Vault {len(documents)}ファイル", flush=True)
        return public_inputs


PACKAGE = "com.kaihenfactory.avatar"
NAMESPACE = uuid.UUID("57093f0a-11d4-4f99-b680-af85d243326e")


def save(path, value):
    write_atomic(path, json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2).encode())


def digest(value):
    return hashlib.sha256(value).hexdigest()


def meta(relative, folder=False):
    guid = uuid.uuid5(NAMESPACE, PACKAGE + "/" + relative).hex
    head = f"fileFormatVersion: 2\nguid: {guid}\n"
    if folder:
        head += "folderAsset: yes\nDefaultImporter:\n  externalObjects: {}\n"
    elif relative.endswith(".cs"):
        head += "MonoImporter:\n  externalObjects: {}\n  serializedVersion: 2\n  defaultReferences: []\n  executionOrder: 0\n  icon: {instanceID: 0}\n"
    elif relative.endswith(".asmdef"):
        head += "AssemblyDefinitionImporter:\n  externalObjects: {}\n"
    else:
        head += "TextScriptImporter:\n  externalObjects: {}\n"
    return (head + "  userData: \n  assetBundleName: \n  assetBundleVariant: \n").encode()


def vpm_missing(unity, expected, manifest):
    locked = manifest.get("locked", {})
    missing = []
    for name, version in expected.items():
        actual = locked.get(name, {}).get("version")
        present = safe(unity, "Packages/" + name + "/package.json").is_file()
        if actual != version or not present:
            missing.append(f"{name} (必要 {version}, locked {actual or 'なし'}, ファイル {'あり' if present else 'なし'})")
    return missing


# Official author repositories; VRChat's official repository is built into vrc-get.
VPM_REPOSITORIES = (
    "https://vpm.nadena.dev/vpm.json",
    "https://vpm.anatawa12.com/vpm.json",
    "https://vpm.limitex.dev/index.json",
    "https://azukimochi.github.io/vpm-repos/index.json",
    "https://vpm.narazaka.net/index.json",
    "https://vcc.vrcfury.com/",
    "https://suzuryg.github.io/vpm-repos/vpm.json",
    "https://kurotu.github.io/vpm-repos/vpm.json",
)


def vrc_get(unity, *args, check=True):
    try:
        result = subprocess.run(["vrc-get", *args], cwd=unity, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                encoding="utf-8", errors="replace")
    except FileNotFoundError as exc:
        raise RuntimeError("Install vrc-get (winget install anatawa12.vrc-get), then reopen the terminal") from exc
    if check and result.returncode:
        details = " / ".join(line.strip() for line in result.stdout.splitlines() if line.strip())[-2000:]
        raise RuntimeError(f"vrc-get {' '.join(args)} 失敗（終了コード {result.returncode}）: "
                           f"{details or '診断出力なし'}")
    return result.stdout if check else (result.returncode, result.stdout)


def resolve_vpm(unity):
    expected = read_json(ROOT / "unity/package.json")["vpmDependencies"]
    expected = {"com.vrchat.base": expected["com.vrchat.avatars"], **expected}
    manifest_path = safe(unity, "Packages/vpm-manifest.json")
    manifest = read_json(manifest_path)
    missing = vpm_missing(unity, expected, manifest)
    if not missing:
        return
    if (unity / "Temp/UnityLockfile").exists():
        raise ValueError("Close Unity Editor first")
    marker = safe(unity, ".kaihenfactory/project.json")
    if not marker.is_file() or not read_json(marker).get("template"):
        raise ValueError("管理外のプロジェクトはVPMで依存を準備してください: " + ", ".join(missing))
    print("KAIHEN_PROGRESS: VPM依存を準備中: " + ", ".join(missing), flush=True)
    registered_rc, registered = vrc_get(unity, "repo", "list", check=False)
    if registered_rc and not registered.strip():
        raise RuntimeError("vrc-get repo list failed")
    for url in VPM_REPOSITORIES:
        norm = url.rstrip("/")
        if f"(from {norm})" not in registered and f"(from {norm}/)" not in registered:
            rc, out = vrc_get(unity, "repo", "add", url, check=False)
            if rc and "already repository added" not in out:
                raise RuntimeError(f"vrc-get repo add {url} 失敗: {out.strip()}")
            if out.strip():
                print(out.strip(), flush=True)

    # A bare VPM project dependency version means >=, not exact.
    locked = manifest.get("locked", {})
    unlocked = {name: {"version": f"={version}"} for name, version in expected.items()
                if name not in locked}
    if unlocked:
        manifest.setdefault("dependencies", {}).update(unlocked)
        save(manifest_path, manifest)

    # Existing locked versions are changed only through vrc-get.
    for name, version in reversed(list(expected.items())):
        if name not in locked:
            continue
        actual = read_json(manifest_path).get("locked", {}).get(name, {}).get("version")
        if actual == version:
            continue
        core = lambda v: tuple(map(int, v.split("+", 1)[0].split("-", 1)[0].split(".")))
        command = ("downgrade" if actual and
                   (core(actual), "-" not in actual.split("+", 1)[0]) >= (core(version), True)
                   else "install")
        print(vrc_get(unity, command, name, version, "--yes"), flush=True)
    if vpm_missing(unity, expected, read_json(manifest_path)):
        rc, out = vrc_get(unity, "resolve", check=False)
        if rc:
            # Dead third-party repos can break remote metadata refresh; retry using local repo cache if present.
            print(vrc_get(unity, "resolve", "--no-update"), flush=True)
        elif out.strip():
            print(out.strip(), flush=True)
        if missing := vpm_missing(unity, expected, read_json(manifest_path)):
            raise ValueError("必要なVPMパッケージが揃っていません: " + ", ".join(missing))

def deploy(unity, data):
    resolve_vpm(unity)
    source = ROOT / "unity"
    dest = safe(unity, "Packages/" + PACKAGE)
    ledger = safe(data, "embedded-package.json")
    previous = read_json(ledger) if ledger.exists() else {}
    files = {"package.json": (source / "package.json").read_bytes(),
             "package.json.meta": meta("package.json"), "Editor.meta": meta("Editor", True)}
    for p in sorted((source / "Editor").rglob("*")):
        if not no_links(p):
            raise ValueError("Link in public package")
        relative = p.relative_to(source).as_posix()
        if p.is_dir():
            files[relative + ".meta"] = meta(relative, True)
        elif p.suffix in {".cs", ".asmdef"}:
            files[relative] = p.read_bytes()
            files[relative + ".meta"] = meta(relative)
    if dest.exists():
        for p in dest.rglob("*"):
            if not no_links(p) or (p.is_file() and p.relative_to(dest).as_posix() not in files):
                raise ValueError("Unknown embedded package file; preserve it")
    changes = {}
    for relative, payload in files.items():
        path = safe(dest, relative)
        if path.exists():
            current = path.read_bytes()
            if current == payload:
                continue
            if relative.endswith(".meta") or previous.get(relative) != digest(current):
                raise ValueError("Local package conflict: " + relative)
        changes[relative] = payload
    for relative, payload in changes.items():
        write_atomic(safe(dest, relative), payload)
    save(ledger, {k: digest(v) for k, v in files.items()})


def editor(unity):
    version = re.search(r"^m_EditorVersion:\s*(\S+)", (unity / "ProjectSettings/ProjectVersion.txt").read_text(), re.M)
    if not version:
        raise ValueError("No Unity version")
    v = version.group(1)
    candidates = [Path(os.environ.get("ProgramFiles", "C:/Program Files")) / "Unity/Hub/Editor" / v / "Editor/Unity.exe",
                  Path("/Applications/Unity/Hub/Editor") / v / "Unity.app/Contents/MacOS/Unity",
                  Path.home() / "Unity/Hub/Editor" / v / "Editor/Unity"]
    override = read_json(ROOT / "config.json").get("unity_editor")
    if override:
        candidates.insert(0, Path(override))
    for p in candidates:
        if p.is_absolute() and p.is_file():
            return p
    raise ValueError("Matching Unity executable not found; set local config.json unity_editor")


def check_platform_support(executable):
    """Detect installed Unity PlaybackEngines for Windows, Quest (Android), and iOS."""
    engines_dirs = [
        executable.parent / "Data/PlaybackEngines",
        executable.parent.parent / "PlaybackEngines",
        executable.parent.parent.parent / "PlaybackEngines",
    ]
    found_dirs = set()
    for base in engines_dirs:
        if base.is_dir():
            for child in base.iterdir():
                if child.is_dir():
                    found_dirs.add(child.name.casefold())
    return {
        "windows": any(n in found_dirs for n in ("windowsstandalonesupport",)),
        "quest": any(n in found_dirs for n in ("androidplayer", "android")),
        "ios": any(n in found_dirs for n in ("iossupport", "ios")),
    }


def check_platform_support_for_unity(unity):
    try:
        return check_platform_support(editor(unity))
    except (OSError, ValueError):
        return {"windows": False, "quest": False, "ios": False}


def open_review(unity, data):
    # The catalog is published before launching; Unity revalidates the pending settings.
    catalog = read_json(safe(data, "catalog.json"))
    if not any(row.get("state") == "cau_registered" for row in catalog["uploads"]):
        return
    if (unity / "Temp/UnityLockfile").exists():
        print("KAIHEN_REVIEW_NOTICE: Unity is already open. Select pending CAU settings in that Editor.")
        return
    options = ({"creationflags": subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP}
               if os.name == "nt" else {"start_new_session": True})
    subprocess.Popen([str(editor(unity)), "-projectPath", str(unity),
                      "-executeMethod", "KaihenFactory.Batch.OpenReview"],
                     stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                     stderr=subprocess.DEVNULL, **options)
    print("KAIHEN_REVIEW_NOTICE: Unity launched for review. Confirm appearance and settings before starting CAU.")


def identity(row):
    id_ = row["selection_id"]
    if str(uuid.UUID(id_)) != id_:
        raise ValueError("Invalid selection ID")
    return id_


class CompatibilityUnconfirmed(ValueError):
    pass


def _validate_target_path(raw, allow_empty=False):
    if raw is None or raw == "":
        if allow_empty:
            return ""
        raise ValueError("Modification target path must not be empty")
    if not isinstance(raw, str):
        raise ValueError("Modification target path must be a string")
    cleaned = raw.strip().replace("\\", "/").strip("/")
    if not cleaned or any(part in ("", ".", "..") for part in cleaned.split("/")):
        raise ValueError(f"Invalid modification target path: {raw!r}")
    return cleaned


def _validate_overrides(raw):
    import math
    if raw is None:
        return []
    if not isinstance(raw, list):
        raise ValueError("overrides must be a list")
    validated = []
    for entry in raw:
        if not isinstance(entry, dict):
            raise ValueError("Each override must be an object")
        kind = entry.get("kind")
        if kind == "toggle":
            target = _validate_target_path(entry.get("target_path"))
            enabled = entry.get("enabled")
            if not isinstance(enabled, bool):
                raise ValueError("toggle override requires boolean enabled")
            validated.append({
                "kind": "toggle", "target_path": target, "name": "", "value": 0.0,
                "enabled": enabled, "rgba": [],
            })
        elif kind == "blendshape":
            target = _validate_target_path(entry.get("target_path") or "", allow_empty=True)
            name = entry.get("name")
            val = entry.get("value")
            if not isinstance(name, str) or not name.strip():
                raise ValueError("blendshape override requires non-empty name")
            if isinstance(val, bool) or not isinstance(val, (int, float)) or not math.isfinite(val) or val < 0.0 or val > 100.0:
                raise ValueError("blendshape override value must be finite in [0, 100]")
            validated.append({
                "kind": "blendshape", "target_path": target, "name": name.strip(),
                "value": float(val), "enabled": False, "rgba": [],
            })
        elif kind == "material_color":
            target = _validate_target_path(entry.get("target_path"))
            prop = entry.get("name") or ""
            if not isinstance(prop, str):
                raise ValueError("material_color name must be a string")
            rgba = entry.get("rgba")
            if (not isinstance(rgba, list) or len(rgba) != 4
                    or any(isinstance(c, bool) or not isinstance(c, (int, float)) or not math.isfinite(c) or c < 0.0 or c > 1.0 for c in rgba)):
                raise ValueError("material_color requires rgba array of 4 floats in [0, 1]")
            validated.append({
                "kind": "material_color", "target_path": target, "name": prop.strip(),
                "value": 0.0, "enabled": False, "rgba": [float(c) for c in rgba],
            })
        else:
            raise ValueError(f"Unsupported override kind: {kind!r}")
    return validated


def _norm_char_key(value):
    if not isinstance(value, str):
        return ""
    return re.sub(r"[^a-z0-9]+", "", value.lower())


def job_for(row, attempt, blueprint_id=None):
    import math
    guid = lambda x: isinstance(x, str) and re.fullmatch("[0-9a-fA-F]{32}", x)
    items = row.get("items")
    if not isinstance(items, list) or any(not isinstance(item, dict) for item in items):
        raise ValueError("Invalid item list")
    raw_fit_mode = row.get("fit_mode")
    fit_mode = "native" if raw_fit_mode is None or raw_fit_mode == "" else str(raw_fit_mode).strip().lower()
    if fit_mode not in ("native", "mochifitter"):
        raise ValueError(f"Unsupported fit_mode: {fit_mode!r}")
    source_character = str(row.get("source_character") or "").strip()
    target_character = str(row.get("target_character") or "").strip()
    profile_id = str(row.get("profile_id") or "").strip()

    avatar_only = (not items and row.get("compatibility_source") == "avatar_only"
                   and row.get("compatibility_confirmed") is False)
    if avatar_only and fit_mode != "native":
        raise ValueError("MochiFitter requires at least one outfit item")
    if items and (row.get("compatibility_confirmed") is not True
                  or row.get("compatibility_source") not in ("manual", "previous_upload", "mochifitter")):
        raise CompatibilityUnconfirmed(
            "この予約には衣装の試着実行確認がありません。予約を取り消し、衣装とPrefabを選び直して確認してください"
        )
    if fit_mode == "mochifitter":
        if not source_character or not target_character:
            raise ValueError("MochiFitter fit_mode requires non-empty source_character and target_character")
        if row.get("compatibility_source") not in ("mochifitter", "manual", "previous_upload"):
            raise ValueError("Invalid compatibility_source for MochiFitter request")
    elif row.get("compatibility_source") == "mochifitter":
        raise ValueError("compatibility_source='mochifitter' requires fit_mode='mochifitter'")
    platforms = row.get("platforms")
    if (not isinstance(platforms, list) or not platforms
            or any(p not in ("windows", "quest", "ios") for p in platforms)
            or len(set(platforms)) != len(platforms)):
        raise ValueError("Choose at least one supported platform")
    upload_mode = row.get("upload_mode")
    visibility = row.get("visibility")
    if upload_mode == "new":
        allowed_vis = ("private", "public")
        if visibility is None:
            visibility = "private"
    elif upload_mode == "update":
        allowed_vis = ("preserve", "private", "public")
        if visibility is None:
            visibility = "preserve"
    else:
        allowed_vis = ()
    public_confirmed = row.get("public_confirmed") is True
    if visibility == "public" and not public_confirmed:
        raise ValueError("Public upload requires explicit pre-upload confirmation (public_confirmed=true)")
    if (visibility not in allowed_vis or upload_mode not in ("new", "update")
        or (upload_mode == "update") != bool(blueprint_id)
        or (upload_mode == "new" and row.get("update_from_selection_id"))
        or row.get("blueprint_id") or row.get("upload_setting_id")
        or not guid(row.get("avatar_prefab_guid"))
        or not isinstance(row.get("avatar_name"), str) or not row["avatar_name"].strip()
        or (not items and not avatar_only)
        or any(not guid(i.get("prefab_guid")) for i in items)):
        raise ValueError("Invalid request fields or unsupported upload mode/visibility")

    base_removes_raw = row.get("remove_objects") or []
    if not isinstance(base_removes_raw, list):
        raise ValueError("remove_objects must be a list")
    base_removes = [_validate_target_path(t) for t in base_removes_raw]

    item_removals = []
    item_attach_targets = []
    for idx, item in enumerate(items):
        rem = item.get("remove_objects") or []
        if not isinstance(rem, list):
            raise ValueError("item remove_objects must be a list")
        for t in rem:
            item_removals.append({"item_index": idx, "target": _validate_target_path(t)})
        attach = item.get("attach_target")
        item_attach_targets.append(_validate_target_path(attach, allow_empty=True) if attach else "")

    overrides = _validate_overrides(row.get("overrides"))

    raw_offset = row.get("floor_adjust_offset")
    has_floor_offset = raw_offset is not None
    floor_offset = 0.0
    if has_floor_offset:
        if isinstance(raw_offset, bool) or not isinstance(raw_offset, (int, float)) or not math.isfinite(raw_offset) or abs(raw_offset) > 2.0:
            raise ValueError("floor_adjust_offset must be a finite number in [-2.0, 2.0]")
        floor_offset = float(raw_offset)

    ids = [i["prefab_guid"].lower() for i in items]
    if len(set(ids)) != len(ids) or row["avatar_prefab_guid"].lower() in ids:
        raise ValueError("Duplicate or self-referential outfit")
    return {**attempt, "avatar_name": row["avatar_name"],
            "avatar_prefab_guid": row["avatar_prefab_guid"], "item_guids": ids,
            "platforms": platforms, "blueprint_id": blueprint_id,
            "visibility": visibility, "public_confirmed": public_confirmed,
            "fit_mode": fit_mode, "source_character": source_character,
            "target_character": target_character, "profile_id": profile_id,
            "remove_objects": base_removes, "item_attach_targets": item_attach_targets,
            "item_removals": item_removals, "overrides": overrides,
            "has_floor_adjust_offset": has_floor_offset, "floor_adjust_offset": floor_offset}


def completed_batch(unity, response, attempt):
    result = read_json(response)
    id_ = identity(attempt)
    output, cau = output_paths(id_)
    if (result.get("attempt_id") != attempt["attempt_id"]
        or result.get("selection_id") != id_ or result.get("request_hash") != attempt["request_hash"]
        or result.get("state") != "cau_registered" or result.get("output_prefab_path") != output
        or result.get("upload_setting_id") != cau
        or not re.fullmatch(r"[0-9a-f]{32}", str(result.get("output_prefab_guid", "")))):
        raise ValueError("No matching completed Unity batch")
    for relative, field in ((output, "output_sha256"), (output + ".meta", "output_meta_sha256"),
                            (cau, "setting_sha256"), (cau + ".meta", "setting_meta_sha256")):
        if hash_file(safe(unity, relative)).hex() != result.get(field):
            raise ValueError("Completed batch output changed; preserve it: " + relative)
    match = re.search(r"^guid:\s*([0-9a-f]{32})\s*$",
                      safe(unity, output + ".meta").read_text(encoding="utf-8"), re.M)
    if not match or match.group(1) != result["output_prefab_guid"]:
        raise ValueError("Completed batch prefab GUID changed")
    return result


def cancel_pending(unity, data, selection_id):
    id_ = identity({"selection_id": selection_id})
    requests = safe(unity, ".kaihenfactory/requests")
    rows = list(history_rows(requests))
    originals = [row for row in rows if row.get("selection_id") == id_]
    if len(originals) != 1 or originals[0].get("decision") != "accepted":
        raise ValueError("Choose an accepted selection")
    successors = [row for row in rows if row.get("supersedes_selection_id") == id_
                  and row.get("decision") in ("accepted", "cancelled")]
    if successors:
        if len(successors) == 1 and successors[0]["decision"] == "cancelled":
            print("noop: selection already cancelled")
            return id_, request_hash(originals[0]), successors[0]["selection_id"]
        raise ValueError("Selection already superseded; refresh catalog")
    active = safe(data, "active-attempt.json")
    if active.exists() and read_json(active).get("selection_id") == id_:
        raise ValueError("Recover interrupted operation before cancelling")
    for relative in (f".kaihenfactory/results/{id_}.json", *output_paths(id_)):
        if safe(unity, relative).exists() or safe(unity, relative + ".meta").exists():
            raise ValueError("Generated or partial output exists; preserve it")
    if any(event.get("selection_id") == id_ and event.get("event_type") == "upload"
           for event in history_rows(safe(unity, ".kaihenfactory/events"))):
        raise ValueError("Upload history exists; preserve the selection")
    cancel_id = str(uuid.uuid4())
    save(safe(requests, cancel_id + ".json"), {**originals[0], "selection_id": cancel_id,
         "origin": "manual", "decision": "cancelled", "supersedes_selection_id": id_})
    print("done: cancelled", id_)
    return id_, request_hash(originals[0]), cancel_id


def resolve_cancelled_issues(unity, db_dir, selection_id, selection_hash, cancellation_id):
    import datetime as dt
    import duckdb
    with closing(duckdb.connect(str(safe(db_dir, "kaihen.duckdb")), read_only=True)) as db:
        rows = db.execute("""
            select issue_id, last_event_id
            from main.mart_issues
            where state = 'open' and event_type in ('error', 'crash')
              and selection_id = ? and request_hash = ?
        """, [selection_id, selection_hash]).fetchall()
    for issue_id, occurrence_event_id in rows:
        event_id = str(uuid.uuid4())
        save(safe(unity, ".kaihenfactory/events/" + event_id + ".json"), {
            "schema_version": 1,
            "event_id": event_id,
            "event_type": "resolution",
            "occurred_at": dt.datetime.now(dt.timezone.utc).isoformat(),
            "selection_id": selection_id,
            "request_hash": selection_hash,
            "issue_id": issue_id,
            "occurrence_event_id": occurrence_event_id,
            "cause": "The unstarted selection was withdrawn through an explicit cancellation record.",
            "resolution": "The selection is no longer eligible for execution. No asset repair, retry, or upload was performed; the failure remains in history.",
            "resolution_result": "success",
            "source": "cancelled_unstarted_selection",
            "evidence": f".kaihenfactory/requests/{cancellation_id}.json supersedes {selection_id}; occurrence {occurrence_event_id}",
        })
    return len(rows)


class CheckpointUserModifiedError(RuntimeError):
    pass


def checkpoint_dir(unity, attempt_id):
    return safe(unity, ".kaihenfactory/checkpoints/" + str(uuid.UUID(attempt_id)))


def _entry_disk_state(unity, relative_path):
    target = safe(unity, relative_path)
    for part in (target, *target.parents):
        if not no_links(part):
            raise ValueError("Link in checkpoint target path: " + relative_path)
        if part == unity:
            break
    if not target.exists():
        return {"exists": False, "is_dir": False, "sha256": None, "size": None, "mtime_ns": None}
    st = target.stat()
    if target.is_dir():
        return {"exists": True, "is_dir": True, "sha256": None, "size": 0, "mtime_ns": st.st_mtime_ns}
    return {
        "exists": True,
        "is_dir": False,
        "sha256": hash_file(target).hex(),
        "size": st.st_size,
        "mtime_ns": st.st_mtime_ns,
    }


def create_checkpoint(unity, cp_dir, attempt, scope, targets):
    manifest_path = safe(cp_dir, "manifest.json")
    if manifest_path.is_file():
        manifest = read_json(manifest_path)
    else:
        cp_dir.mkdir(parents=True, exist_ok=True)
        manifest = {
            "schema_version": 1,
            "attempt_id": attempt["attempt_id"],
            "selection_id": attempt["selection_id"],
            "request_hash": attempt["request_hash"],
            "import_completed": False,
            "entries": [],
        }
    seen = {entry["relative_path"] for entry in manifest["entries"]}
    for target in targets:
        rel = target["relative_path"]
        if rel in seen:
            continue
        seen.add(rel)
        state = _entry_disk_state(unity, rel)
        backup_rel = None
        if state["exists"] and not state["is_dir"]:
            files_dir = safe(cp_dir, "files")
            files_dir.mkdir(parents=True, exist_ok=True)
            backup_rel = f"files/{len(manifest['entries'])}.bin"
            shutil.copyfile(safe(unity, rel), safe(cp_dir, backup_rel))
        manifest["entries"].append({
            "scope": scope,
            "relative_path": rel,
            "is_dir": bool(target.get("is_dir") or state["is_dir"]),
            "existed_before": state["exists"],
            "before_sha256": state["sha256"],
            "backup_file": backup_rel,
            "expected_after_sha256": target.get("expected_after_sha256"),
        })
    save(manifest_path, manifest)
    return manifest_path


def mark_checkpoint_import_complete(cp_dir):
    manifest_path = safe(cp_dir, "manifest.json")
    if not manifest_path.is_file():
        return
    manifest = read_json(manifest_path)
    manifest["import_completed"] = True
    save(manifest_path, manifest)


def resolve_mochifitter_package_specs(unity, db, source_character, target_character, profile_id=None):
    """Locate any missing MochiFitter core or profile packages among owned BOOTH assets."""
    src_key = _norm_char_key(source_character)
    dst_key = _norm_char_key(target_character)
    if not src_key or not dst_key:
        raise ImportDependencyError(
            "MochiFitter requires valid source_character and target_character",
            error_code="invalid_mochifitter_character",
            resume_condition="元アバター・変換先アバターの文字キーを確認してください。",
        )

    src_cfg_re = re.compile(rf"^assets/outfitretargetingsystem/editor/config_{re.escape(src_key)}[a-z0-9_]*2template\.json$")
    dst_cfg_re = re.compile(rf"^assets/outfitretargetingsystem/editor/config_templatel?2{re.escape(dst_key)}[a-z0-9_]*\.json$")
    core_dll_re = re.compile(r"^assets/outfitretargetingsystem/editor/outfitretargetingsystem\.dll$")
    core_omochi_re = re.compile(r"^assets/outfitretargetingsystem/editor/template\.omochi$")
    core_exe_re = re.compile(r"^assets/outfitretargetingsystem/(?:supermochifitter/)?editor/outfitretargetingsystem\.exe$")

    ors_dir = unity / "Assets/OutfitRetargetingSystem"
    local_paths = set()
    if ors_dir.is_dir():
        for root_dir, _, names in os.walk(ors_dir, onerror=fail_walk):
            rp = Path(root_dir)
            for name in names:
                p = rp / name
                if no_links(p) and p.is_file():
                    local_paths.add(p.relative_to(unity).as_posix().lower())

    have_core = (
        any(core_dll_re.match(p) for p in local_paths)
        and any(core_omochi_re.match(p) for p in local_paths)
        and any(core_exe_re.match(p) for p in local_paths)
    )
    have_src = any(src_cfg_re.match(p) for p in local_paths)
    have_dst = any(dst_cfg_re.match(p) for p in local_paths)
    if have_core and have_src and have_dst:
        return []

    rows = db.execute("""
        select pkg.source, pkg.sha256, [lower(coalesce(a.path, '')) for a in coalesce(pkg.assets, [])]
        from main.mart_products p, unnest(coalesce(p.packages, [])) as t(pkg)
        where p.saved is true and pkg.inspection_error is null
        order by pkg.source desc, pkg.sha256
    """).fetchall()

    candidates = []
    for pkg_source, pkg_sha, asset_paths in rows:
        path_set = [p for p in (asset_paths or []) if p]
        if is_mochifitter_package(path_set):
            candidates.append((pkg_source, pkg_sha, path_set))

    selected = []
    seen_sha = set()

    def pick(predicate):
        for pkg_source, pkg_sha, path_set in candidates:
            if predicate(path_set):
                if pkg_sha not in seen_sha:
                    seen_sha.add(pkg_sha)
                    selected.append((pkg_source, pkg_sha))
                return True
        return False

    missing_items = []
    if not have_core:
        if not pick(lambda ps: any(core_dll_re.match(p) for p in ps)
                    and any(core_omochi_re.match(p) for p in ps)
                    and any(core_exe_re.match(p) for p in ps)):
            missing_items.append({
                "kind": "mochifitter_core",
                "target": "Assets/OutfitRetargetingSystem",
                "summary": "MochiFitter本体（OutfitRetargetingSystem.dll / .exe / Template.omochi）がUnityにも所持BOOTH商品にもありません",
                "referrers": [],
            })
    if not have_src:
        # Prefer standard non-FC profile first when multiple exist for the same base character.
        src_matched = (
            pick(lambda ps: any(src_cfg_re.match(p) and "fc" not in Path(p).name for p in ps))
            or pick(lambda ps: any(src_cfg_re.match(p) for p in ps))
        )
        if not src_matched:
            missing_items.append({
                "kind": "mochifitter_source_profile",
                "target": f"config_{src_key}*2template.json",
                "summary": f"MochiFitter元キャラ設定 ({source_character} -> Template) がUnityにも所持BOOTH商品にもありません",
                "referrers": [],
            })
    if not have_dst:
        dst_matched = (
            pick(lambda ps: any(dst_cfg_re.match(p) and "fc" not in Path(p).name for p in ps))
            or pick(lambda ps: any(dst_cfg_re.match(p) for p in ps))
        )
        if not dst_matched:
            missing_items.append({
                "kind": "mochifitter_target_profile",
                "target": f"config_template2{dst_key}.json",
                "summary": f"MochiFitter変換先キャラ設定 (Template -> {target_character}) がUnityにも所持BOOTH商品にもありません",
                "referrers": [],
            })

    if missing_items:
        raise ImportDependencyError(
            "; ".join(m["summary"] for m in missing_items),
            error_code="missing_mochifitter_profile",
            missing_prerequisites=missing_items,
            resume_condition="必要なMochiFitter本体・変換プロファイルをBOOTHから取得・保存したうえで「カタログ更新」後に再実行してください。",
        )
    return selected


def run_check_setup(unity, data, *, fix=False):
    """Verify (and optionally repair with --fix) VPM repositories, Unity Editor, and MochiFitter readiness."""
    expected = read_json(ROOT / "unity/package.json")["vpmDependencies"]
    expected = {"com.vrchat.base": expected["com.vrchat.avatars"], **expected}
    manifest_path = safe(unity, "Packages/vpm-manifest.json")
    manifest = read_json(manifest_path) if manifest_path.is_file() else {}
    if fix:
        deploy(unity, data)
        manifest = read_json(manifest_path) if manifest_path.is_file() else {}
    missing = vpm_missing(unity, expected, manifest)
    try:
        ed = editor(unity)
        ed_path = str(ed)
        ed_error = None
        platform_support = check_platform_support(ed)
    except (OSError, ValueError) as exc:
        ed_path = None
        ed_error = str(exc)
        platform_support = {"windows": False, "quest": False, "ios": False}
    ors_ed = unity / "Assets/OutfitRetargetingSystem/Editor"
    mf_core = (
        (ors_ed / "OutfitRetargetingSystem.dll").is_file()
        and (ors_ed / "Template.omochi").is_file()
        and ((unity / "Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/OutfitRetargetingSystem.exe").is_file()
             or (ors_ed / "OutfitRetargetingSystem.exe").is_file())
    )
    status = {
        "unity_project": str(unity),
        "unity_editor": ed_path,
        "unity_editor_error": ed_error,
        "platform_support": platform_support,
        "vpm_repositories": list(VPM_REPOSITORIES),
        "vpm_missing": missing,
        "vpm_ok": len(missing) == 0,
        "mochifitter_core_installed": mf_core,
        "ok": len(missing) == 0 and ed_error is None,
    }
    print(json.dumps(status, ensure_ascii=False, indent=2), flush=True)
    return status["ok"]


def record_checkpoint_failure_snapshot(unity, cp_dir):
    manifest_path = safe(cp_dir, "manifest.json")
    if not manifest_path.is_file():
        return
    manifest = read_json(manifest_path)
    # The first snapshot is the recovery boundary. Never bless later edits by
    # replacing it after a retry detects a mismatch.
    if manifest.get("failure_snapshot") is not None:
        return
    tracked = {entry["relative_path"] for entry in manifest.get("entries", [])}
    tracked.update(_unity_output_dir_files(unity, manifest["selection_id"]))
    manifest["failure_snapshot"] = {
        rel: _entry_disk_state(unity, rel) for rel in sorted(tracked)
    }
    save(manifest_path, manifest)


def cleanup_checkpoint(cp_dir):
    if cp_dir.exists():
        if not no_links(cp_dir):
            raise ValueError("Linked checkpoint directory")
        shutil.rmtree(cp_dir)


def restore_checkpoint(
    unity,
    cp_dir,
    *,
    allow_import_rollback=True,
    allow_unity_rollback=True,
    reference_end_ns=None,
):
    manifest_path = safe(cp_dir, "manifest.json")
    if not manifest_path.is_file():
        return False
    manifest = read_json(manifest_path)
    manifest_mtime_ns = manifest_path.stat().st_mtime_ns
    failure_snapshot = manifest.get("failure_snapshot")
    has_failure_snapshot = isinstance(failure_snapshot, dict)
    if has_failure_snapshot:
        for rel, snap in failure_snapshot.items():
            curr = _entry_disk_state(unity, rel)
            if (curr["exists"], curr["is_dir"], curr["sha256"]) != (
                snap.get("exists"), snap.get("is_dir"), snap.get("sha256")
            ):
                raise CheckpointUserModifiedError(
                    "失敗後に利用者がファイルを変更したため復元を停止しました: " + rel
                )
    # Unity may serialize a just-imported YAML asset differently from the raw
    # package bytes. After a failed attempt, the recorded disk snapshot is the
    # authoritative guard against later user edits.
    if manifest.get("import_completed") and not has_failure_snapshot:
        for entry in manifest.get("entries", []):
            if entry.get("scope") != "import":
                continue
            rel = entry["relative_path"]
            curr = _entry_disk_state(unity, rel)
            if entry.get("is_dir"):
                if not (curr["exists"] and curr["is_dir"]):
                    raise CheckpointUserModifiedError(
                        "失敗後にインポート済みフォルダが変更・削除されたため停止しました: " + rel
                    )
            elif entry.get("expected_after_sha256"):
                if not (
                    curr["exists"] and not curr["is_dir"]
                    and curr["sha256"] == entry["expected_after_sha256"]
                ):
                    raise CheckpointUserModifiedError(
                        "失敗後にインポート済みアセットが変更されたため停止しました: " + rel
                    )

    for entry in manifest.get("entries", []):
        rel = entry["relative_path"]
        curr = _entry_disk_state(unity, rel)
        if entry.get("existed_before") and not entry.get("is_dir") and curr["exists"]:
            if (
                curr["sha256"] != entry.get("before_sha256")
                and curr["sha256"] != entry.get("expected_after_sha256")
                and not has_failure_snapshot
            ):
                raise CheckpointUserModifiedError(
                    "変更前の対象ファイルに外部編集を検知したため停止しました: " + rel
                )
        elif (
            not entry.get("existed_before")
            and curr["exists"]
            and not curr["is_dir"]
            and not has_failure_snapshot
        ):
            if entry.get("scope") == "import" and not manifest.get("import_completed"):
                if (
                    curr["sha256"] != entry.get("expected_after_sha256")
                    and curr["mtime_ns"] is not None
                    and curr["mtime_ns"] > manifest_mtime_ns + 2_000_000_000
                ):
                    raise CheckpointUserModifiedError(
                        "中断後に新しいファイル変更を検知したため停止しました: " + rel
                    )
            elif entry.get("scope") == "unity_output" and reference_end_ns is not None:
                if curr["mtime_ns"] is not None and curr["mtime_ns"] > reference_end_ns + 2_000_000_000:
                    raise CheckpointUserModifiedError(
                        "失敗後に生成出力への変更を検知したため停止しました: " + rel
                    )

    scopes = set()
    if allow_import_rollback and not manifest.get("import_completed"):
        scopes.add("import")
    if allow_unity_rollback:
        scopes.add("unity_output")

    # Remove incomplete derived materials and MochiFitter outputs created during an unfinished Unity run.
    if "unity_output" in scopes:
        mat_entry = next(
            (e for e in manifest.get("entries", [])
             if e.get("scope") == "unity_output"
             and e.get("relative_path") == f"Assets/KaihenFactory/Materials/{manifest['selection_id']}"),
            None,
        )
        if mat_entry is not None and not mat_entry.get("existed_before"):
            mat_rels = _unity_output_dir_files(unity, manifest["selection_id"])
            for rel in sorted(mat_rels, key=lambda p: (len(Path(p).parts), p), reverse=True):
                p = safe(unity, rel)
                if p.is_file():
                    p.unlink(missing_ok=True)
                elif p.is_dir():
                    try:
                        p.rmdir()
                    except OSError:
                        pass

    restore_entries = [e for e in manifest.get("entries", []) if e.get("scope") in scopes]
    for entry in sorted(
        restore_entries,
        key=lambda e: (-len(Path(e["relative_path"]).parts), bool(e.get("is_dir")), e["relative_path"]),
    ):
        rel = entry["relative_path"]
        target = safe(unity, rel)
        if entry.get("existed_before"):
            if entry.get("is_dir"):
                target.mkdir(parents=True, exist_ok=True)
            elif entry.get("backup_file"):
                backup = safe(cp_dir, entry["backup_file"])
                write_atomic(target, backup.read_bytes())
        else:
            if not target.exists():
                continue
            if not no_links(target):
                raise ValueError("Link in checkpoint restore target: " + rel)
            if entry.get("is_dir") and target.is_dir():
                try:
                    target.rmdir()
                except OSError:
                    pass
            elif target.is_file():
                target.unlink(missing_ok=True)
    cleanup_checkpoint(cp_dir)
    return True


def _code_fingerprint():
    files = [
        Path(__file__),
        Path(__file__).with_name("unitypackage.py"),
        ROOT / "unity/Editor/Batch.cs",
        ROOT / "unity/package.json",
    ]
    for directory in ("models", "macros"):
        dbt_dir = ROOT / "dbt" / directory
        if dbt_dir.is_dir():
            files.extend(sorted(p for p in dbt_dir.rglob("*") if p.is_file() and p.suffix in (".sql", ".yml", ".yaml")))
    items = []
    for p in files:
        if p.is_file():
            items.append((p.relative_to(ROOT).as_posix(), hash_file(p).hex()))
    return digest(json.dumps(items, sort_keys=True).encode())


def _assets_tree_stamp(unity):
    assets = unity / "Assets"
    if not assets.is_dir() or not no_links(assets):
        return ""
    rows = []
    stack = [assets]
    while stack:
        current = stack.pop()
        with os.scandir(current) as it:
            for entry in it:
                st = entry.stat(follow_symlinks=False)
                is_dir = entry.is_dir(follow_symlinks=False)
                rel = Path(entry.path).relative_to(unity).as_posix()
                rows.append((rel, is_dir, 0 if is_dir else st.st_size, 0 if is_dir else st.st_mtime_ns))
                if is_dir:
                    stack.append(Path(entry.path))
    rows.sort()
    return digest(json.dumps(rows, separators=(",", ":")).encode())


def _unity_license_stamp():
    candidates = []
    if os.name == "nt":
        prog = os.environ.get("PROGRAMDATA", "C:/ProgramData")
        local_app = os.environ.get("LOCALAPPDATA", "")
        appdata = os.environ.get("APPDATA", "")
        candidates.append(Path(prog) / "Unity/Unity_lic.ulf")
        if local_app:
            candidates.append(Path(local_app) / "Unity/licenses")
        if appdata:
            candidates.append(Path(appdata) / "UnityHub/licenseVerification.json")
    else:
        candidates.extend([
            Path.home() / ".local/share/unity3d/Unity/Unity_lic.ulf",
            Path("/Library/Application Support/Unity/Unity_lic.ulf"),
        ])
    stamps = []
    for p in candidates:
        if p.is_file():
            st = p.stat()
            stamps.append([str(p), "file", st.st_size, st.st_mtime_ns])
        elif p.is_dir():
            children = sorted((c.name, c.stat().st_size, c.stat().st_mtime_ns) for c in p.iterdir() if c.is_file())
            stamps.append([str(p), "dir", children])
        else:
            stamps.append([str(p), "missing"])
    return digest(json.dumps(stamps, sort_keys=True).encode())


def _unity_editor_stamp(unity):
    try:
        ed = editor(unity)
        st = ed.stat()
        return [str(ed), st.st_size, st.st_mtime_ns]
    except (OSError, ValueError):
        return "missing"


def _project_manifests_stamp(unity):
    items = []
    for rel in (
        "ProjectSettings/ProjectVersion.txt",
        "Packages/manifest.json",
        "Packages/packages-lock.json",
        "Packages/vpm-manifest.json",
        "Library/KaihenFactory/embedded-package.json",
    ):
        p = unity / rel
        items.append((rel, hash_file(p).hex() if p.is_file() else None))
    return digest(json.dumps(items, sort_keys=True).encode())


def compute_condition_hash(
    unity,
    db_dir,
    lookup_dependencies,
    *,
    selection_id,
    request_hash,
    stage,
    error_code,
    target_guid=None,
    missing_guids=(),
):
    dep_targets = sorted({g for g in (missing_guids or ()) if g} | ({target_guid} if target_guid else set()))
    dep_resolution = {}
    if lookup_dependencies is not None and dep_targets:
        for guid in dep_targets:
            try:
                dep_resolution[guid] = [list(row) for row in lookup_dependencies(guid)]
            except Exception:
                dep_resolution[guid] = []
    products_stamp = None
    if db_dir is not None:
        products_ndjson = safe(db_dir, "sources/products.ndjson")
        if products_ndjson.is_file():
            products_stamp = hash_file(products_ndjson).hex()
    payload = {
        "selection_id": selection_id,
        "request_hash": request_hash,
        "stage": stage,
        "error_code": error_code,
        "target_guid": target_guid,
        "missing_guids": list(sorted(set(missing_guids or ()))),
        "code_fingerprint": _code_fingerprint(),
        "unity_lock_present": (unity / "Temp/UnityLockfile").exists(),
        "unity_editor": _unity_editor_stamp(unity),
        "unity_license": _unity_license_stamp(),
        "platform_support": check_platform_support_for_unity(unity),
        "project_manifests": _project_manifests_stamp(unity),
        "products_stamp": products_stamp,
        "assets_stamp": _assets_tree_stamp(unity),
        "dependency_lookup": dep_resolution,
    }
    return digest(json.dumps(payload, sort_keys=True, separators=(",", ":")).encode())


def _referenced_by_rows(referenced_by):
    if not referenced_by:
        return []
    return [
        {"guid": guid, "referrers": sorted(set(paths))}
        for guid, paths in sorted(referenced_by.items())
    ]


def classify_runtime_error(stage, exc, message):
    if isinstance(exc, ImportDependencyError):
        return {
            "error_code": exc.error_code,
            "target_guid": exc.target_guid,
            "missing_guids": exc.missing_guids,
            "script_guids": getattr(exc, "strict_guids", []),
            "referenced_by": _referenced_by_rows(exc.referenced_by),
            "missing_prerequisites": exc.missing_prerequisites,
            "resume_condition": exc.resume_condition,
        }
    if isinstance(exc, CheckpointUserModifiedError):
        return {
            "error_code": "checkpoint_user_modified",
            "missing_prerequisites": [{
                "kind": "checkpoint_user_modified",
                "target": None,
                "summary": str(exc),
                "referrers": [],
            }],
            "resume_condition": "失敗後に利用者が変更したファイルをUnityで確認・整理してから再実行してください。",
        }
    low = (message or "").lower()
    if "close unity editor first" in low:
        return {
            "error_code": "unity_editor_open",
            "missing_prerequisites": [{
                "kind": "unity_lock",
                "target": "Temp/UnityLockfile",
                "summary": "Unity Editor が起動中です（Temp/UnityLockfile が存在）",
                "referrers": [],
            }],
            "resume_condition": "Unity Editor を閉じてから再実行してください。",
        }
    if "no valid unity editor license" in low or "license is not active" in low:
        return {
            "error_code": "unity_license_inactive",
            "missing_prerequisites": [{
                "kind": "unity_license",
                "target": "UnityHub",
                "summary": "Unity Editor のライセンスが未認証・非アクティブです",
                "referrers": [],
            }],
            "resume_condition": "Unity Hub でライセンスを有効化・ログインしてから再実行してください。",
        }
    if "matching unity executable not found" in low:
        return {
            "error_code": "unity_editor_missing",
            "missing_prerequisites": [{
                "kind": "unity_editor",
                "target": "config.json",
                "summary": "一致する Unity Editor 実行ファイルが見つかりません",
                "referrers": [],
            }],
            "resume_condition": "Unity 2022.3.22f1 を導入するか config.json の unity_editor を設定してから再実行してください。",
        }
    if "existing partial output" in low or "existing output" in low:
        return {
            "error_code": "output_conflict",
            "missing_prerequisites": [{
                "kind": "output_conflict",
                "target": None,
                "summary": str(exc),
                "referrers": [],
            }],
            "resume_condition": "既存の部分生成物・出力ファイルを確認・整理してから再実行してください。",
        }
    if stage == "VPM依存・Unity拡張の準備":
        return {
            "error_code": "vpm_dependency_error",
            "missing_prerequisites": [{
                "kind": "vpm_dependency",
                "target": "Packages/vpm-manifest.json",
                "summary": str(exc),
                "referrers": [],
            }],
            "resume_condition": "Unity を閉じた状態で VPM 依存とネットワーク接続を確認し、再同期してください。",
        }
    if stage == "Unity Batchmode":
        return {
            "error_code": "unity_batchmode_failed",
            "missing_prerequisites": [{
                "kind": "unity_batchmode",
                "target": None,
                "summary": message,
                "referrers": [],
            }],
            "resume_condition": "Unity Batchmode の診断ログを確認して原因を解消してから再実行してください。",
        }
    return {
        "error_code": "kaihen_error",
        "missing_prerequisites": [{
            "kind": "runtime_error",
            "target": None,
            "summary": message,
            "referrers": [],
        }],
        "resume_condition": "原因を解消してから「保存済みを再開」で再実行してください。",
    }


def _unpack_issue_row(row):
    if len(row) == 5:
        issue_id, event_id, stage, error_code, missing_guids = row
        return issue_id, event_id, stage, error_code, missing_guids or (), None, None, None
    issue_id, event_id, stage, error_code, missing_guids, target_guid, condition_hash, resume_condition = row[:8]
    return issue_id, event_id, stage, error_code, missing_guids or (), target_guid, condition_hash, resume_condition


def run(
    booth,
    unity,
    data,
    lookup_dependencies,
    lookup_issues,
    lookup_update,
    *,
    db_dir=None,
    lookup_existing_provenance=None,
    lookup_mochifitter=None,
):
    import datetime as dt
    active = safe(data, "active-attempt.json")
    response = safe(data, "batch-result.json")
    def attempt_logs(attempt):
        return safe(unity, ".kaihenfactory/logs/" + str(uuid.UUID(attempt["attempt_id"])))

    def problem(attempt, kind, message, stage=None, **details):
        path = safe(unity, ".kaihenfactory/events/" + str(uuid.UUID(attempt["attempt_id"])) + ".json")
        if not path.exists():
            logs = attempt_logs(attempt)
            source = str(logs) if any(safe(logs, name).is_file()
                                     for name in ("unity.log", "launcher.log")) else None
            effective_stage = stage or attempt.get("stage", "kaihen")
            if "condition_hash" not in details:
                details["condition_hash"] = compute_condition_hash(
                    unity,
                    db_dir,
                    lookup_dependencies,
                    selection_id=attempt["selection_id"],
                    request_hash=attempt["request_hash"],
                    stage=effective_stage,
                    error_code=details.get("error_code"),
                    target_guid=details.get("target_guid"),
                    missing_guids=details.get("missing_guids") or (),
                )
            save(path, {**attempt, "schema_version": 1, "event_id": attempt["attempt_id"], "event_type": kind,
                        "occurred_at": dt.datetime.now(dt.timezone.utc).isoformat(),
                        "stage": effective_stage, "symptom": message,
                        "source": source, **details})
            if source is not None:
                print("診断ログの保存先:", source, file=sys.stderr, flush=True)
    def record_import_warning(attempt, warning):
        event_id = str(uuid.uuid4())
        error_code = warning["error_code"]
        missing = warning.get("guids", [])
        referenced_by_rows = []
        if error_code == "missing_non_script_dependency_guids":
            ref_map = warning.get("referenced_by", {})
            referenced_by_rows = _referenced_by_rows(ref_map)
            details = "; ".join(
                guid + " <- " + ", ".join(ref_map.get(guid, ()))
                for guid in missing
            )
            symptom = f"Missing dependency GUIDs ({len(missing)}): {details}"
        elif error_code == "existing_yaml_asset_reused":
            reused = warning["reused_assets"]
            details = "; ".join(
                f"{asset['guid']} <- {asset['path']} ({asset['importer']})" for asset in reused
            )
            symptom = f"同一GUID・パス・Importerの既存YAMLアセットを再利用しました ({len(reused)}): {details}"
        else:
            raise ValueError("Unknown import warning: " + str(error_code))
        path = safe(unity, ".kaihenfactory/events/" + event_id + ".json")
        payload = {
            "schema_version": 1,
            "event_id": event_id,
            "event_type": "warning",
            "attempt_id": attempt["attempt_id"],
            "selection_id": attempt["selection_id"],
            "request_hash": attempt["request_hash"],
            "occurred_at": dt.datetime.now(dt.timezone.utc).isoformat(),
            "stage": "BOOTH資産の取り込み",
            "symptom": symptom,
            "error_code": error_code,
            "missing_guids": missing,
            "source": "unitypackage_import_warning",
        }
        if referenced_by_rows:
            payload["referenced_by"] = referenced_by_rows
        save(path, payload)
        if error_code == "missing_non_script_dependency_guids":
            print(f"warning: {len(missing)} non-script dependency GUID(s) recorded", flush=True)
        else:
            print(f"warning: {len(warning['reused_assets'])} existing YAML asset(s) reused; local files preserved",
                  flush=True)
    def resolve_previous(attempt, result_path):
        resolved = False
        for row_issue in lookup_issues(attempt["selection_id"], attempt["request_hash"]):
            issue_id, event_id, *_ = _unpack_issue_row(row_issue)
            event = str(uuid.uuid4())
            save(safe(unity, ".kaihenfactory/events/" + event + ".json"), {
                "schema_version": 1, "event_id": event, "event_type": "resolution",
                "occurred_at": dt.datetime.now(dt.timezone.utc).isoformat(),
                "selection_id": attempt["selection_id"], "request_hash": attempt["request_hash"],
                "issue_id": issue_id, "occurrence_event_id": event_id,
                "resolution": "同じ選択からPrefabとCAU設定を生成しました。",
                "resolution_result": "success", "source": "completed_batch",
                "evidence": str(result_path.relative_to(unity)) + " / attempt " + attempt["attempt_id"]})
            resolved = True
        return resolved
    changed = False
    if active.exists():
        if (unity / "Temp/UnityLockfile").exists():
            print("blocked: close Unity before recovering the interrupted operation", file=sys.stderr)
            return False
        old = read_json(active)
        old_cp = checkpoint_dir(unity, old["attempt_id"])
        result = safe(unity, ".kaihenfactory/results/" + identity(old) + ".json")
        if not result.exists():
            try:
                request = read_json(safe(unity, ".kaihenfactory/requests/" + identity(old) + ".json"))
                if request.get("decision") != "accepted" or request_hash(request) != old["request_hash"]:
                    raise ValueError("Original selection changed")
                save(result, completed_batch(unity, response, old))
                cleanup_checkpoint(old_cp)
                resolve_previous(old, result)
                changed = True
                print("recovered:", identity(old), "CAU registered")
            except (OSError, ValueError, KeyError, TypeError) as exc:
                old_logs = attempt_logs(old)
                ref_end = None
                for log_name in ("unity.log", "launcher.log"):
                    log_file = safe(old_logs, log_name)
                    if log_file.is_file():
                        ref_end = max(ref_end or 0, log_file.stat().st_mtime_ns)
                if old_cp.exists():
                    try:
                        restore_checkpoint(unity, old_cp, reference_end_ns=ref_end)
                    except CheckpointUserModifiedError as cp_exc:
                        problem(
                            old,
                            "crash",
                            "Interrupted operation stopped fail-closed; user modified target files: " + str(cp_exc),
                            **classify_runtime_error(old.get("stage", "kaihen"), cp_exc, str(cp_exc)),
                        )
                        active.unlink()
                        return False
                    problem(
                        old,
                        "crash",
                        "Interrupted operation; incomplete changes restored from checkpoint: " + str(exc),
                        error_code="interrupted_attempt",
                        resume_condition="中断前の未完了変更を復元しました。内容を確認してから「保存済みを再開」で再試行してください。",
                    )
                else:
                    problem(old, "crash", "Interrupted operation; preserve partial output: " + str(exc))
        else:
            if read_json(result).get("request_hash") != old["request_hash"]:
                problem(old, "crash", "Recorded result does not match interrupted operation; preserve output")
            cleanup_checkpoint(old_cp)
        active.unlink()
    requests = list(history_rows(safe(unity, ".kaihenfactory/requests")))
    accepted = [r for r in requests if r.get("decision") == "accepted"]
    superseded = {r.get("supersedes_selection_id") for r in requests
                  if r.get("decision") in ("accepted", "cancelled")}
    failed = False
    deployed = False
    for row in accepted:
        id_ = identity(row)
        if id_ in superseded:
            continue
        result_path = safe(unity, ".kaihenfactory/results/" + id_ + ".json")
        attempt = {"attempt_id": str(uuid.uuid4()), "selection_id": id_, "request_hash": request_hash(row)}
        cp_dir = checkpoint_dir(unity, attempt["attempt_id"])
        stage = "入力確認"
        unity_log = None
        try:
            output, cau = output_paths(id_)
            if result_path.exists():
                result = read_json(result_path)
                if (result.get("request_hash") != attempt["request_hash"] or result.get("state") != "cau_registered"
                    or not safe(unity, output).is_file() or not safe(unity, output + ".meta").is_file()
                    or not current_cau_present(unity, result)):
                    raise ValueError("Recorded output changed or missing; reconcile manually")
                result_attempt = {
                    "attempt_id": str(uuid.UUID(result.get("attempt_id", ""))),
                    "selection_id": id_,
                    "request_hash": attempt["request_hash"],
                }
                changed = resolve_previous(result_attempt, result_path) or changed
                continue
            open_issues = lookup_issues(id_, attempt["request_hash"])
            blocking = []
            for row_issue in open_issues:
                _, _, issue_stage, err_code, missing_g, tgt_guid, cond_hash, resume_cond = _unpack_issue_row(row_issue)
                if cond_hash:
                    current_cond = compute_condition_hash(
                        unity,
                        db_dir,
                        lookup_dependencies,
                        selection_id=id_,
                        request_hash=attempt["request_hash"],
                        stage=issue_stage,
                        error_code=err_code,
                        target_guid=tgt_guid,
                        missing_guids=missing_g,
                    )
                    if current_cond == cond_hash:
                        blocking.append((err_code, cond_hash, resume_cond))
            if blocking:
                failed = True
                err_code, cond_hash, resume_cond = blocking[0]
                print(
                    f"blocked: {id_} unresolved prerequisite unchanged ({err_code or 'error'}, {cond_hash[:8]}): "
                    f"{resume_cond or '前提条件を解消してから同じ選択を再実行してください'}",
                    file=sys.stderr,
                    flush=True,
                )
                continue
            if open_issues:
                print(
                    f"retry: {id_} prerequisite state changed; retrying ({len(open_issues)} open issue(s))",
                    flush=True,
                )
            blueprint_id = lookup_update(row) if row.get("upload_mode") == "update" else None
            job = job_for(row, attempt, blueprint_id)
            for relative in (output, cau):
                target = safe(unity, relative)
                if target.exists() or Path(str(target) + ".meta").exists():
                    raise ValueError("Existing partial output; reconcile manually, never overwrite")
            if (unity / "Temp/UnityLockfile").exists():
                raise ValueError("Close Unity Editor first")
            stage = "Unityの起動条件"
            executable = editor(unity)
            platform_support = check_platform_support(executable)
            missing_platforms = [p for p in job["platforms"] if not platform_support.get(p, False)]
            if missing_platforms:
                raise ImportDependencyError(
                    "Missing Unity Build Support for platform(s): " + ", ".join(missing_platforms),
                    error_code="missing_unity_build_support",
                    missing_prerequisites=[{
                        "kind": "unity_build_support",
                        "target": plat,
                        "summary": f"Unity {plat} Build Support が未導入です",
                        "referrers": [],
                    } for plat in missing_platforms],
                    resume_condition=(
                        "Unity Hub から対象エディタの "
                        + ", ".join(p.upper() for p in missing_platforms)
                        + " Build Support をインストールしてから再試行してください。"
                    ),
                )
            save(active, attempt)
            if not deployed:
                stage = "VPM依存・Unity拡張の準備"
                deploy(unity, data)
                deployed = True
            stage = "BOOTH資産の取り込み"
            imports = []
            refs = [(row["avatar_product_key"], row["avatar_prefab_guid"], row.get("avatar_package"))]
            refs.extend((item["product_key"], item["prefab_guid"], item.get("package")) for item in row["items"])
            for key, guid, package in refs:
                if package is None:
                    continue
                source = package.get("source")
                expected = package.get("sha256")
                if (not isinstance(source, str) or not isinstance(expected, str)
                    or not re.fullmatch(r"[0-9a-f]{64}", expected)
                    or not re.fullmatch(r"local:b[0-9]+", key)
                    or not source.startswith(key.removeprefix("local:") + "/")
                    or Path(source).is_absolute() or ".." in Path(source).parts):
                    raise ValueError("Selected package does not belong to its product")
                imports.append((source, guid, expected))

            def snapshot_import_plan(plan_items):
                if not plan_items:
                    return
                targets = []
                for dest, dest_meta, source, meta_bytes in plan_items:
                    rel_dest = dest.relative_to(unity).as_posix()
                    rel_meta = dest_meta.relative_to(unity).as_posix()
                    targets.append({
                        "relative_path": rel_dest,
                        "is_dir": source is None,
                        "expected_after_sha256": None if source is None else hash_file(source).hex(),
                    })
                    targets.append({
                        "relative_path": rel_meta,
                        "is_dir": False,
                        "expected_after_sha256": digest(meta_bytes),
                    })
                create_checkpoint(unity, cp_dir, attempt, "import", targets)

            if job.get("fit_mode") == "mochifitter" and lookup_mochifitter is not None:
                mf_specs = lookup_mochifitter(
                    job.get("source_character", ""),
                    job.get("target_character", ""),
                    job.get("profile_id"),
                )
                if mf_specs:
                    print(
                        "KAIHEN_PROGRESS: MochiFitter変換設定・本体を安全取り込み中: "
                        + ", ".join(src for src, _ in mf_specs),
                        flush=True,
                    )
                    mf_warnings = import_mochifitter_packages(
                        booth,
                        unity,
                        data,
                        mf_specs,
                        lookup_dependencies,
                        before_write=snapshot_import_plan,
                        lookup_existing_provenance=lookup_existing_provenance,
                    )
                    for warning in mf_warnings:
                        record_import_warning(attempt, warning)

            import_warnings = import_prefabs(
                booth,
                unity,
                data,
                imports,
                lookup_dependencies,
                before_write=snapshot_import_plan,
                lookup_existing_provenance=lookup_existing_provenance,
            )
            if cp_dir.exists():
                mark_checkpoint_import_complete(cp_dir)
            for warning in import_warnings:
                record_import_warning(attempt, warning)
            response.unlink(missing_ok=True)
            save(safe(data, "upload-request.json"), job)
            stage = "Unity Batchmode"
            attempt["stage"] = stage
            save(active, attempt)
            unity_targets = [
                {"relative_path": "Assets/KaihenFactory", "is_dir": True},
                {"relative_path": "Assets/KaihenFactory.meta", "is_dir": False},
                {"relative_path": "Assets/KaihenFactory/Prefabs", "is_dir": True},
                {"relative_path": "Assets/KaihenFactory/Prefabs.meta", "is_dir": False},
                {"relative_path": "Assets/KaihenFactory/Materials", "is_dir": True},
                {"relative_path": "Assets/KaihenFactory/Materials.meta", "is_dir": False},
                {"relative_path": f"Assets/KaihenFactory/Materials/{id_}", "is_dir": True},
                {"relative_path": f"Assets/KaihenFactory/Materials/{id_}.meta", "is_dir": False},
                {"relative_path": output, "is_dir": False},
                {"relative_path": output + ".meta", "is_dir": False},
                {"relative_path": "Assets/Uploader", "is_dir": True},
                {"relative_path": "Assets/Uploader.meta", "is_dir": False},
                {"relative_path": "Assets/Uploader/KaihenFactory", "is_dir": True},
                {"relative_path": "Assets/Uploader/KaihenFactory.meta", "is_dir": False},
                {"relative_path": cau, "is_dir": False},
                {"relative_path": cau + ".meta", "is_dir": False},
            ]
            if job.get("fit_mode") == "mochifitter":
                unity_targets.extend([
                    {"relative_path": "Assets/OutfitRetargetingSystem", "is_dir": True},
                    {"relative_path": "Assets/OutfitRetargetingSystem.meta", "is_dir": False},
                    {"relative_path": "Assets/OutfitRetargetingSystem/Outputs", "is_dir": True},
                    {"relative_path": "Assets/OutfitRetargetingSystem/Outputs.meta", "is_dir": False},
                ])
            create_checkpoint(unity, cp_dir, attempt, "unity_output", unity_targets)
            logs = attempt_logs(attempt)
            logs.mkdir(parents=True, exist_ok=False)
            unity_log = safe(logs, "unity.log")
            launcher_log = safe(logs, "launcher.log")
            # Keep each failed or interrupted attempt outside Unity's regenerable Library.
            # Launcher output also survives failures before Unity creates its own log.
            with launcher_log.open("xb") as launch:
                batch_cmd = [str(executable), "-batchmode"]
                if os.environ.get("KAIHEN_NOGRAPHICS") == "1":
                    batch_cmd.append("-nographics")
                batch_cmd.extend(["-projectPath", str(unity), "-executeMethod", "KaihenFactory.Batch.Run"])
                if job.get("fit_mode") == "mochifitter":
                    import time
                    cmd = [*batch_cmd, "-logFile", str(unity_log)]
                    proc = subprocess.Popen(cmd, stdout=launch, stderr=subprocess.STDOUT)
                    deadline = time.monotonic() + 360.0
                    aborted_reason = None
                    while proc.poll() is None:
                        if time.monotonic() > deadline:
                            aborted_reason = "Unity Batchmode MochiFitter timed out (360s)"
                            break
                        if unity_log.is_file():
                            try:
                                text = unity_log.read_text(encoding="utf-8", errors="replace")
                                if ("Scripts have compiler errors." in text
                                        or "Aborting batchmode due to" in text
                                        or "executeMethod method 'KaihenFactory.Batch.Run'" in text):
                                    time.sleep(1.5)
                                    if proc.poll() is None:
                                        aborted_reason = "Unity Batchmode aborted during MochiFitter launch"
                                    break
                            except OSError:
                                pass
                        time.sleep(0.5)
                    if aborted_reason is not None and proc.poll() is None:
                        proc.terminate()
                        try:
                            proc.wait(timeout=10)
                        except subprocess.TimeoutExpired:
                            proc.kill()
                            proc.wait()
                        raise RuntimeError(aborted_reason)
                    if proc.returncode:
                        raise subprocess.CalledProcessError(proc.returncode, cmd)
                else:
                    subprocess.run([*batch_cmd, "-quit", "-logFile", str(unity_log)],
                                   stdout=launch, stderr=subprocess.STDOUT, check=True)
            stage = "生成結果の確定"
            save(result_path, completed_batch(unity, response, attempt))
            active.unlink()
            cleanup_checkpoint(cp_dir)
            resolve_previous(attempt, result_path)
            changed = True
            # The durable result is authoritative; successful diagnostics are disposable.
            try:
                unity_log.unlink(missing_ok=True)
                launcher_log.unlink(missing_ok=True)
                logs.rmdir()
            except OSError as cleanup_error:
                print("Unityログの削除に失敗:", cleanup_error, file=sys.stderr)
            print("done:", id_, "CAU registered")
        except CompatibilityUnconfirmed as exc:
            # The immutable request already records this state; do not create another failure event.
            failed = True
            print("stopped:", id_, str(exc), file=sys.stderr, flush=True)
        except Exception as exc:
            failed = True
            message = f"{stage}: {type(exc).__name__}: {exc}"
            if isinstance(exc, subprocess.CalledProcessError):
                message = f"{stage}: 終了コード {exc.returncode}"
                if stage == "Unity Batchmode" and unity_log is not None:
                    details = []
                    if unity_log.is_file():
                        try:
                            with unity_log.open(encoding="utf-8", errors="replace") as log:
                                for line in log:
                                    if re.search(r"error CS[0-9]+|\b[A-Za-z]+Exception:|batchmode.*(?:abort|fail)|fatal error|compilation failed|executeMethod.*(?:not found|failed)|No valid Unity Editor license found|License is not active", line, re.I):
                                        details.append(line.strip()[:500])
                                        details = details[-3:]
                        except OSError as log_error:
                            details.append(f"ログを読めません: {log_error}")
                    if details:
                        message += " / " + " / ".join(details)
                    if not unity_log.is_file():
                        message += " / Unityログ未生成（起動時の出力を参照）"
                else:
                    message += f" / コマンド: {exc.cmd}"
            print("stopped:", id_, message, file=sys.stderr, flush=True)
            if isinstance(exc, MissingDependencies) and exc.warning_guids:
                record_import_warning(attempt, {
                    "error_code": "missing_non_script_dependency_guids",
                    "guids": exc.warning_guids,
                    "referenced_by": exc.warning_referenced_by,
                })
            # Unity may have finished saving before a later process error.
            # Never discard a matching receipt or overwrite a recorded result.
            recovered_batch = False
            if active.exists() and not result_path.exists() and response.is_file():
                try:
                    save(result_path, completed_batch(unity, response, attempt))
                    cleanup_checkpoint(cp_dir)
                    changed = True
                    recovered_batch = True
                    print("recovered:", id_, "CAU registered")
                except (OSError, ValueError, KeyError, TypeError):
                    recovered_batch = False
            if not recovered_batch and cp_dir.exists():
                try:
                    manifest_path = safe(cp_dir, "manifest.json")
                    checkpoint = read_json(manifest_path) if manifest_path.is_file() else {}
                    # Unity can reserialize imported YAML after the archive
                    # hash was recorded. Capture the failed run's disk state
                    # once, then use it to detect any later owner edits.
                    if checkpoint.get("import_completed") and checkpoint.get("failure_snapshot") is None:
                        record_checkpoint_failure_snapshot(unity, cp_dir)
                    restore_checkpoint(unity, cp_dir)
                except CheckpointUserModifiedError as cp_exc:
                    message = (
                        f"{stage}: {type(exc).__name__}: {exc}; "
                        f"checkpoint cleanup safely refused: {cp_exc}"
                    )
            error_details = classify_runtime_error(stage, exc, message)
            problem(attempt, "error", message, stage, **error_details)
            active.unlink(missing_ok=True)
            if stage == "VPM依存・Unity拡張の準備":
                print("共通のVPM依存を復元できないため、残りの予約は未処理のまま保持します。", flush=True)
                break
    if changed:
        print("Unity: Tools > KaihenFactory > Select pending CAU settings")
    if not changed and not failed:
        print("noop")
    return not failed


def vault(unity, target, documents):
    owner = safe(target, ".kaihenfactory-vault.json")
    previous = read_json(owner) if owner.exists() else None
    if previous is None and ((target / "index.md").exists() or (target / "wiki").exists()):
        raise ValueError(f"未管理のVaultを保護して停止しました: {target}")
    if previous is not None and previous.get("unity_project_root") != str(unity):
        raise ValueError(f"Vaultが別のUnityプロジェクトに属します: {target}")
    old = previous.get("files", {}) if previous else {}
    payloads = {relative: text.encode() for relative, text in documents.items()}
    hashes = {relative: digest(payload) for relative, payload in payloads.items()}
    changes = {}
    for relative in sorted(old.keys() | payloads.keys()):
        path = safe(target, relative)
        current_hash = None
        if path.exists():
            current_hash = hash_file(path).hex()
            if relative not in old or current_hash != old[relative]:
                raise ValueError(f"未管理または編集されたVaultファイルを保護して停止しました: {path}")
        if relative in payloads and current_hash != hashes[relative]:
            changes[relative] = payloads[relative]
    for relative, payload in changes.items():
        write_atomic(safe(target, relative), payload)
    resolved_target = target.resolve()
    for relative in sorted(old.keys() - payloads.keys()):
        removed = safe(target, relative)
        removed.unlink(missing_ok=True)
        parent = removed.parent.resolve()
        while parent != resolved_target and parent.is_dir():
            if any(part.startswith(".") for part in parent.relative_to(resolved_target).parts):
                break
            try:
                parent.rmdir()
            except OSError:
                break
            parent = parent.parent
    save(owner, {"unity_project_root": str(unity), "files": hashes})


def _pick_default_prefab(product, *, for_avatar):
    prev = product.get("previous_avatar") if for_avatar else product.get("previous_item")
    if prev and prev.get("guid") and prev.get("source") and prev.get("sha256"):
        return prev["guid"], {"source": prev["source"], "sha256": prev["sha256"]}
    if for_avatar:
        last_av = product.get("last_avatar")
        if last_av and last_av.get("guid") and last_av.get("source") and last_av.get("sha256"):
            return last_av["guid"], {"source": last_av["source"], "sha256": last_av["sha256"]}
    single = product.get("single_prefab")
    if single and single.get("guid") and single.get("source") and single.get("sha256"):
        return single["guid"], {"source": single["source"], "sha256": single["sha256"]}
    best = None
    for pkg in product.get("packages") or []:
        if pkg.get("inspection_error"):
            continue
        for pf in pkg.get("prefabs") or []:
            is_desc = bool(pf.get("has_avatar_descriptor") or pf.get("prefab_role") == "avatar"
                           or pf.get("role_hint") == "descriptor_candidate")
            is_util = pf.get("prefab_role") == "utility"
            rank = (
                0 if (is_desc == for_avatar and not is_util) else (1 if not is_util else 2),
                0 if pf.get("preview_png") else 1,
                pf.get("path") or "",
            )
            if best is None or rank < best[0]:
                best = (rank, pf.get("guid"), {"source": pkg.get("source"), "sha256": pkg.get("sha256")})
    if best is None or not best[1]:
        return None, None
    return best[1], best[2]


def run_propose(booth, unity, data, db_dir, target):
    """Generate deterministic zero-token outfit proposals directly into requests/."""
    from contextlib import closing
    import duckdb

    public_inputs = refresh_locked(booth, unity, data, db_dir, target)
    requests_dir = safe(unity, ".kaihenfactory/requests")
    requests_dir.mkdir(parents=True, exist_ok=True)
    all_requests = list(history_rows(requests_dir, request_source=True))
    superseded_ids = {
        r.get("supersedes_selection_id")
        for r in all_requests
        if r.get("decision") in ("accepted", "rejected", "cancelled") and r.get("supersedes_selection_id")
    }
    active_proposed = [
        r for r in all_requests
        if r.get("decision") == "proposed" and r.get("selection_id") not in superseded_ids
        and not r.get("external_product_id")
    ]
    active_keys = {r.get("proposal_key") for r in active_proposed if r.get("proposal_key")}

    accepted_pairs = set()
    avatar_affinity = {}
    for r in all_requests:
        if (r.get("decision") != "accepted" or r.get("selection_id") in superseded_ids
                or r.get("compatibility_confirmed") is not True
                or r.get("compatibility_source") == "proposal"):
            continue
        av_key = r.get("avatar_product_key")
        if av_key:
            avatar_affinity[av_key] = avatar_affinity.get(av_key, 0) + 1
        for it in r.get("items") or []:
            if av_key and it.get("product_key"):
                accepted_pairs.add((av_key, it["product_key"]))

    rejected_records = {}
    for r in all_requests:
        if r.get("decision") != "rejected":
            continue
        pk = r.get("proposal_key")
        items = r.get("items") or []
        if not pk:
            av_k = r.get("avatar_product_key") or ""
            it_k = (items[0].get("product_key") if items else "") or ""
            fm = r.get("fit_mode") or "native"
            pk = f"{av_k}::{it_k}::{fm}"
        inferred_actionable = bool(items)
        act = r.get("actionable_now")
        rejected_records.setdefault(pk, []).append({
            "condition_hash": r.get("condition_hash"),
            "actionable_now": inferred_actionable if act is None else bool(act),
        })

    db_path = safe(db_dir, "kaihen.duckdb")
    with closing(duckdb.connect(str(db_path))) as db:
        prod_rows = db.execute("""
            select product_key, name, product_id, selection_role, can_select_avatar, can_add_item,
                   image_uri, packages, previous_avatar, last_avatar, previous_item, single_prefab
            from main.mart_products where saved is true
        """).fetchall()
        products_by_key = {
            r[0]: {
                "product_key": r[0], "name": r[1], "product_id": r[2], "selection_role": r[3],
                "can_select_avatar": r[4], "can_add_item": r[5], "image_uri": r[6],
                "packages": r[7], "previous_avatar": r[8], "last_avatar": r[9],
                "previous_item": r[10], "single_prefab": r[11],
            }
            for r in prod_rows
        }
        combos = db.execute("""
            select avatar_product_key, item_product_key,
                   arg_min(compatibility_tier, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end) as tier,
                   arg_min(fit_mode, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end) as fit_mode,
                   arg_min(source_character, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end) as source_char,
                   arg_min(target_character, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end) as target_char,
                   arg_min(profile_id, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end) as profile_id,
                   arg_min(item_package_source, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end) as item_pkg_src,
                   arg_min(item_package_sha256, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end) as item_pkg_sha,
                   arg_min(item_prefab_guid, case compatibility_tier when 'confirmed' then 0 when 'listed' then 1 else 2 end) as item_guid,
                   bool_or(coalesce(mochifitter_profiles_owned, false)) as mf_owned,
                   bool_or(coalesce(source_profile_free, false) and coalesce(target_profile_free, false)) as mf_free
            from main.mart_combinations
            where used_before is false and compatibility_tier in ('listed', 'convertible')
            group by avatar_product_key, item_product_key
            order by avatar_product_key, item_product_key
        """).fetchall()

    owned_signature = digest(json.dumps({
        "owned": sorted(products_by_key.keys()),
        "combos": combos,
        "accepted_pairs": sorted([list(pair) for pair in accepted_pairs]),
        "avatar_affinity": sorted(avatar_affinity.items()),
    }, sort_keys=True).encode())

    condition_hash = owned_signature

    def is_suppressed(proposal_key):
        return any(prev["condition_hash"] == condition_hash for prev in rejected_records.get(proposal_key, ()))

    candidates = []
    seen_combo = set()
    for av_key, it_key, tier, fit_mode, src_char, dst_char, prof_id, it_src, it_sha, it_guid, mf_owned, mf_free in combos:
        if (av_key, it_key) in accepted_pairs:
            continue
        av_prod = products_by_key.get(av_key)
        it_prod = products_by_key.get(it_key)
        if not av_prod or not it_prod or not av_prod["can_select_avatar"] or not it_prod["can_add_item"]:
            continue
        av_guid, av_pkg = _pick_default_prefab(av_prod, for_avatar=True)
        if not av_guid or not av_pkg or not it_guid or not it_src or not it_sha:
            continue
        proposal_key = f"{av_key}::{it_key}::{fit_mode}"
        if proposal_key in active_keys or proposal_key in seen_combo:
            continue
        conv_req = fit_mode == "mochifitter"
        actionable_now = not conv_req or bool(mf_owned)
        if is_suppressed(proposal_key):
            continue
        seen_combo.add(proposal_key)
        affinity = avatar_affinity.get(av_key, 0)
        if not conv_req:
            score = 100.0 + affinity * 5.0 + (10.0 if av_prod.get("single_prefab") else 0.0)
            reason = f"所持アバター向け商品記載の未着用コーデ ({it_prod['name']})"
            caveats = ["Unity適用・見た目確認は未実施です"]
        else:
            score = (80.0 if mf_owned else (65.0 if mf_free else 45.0)) + affinity * 4.0
            reason = f"所持アバター向けMochiFitter変換候補 ({src_char} -> {dst_char})"
            caveats = ["MochiFitter自動変換が必要・見た目/干渉は要確認"]
            if not mf_owned:
                caveats.append("無料プロファイル取得済み確認が必要" if mf_free else "MochiFitterプロファイル所持・費用を確認してください")
        candidates.append({
            "score": round(score, 2),
            "proposal_key": proposal_key,
            "avatar_product_key": av_key,
            "avatar_prefab_guid": av_guid,
            "avatar_package": av_pkg,
            "items": [{
                "product_key": it_key,
                "prefab_guid": it_guid,
                "package": {"source": it_src, "sha256": it_sha},
                "remove_objects": [],
            }],
            "avatar_name": f"{av_prod['name']} + {it_prod['name']}",
            "fit_mode": fit_mode,
            "source_character": src_char if conv_req else None,
            "target_character": dst_char if conv_req else None,
            "profile_id": prof_id if conv_req else None,
            "conversion_required": conv_req,
            "actionable_now": actionable_now,
            "caveats": caveats,
            "proposal_reason": reason,
        })

    candidates.sort(key=lambda c: (-c["score"], c["proposal_key"]))
    slots_left = max(0, 5 - len(active_proposed))
    chosen = []
    used_items = {it.get("product_key") for r in active_proposed for it in (r.get("items") or [])}
    for cand in candidates:
        if len(chosen) >= slots_left:
            break
        it_id = cand["items"][0]["product_key"]
        if it_id in used_items:
            continue
        used_items.add(it_id)
        chosen.append(cand)

    written = 0
    for cand in chosen:
        prop_id = str(uuid.uuid4())
        payload = {
            "selection_id": prop_id,
            "origin": "scheduled",
            "decision": "proposed",
            "avatar_product_key": cand["avatar_product_key"],
            "avatar_prefab_guid": cand["avatar_prefab_guid"],
            "avatar_package": cand["avatar_package"],
            "items": cand["items"],
            "avatar_name": cand["avatar_name"],
            "platforms": ["windows"],
            "visibility": "private",
            "upload_mode": "new",
            "fit_mode": cand["fit_mode"],
            "update_from_selection_id": None,
            "upload_setting_id": None,
            "blueprint_id": None,
            "overrides": [],
            "supersedes_selection_id": None,
            "compatibility_confirmed": False,
            "compatibility_source": "proposal",
            "proposal_key": cand["proposal_key"],
            "proposal_score": cand["score"],
            "conversion_required": cand["conversion_required"],
            "actionable_now": cand["actionable_now"],
            "caveats": cand["caveats"],
            "proposal_reason": cand["proposal_reason"],
            "condition_hash": condition_hash,
        }
        if cand["source_character"]:
            payload["source_character"] = cand["source_character"]
        if cand["target_character"]:
            payload["target_character"] = cand["target_character"]
        if cand["profile_id"]:
            payload["profile_id"] = cand["profile_id"]
        save(safe(requests_dir, prop_id + ".json"), payload)
        written += 1
    if written == 0:
        print(f"noop: {len(active_proposed)} active proposal(s) already up to date", flush=True)
    else:
        print(f"generated: {written} proposal(s)", flush=True)
    return written, public_inputs


if __name__ == "__main__":
    try:
        args = sys.argv[1:]
        if not args or args[-1] in ("-h", "--help"):
            print(
                "Usage: kaihen.py <command> [options]\n"
                "Commands:\n"
                "  refresh-catalog                 Refresh the local catalog and Vault\n"
                "  check-setup [--fix]             Verify (and optionally install/repair) VPM, Unity, and MochiFitter dependencies\n"
                "  propose                         Generate deterministic outfit proposals from owned assets & history\n"
                "  create-avatar [--review]        Create saved avatar modifications\n"
                "  cancel-avatar-request <id>      Cancel an unstarted avatar request\n"
                "Options:\n"
                "  -h, --help                      Show this help without changing local data"
            )
            raise SystemExit(0)
        if args in (["check-setup"], ["check-setup", "--fix"]):
            _, unity, _, _ = paths(create=False)
            data = safe(unity, "Library/KaihenFactory")
            data.mkdir(parents=True, exist_ok=True)
            with writer_lock(safe(data, "writer.lock")):
                ok = run_check_setup(unity, data, fix=("--fix" in args))
            raise SystemExit(0 if ok else 2)
        is_propose = len(args) >= 1 and args[0] == "propose"
        if is_propose and args != ["propose"]:
            raise ValueError("Usage: kaihen.py propose")
        review = args == ["create-avatar", "--review"]
        if review:
            args = ["create-avatar"]
        if args == ["refresh-catalog"]:
            print("KAIHEN_PROGRESS: Unity・Vaultの保存先を準備中", flush=True)
        booth, unity, db_dir, target = paths(create=args == ["refresh-catalog"])
        data = safe(unity, "Library/KaihenFactory")
        data.mkdir(parents=True, exist_ok=True)
        with writer_lock(safe(data, "writer.lock")):
            if len(args) == 2 and args[0] == "cancel-avatar-request":
                cancelled = cancel_pending(unity, data, args[1])
                if cancelled:
                    selection_id, selection_hash, cancellation_id = cancelled
                    resolved = resolve_cancelled_issues(
                        unity, db_dir, selection_id, selection_hash, cancellation_id
                    )
                    if resolved:
                        print(f"resolved {resolved} issue(s): request cancellation recorded", flush=True)
            elif not is_propose and args not in (["create-avatar"], ["refresh-catalog"]):
                raise ValueError("Unknown command")
            ok = True
            public_inputs = None
            if is_propose:
                written, public_inputs = run_propose(booth, unity, data, db_dir, target)
            elif args == ["create-avatar"]:
                # Refresh the existing input catalog before planning, including the
                # migration of older product records without the asset index.
                public_inputs = refresh_locked(booth, unity, data, db_dir, target)
                import duckdb
                # Match the default connection configuration used during refresh; this scope runs SELECTs only.
                with closing(duckdb.connect(str(safe(db_dir, "kaihen.duckdb")))) as db:
                    def lookup_dependencies(guid):
                        return db.execute("""
                            select distinct pkg.source, pkg.sha256
                            from main.mart_products p, unnest(p.packages) as t(pkg),
                                 unnest(pkg.assets) as a(asset)
                            where asset.guid = ? and pkg.inspection_error is null
                            order by pkg.source, pkg.sha256
                        """, [guid]).fetchall()
                    def lookup_issues(selection_id, request_hash):
                        return db.execute("""
                            select i.issue_id, i.last_event_id, i.stage, i.error_code,
                                   i.missing_guids, i.target_guid, i.condition_hash, i.resume_condition
                            from main.mart_issues i
                            where i.state = 'open' and i.event_type in ('error', 'crash')
                              and i.selection_id = ? and i.request_hash = ?
                        """, [selection_id, request_hash]).fetchall()
                    def lookup_existing_provenance(guid, existing_rel):
                        rows = db.execute("""
                            select provenance_summary
                            from main.mart_assets
                            where asset_guid = ?
                        """, [guid]).fetchall()
                        if rows and rows[0][0]:
                            return rows[0][0]
                        pkg_rows = db.execute("""
                            select distinct pkg.source
                            from main.mart_products p, unnest(p.packages) as t(pkg),
                                 unnest(pkg.assets) as a(asset)
                            where a.guid = ? and lower(a.path) = lower(?)
                              and pkg.inspection_error is null
                            order by pkg.source
                        """, [guid, existing_rel]).fetchall()
                        return ", ".join(r[0] for r in pkg_rows) if pkg_rows else None
                    def lookup_update(row):
                        target = row.get("update_from_selection_id")
                        if not isinstance(target, str) or not re.fullmatch(r"[0-9a-fA-F-]{36}", target):
                            raise ValueError("Choose a confirmed local avatar update target")
                        if target == identity(row):
                            raise ValueError("An update cannot target itself")
                        targets = db.execute("""
                            select blueprint_id, pending_updates from main.mart_update_targets
                            where selection_id = ? and avatar_product_key = ?
                        """, [target, row.get("avatar_product_key")]).fetchall()
                        if len(targets) != 1 or targets[0][1] != 1:
                            raise ValueError("Update target is unconfirmed, stale or has conflicting reservations")
                        return targets[0][0]
                    def lookup_mochifitter(src_char, dst_char, profile_id=None):
                        return resolve_mochifitter_package_specs(unity, db, src_char, dst_char, profile_id)
                    ok = run(
                        booth,
                        unity,
                        data,
                        lookup_dependencies,
                        lookup_issues,
                        lookup_update,
                        db_dir=db_dir,
                        lookup_existing_provenance=lookup_existing_provenance,
                        lookup_mochifitter=lookup_mochifitter,
                    )
            refresh_locked(booth, unity, data, db_dir, target, public_inputs)
            if args == ["refresh-catalog"] and not (unity / "Temp/UnityLockfile").exists():
                try:
                    deploy(unity, data)
                except (OSError, ValueError, RuntimeError) as exc:
                    # The published catalog remains usable even if Unity preparation fails.
                    print(f"stopped: Unity・VPMの準備: {exc}", file=sys.stderr, flush=True)
                    ok = False
            if review:
                try:
                    open_review(unity, data)
                except (OSError, ValueError, RuntimeError) as exc:
                    print("KAIHEN_REVIEW_NOTICE: Cannot open Unity for review; open the project manually. " + str(exc))
        # Only the CLI can attest that both publications completed.
        print("KAIHEN_SYNC_COMPLETE", flush=True)
        raise SystemExit(0 if ok else 2)
    except WriterBusy:
        print("blocked: another local writer holds the lock", file=sys.stderr)
        raise SystemExit(75)
    except Exception as exc:
        import traceback
        print(f"stopped: {type(exc).__name__}: {exc}", file=sys.stderr)
        traceback.print_exc()
        raise SystemExit(1)
