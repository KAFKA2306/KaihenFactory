"""Local BOOTH filesystem extraction and dbt catalog publication."""
import hashlib
import json
import os
import re
import tempfile
from contextlib import contextmanager
import errno
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
IMAGE_EXTS = {".png", ".jpg", ".jpeg", ".webp", ".gif"}
KEYS = ("BOOTH_ROOT", "UNITY_PROJECT_ROOT", "OBSIDIAN_VAULT_ROOT")


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def write_atomic(path, data):
    if path.exists() and path.read_bytes() == data:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(dir=path.parent, prefix=".kaihen-")
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(name, path)
    finally:
        Path(name).unlink(missing_ok=True)


def ndjson(path, rows):
    write_atomic(path, b"".join(
        (json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n").encode()
        for row in rows
    ))


def paths():
    config = read_json(ROOT / "config.json")
    values = []
    for key in KEYS:
        raw = config.get("paths", {}).get(key)
        if not isinstance(raw, str) or not Path(raw).is_absolute():
            raise ValueError(f"{key}: select an existing absolute directory")
        path = Path(raw).resolve(strict=True)
        if not path.is_dir():
            raise ValueError(f"{key}: not a directory")
        values.append(path)
    for i, left in enumerate([ROOT, *values]):
        for right in [ROOT, *values][i + 1:]:
            if left == right or left in right.parents or right in left.parents:
                raise ValueError("Source checkout, BOOTH, Unity and Vault must be separate directories")
    unity = values[1]
    if not (unity / "Assets").is_dir() or not (unity / "ProjectSettings/ProjectVersion.txt").is_file():
        raise ValueError("UNITY_PROJECT_ROOT is not an existing Unity project")
    if not (unity / "Packages/vpm-manifest.json").is_file():
        raise ValueError("UNITY_PROJECT_ROOT has no VRChat VPM manifest")
    return values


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


def no_links(path):
    return not path.is_symlink() and not getattr(path, "is_junction", lambda: False)()


def safe(root, relative):
    path = root / relative
    if not path.resolve().is_relative_to(root.resolve()):
        raise ValueError("Path outside local root")
    for part in (path, *path.parents):
        if not no_links(part):
            raise ValueError("Link in managed path")
        if part == root:
            break
    return path


def request_hash(row):
    return hashlib.sha256(json.dumps(row, ensure_ascii=False, sort_keys=True,
        separators=(",", ":")).encode()).hexdigest()


def fail_walk(error):
    raise error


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
                select r.id, b.id, b.name, c.name
                from registered_items r
                join booth_items b on b.id = r.booth_item_id
                left join sub_categories c on c.id = b.sub_category
            """).fetchall()
    except sqlite3.Error as exc:
        raise ValueError("Cannot read BOOTH Library Manager metadata; check database location or schema: " + str(exc)) from exc
    result = {}
    for folder, product_id, name, category in rows:
        if not isinstance(folder, str) or not re.fullmatch(r"b[0-9]+", folder):
            continue
        product_id = str(product_id)
        if not re.fullmatch(r"[0-9]+", product_id):
            continue
        record = {"product_id": product_id, "name": name if isinstance(name, str) and name.strip() else folder,
                  "product_type": category if isinstance(category, str) else None}
        if folder in result and result[folder] != record:
            raise ValueError("Conflicting BOOTH Library Manager registration")
        result[folder] = record
    return result


def extract(booth, sources):
    from unitypackage import list_prefabs
    import tarfile
    products = []
    metadata = booth_metadata()
    previous = sources / "products.ndjson"
    old = {}
    # Reuse the former flat cache during the one-time layout migration.
    legacy = sources / "packages.ndjson"
    if legacy.exists():
        for line in legacy.read_text(encoding="utf-8").splitlines():
            row = json.loads(line)
            old[(row["product_key"], row["package_path"])] = row
    if previous.exists():
        for line in previous.read_text(encoding="utf-8").splitlines():
            row = json.loads(line)
            for package in row.get("packages") or []:
                old[(row["product_key"], package["package_path"])] = package
    for folder in sorted(booth.iterdir()):
        if not re.fullmatch(r"b[0-9]+", folder.name) or not no_links(folder) or not folder.is_dir():
            continue
        files = []
        for directory, dirs, names in os.walk(folder, onerror=fail_walk):
            root = Path(directory)
            dirs[:] = sorted(d for d in dirs if no_links(root / d))
            files.extend(root / n for n in sorted(names) if no_links(root / n) and (root / n).is_file())
        key = f"local:{folder.name}"
        images = [p for p in files if p.suffix.lower() in IMAGE_EXTS]
        archives = [p for p in files if p.suffix.lower() == ".unitypackage"]
        packages = []
        products.append({
            "packages": packages,
            "product_key": key, "booth_folder": folder.name,
            "product_id": None, "name": folder.name, "product_type": None,
            **metadata.get(folder.name, {}),
            "purchased": None, "saved": bool(files),
            "image_path": images[0].relative_to(booth).as_posix() if images else None,
            "source": "BLM:registered_items/booth_items/sub_categories" if folder.name in metadata else folder.name, "sha256": None,
        })
        for file in archives:
            relative = file.relative_to(folder).as_posix()
            stat = file.stat()
            old_row = old.get((key, relative), {})
            identity = [stat.st_size, stat.st_mtime_ns, stat.st_ino]
            digest = old_row.get("sha256") if old_row.get("identity") == identity else None
            if not digest:
                with file.open("rb") as stream:
                    digest = hashlib.file_digest(stream, "sha256").hexdigest()
                after = file.stat()
                if [after.st_size, after.st_mtime_ns, after.st_ino] != identity:
                    raise RuntimeError("A package changed during extraction; retry")
            if old_row.get("sha256") == digest and "prefabs" in old_row and not old_row.get("inspection_error"):
                prefabs, error = old_row["prefabs"], None
            else:
                try:
                    prefabs, error = list_prefabs(file), None
                except (tarfile.TarError, OSError, ValueError, UnicodeError) as exc:
                    prefabs, error = [], str(exc)
            after = file.stat()
            if [after.st_size, after.st_mtime_ns, after.st_ino] != identity:
                raise RuntimeError("A package changed during inspection; retry")
            packages.append({
                "prefabs": prefabs, "inspection_error": error,
                "package_path": relative, "sha256": digest,
                "source": file.relative_to(booth).as_posix(), "identity": identity,
            })
    ndjson(sources / "products.ndjson", products)


def history_rows(directory):
    if not directory.exists():
        return []
    if not no_links(directory) or not directory.is_dir():
        raise ValueError("Unsafe history directory")
    rows = []
    for path in sorted(directory.glob("*.json")):
        if not no_links(path) or not path.is_file():
            raise ValueError("Unsafe history file")
        rows.append(read_json(path))
    return rows


def current_results(unity, directory):
    import uuid
    for row in history_rows(directory):
        id_ = row["selection_id"]
        if str(uuid.UUID(id_)) != id_:
            raise ValueError("Invalid result ID")
        relative = f"Assets/KaihenFactory/Prefabs/{id_}.prefab"
        path = unity / relative
        meta = Path(str(path) + ".meta")
        sha = None
        for candidate in (path, meta):
            safe(unity, candidate)
        if row.get("output_prefab_path") == relative and path.is_file() and meta.is_file():
            match = re.search(r"^guid:\s*([0-9a-fA-F]{32})\s*$", meta.read_text(encoding="utf-8"), re.M)
            if match and match.group(1).lower() == str(row.get("output_prefab_guid", "")).lower():
                with path.open("rb") as stream:
                    sha = hashlib.file_digest(stream, "sha256").hexdigest()
        yield {**row, "current_prefab_sha256": sha}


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
        if row.get("event_type") != "upload" or row.get("upload_result") != "success":
            yield row
            continue
        snapshot = row.get("dependencies")
        state = "unknown"
        if isinstance(snapshot, list) and snapshot:
            try:
                recorded = {entry["path"]: entry["sha256"] for entry in snapshot}
                required = {"Packages/manifest.json", "Packages/packages-lock.json",
                            "Packages/vpm-manifest.json", "ProjectSettings/ProjectVersion.txt",
                            f"Assets/KaihenFactory/Prefabs/{row['selection_id']}.prefab.meta",
                            row["upload_setting_id"], row["upload_setting_id"] + ".meta"}
                if (len(recorded) != len(snapshot) or not required <= recorded.keys()
                    or any(not isinstance(v, str) or (v and not re.fullmatch(r"[0-9a-f]{64}", v))
                           for v in recorded.values())):
                    raise ValueError("Incomplete dependency snapshot")
                state = "match" if all(current_hash(p) == h for p, h in recorded.items()) else "changed"
            except (OSError, ValueError, TypeError, KeyError):
                state = "unknown"
        yield {**row, "dependency_state": state}


def refresh_locked(booth, unity, data):
        sources = data / "sources"
        extract(booth, sources)
        local = unity / ".kaihenfactory"
        if not no_links(local):
            raise ValueError("Unsafe history root")
        requests = history_rows(local / "requests")
        ndjson(sources / "requests.ndjson", [
            {**row, "request_hash": request_hash(row)} for row in requests
        ])
        ndjson(sources / "results.ndjson", current_results(unity, local / "results"))
        ndjson(sources / "events.ndjson", current_events(unity, local / "events"))
        os.environ["KAIHEN_DATA_ROOT"] = data.as_posix()
        os.environ["DBT_SEND_ANONYMOUS_USAGE_STATS"] = "false"
        os.environ["DBT_TARGET_PATH"] = str(data / "target")
        os.environ["DBT_LOG_PATH"] = str(data / "logs")
        from dbt.cli.main import dbtRunner
        result = dbtRunner().invoke([
            "run", "--project-dir", str(ROOT / "dbt"),
            "--profiles-dir", str(ROOT / "dbt"),
            "--no-send-anonymous-usage-stats",
        ])
        if not result.success:
            raise RuntimeError(f"dbt stopped: {result.exception or 'model execution failed'}")
        import duckdb
        with duckdb.connect(str(data / "kaihen.duckdb")) as db:
            # The retired table was a derived dbt projection of the same inputs.
            # Drop only after the replacement models have completed successfully.
            db.execute("drop table if exists main.mart_unitypackages")
            cursor = db.execute("select * from main.mart_products order by product_key")
            names = [column[0] for column in cursor.description]
            products = [dict(zip(names, row)) for row in cursor.fetchall()]
            cursor = db.execute("select * exclude (blueprint_id) from main.mart_uploads order by selection_id, platform")
            names = [column[0] for column in cursor.description]
            uploads = [dict(zip(names, row)) for row in cursor.fetchall()]
            cursor = db.execute("select * from main.mart_issues order by (state = 'open') desc, occurrences desc, issue_id")
            names = [column[0] for column in cursor.description]
            issues = [dict(zip(names, row)) for row in cursor.fetchall()]
        write_atomic(data / "catalog.json", json.dumps(
            {"schema_version": 1, "products": products, "uploads": uploads, "issues": issues},
            ensure_ascii=False, sort_keys=True, indent=2, default=str,
        ).encode())
        # Retire only the derived legacy cache, after publication succeeds.
        safe(sources, "packages.ndjson").unlink(missing_ok=True)
        print(f"done: {len(products)} saved folders")

