"""Select a prefab and its in-package GUID dependencies without overwriting Assets."""
import hashlib
import os
from pathlib import Path
import re
import shutil
import tarfile
import tempfile

from catalog import fail_walk, no_links

GUID = re.compile(rb"\bguid:\s*([0-9a-fA-F]{32})\b")
META = re.compile(rb"^guid:\s*([0-9a-fA-F]{32})\s*$", re.M)
BUILTIN = {"0" * 32, "0000000000000000e000000000000000",
           "0000000000000000f000000000000000"}
YAML = {".prefab", ".mat", ".asset", ".anim", ".controller", ".overridecontroller",
        ".mask", ".playable", ".physicmaterial", ".physicsmaterial2d"}
MEDIA = {".png", ".jpg", ".jpeg", ".tga", ".psd", ".exr", ".hdr", ".bmp", ".tif",
         ".tiff", ".fbx", ".obj", ".wav", ".ogg", ".mp3"}


def confined(root, path):
    if not path.resolve().is_relative_to(root):
        raise ValueError("Path escapes local root")
    for p in (path, *path.parents):
        if p == root:
            break
        if not no_links(p):
            raise ValueError("Linked path is unsupported")
    return path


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


def installed(unity):
    by_guid, by_path = {}, {}
    for root in (unity / "Assets", unity / "Packages"):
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
                    raise ValueError("Orphan meta: " + asset.relative_to(unity).as_posix())
                guid = meta_guid(path.read_bytes())
                if guid in by_guid:
                    raise ValueError("Duplicate installed GUID: " + guid)
                by_guid[guid] = asset
    return by_guid, by_path


def read_member(tf, member, limit=16 * 1024 * 1024):
    if member.size > limit:
        raise ValueError("Unsupported metadata or text asset size")
    with tf.extractfile(member) as f:
        return f.read()


def inspect_archive(tf):
    members = {}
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
    entries, archive_paths = {}, {}
    for name, member in members.items():
        if not name.endswith("/pathname"):
            continue
        guid = name.split("/")[0]
        path = pathname(read_member(tf, member, 65536))
        if path.casefold() in archive_paths:
            raise ValueError("Duplicate package path")
        meta_member = members.get(guid + "/asset.meta")
        if meta_member is None:
            raise ValueError("Missing archive meta")
        meta = read_member(tf, meta_member)
        if meta_guid(meta) != guid:
            raise ValueError("Archive GUID mismatch")
        asset = members.get(guid + "/asset")
        if asset is None and not re.search(rb"^folderAsset:\s*yes\s*$", meta, re.M):
            raise ValueError("Missing archive asset")
        entries[guid] = (path, meta, asset)
        archive_paths[path.casefold()] = guid
    if any(name.split("/")[0] not in entries for name in members):
        raise ValueError("Archive member without pathname")
    prefabs = {g: p for g, (p, _, a) in entries.items() if a and p.lower().endswith(".prefab")}
    return entries, archive_paths, prefabs


def list_prefabs(package):
    with tarfile.open(package, "r:gz") as tf:
        _, _, prefabs = inspect_archive(tf)
    return [{"guid": guid, "path": path} for guid, path in sorted(prefabs.items(), key=lambda x: x[1])]


def import_prefab(booth, unity, data, filename, selected=None, expected_sha256=None):
    package = Path(filename)
    if not package.is_absolute():
        package = booth / package
    package = confined(booth, package)
    relative = package.relative_to(booth)
    if (len(relative.parts) < 2 or not re.fullmatch(r"b[0-9]+", relative.parts[0])
            or package.suffix.lower() != ".unitypackage" or not package.is_file()):
        raise ValueError("Choose a saved .unitypackage beneath BOOTH_ROOT/b<number>")
    with package.open("rb") as stream:
        before = os.fstat(stream.fileno())
        if expected_sha256 is not None:
            if hashlib.file_digest(stream, "sha256").hexdigest() != expected_sha256:
                raise ValueError("Selected BOOTH package changed; refresh and reselect")
            stream.seek(0)
        with tarfile.open(fileobj=stream, mode="r:gz") as tf:
            return import_archive(tf, unity, data, selected, stream, before)


def import_archive(tf, unity, data, selected, stream, before):
        entries, archive_paths, prefabs = inspect_archive(tf)
        if not selected:
            for guid, path in sorted(prefabs.items(), key=lambda x: x[1]):
                print(guid, path)
            return
        selected = selected.lower()
        if selected not in prefabs:
            raise ValueError("Specify the exact prefab GUID from the package listing")
        if (unity / "Temp/UnityLockfile").exists():
            raise ValueError("Close Unity Editor first")
        guids, paths = installed(unity)
        closure, queue = set(), [selected]
        while queue:
            guid = queue.pop()
            if guid in closure:
                continue
            if guid not in entries:
                if guid not in guids:
                    raise ValueError("Missing dependency GUID: " + guid)
                continue
            closure.add(guid)
            path, meta, asset = entries[guid]
            # Reuse installed packages rather than copying their code into Assets.
            if guid in guids and guids[guid].is_relative_to(unity / "Packages"):
                if guid == selected:
                    raise ValueError("Selected prefab is not an Assets prefab")
                continue
            queue.extend(references(meta) - {guid})
            if asset:
                suffix = Path(path).suffix.lower()
                if suffix in YAML:
                    payload = read_member(tf, asset, 128 * 1024 * 1024)
                    if not payload.startswith(b"%YAML"):
                        raise ValueError("Unsupported non-text Unity asset: " + path)
                    queue.extend(references(payload) - {guid})
                elif suffix not in MEDIA:
                    raise ValueError("Manual import required for asset type: " + path)
            for parent in Path(path).parents:
                key = parent.as_posix().casefold()
                if key in archive_paths:
                    queue.append(archive_paths[key])
                elif parent.as_posix() not in {"Assets", "."} and key not in paths:
                    raise ValueError("Missing ancestor folder metadata: " + parent.as_posix())
        with tempfile.TemporaryDirectory(dir=data, prefix="import-") as scratch:
            staged = Path(scratch)
            plan = []
            for guid in sorted(closure, key=lambda g: (entries[g][0].count("/"), entries[g][0])):
                path, meta, asset = entries[guid]
                dest = confined(unity, unity / path)
                if guid in guids and guids[guid].is_relative_to(unity / "Packages"):
                    continue
                dest_meta = confined(unity, Path(str(dest) + ".meta"))
                existing = guids.get(guid)
                if existing is not None and existing != dest:
                    raise ValueError("GUID already exists at a different path: " + path)
                if (path.casefold() in paths and paths[path.casefold()] != dest
                    or (path + ".meta").casefold() in paths and paths[(path + ".meta").casefold()] != dest_meta):
                    raise ValueError("Case-insensitive destination collision: " + path)
                if asset:
                    source = staged / guid
                    with tf.extractfile(asset) as src, source.open("xb") as out:
                        shutil.copyfileobj(src, out)
                else:
                    source = None
                if existing is not None:
                    if not dest_meta.is_file() or importer(dest_meta.read_bytes()) != importer(meta):
                        raise ValueError("Existing importer mismatch: " + path)
                    if (source is None and not dest.is_dir()) or (source is not None and
                            (not dest.is_file() or hash_file(dest) != hash_file(source))):
                        raise ValueError("Existing asset content conflict: " + path)
                    continue
                if dest.exists() or dest_meta.exists():
                    raise ValueError("Unowned destination collision: " + path)
                plan.append((dest, dest_meta, source, meta))
            if (unity / "Temp/UnityLockfile").exists():
                raise ValueError("Close Unity Editor first")
            after = os.fstat(stream.fileno())
            if (before.st_size, before.st_mtime_ns, before.st_ino) != (after.st_size, after.st_mtime_ns, after.st_ino):
                raise ValueError("Package changed during import")
            # Preflight is complete. No replacement, deletion, or automatic script import.
            for dest, dest_meta, source, meta in plan:
                if source is None:
                    dest.mkdir()
                else:
                    with source.open("rb") as src, dest.open("xb") as out:
                        shutil.copyfileobj(src, out)
                with dest_meta.open("xb") as out:
                    out.write(meta)
            print("done" if plan else "noop", prefabs[selected], "GUID", selected, "new assets", len(plan))
