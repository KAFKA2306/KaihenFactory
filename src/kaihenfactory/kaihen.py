"""Prepare accepted prefabs and CAU settings; upload starts in CAU."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import uuid
from catalog import (ROOT, WriterBusy, no_links, paths, read_json, write_atomic,
                     writer_lock, safe, request_hash, history_rows, refresh_locked)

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
            "request_hash": request_hash(row),
            "avatar_name": row["avatar_name"], "avatar_prefab_guid": row["avatar_prefab_guid"], "item_guids": ids,
            "structural_preview": structural_preview}


def completed_batch(unity, response, attempt):
    result = read_json(response)
    id_ = identity(attempt)
    output = f"Assets/KaihenFactory/Prefabs/{id_}.prefab"
    cau = f"Assets/Uploader/KaihenFactory/{id_}.asset"
    if (result.get("attempt_id") != attempt["attempt_id"]
        or result.get("selection_id") != id_ or result.get("request_hash") != attempt["request_hash"]
        or result.get("state") != "cau_registered" or result.get("output_prefab_path") != output
        or result.get("upload_setting_id") != cau
        or not re.fullmatch(r"[0-9a-f]{32}", str(result.get("output_prefab_guid", "")))):
        raise ValueError("No matching completed Unity batch")
    for relative, field in ((output, "output_sha256"), (output + ".meta", "output_meta_sha256"),
                            (cau, "setting_sha256"), (cau + ".meta", "setting_meta_sha256")):
        with safe(unity, relative).open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != result.get(field):
                raise ValueError("Completed batch output changed; preserve it: " + relative)
    match = re.search(r"^guid:\s*([0-9a-f]{32})\s*$",
                      safe(unity, output + ".meta").read_text(encoding="utf-8"), re.M)
    if not match or match.group(1) != result["output_prefab_guid"]:
        raise ValueError("Completed batch prefab GUID changed")
    return result


def cancel_pending(unity, data, selection_id):
    id_ = identity({"selection_id": selection_id})
    requests = safe(unity, ".kaihenfactory/requests")
    rows = history_rows(requests)
    originals = [row for row in rows if row.get("selection_id") == id_]
    if len(originals) != 1 or originals[0].get("decision") != "accepted":
        raise ValueError("Choose an accepted selection")
    successors = [row for row in rows if row.get("supersedes_selection_id") == id_
                  and row.get("decision") in ("accepted", "cancelled")]
    if successors:
        if len(successors) == 1 and successors[0]["decision"] == "cancelled":
            print("noop: selection already cancelled")
            return
        raise ValueError("Selection already superseded; refresh catalog")
    active = safe(data, "active-attempt.json")
    if active.exists() and read_json(active).get("selection_id") == id_:
        raise ValueError("Recover interrupted operation before cancelling")
    for relative in (f".kaihenfactory/results/{id_}.json",
                     f"Assets/KaihenFactory/Prefabs/{id_}.prefab",
                     f"Assets/Uploader/KaihenFactory/{id_}.asset"):
        if safe(unity, relative).exists() or safe(unity, relative + ".meta").exists():
            raise ValueError("Generated or partial output exists; preserve it")
    if any(event.get("selection_id") == id_ and event.get("event_type") == "upload"
           for event in history_rows(safe(unity, ".kaihenfactory/events"))):
        raise ValueError("Upload history exists; preserve the selection")
    cancel_id = str(uuid.uuid4())
    save(safe(requests, cancel_id + ".json"), {**originals[0], "selection_id": cancel_id,
         "origin": "manual", "decision": "cancelled", "supersedes_selection_id": id_})
    print("done: cancelled", id_)


def run(booth, unity, data):
    import datetime as dt
    active = safe(data, "active-attempt.json")
    response = safe(data, "batch-result.json")
    def problem(attempt, kind, message):
        path = safe(unity, ".kaihenfactory/events/" + str(uuid.UUID(attempt["attempt_id"])) + ".json")
        if not path.exists():
            save(path, {**attempt, "schema_version": 1, "event_id": attempt["attempt_id"], "event_type": kind,
                        "occurred_at": dt.datetime.now(dt.timezone.utc).isoformat(), "stage": "kaihen", "symptom": message})
    if active.exists():
        if (unity / "Temp/UnityLockfile").exists():
            print("blocked: close Unity before recovering the interrupted operation", file=sys.stderr)
            return False
        old = read_json(active)
        result = safe(unity, ".kaihenfactory/results/" + identity(old) + ".json")
        if not result.exists():
            try:
                request = read_json(safe(unity, ".kaihenfactory/requests/" + identity(old) + ".json"))
                if request.get("decision") != "accepted" or request_hash(request) != old["request_hash"]:
                    raise ValueError("Original selection changed")
                save(result, completed_batch(unity, response, old))
                print("recovered:", identity(old), "CAU registered")
            except (OSError, ValueError, KeyError, TypeError) as exc:
                problem(old, "crash", "Interrupted operation; preserve partial output: " + str(exc))
        elif read_json(result).get("request_hash") != old["request_hash"]:
            problem(old, "crash", "Recorded result does not match interrupted operation; preserve output")
        active.unlink()
    requests = history_rows(safe(unity, ".kaihenfactory/requests"))
    accepted = [r for r in requests if r.get("decision") == "accepted"]
    superseded = {r.get("supersedes_selection_id") for r in requests
                  if r.get("decision") in ("accepted", "cancelled")}
    failed = False
    deployed = False
    changed = False
    for row in accepted:
        id_ = identity(row)
        if id_ in superseded:
            continue
        result_path = safe(unity, ".kaihenfactory/results/" + id_ + ".json")
        attempt = {"attempt_id": str(uuid.uuid4()), "selection_id": id_, "request_hash": request_hash(row)}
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
            save(active, attempt)
            if not deployed:
                deploy(unity, data)
                deployed = True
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
            response.unlink(missing_ok=True)
            save(safe(data, "upload-request.json"), {**job, "attempt_id": attempt["attempt_id"]})
            subprocess.run([str(executable), "-batchmode", "-nographics", "-projectPath", str(unity),
                            "-executeMethod", "KaihenFactory.Batch.Run", "-quit",
                            "-logFile", str(safe(data, "unity.log"))], check=True)
            save(result_path, completed_batch(unity, response, attempt))
            active.unlink()
            changed = True
            print("done:", id_, "CAU registered")
        except Exception as exc:
            failed = True
            message = (f"Unity exited with code {exc.returncode}; see Library/KaihenFactory/unity.log"
                       if isinstance(exc, subprocess.CalledProcessError) else str(exc))
            print("stopped:", id_, message, file=sys.stderr)
            problem(attempt, "error", message)
            # Unity may have finished saving before a later process error.
            # Never discard a matching receipt or overwrite a recorded result.
            if active.exists() and not result_path.exists() and response.is_file():
                try:
                    save(result_path, completed_batch(unity, response, attempt))
                    changed = True
                    print("recovered:", id_, "CAU registered")
                except (OSError, ValueError, KeyError, TypeError):
                    pass  # The failure event above remains; preserve all output files.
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


def open_booth():
    import webbrowser
    config_path = ROOT / "config.json"
    if config_path.is_file():
        config = read_json(config_path)
        raw = config.get("paths", {}).get("BOOTH_ROOT")
        if isinstance(raw, str) and Path(raw).is_absolute():
            root = Path(raw).resolve(strict=True)
            extension = safe(root, "b7858580/BOOTH_Auto_DL_V1/BOOTH Auto DL V1")
            if (extension / "popup.html").is_file() and (extension / "manifest.json").is_file():
                print("Auto DL extension folder:", extension)
                print("Load this folder in Chrome Extensions if not already installed.")
    print("Open BOOTH Library Manager and use Auto DL in the signed-in Chrome library tab.")
    if not webbrowser.open("https://booth.pm/library", new=2):
        raise RuntimeError("Open https://booth.pm/library in Chrome")
    print("After downloads finish, run: mise run sync")


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["booth"]:
            open_booth()
            raise SystemExit(0)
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
            if len(args) == 2 and args[0] == "cancel":
                cancel_pending(unity, data, args[1])
            elif args not in ([], ["sync"], ["vault"]):
                raise ValueError("Unknown command")
            ok = run(booth, unity, data) if not args else True
            refresh_locked(booth, unity, data)
            vault(unity, target, data)
        # Exit 2 means work failed but catalog and Vault were refreshed.
        raise SystemExit(0 if ok else 2)
    except WriterBusy:
        print("blocked: another local writer holds the lock", file=sys.stderr)
        raise SystemExit(75)
    except Exception as exc:
        print("stopped:", exc, file=sys.stderr)
        raise SystemExit(1)
