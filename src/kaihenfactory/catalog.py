"""Local BOOTH filesystem extraction and dbt catalog publication."""
import hashlib
import json
import os
import re
import sys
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


def fail_walk(error):
    raise error


def extract(booth, sources):
    from unitypackage import list_prefabs
    import tarfile
    products, packages = [], []
    previous = sources / "packages.ndjson"
    old = {}
    if previous.exists():
        for line in previous.read_text(encoding="utf-8").splitlines():
            row = json.loads(line)
            old[(row["product_key"], row["package_path"])] = row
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
        products.append({
            "product_key": key, "booth_folder": folder.name,
            "product_id": None, "name": folder.name, "product_type": None,
            "purchased": None, "saved": bool(files),
            "image_path": images[0].relative_to(booth).as_posix() if images else None,
            "source": folder.name, "sha256": None,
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
                "product_key": key, "package_path": relative, "sha256": digest,
                "source": file.relative_to(booth).as_posix(), "identity": identity,
            })
    ndjson(sources / "products.ndjson", products)
    ndjson(sources / "packages.ndjson", packages)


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


def refresh():
    booth, unity, _vault = paths()
    data = unity / "Library/KaihenFactory"
    data.mkdir(parents=True, exist_ok=True)
    with writer_lock(data / "writer.lock"):
        refresh_locked(booth, unity, data)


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
            if not candidate.resolve().is_relative_to(unity):
                raise ValueError("Unsafe result path")
            for part in (candidate, *candidate.parents):
                if part == unity:
                    break
                if not no_links(part):
                    raise ValueError("Link in result path")
        if row.get("output_prefab_path") == relative and path.is_file() and meta.is_file():
            match = re.search(r"^guid:\s*([0-9a-fA-F]{32})\s*$", meta.read_text(encoding="utf-8"), re.M)
            if match and match.group(1).lower() == str(row.get("output_prefab_guid", "")).lower():
                with path.open("rb") as stream:
                    sha = hashlib.file_digest(stream, "sha256").hexdigest()
        group = row.get("upload_group_path")
        if isinstance(group, str) and re.fullmatch(r"Assets/Uploader/KaihenFactory/Batches/[0-9a-f-]{36}\.asset", group):
            group_path = unity / group
            if (not group_path.resolve().is_relative_to(unity)
                or any(not no_links(part) for part in (group_path, *group_path.parents) if part.is_relative_to(unity) and part != unity)):
                raise ValueError("Unsafe CAU group path")
            if not group_path.is_file():
                group = None
        else:
            group = None
        yield {**row, "current_prefab_sha256": sha, "upload_group_path": group}


def refresh_locked(booth, unity, data):
        sources = data / "sources"
        extract(booth, sources)
        local = unity / ".kaihenfactory"
        if not no_links(local):
            raise ValueError("Unsafe history root")
        requests = history_rows(local / "requests")
        ndjson(sources / "requests.ndjson", [
            {**row, "request_hash": hashlib.sha256(json.dumps(row, ensure_ascii=False, sort_keys=True,
              separators=(",", ":")).encode()).hexdigest()} for row in requests
        ])
        ndjson(sources / "results.ndjson", current_results(unity, local / "results"))
        ndjson(sources / "events.ndjson", history_rows(local / "events"))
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
        with duckdb.connect(str(data / "kaihen.duckdb"), read_only=True) as db:
            cursor = db.execute("""
                select p.*, coalesce(n.package_count, 0) as package_count
                from main.mart_products p
                left join (select product_key, count(*) as package_count
                           from main.mart_unitypackages group by product_key) n using (product_key)
                order by p.product_key
            """)
            names = [column[0] for column in cursor.description]
            products = [dict(zip(names, row)) for row in cursor.fetchall()]
            cursor = db.execute("select product_key, source, sha256, prefabs, inspection_error from main.mart_unitypackages order by product_key, source")
            names = [column[0] for column in cursor.description]
            packages = [dict(zip(names, row)) for row in cursor.fetchall()]
            cursor = db.execute("select * exclude (blueprint_id) from main.mart_uploads order by selection_id, platform")
            names = [column[0] for column in cursor.description]
            uploads = [dict(zip(names, row)) for row in cursor.fetchall()]
            cursor = db.execute("select * from main.mart_issues order by (state = 'open') desc, occurrences desc, issue_id")
            names = [column[0] for column in cursor.description]
            issues = [dict(zip(names, row)) for row in cursor.fetchall()]
        write_atomic(data / "catalog.json", json.dumps(
            {"schema_version": 1, "products": products, "packages": packages, "uploads": uploads, "issues": issues},
            ensure_ascii=False, sort_keys=True, indent=2, default=str,
        ).encode())
        print(f"done: {len(products)} saved folders")


if __name__ == "__main__":
    try:
        refresh()
    except WriterBusy:
        print("blocked: another local writer holds the lock", file=sys.stderr)
        raise SystemExit(75)
    except Exception as exc:
        print(f"stopped: {exc}", file=sys.stderr)
        raise SystemExit(1)
