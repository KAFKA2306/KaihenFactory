"""Prepare accepted prefabs and CAU settings; upload starts in CAU."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import uuid
from catalog import ROOT, WriterBusy, no_links, paths, read_json, write_atomic, writer_lock

PACKAGE = "com.kaihenfactory.avatar"
NAMESPACE = uuid.UUID("57093f0a-11d4-4f99-b680-af85d243326e")


def save(path, value):
    write_atomic(path, json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2).encode())


def digest(value):
    return hashlib.sha256(value).hexdigest()


def safe(root, relative):
    path = root / relative
    if not path.resolve().is_relative_to(root.resolve()):
        raise ValueError("Output outside local root")
    for p in (path, *path.parents):
        if p == root:
            break
        if not no_links(p):
            raise ValueError("Link in managed path")
    return path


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


def deploy(unity, data):
    source = ROOT / "unity"
    expected = read_json(source / "package.json")["vpmDependencies"]
    locked = read_json(safe(unity, "Packages/vpm-manifest.json")).get("locked", {})
    missing = [f"{k} ({v})" for k, v in expected.items()
               if locked.get(k, {}).get("version") != v or not safe(unity, "Packages/" + k + "/package.json").is_file()]
    if missing:
        raise ValueError("Install supported VPM versions first: " + ", ".join(missing))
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
    for relative, payload in files.items():
        path = safe(dest, relative)
        if path.exists() and path.read_bytes() != payload:
            if relative.endswith(".meta") or previous.get(relative) != digest(path.read_bytes()):
                raise ValueError("Local package conflict: " + relative)
    for relative, payload in files.items():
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


def rows(directory):
    if not directory.exists():
        return []
    return [read_json(safe(directory, p.name)) for p in sorted(directory.glob("*.json"))]


def identity(row):
    id_ = row["selection_id"]
    if str(uuid.UUID(id_)) != id_:
        raise ValueError("Invalid selection ID")
    return id_


def job_for(row):
    guid = lambda x: isinstance(x, str) and re.fullmatch("[0-9a-fA-F]{32}", x)
    items = row.get("items") or []
    structural_preview = (row.get("compatibility_source") == "structural_preview"
                          and row.get("compatibility_confirmed") is False)
    if structural_preview and (not isinstance(row.get("avatar_package"), dict)
                               or any(not isinstance(i.get("package"), dict) for i in items)):
        raise ValueError("Preview requires exact saved package references")
    if (row.get("platforms") != ["windows"] or row.get("visibility") != "private" or row.get("upload_mode") != "new"
        or row.get("blueprint_id") or row.get("upload_setting_id") or row.get("overrides")
        or (row.get("compatibility_confirmed") is not True and not structural_preview) or not guid(row.get("avatar_prefab_guid"))
        or not isinstance(row.get("avatar_name"), str) or not row["avatar_name"].strip()
        or not items or any(not guid(i.get("prefab_guid")) or i.get("remove_objects") for i in items)):
        raise ValueError("Only confirmed imported outfits, new private Windows avatar and no overrides supported")
    ids = [i["prefab_guid"].lower() for i in items]
    if len(set(ids)) != len(ids) or row["avatar_prefab_guid"].lower() in ids:
        raise ValueError("Duplicate or self-referential outfit")
    return {"selection_id": identity(row),
            "request_hash": digest(json.dumps(row, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()),
            "avatar_name": row["avatar_name"], "avatar_prefab_guid": row["avatar_prefab_guid"], "item_guids": ids,
            "structural_preview": structural_preview}


def run(booth, unity, data):
    import datetime as dt
    active = safe(data, "active-attempt.json")
    def problem(attempt, kind, message):
        path = safe(unity, ".kaihenfactory/events/" + str(uuid.UUID(attempt["attempt_id"])) + ".json")
        if not path.exists():
            save(path, {**attempt, "schema_version": 1, "event_id": attempt["attempt_id"], "event_type": kind,
                        "occurred_at": dt.datetime.now(dt.timezone.utc).isoformat(), "stage": "kaihen", "symptom": message})
    if (unity / "Temp/UnityLockfile").exists():
        raise ValueError("Close Unity Editor first")
    if active.exists():
        old = read_json(active)
        result = safe(unity, ".kaihenfactory/results/" + identity(old) + ".json")
        if not result.exists() or read_json(result).get("request_hash") != old["request_hash"]:
            problem(old, "crash", "Interrupted operation; preserve any partial output")
        active.unlink()
    accepted = [r for r in rows(safe(unity, ".kaihenfactory/requests")) if r.get("decision") == "accepted"]
    superseded = {r.get("supersedes_selection_id") for r in accepted}
    failed = False
    deployed = False
    changed = False
    for row in accepted:
        id_ = identity(row)
        if id_ in superseded:
            continue
        result_path = safe(unity, ".kaihenfactory/results/" + id_ + ".json")
        attempt = None
        try:
            job = job_for(row)
            output = f"Assets/KaihenFactory/Prefabs/{id_}.prefab"
            cau = f"Assets/Uploader/KaihenFactory/{id_}.asset"
            if result_path.exists():
                result = read_json(result_path)
                if (result.get("request_hash") != job["request_hash"] or result.get("state") != "cau_registered"
                    or not safe(unity, output).is_file() or not safe(unity, cau).is_file()):
                    raise ValueError("Recorded output changed or missing; reconcile manually")
                continue
            for relative in (output, cau):
                target = safe(unity, relative)
                if target.exists() or Path(str(target) + ".meta").exists():
                    raise ValueError("Existing partial output; reconcile manually, never overwrite")
            if (unity / "Temp/UnityLockfile").exists():
                raise ValueError("Close Unity Editor first")
            executable = editor(unity)
            if not deployed:
                deploy(unity, data)
                deployed = True
            attempt = {"attempt_id": str(uuid.uuid4()), "selection_id": id_, "request_hash": job["request_hash"]}
            save(active, attempt)
            from unitypackage import import_prefabs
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
            import_prefabs(booth, unity, data, imports)
            response = safe(data, "batch-result.json")
            response.unlink(missing_ok=True)
            save(safe(data, "upload-request.json"), job)
            subprocess.run([str(executable), "-batchmode", "-nographics", "-projectPath", str(unity),
                            "-executeMethod", "KaihenFactory.Batch.Run", "-quit",
                            "-logFile", str(safe(data, "unity.log"))], check=True)
            result = read_json(response)
            if (result.get("selection_id") != id_ or result.get("request_hash") != job["request_hash"]
                or result.get("state") != "cau_registered" or result.get("output_prefab_path") != output
                or result.get("upload_setting_id") != cau or not result.get("output_prefab_guid")
                or not safe(unity, output).is_file() or not safe(unity, cau).is_file()):
                raise ValueError("Unity returned no matching terminal result")
            save(result_path, result)
            active.unlink()
            changed = True
            print("done:", id_, "CAU registered")
        except Exception as exc:
            failed = True
            print("stopped:", id_, exc, file=sys.stderr)
            if attempt:
                problem(attempt, "error", str(exc))
                active.unlink(missing_ok=True)
    if changed:
        print("Unity: Tools > KaihenFactory > Select pending CAU settings")
    if not changed and not failed:
        print("noop")
    return not failed


def vault(unity, target, data):
    import duckdb
    owner = safe(target, ".kaihenfactory-vault.json")
    previous = read_json(owner) if owner.exists() else None
    if previous is None and ((target / "index.md").exists() or (target / "wiki").exists()):
        raise ValueError("Unowned Vault; choose an empty Vault")
    if previous is not None and previous.get("unity_project_root") != str(unity):
        raise ValueError("Vault belongs to a different Unity project")
    old = previous.get("files", {}) if previous else {}
    with duckdb.connect(str(data / "kaihen.duckdb"), read_only=True) as db:
        documents = dict(db.execute("select path, content from main.mart_vault_files").fetchall())
    for relative in old.keys() | documents.keys():
        path = safe(target, relative)
        if path.exists() and (relative not in old or digest(path.read_bytes()) != old[relative]):
            raise ValueError("Unowned or modified Vault file; preserve it")
    for relative, text in documents.items():
        write_atomic(safe(target, relative), text.encode())
    for relative in old.keys() - documents.keys():
        safe(target, relative).unlink(missing_ok=True)
    save(owner, {"unity_project_root": str(unity),
                 "files": {relative: digest(text.encode()) for relative, text in documents.items()}})


if __name__ == "__main__":
    try:
        from catalog import refresh_locked
        booth, unity, target = paths()
        data = safe(unity, "Library/KaihenFactory")
        data.mkdir(parents=True, exist_ok=True)
        with writer_lock(safe(data, "writer.lock")):
            args = sys.argv[1:]
            if args and args[0] == "import":
                if len(args) not in (2, 3):
                    raise ValueError("Usage: mise run import -- PACKAGE [PREFAB_GUID]")
                from unitypackage import import_prefab
                import_prefab(booth, unity, data, *args[1:])
                raise SystemExit(0)
            if args == ["install"]:
                if (unity / "Temp/UnityLockfile").exists():
                    raise ValueError("Close Unity Editor first")
                deploy(unity, data)
                print("done: local Unity extension installed")
                raise SystemExit(0)
            if args not in ([], ["sync"], ["vault"]):
                raise ValueError("Unknown command")
            ok = run(booth, unity, data) if not args else True
            refresh_locked(booth, unity, data)
            if args != ["sync"] or (target / ".kaihenfactory-vault.json").is_file():
                vault(unity, target, data)
        raise SystemExit(0 if ok else 1)
    except WriterBusy:
        print("blocked: another local writer holds the lock", file=sys.stderr)
        raise SystemExit(75)
    except Exception as exc:
        print("stopped:", exc, file=sys.stderr)
        raise SystemExit(1)
