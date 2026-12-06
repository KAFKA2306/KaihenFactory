"""Select a prefab and its in-package GUID dependencies without overwriting Assets."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import tarfile
import tempfile
import uuid
from contextlib import ExitStack

GUID = re.compile(rb"\bguid:\s*([0-9a-fA-F]{32})\b")
SCRIPT_GUID = re.compile(
    rb"(?m)^\s*m_Script:\s*\{[^}\r\n]*\bguid:\s*([0-9a-fA-F]{32})\b"
)
META = re.compile(rb"^guid:\s*([0-9a-fA-F]{32})\s*$", re.M)
BUILTIN = {"0" * 32, "0000000000000000e000000000000000",
           "0000000000000000f000000000000000"}
IMPLICIT_FOLDER_NAMESPACE = uuid.UUID("55d9b0aa-63cb-5e41-8851-206187a8b26a")
YAML = {".prefab", ".mat", ".asset", ".anim", ".controller", ".overridecontroller",
        ".mask", ".playable", ".physicmaterial", ".physicsmaterial2d"}
MEDIA = {".png", ".jpg", ".jpeg", ".tga", ".psd", ".exr", ".hdr", ".bmp", ".tif",
         ".tiff", ".fbx", ".obj", ".wav", ".ogg", ".mp3"}
SAFE_RAW = MEDIA | {".shader"}


class MissingDependencies(ValueError):
    def __init__(self, missing, referenced_by, strict_missing=None, warning_missing=None):
        self.guids = sorted(missing)
        self.strict_guids = sorted(strict_missing or missing)
        self.warning_guids = sorted(warning_missing or ())
        self.warning_referenced_by = {
            guid: sorted(referenced_by.get(guid, ())) for guid in self.warning_guids
        }
        details = "; ".join(guid + " <- " + ", ".join(sorted(referenced_by.get(guid, ())))
                            for guid in self.guids)
        super().__init__("Missing script dependency GUIDs (" + str(len(self.guids)) + "): " + details)


def script_references(data):
    return {match.decode().lower() for match in SCRIPT_GUID.findall(data)}


def classify_missing_dependencies(
    missing,
    script_referenced,
    referenced_by=None,
    package_controller_scripts=(),
):
    """Partition missing GUIDs into strict blockers and warning-grade gaps."""
    missing = set(missing)
    strict = missing & set(script_referenced)
    if package_controller_scripts and referenced_by is not None:
        allowed = set(package_controller_scripts)
        controller_legacy = {
            guid for guid in strict
            if guid in allowed and referenced_by.get(guid)
            and all(path.lower().endswith(".controller") for path in referenced_by[guid])
        }
        strict -= controller_legacy
    return strict, missing - strict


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


def fail_walk(error):
    raise error


def pathname(raw):
    value = raw.decode("utf-8-sig").rstrip("\r\n")
    parts = value.split("/")
    if len(parts) < 2 or parts[0] != "Assets":
        raise ValueError("Package pathname outside Assets")
    for p in parts:
        if (not p or p in {".", ".."} or p.endswith((".", " "))
                or any(ord(c) < 32 or c in '\\/:*?"<>|' for c in p)
                or re.fullmatch(r"(?i)(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\..*)?", p)):
            raise ValueError("Unsafe package pathname")
    if value.lower().endswith(".meta"):
        raise ValueError("Unexpected asset named .meta")
    return value


def meta_guid(data):
    m = META.search(data)
    if not m:
        raise ValueError("Missing meta GUID")
    return m.group(1).decode().lower()


def importer(data):
    m = re.search(rb"^([A-Za-z][A-Za-z0-9]*Importer):\s*$", data, re.M)
    if not m:
        raise ValueError("Unknown importer")
    return m.group(1)


def hash_file(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").digest()


def references(data):
    return {m.decode().lower() for m in GUID.findall(data)} - BUILTIN


def registry_package_roots(unity):
    """Only include unambiguous registry versions from Unity's resolved lockfile.

    PackageCache may contain stale versions and unrelated cached packages.
    Embedded/VPM packages are already scanned under Packages.
    """
    cache = safe(unity, "Library/PackageCache")
    lock = safe(unity, "Packages/packages-lock.json")
    if not cache.is_dir() or not lock.is_file():
        return []
    dependencies = json.loads(lock.read_text(encoding="utf-8-sig")).get("dependencies", {})
    roots = []
    for name, spec in sorted(dependencies.items()):
        if (not isinstance(spec, dict) or spec.get("source") != "registry"
                or not re.fullmatch(r"[a-zA-Z0-9_.-]+", name)
                or not isinstance(spec.get("version"), str)
                or (unity / "Packages" / name).exists()):
            continue
        candidates = []
        for folder in cache.glob(name + "@*"):
            if not folder.is_dir() or not no_links(folder):
                continue
            manifest = safe(cache, folder / "package.json")
            if not manifest.is_file():
                continue
            metadata = json.loads(manifest.read_text(encoding="utf-8-sig"))
            if metadata.get("name") == name and metadata.get("version") == spec["version"]:
                candidates.append(folder)
        if len(candidates) == 1:
            roots.append(candidates[0])
    return roots


def package_asset(unity, path):
    return path.is_relative_to(unity / "Packages") or path.is_relative_to(unity / "Library/PackageCache")


def installed(unity):
    by_guid, by_path = {}, {}
    for root in (unity / "Assets", unity / "Packages", *registry_package_roots(unity)):
        if not root.is_dir() or not no_links(root):
            raise ValueError("Missing or linked asset root")
        for directory, dirs, names in os.walk(root, onerror=fail_walk):
            parent = Path(directory)
            for name in dirs + names:
                path = parent / name
                if not no_links(path):
                    raise ValueError("Linked asset path")
                key = path.relative_to(unity).as_posix().casefold()
                if key in by_path:
                    raise ValueError("Case-insensitive installed path collision")
                by_path[key] = path
            for name in names:
                if not name.endswith(".meta"):
                    continue
                path = parent / name
                asset = path.with_suffix("")
                if not asset.exists():
                    # VPM-managed Packages can ship sidecar metadata for files
                    # that are absent from the installed package. Such GUIDs
                    # are not valid dependency targets; keep them unresolved
                    # so an archive that actually references one still fails
                    # closed in import_archives().
                    if package_asset(unity, root):
                        continue
                    raise ValueError("Orphan meta: " + asset.relative_to(unity).as_posix())
                guid = meta_guid(path.read_bytes())
                if guid in by_guid:
                    raise ValueError("Duplicate installed GUID: " + guid)
                by_guid[guid] = asset
    return by_guid, by_path


def installed_package_controller_scripts(unity):
    """Collect m_Script GUIDs embedded in installed VPM or registry package controllers."""
    scripts = set()
    for root in (unity / "Packages", *registry_package_roots(unity)):
        if not root.is_dir() or not no_links(root):
            continue
        for directory, _, names in os.walk(root, onerror=fail_walk):
            parent = Path(directory)
            for name in names:
                if not name.lower().endswith(".controller"):
                    continue
                path = parent / name
                if not no_links(path):
                    raise ValueError("Linked asset path")
                data = path.read_bytes()
                if data.startswith(b"%YAML"):
                    scripts.update(script_references(data))
    return scripts


def read_member(tf, member, limit=16 * 1024 * 1024):
    if member.size > limit:
        raise ValueError("Unsupported metadata or text asset size")
    with tf.extractfile(member) as f:
        return f.read()


def inspect_archive(tf, *, retain_meta=True):
    members, paths, metas = {}, {}, {}
    for member in tf:
        name = member.name.rstrip("/")
        if member.isdir() and re.fullmatch(r"[0-9a-fA-F]{32}", name):
            continue
        if not member.isfile() or not re.fullmatch(r"[0-9a-fA-F]{32}/(?:asset|asset\.meta|pathname|preview\.png)", name):
            raise ValueError("Unsafe or unsupported archive member")
        name = name.lower()
        if name in members:
            raise ValueError("Duplicate archive member")
        members[name] = member
        # Read small records while the gzip stream is already at their offset.
        # Seeking backward for every pathname/meta repeatedly decompresses the archive.
        if name.endswith("/pathname"):
            paths[name] = pathname(read_member(tf, member, 65536))
        elif name.endswith("/asset.meta"):
            meta = read_member(tf, member)
            if meta_guid(meta) != name.split("/")[0]:
                raise ValueError("Archive GUID mismatch")
            is_folder = re.search(rb"^folderAsset:\s*yes\s*$", meta, re.M) is not None
            # Catalog discovery needs only the folder flag after checking the GUID.
            # Retain raw metadata only for the import path that writes assets.
            metas[name] = (meta if retain_meta else None, is_folder)
    entries, archive_paths = {}, {}
    for name, member in members.items():
        if not name.endswith("/pathname"):
            continue
        guid = name.split("/")[0]
        path = paths[name]
        if path.casefold() in archive_paths:
            raise ValueError("Duplicate package path")
        meta_member = members.get(guid + "/asset.meta")
        if meta_member is None:
            raise ValueError("Missing archive meta")
        meta, is_folder = metas[guid + "/asset.meta"]
        asset = members.get(guid + "/asset")
        if asset is None and not is_folder:
            raise ValueError("Missing archive asset")
        entries[guid] = (path, meta, asset)
        archive_paths[path.casefold()] = guid
    if any(name.split("/")[0] not in entries for name in members):
        raise ValueError("Archive member without pathname")
    prefabs = {g: p for g, (p, _, a) in entries.items() if a and p.lower().endswith(".prefab")}
    return entries, archive_paths, prefabs


def list_prefabs(package, preview_dir=None, asset_index=None):
    previews, hints = set(), {}
    with tarfile.open(package, "r:gz") as tf:
        entries, _, prefabs = inspect_archive(tf, retain_meta=False)
        if asset_index is not None:
            asset_index.extend({"guid": guid, "path": entry[0]} for guid, entry in sorted(entries.items()))
        for member in tf.getmembers():
            guid, _, name = member.name.lower().partition("/")
            if guid not in prefabs:
                continue
            if name == "asset" and member.size <= 16 * 1024 * 1024:
                payload = read_member(tf, member)
                if payload.startswith(b"%YAML"):
                    # A serialized descriptor is only a candidate hint. Unity
                    # resolves inherited/stripped components and actual SDK types.
                    for block in re.split(rb"(?m)^--- !u!", payload):
                        if not block.startswith(b"114 "):
                            continue
                        if (re.search(rb"(?m)^  m_EditorClassIdentifier: .*VRCAvatarDescriptor\s*$", block)
                                or (re.search(rb"(?m)^  ViewPosition:", block)
                                    and re.search(rb"(?m)^  baseAnimationLayers:", block)
                                    and re.search(rb"(?m)^  specialAnimationLayers:", block))):
                            hints[guid] = "descriptor_candidate"
                            break
            if name == "preview.png" and preview_dir is not None:
                if member.size > 4 * 1024 * 1024:
                    continue
                raw = read_member(tf, member, 4 * 1024 * 1024)
                # Bound decoded image dimensions as well as the archived byte size.
                if (len(raw) < 24 or raw[:8] != b"\x89PNG\r\n\x1a\n" or raw[12:16] != b"IHDR"
                        or not all(0 < int.from_bytes(raw[i:i+4], "big") <= 2048 for i in (16, 20))):
                    continue
                preview_dir.mkdir(parents=True, exist_ok=True)
                target = safe(preview_dir, guid + ".png")
                temporary = None
                try:
                    with tempfile.NamedTemporaryFile(dir=preview_dir, delete=False) as out:
                        temporary = Path(out.name)
                        out.write(raw)
                    os.replace(temporary, target)
                finally:
                    if temporary is not None:
                        temporary.unlink(missing_ok=True)
                previews.add(guid)
    return [{"guid": guid, "path": path, "preview_png": guid in previews,
             "role_hint": hints.get(guid, "unknown")}
            for guid, path in sorted(prefabs.items(), key=lambda x: x[1])]


def package_path(booth, filename):
    package = Path(filename)
    if not package.is_absolute():
        package = booth / package
    package = safe(booth, package)
    relative = package.relative_to(booth)
    if (len(relative.parts) < 2 or not re.fullmatch(r"b[0-9]+", relative.parts[0])
            or package.suffix.lower() != ".unitypackage" or not package.is_file()):
        raise ValueError("Choose a saved .unitypackage beneath BOOTH_ROOT/b<number>")
    return package


def member_hash(tf, member):
    if member is None:
        return None
    with tf.extractfile(member) as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def import_prefabs(booth, unity, data, selections, lookup_dependencies=None):
    if not selections:
        return []
    if (unity / "Temp/UnityLockfile").exists():
        raise ValueError("Close Unity Editor first")
    with ExitStack() as stack:
        archives, entries, archive_paths, selected = {}, {}, {}, set()
        for filename, guid, expected in selections:
            package = package_path(booth, filename)
            if package not in archives:
                stream = stack.enter_context(package.open("rb"))
                before = os.fstat(stream.fileno())
                if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
                    raise ValueError("Selected BOOTH package changed; refresh and reselect")
                stream.seek(0)
                tf = stack.enter_context(tarfile.open(fileobj=stream, mode="r:gz"))
                items, _, prefabs = inspect_archive(tf)
                archives[package] = (stream, before, expected, prefabs)
                for key, (path, meta, asset) in items.items():
                    existing = entries.get(key)
                    if existing:
                        old_path, old_meta, old_asset, old_tf = existing
                        if old_path != path or old_meta != meta or member_hash(old_tf, old_asset) != member_hash(tf, asset):
                            raise ValueError("Conflicting GUID across selected packages: " + path)
                    else:
                        if path.casefold() in archive_paths:
                            raise ValueError("Conflicting path across selected packages: " + path)
                        entries[key] = (path, meta, asset, tf)
                        archive_paths[path.casefold()] = key
            _, _, original_expected, prefabs = archives[package]
            if expected != original_expected:
                raise ValueError("Different package versions selected")
            guid = guid.lower()
            if guid not in prefabs:
                raise ValueError("Selected GUID is not a prefab in its package")
            selected.add(guid)
        # The synchronized DuckDB catalog identifies archives containing a GUID.
        # Prefer explicitly selected products, and only open candidate archives.
        product_roots = {package.relative_to(booth).parts[0] for package in archives}
        supplemental = {}
        def resolve_missing(guid):
            if lookup_dependencies is None:
                return False
            rows = lookup_dependencies(guid)
            preferred = [row for row in rows if row[0].split("/", 1)[0] in product_roots]
            rows = preferred or rows
            matches = []
            for source, expected in rows:
                package = package_path(booth, source)
                if package in archives and package not in supplemental:
                    continue
                if package not in supplemental:
                    stream = stack.enter_context(package.open("rb"))
                    before = os.fstat(stream.fileno())
                    if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
                        raise ValueError("Dependency BOOTH package changed; refresh catalog: " + source)
                    stream.seek(0)
                    tf = stack.enter_context(tarfile.open(fileobj=stream, mode="r:gz"))
                    items, paths, prefabs = inspect_archive(tf)
                    archives[package] = (stream, before, expected, prefabs)
                    supplemental[package] = (items, paths, tf)
                items, paths, tf = supplemental[package]
                if archives[package][2] != expected or guid not in items:
                    raise ValueError("Dependency catalog no longer matches package; refresh catalog: " + source)
                matches.append((items[guid], tf, paths, items, package, expected))
            if not matches:
                return False
            item, tf, paths, items, package, expected = matches[0]
            path, meta, asset = item
            for other, other_tf, _, _, _, _ in matches[1:]:
                other_path, other_meta, other_asset = other
                if (other_path != path or other_meta != meta
                        or member_hash(other_tf, other_asset) != member_hash(tf, asset)):
                    raise ValueError("Conflicting dependency candidates for GUID: " + guid)
            def include(key):
                relative, metadata, payload = items[key]
                existing = entries.get(key)
                if existing:
                    old_path, old_meta, old_asset, old_tf = existing
                    if (old_path != relative or old_meta != metadata
                            or member_hash(old_tf, old_asset) != member_hash(tf, payload)):
                        raise ValueError("Conflicting dependency GUID: " + key)
                    return
                previous = archive_paths.get(relative.casefold())
                if previous is not None and previous != key:
                    raise ValueError("Conflicting dependency path: " + relative)
                entries[key] = (relative, metadata, payload, tf)
                archive_paths[relative.casefold()] = key
            include(guid)
            for parent in Path(path).parents:
                key = paths.get(parent.as_posix().casefold())
                if key is not None:
                    include(key)
            print("BOOTH dependency:", guid, "<-", package.relative_to(booth).as_posix(),
                  "sha256:", expected, flush=True)
            return True

        warnings = import_archives(unity, data, entries, archive_paths, selected, archives, resolve_missing)
        return warnings


def import_archives(unity, data, entries, archive_paths, selected, archives, resolve_missing=None):
    guids, paths = installed(unity)
    with tempfile.TemporaryDirectory(dir=data, prefix="import-") as scratch:
        staged = Path(scratch)
        yaml_hashes, implicit_folders = {}, set()
        reused_yaml = []
        closure, visited, queue = set(), set(), sorted(selected)
        missing, referenced_by, script_referenced = set(), {}, set()
        def enqueue(dependencies, source, scripts=()):
            for dependency in sorted(dependencies):
                referenced_by.setdefault(dependency, set()).add(source)
                if dependency in scripts:
                    script_referenced.add(dependency)
                queue.append(dependency)
        while queue:
            guid = queue.pop()
            if guid in visited:
                continue
            visited.add(guid)
            if guid not in entries:
                if guid in guids:
                    continue
                if resolve_missing is None or not resolve_missing(guid):
                    missing.add(guid)
                    continue
            closure.add(guid)
            path, meta, asset, tf = entries[guid]
            # Reuse installed packages rather than copying their code into Assets.
            if guid in guids and package_asset(unity, guids[guid]):
                if guid in selected:
                    raise ValueError("Selected prefab is not an Assets prefab")
                continue
            enqueue(references(meta) - {guid}, path + ".meta")
            if asset:
                suffix = Path(path).suffix.lower()
                if suffix in YAML:
                    payload = read_member(tf, asset, 128 * 1024 * 1024)
                    if not payload.startswith(b"%YAML"):
                        raise ValueError("Unsupported non-text Unity asset: " + path)
                    enqueue(references(payload) - {guid}, path, script_references(payload))
                    # Reuse this payload instead of decompressing the same YAML again.
                    if guid in guids:
                        yaml_hashes[guid] = hashlib.sha256(payload).digest()
                    else:
                        with (staged / guid).open("xb") as out:
                            out.write(payload)
                    del payload
                elif suffix not in SAFE_RAW:
                    raise ValueError("Manual import required for asset type: " + path)
            for parent in Path(path).parents:
                key = parent.as_posix().casefold()
                if key in archive_paths:
                    queue.append(archive_paths[key])
                elif parent.as_posix() not in {"Assets", "."} and key not in paths:
                    implicit_folders.add(parent.as_posix())
        warning_guids = set()
        if missing:
            candidate_scripts = missing & script_referenced
            package_controller_scripts = (
                installed_package_controller_scripts(unity)
                if candidate_scripts else ()
            )
            strict_missing, warning_guids = classify_missing_dependencies(
                missing, script_referenced, referenced_by, package_controller_scripts
            )
            if strict_missing:
                raise MissingDependencies(
                    strict_missing, referenced_by, strict_missing, warning_guids
                )
        # An explicit folder from a supplemental package supersedes an implicit
        # folder discovered earlier in the same dependency traversal.
        implicit_folders = {path for path in implicit_folders if path.casefold() not in archive_paths}
        plan = []
        # Read asset payloads in archive order; commit directories before children.
        # Sorting by destination during extraction forces gzip to seek backwards.
        archive_order = {id(tf): index for index, tf in enumerate(
            dict.fromkeys(entries[g][3] for g in sorted(closure)))}
        for relative in sorted(implicit_folders, key=lambda value: (value.count("/"), value.casefold())):
            dest = safe(unity, relative)
            dest_meta = safe(unity, Path(str(dest) + ".meta"))
            if dest.exists() or dest_meta.exists():
                raise ValueError("Unowned ancestor folder collision: " + relative)
            guid = uuid.uuid5(IMPLICIT_FOLDER_NAMESPACE, relative.casefold()).hex
            if guid in guids or guid in entries:
                raise ValueError("Generated ancestor folder GUID collision: " + relative)
            folder_meta = (
                f"fileFormatVersion: 2\nguid: {guid}\nfolderAsset: yes\n"
                "DefaultImporter:\n  externalObjects: {}\n  userData: \n"
                "  assetBundleName: \n  assetBundleVariant: \n"
            ).encode()
            plan.append((dest, dest_meta, None, folder_meta))
        for guid in sorted(closure, key=lambda g: (
                archive_order[id(entries[g][3])],
                entries[g][2].offset_data if entries[g][2] is not None else -1)):
            path, meta, asset, tf = entries[guid]
            dest = safe(unity, unity / path)
            if guid in guids and package_asset(unity, guids[guid]):
                continue
            dest_meta = safe(unity, Path(str(dest) + ".meta"))
            existing = guids.get(guid)
            if existing is not None and existing != dest:
                raise ValueError("GUID already exists at a different path: " + path)
            if (path.casefold() in paths and paths[path.casefold()] != dest
                or (path + ".meta").casefold() in paths and paths[(path + ".meta").casefold()] != dest_meta):
                raise ValueError("Case-insensitive destination collision: " + path)
            if existing is not None:
                if not dest_meta.is_file() or importer(dest_meta.read_bytes()) != importer(meta):
                    raise ValueError("Existing importer mismatch: " + path)
                if asset is None:
                    matches = dest.is_dir()
                else:
                    matches = dest.is_file() and hash_file(dest) == (
                        yaml_hashes[guid] if guid in yaml_hashes else member_hash(tf, asset))
                    if (not matches and dest.is_file() and Path(path).suffix.lower() in YAML
                            and yaml_hashes.get(guid) is not None):
                        with dest.open("rb") as existing_asset:
                            matches = existing_asset.read(5) == b"%YAML"
                        if matches:
                            reused_yaml.append({
                                "guid": guid,
                                "path": path,
                                "importer": importer(meta).decode("ascii"),
                            })
                if not matches:
                    raise ValueError("Existing asset content conflict: " + path)
                continue
            if dest.exists() or dest_meta.exists():
                raise ValueError("Unowned destination collision: " + path)
            source = None
            if asset is not None:
                source = staged / guid
                if Path(path).suffix.lower() not in YAML:
                    with tf.extractfile(asset) as src, source.open("xb") as out:
                        shutil.copyfileobj(src, out)
            plan.append((dest, dest_meta, source, meta))
        if (unity / "Temp/UnityLockfile").exists():
            raise ValueError("Close Unity Editor first")
        for stream, before, _, _ in archives.values():
            after = os.fstat(stream.fileno())
            if (before.st_size, before.st_mtime_ns, before.st_ino) != (after.st_size, after.st_mtime_ns, after.st_ino):
                raise ValueError("Package changed during import")
        # Preflight is complete. No replacement, deletion, or automatic script import.
        for dest, dest_meta, source, meta in sorted(
                plan, key=lambda entry: (len(entry[0].parts), entry[0].as_posix())):
            if source is None:
                dest.mkdir()
            else:
                with source.open("rb") as src, dest.open("xb") as out:
                    shutil.copyfileobj(src, out)
            with dest_meta.open("xb") as out:
                out.write(meta)
        print("done" if plan else "noop", "selected prefabs", len(selected), "new assets", len(plan))
        warnings = []
        if reused_yaml:
            warnings.append({
                "error_code": "existing_yaml_asset_reused",
                "reused_assets": sorted(reused_yaml, key=lambda item: (item["path"].casefold(), item["guid"])),
            })
        if warning_guids:
            warnings.append({
                "error_code": "missing_non_script_dependency_guids",
                "guids": sorted(warning_guids),
                "referenced_by": {
                    guid: sorted(referenced_by.get(guid, ())) for guid in sorted(warning_guids)
                },
            })
        return warnings
