"""Select a prefab and its in-package GUID dependencies without overwriting Assets."""
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import tarfile
import tempfile
import time
import uuid
import unity_lock
from contextlib import ExitStack, closing, contextmanager
from heapq import merge
from itertools import chain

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
MOCHIFITTER_ROOT = "assets/outfitretargetingsystem/"
MOCHIFITTER_RAW = {
    ".cs", ".dll", ".exe", ".py", ".omochi", ".json", ".npz",
    ".blend", ".dylib", ".txt", ".md", ".pyc",
}
MOCHIFITTER_EXACT_NOEXT = {
    "assets/outfitretargetingsystem/supermochifitter/editor/linux-x64/outfitretargetingsystem",
    "assets/outfitretargetingsystem/supermochifitter/editor/mac-arm64/outfitretargetingsystem",
}
_MOCHIFITTER_MARKERS = re.compile(
    r"^assets/outfitretargetingsystem/editor/(?:"
    r"outfitretargetingsystem\.dll|outfitretargetingsettings\.cs|template\.omochi|"
    r"(?:config|avatar_data|pose_basis|posediff)_[^/]+\.json|deformation_[^/]+\.npz)$",
    re.I,
)


def is_mochifitter_package(archive_paths):
    """Return True only when an archive looks like an authentic MochiFitter tool/profile package."""
    has_marker = any(_MOCHIFITTER_MARKERS.match(p) for p in archive_paths)
    if not has_marker:
        return False
    for p in archive_paths:
        if p.startswith(MOCHIFITTER_ROOT):
            continue
        suf = Path(p).suffix.lower()
        if suf and suf not in YAML and suf not in SAFE_RAW:
            return False
    return True


def _is_allowed_mochifitter_asset(path):
    folded = path.casefold()
    if not folded.startswith(MOCHIFITTER_ROOT):
        return False
    suf = Path(folded).suffix
    if suf in MOCHIFITTER_RAW:
        return True
    return folded in MOCHIFITTER_EXACT_NOEXT


class ImportDependencyError(ValueError):
    """Structured import or dependency-closure failure with provenance."""

    def __init__(
        self,
        message,
        *,
        error_code,
        target_guid=None,
        missing_guids=(),
        referenced_by=None,
        missing_prerequisites=(),
        resume_condition=None,
        details=None,
    ):
        super().__init__(message)
        self.error_code = error_code
        self.target_guid = target_guid
        self.missing_guids = sorted(set(missing_guids))
        self.referenced_by = {
            guid: sorted(set(paths)) for guid, paths in (referenced_by or {}).items()
        }
        self.missing_prerequisites = list(missing_prerequisites)
        self.resume_condition = resume_condition
        self.details = details or {}


class ConflictingDependencyCandidates(ImportDependencyError):
    pass


class MissingDependencies(ImportDependencyError):
    def __init__(self, missing, referenced_by, strict_missing=None, warning_missing=None):
        self.guids = sorted(missing)
        self.strict_guids = sorted(strict_missing or missing)
        self.warning_guids = sorted(warning_missing or ())
        self.warning_referenced_by = {
            guid: sorted(referenced_by.get(guid, ())) for guid in self.warning_guids
        }
        all_refs = {
            guid: sorted(referenced_by.get(guid, ()))
            for guid in sorted(set(self.guids) | set(self.warning_guids))
        }
        prerequisites = [
            {
                "kind": "missing_script_dependency",
                "target": guid,
                "summary": f"不足スクリプトGUID {guid}（参照元 {len(all_refs[guid])}件）",
                "referrers": all_refs[guid],
            }
            for guid in self.strict_guids
        ]
        prerequisites.extend(
            {
                "kind": "missing_dependency",
                "target": guid,
                "summary": f"不足非スクリプトGUID {guid}（参照元 {len(all_refs[guid])}件）",
                "referrers": all_refs[guid],
            }
            for guid in self.warning_guids
        )
        details = "; ".join(guid + " <- " + ", ".join(all_refs[guid]) for guid in self.guids)
        super().__init__(
            "Missing script dependency GUIDs (" + str(len(self.guids)) + "): " + details,
            error_code="missing_script_dependency_guids",
            target_guid=self.strict_guids[0] if len(self.strict_guids) == 1 else None,
            missing_guids=self.guids,
            referenced_by=all_refs,
            missing_prerequisites=prerequisites,
            resume_condition="不足しているスクリプト・アセット依存GUIDをBOOTH商品またはVPMパッケージから導入・再同期してください。",
            details={"strict_guids": self.strict_guids, "warning_guids": self.warning_guids},
        )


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
        raise ValueError("安全な場所の外にあるパスです")
    for part in (path, *path.parents):
        if not no_links(part):
            raise ValueError("管理対象のパスにリンクが含まれています")
        if part == root:
            break
    return path


def fail_walk(error):
    raise error


def pathname(raw):
    value = raw.decode("utf-8-sig").rstrip("\r\n")
    parts = value.split("/")
    if len(parts) < 2 or parts[0] != "Assets":
        raise ValueError("パッケージ内のパスが Assets 配下にありません")
    for p in parts:
        if (not p or p in {".", ".."} or p.endswith((".", " "))
                or any(ord(c) < 32 or c in '\\/:*?"<>|' for c in p)
                or re.fullmatch(r"(?i)(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\..*)?", p)):
            raise ValueError("安全でないパッケージ内パスです")
    if value.lower().endswith(".meta"):
        raise ValueError(".meta という名前のアセットは取り込めません")
    return value


def meta_guid(data):
    m = META.search(data)
    if not m:
        raise ValueError("アセットのメタ情報にGUIDがありません")
    return m.group(1).decode().lower()


def importer(data):
    m = re.search(rb"^([A-Za-z][A-Za-z0-9]*Importer):\s*$", data, re.M)
    if not m:
        raise ValueError("未対応のインポーター種別です")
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


def _asset_pairs(unity, by_path=None):
    """Walk assets in casefolded path order, rejecting ambiguous paths and links."""
    scoped_roots = [
        ("assets", unity / "Assets"),
        ("packages", unity / "Packages"),
        *(("package_cache", root) for root in registry_package_roots(unity)),
    ]
    scoped_roots.sort(key=lambda pair: pair[1].as_posix().casefold() + "/")
    root_keys = [root.as_posix().casefold() for _, root in scoped_roots]
    overlapping = len(set(root_keys)) != len(root_keys)
    seen_paths = set() if overlapping and by_path is None else None

    def actions(scope, root):
        entries, names = {}, set()
        with os.scandir(root) as it:
            for entry in it:
                st = entry.stat(follow_symlinks=False)
                if _entry_is_link(entry, st):
                    raise ValueError("アセットのパスにリンクが含まれています")
                key = entry.name.casefold()
                if key in names:
                    raise ValueError("大文字・小文字だけが異なるパスの衝突があります")
                names.add(key)
                if by_path is not None or seen_paths is not None:
                    path = Path(entry.path)
                    rel = path.relative_to(unity).as_posix().casefold()
                    index = by_path if by_path is not None else seen_paths
                    if rel in index:
                        raise ValueError("大文字・小文字だけが異なるパスの衝突があります")
                    if by_path is not None:
                        by_path[rel] = path
                    else:
                        seen_paths.add(rel)
                entries[entry.name] = (entry, st, stat.S_ISDIR(st.st_mode))
        ordered = []
        for name, (entry, st, is_dir) in entries.items():
            if is_dir:
                ordered.append((name.casefold() + "/", True, Path(entry.path)))
            elif name.endswith(".meta"):
                asset_name = name[:-5]
                asset = entries.get(asset_name)
                if asset is None:
                    if scope in ("packages", "package_cache"):
                        continue
                    raise ValueError("対応するアセットがないメタ情報があります: " + (root / asset_name).relative_to(unity).as_posix())
                ordered.append((asset_name.casefold(), False, (scope, entry, st, *asset)))
        ordered.sort(key=lambda item: item[0])
        return iter(ordered)

    def walk(scope, root):
        if not root.is_dir() or not no_links(root):
            raise ValueError("アセットの保存先が欠落しているかリンクになっています")
        stack = [actions(scope, root)]
        while stack:
            for _, is_dir, value in stack[-1]:
                if is_dir:
                    stack.append(actions(scope, value))
                    break
                yield value
            else:
                stack.pop()

    walks = (walk(scope, root) for scope, root in scoped_roots)
    if overlapping:
        yield from merge(*walks, key=lambda pair: Path(pair[3].path).as_posix().casefold())
    else:
        yield from chain.from_iterable(walks)


def installed(unity):
    by_guid, by_path = {}, {}
    for _, meta_entry, _, asset_entry, _, _ in _asset_pairs(unity, by_path):
        guid = meta_guid(Path(meta_entry.path).read_bytes())
        if guid in by_guid:
            raise ValueError("同じGUIDのアセットが重複しています: " + guid)
        by_guid[guid] = Path(asset_entry.path)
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
                    raise ValueError("アセットのパスにリンクが含まれています")
                data = path.read_bytes()
                if data.startswith(b"%YAML"):
                    scripts.update(script_references(data))
    return scripts


ASSET_TYPE_MAP = {
    ".prefab": "Prefab",
    ".mat": "Material",
    ".controller": "AnimatorController",
    ".overridecontroller": "AnimatorOverrideController",
    ".anim": "AnimationClip",
    ".fbx": "Model",
    ".obj": "Model",
    ".shader": "Shader",
    ".cginc": "ShaderInclude",
    ".hlsl": "ShaderInclude",
    ".shadergraph": "ShaderGraph",
    ".shadersubgraph": "ShaderGraph",
    ".compute": "ComputeShader",
    ".png": "Texture",
    ".jpg": "Texture",
    ".jpeg": "Texture",
    ".tga": "Texture",
    ".psd": "Texture",
    ".exr": "Texture",
    ".hdr": "Texture",
    ".bmp": "Texture",
    ".tif": "Texture",
    ".tiff": "Texture",
    ".wav": "AudioClip",
    ".ogg": "AudioClip",
    ".mp3": "AudioClip",
    ".cs": "Script",
    ".dll": "Plugin",
    ".asmdef": "AssemblyDefinition",
    ".asmref": "AssemblyDefinitionReference",
    ".mask": "AvatarMask",
    ".playable": "TimelineAsset",
    ".physicmaterial": "PhysicMaterial",
    ".physicsmaterial2d": "PhysicsMaterial2D",
    ".unity": "SceneAsset",
}


def classify_asset_type(relative_path, is_dir, importer_name):
    if is_dir:
        return "Folder"
    suffix = Path(relative_path).suffix.lower()
    if suffix in ASSET_TYPE_MAP:
        return ASSET_TYPE_MAP[suffix]
    if suffix == ".asset":
        if relative_path.startswith("Assets/Uploader/"):
            return "AvatarUploadSetting"
        return "ScriptableObject"
    if suffix:
        return suffix.lstrip(".").upper()
    return importer_name or "Unknown"


def _entry_is_link(entry, st):
    return (stat.S_ISLNK(st.st_mode)
            or bool(getattr(st, "st_file_attributes", 0) & 0x400)
            or (os.name == "nt" and entry.is_junction()))


def _package_info_cache(unity):
    cache = {}

    def lookup(scope, relative_path):
        if scope == "assets":
            return None, None
        parts = relative_path.split("/")
        if scope == "packages" and len(parts) >= 2:
            key = ("packages", parts[1])
            manifest = unity / "Packages" / parts[1] / "package.json"
        elif scope == "package_cache" and len(parts) >= 3:
            key = ("package_cache", parts[2])
            manifest = unity / "Library/PackageCache" / parts[2] / "package.json"
        else:
            return None, None
        if key not in cache:
            if manifest.is_file() and no_links(manifest):
                try:
                    data = json.loads(manifest.read_text(encoding="utf-8-sig"))
                    cache[key] = (data.get("name"), data.get("version"))
                except (OSError, ValueError):
                    cache[key] = (None, None)
            else:
                cache[key] = (None, None)
        return cache[key]

    return lookup


def _cached_asset_rows(path):
    if path is not None and path.is_file():
        try:
            with path.open(encoding="utf-8") as stream:
                for line in stream:
                    row = json.loads(line)
                    if isinstance(row.get("asset_path"), str):
                        yield row
        except (OSError, ValueError):
            return


def scan_unity_assets(unity, previous_assets_path=None):
    """Merge the sorted prior catalog with the current validated asset walk."""
    pkg_lookup = _package_info_cache(unity)
    seen_guids = set()
    with closing(_cached_asset_rows(previous_assets_path)) as prior:
        prior_row = next(prior, None)
        for scope, meta_entry, meta_st, asset_entry, asset_st, asset_is_dir in _asset_pairs(unity):
            asset_path_obj = Path(asset_entry.path)
            rel_asset = asset_path_obj.relative_to(unity).as_posix()
            package_name, package_version = pkg_lookup(scope, rel_asset)
            identity = [
                asset_is_dir,
                0 if asset_is_dir else asset_st.st_size,
                0 if asset_is_dir else asset_st.st_mtime_ns,
                meta_st.st_size,
                meta_st.st_mtime_ns,
            ]
            key = rel_asset.casefold()
            while prior_row is not None and prior_row["asset_path"].casefold() < key:
                prior_row = next(prior, None)
            prev = prior_row if prior_row is not None and prior_row["asset_path"] == rel_asset else None
            if (
                prev is not None
                and prev.get("identity") == identity
                and prev.get("source_scope") == scope
                and prev.get("package_name") == package_name
                and prev.get("package_version") == package_version
                and isinstance(prev.get("guid"), str)
                and re.fullmatch(r"[0-9a-f]{32}", prev["guid"])
            ):
                row = prev
            else:
                meta_bytes = Path(meta_entry.path).read_bytes()
                guid = meta_guid(meta_bytes)
                try:
                    imp = importer(meta_bytes).decode("ascii")
                except ValueError:
                    imp = "Unknown"
                deps = references(meta_bytes) - {guid}
                scripts = set()
                asset_sha256 = None
                if not asset_is_dir:
                    asset_file = Path(asset_entry.path)
                    if asset_file.suffix.lower() in YAML and asset_st.st_size <= 128 * 1024 * 1024:
                        payload = asset_file.read_bytes()
                        asset_sha256 = hashlib.sha256(payload).hexdigest()
                        if payload.startswith(b"%YAML"):
                            deps |= references(payload) - {guid}
                            scripts |= script_references(payload)
                        del payload
                    else:
                        asset_sha256 = hash_file(asset_file).hex()
                row = {
                    "guid": guid,
                    "asset_path": rel_asset,
                    "asset_type": classify_asset_type(rel_asset, asset_is_dir, imp),
                    "importer": imp,
                    "source_scope": scope,
                    "package_name": package_name,
                    "package_version": package_version,
                    "asset_sha256": asset_sha256,
                    "dependency_guids": sorted(deps),
                    "script_guids": sorted(scripts),
                    "identity": identity,
                }
            guid = row["guid"]
            if guid in seen_guids:
                raise ValueError("同じGUIDのアセットが重複しています: " + guid)
            seen_guids.add(guid)
            yield row


def read_member(tf, member, limit=16 * 1024 * 1024):
    if member.size > limit:
        raise ValueError("メタ情報またはテキストアセットのサイズが未対応です")
    with tf.extractfile(member) as f:
        return f.read()


def inspect_archive(tf, *, retain_meta=True):
    members, paths, metas = {}, {}, {}
    for member in tf:
        name = member.name.rstrip("/")
        if member.isdir() and re.fullmatch(r"[0-9a-fA-F]{32}", name):
            continue
        if not member.isfile() or not re.fullmatch(r"[0-9a-fA-F]{32}/(?:asset|asset\.meta|pathname|preview\.png)", name):
            raise ValueError("安全でないか未対応のアーカイブ項目です")
        name = name.lower()
        if name in members:
            raise ValueError("アーカイブ内の項目が重複しています")
        members[name] = member
        # Read small records while the gzip stream is already at their offset.
        # Seeking backward for every pathname/meta repeatedly decompresses the archive.
        if name.endswith("/pathname"):
            paths[name] = pathname(read_member(tf, member, 65536))
        elif name.endswith("/asset.meta"):
            meta = read_member(tf, member)
            if meta_guid(meta) != name.split("/")[0]:
                raise ValueError("アーカイブ内のGUIDが一致しません")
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
            raise ValueError("パッケージ内のパスが重複しています")
        meta_member = members.get(guid + "/asset.meta")
        if meta_member is None:
            raise ValueError("アーカイブに対応するメタ情報がありません")
        meta, is_folder = metas[guid + "/asset.meta"]
        asset = members.get(guid + "/asset")
        if asset is None and not is_folder:
            raise ValueError("アーカイブに対応するアセットがありません")
        entries[guid] = (path, meta, asset)
        archive_paths[path.casefold()] = guid
    if any(name.split("/")[0] not in entries for name in members):
        raise ValueError("パス情報のないアーカイブ項目があります")
    prefabs = {g: p for g, (p, _, a) in entries.items() if a and p.lower().endswith(".prefab")}
    return entries, archive_paths, prefabs


def _valid_png_bytes(raw):
    return (
        len(raw) >= 24
        and raw[:8] == b"\x89PNG\r\n\x1a\n"
        and raw[12:16] == b"IHDR"
        and all(0 < int.from_bytes(raw[i:i + 4], "big") <= 2048 for i in (16, 20))
    )


def _prefab_yaml_hints(payload):
    has_mesh = re.search(rb"(?m)^--- !u!(?:137|23)\b", payload) is not None
    has_ma = b"ModularAvatar" in payload or b"VRCFury" in payload
    role_hint = None
    # A serialized descriptor is only a candidate hint. Unity
    # resolves inherited/stripped components and actual SDK types.
    for block in re.split(rb"(?m)^--- !u!", payload):
        if not block.startswith(b"114 "):
            continue
        if (re.search(rb"(?m)^  m_EditorClassIdentifier: .*VRCAvatarDescriptor\s*$", block)
                or (re.search(rb"(?m)^  ViewPosition:", block)
                    and re.search(rb"(?m)^  baseAnimationLayers:", block)
                    and re.search(rb"(?m)^  specialAnimationLayers:", block))):
            role_hint = "descriptor_candidate"
            break
    return has_mesh, has_ma, role_hint


def _write_preview_png(preview_dir, guid, raw):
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


def list_prefabs(package, preview_dir=None, asset_index=None):
    """Single-pass sequential scan of a .unitypackage: validates safety, extracts prefab hints & previews without gzip re-seeks."""
    previews, hints, mesh_hints, ma_hints = set(), {}, set(), set()
    members, paths, metas = {}, {}, {}
    preview_buffers = {}
    preview_buffered_bytes = 0
    overflow_previews = []
    preview_budget = 32 * 1024 * 1024
    with tarfile.open(package, "r:gz") as tf:
        for member in tf:
            name = member.name.rstrip("/")
            if member.isdir() and re.fullmatch(r"[0-9a-fA-F]{32}", name):
                continue
            if not member.isfile() or not re.fullmatch(r"[0-9a-fA-F]{32}/(?:asset|asset\.meta|pathname|preview\.png)", name):
                raise ValueError("安全でないか未対応のアーカイブ項目です")
            name = name.lower()
            if name in members:
                raise ValueError("アーカイブ内の項目が重複しています")
            members[name] = member
            guid, _, leaf = name.partition("/")
            if leaf == "pathname":
                paths[name] = pathname(read_member(tf, member, 65536))
            elif leaf == "asset.meta":
                meta = read_member(tf, member)
                if meta_guid(meta) != guid:
                    raise ValueError("アーカイブ内のGUIDが一致しません")
                is_folder = re.search(rb"^folderAsset:\s*yes\s*$", meta, re.M) is not None
                metas[name] = (None, is_folder)
            elif leaf == "asset" and member.size <= 16 * 1024 * 1024:
                known_path = paths.get(guid + "/pathname")
                if known_path is None or known_path.lower().endswith(".prefab"):
                    with tf.extractfile(member) as f:
                        head = f.read(5)
                        if head == b"%YAML":
                            payload = head + f.read()
                            has_mesh, has_ma, role_hint = _prefab_yaml_hints(payload)
                            del payload
                            if has_mesh:
                                mesh_hints.add(guid)
                            if has_ma:
                                ma_hints.add(guid)
                            if role_hint is not None:
                                hints[guid] = role_hint
            elif leaf == "preview.png" and preview_dir is not None and member.size <= 4 * 1024 * 1024:
                known_path = paths.get(guid + "/pathname")
                if known_path is None or known_path.lower().endswith(".prefab"):
                    if preview_buffered_bytes + member.size <= preview_budget:
                        raw = read_member(tf, member, 4 * 1024 * 1024)
                        if _valid_png_bytes(raw):
                            preview_buffers[guid] = raw
                            preview_buffered_bytes += len(raw)
                    else:
                        overflow_previews.append((guid, member))

        entries, archive_paths = {}, {}
        for name, member in members.items():
            if not name.endswith("/pathname"):
                continue
            guid = name.split("/")[0]
            path = paths[name]
            if path.casefold() in archive_paths:
                raise ValueError("パッケージ内のパスが重複しています")
            meta_member = members.get(guid + "/asset.meta")
            if meta_member is None:
                raise ValueError("アーカイブに対応するメタ情報がありません")
            meta, is_folder = metas[guid + "/asset.meta"]
            asset = members.get(guid + "/asset")
            if asset is None and not is_folder:
                raise ValueError("アーカイブに対応するアセットがありません")
            entries[guid] = (path, meta, asset)
            archive_paths[path.casefold()] = guid
        if any(name.split("/")[0] not in entries for name in members):
            raise ValueError("パス情報のないアーカイブ項目があります")
        prefabs = {g: p for g, (p, _, a) in entries.items() if a and p.lower().endswith(".prefab")}
        if asset_index is not None:
            asset_index.extend({"guid": guid, "path": entry[0]} for guid, entry in sorted(entries.items()))
        if preview_dir is not None:
            for guid in prefabs:
                raw = preview_buffers.pop(guid, None)
                if raw is not None:
                    _write_preview_png(preview_dir, guid, raw)
                    previews.add(guid)
            preview_buffers.clear()
            for guid, member in overflow_previews:
                if guid not in prefabs or guid in previews:
                    continue
                raw = read_member(tf, member, 4 * 1024 * 1024)
                if _valid_png_bytes(raw):
                    _write_preview_png(preview_dir, guid, raw)
                    previews.add(guid)
    return [{"guid": guid, "path": path, "preview_png": guid in previews,
             "role_hint": hints.get(guid, "unknown"),
             "has_mesh_hint": guid in mesh_hints,
             "has_ma_or_vf_hint": guid in ma_hints}
            for guid, path in sorted(prefabs.items(), key=lambda x: x[1])]


def package_path(booth, filename):
    package = Path(filename)
    if not package.is_absolute():
        package = booth / package
    package = safe(booth, package)
    relative = package.relative_to(booth)
    if (len(relative.parts) < 2 or not re.fullmatch(r"b[0-9]+", relative.parts[0])
            or package.suffix.lower() != ".unitypackage" or not package.is_file()):
        raise ValueError("BOOTH_ROOT/b<番号> 配下の保存済み .unitypackage を選んでください")
    return package


def member_hash(tf, member):
    if member is None:
        return None
    with tf.extractfile(member) as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def _open_verified_archive(stack, package, expected, scratch_dir):
    """Verify the source, then decompress once for random dependency reads."""
    stream = stack.enter_context(package.open("rb"))
    before = os.fstat(stream.fileno())
    if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
        return None
    stream.seek(0)
    raw = stack.enter_context(tempfile.TemporaryFile(dir=scratch_dir))
    with gzip.GzipFile(fileobj=stream, mode="rb") as compressed:
        shutil.copyfileobj(compressed, raw, length=1024 * 1024)
    after = os.fstat(stream.fileno())
    if (before.st_size, before.st_mtime_ns, before.st_ino) != (after.st_size, after.st_mtime_ns, after.st_ino):
        raise ValueError("展開中にパッケージの内容が変更されました")
    raw.seek(0)
    tf = stack.enter_context(tarfile.open(fileobj=raw, mode="r:"))
    return stream, before, tf, inspect_archive(tf)


def _open_selected_packages(booth, stack, package_specs, scratch_dir):
    """Open package archives once, verify SHA-256, and detect GUID/path conflicts."""
    archives, entries, archive_paths, entry_sources = {}, {}, {}, {}
    mochifitter_sources = set()
    for filename, expected in package_specs:
        package = package_path(booth, filename)
        pkg_source = package.relative_to(booth).as_posix()
        if package in archives:
            _, _, original_expected, _ = archives[package]
            if expected != original_expected:
                raise ValueError("異なるバージョンのパッケージが同時に選ばれています")
            continue
        opened = _open_verified_archive(stack, package, expected, scratch_dir)
        if opened is None:
            raise ValueError("選択したBOOTHパッケージが変更されました。再同期して選び直してください")
        stream, before, tf, (items, local_paths, prefabs) = opened
        if is_mochifitter_package(local_paths):
            mochifitter_sources.add(pkg_source)
        archives[package] = (stream, before, expected, prefabs)
        for key, (path, meta, asset) in items.items():
            existing = entries.get(key)
            if existing:
                old_path, old_meta, old_asset, old_tf = existing
                if old_path != path or old_meta != meta or member_hash(old_tf, old_asset) != member_hash(tf, asset):
                    raise ImportDependencyError(
                        "Conflicting GUID across selected packages: " + path,
                        error_code="conflicting_selected_guid",
                        target_guid=key,
                        missing_guids=[key],
                        resume_condition=f"選択した複数パッケージ間でGUID {key} ({path}) の内容が衝突しています。パッケージの組み合わせを確認してください。",
                    )
            else:
                if path.casefold() in archive_paths:
                    raise ImportDependencyError(
                        "Conflicting path across selected packages: " + path,
                        error_code="conflicting_selected_path",
                        resume_condition=f"選択した複数パッケージ間で出力先パス '{path}' が衝突しています。パッケージの組み合わせを確認してください。",
                    )
                entries[key] = (path, meta, asset, tf)
                archive_paths[path.casefold()] = key
                entry_sources[key] = {"source": pkg_source, "sha256": expected}
    return archives, entries, archive_paths, entry_sources, mochifitter_sources


def _sorted_candidates(candidates):
    return sorted(
        candidates,
        key=lambda candidate: (
            candidate.get("source", ""),
            candidate.get("sha256", ""),
            candidate.get("path", ""),
        ),
    )


def _conflict_candidate_names(candidates):
    return "、".join(sorted({candidate["source"] for candidate in candidates}))


def _conflicting_candidates_message(candidates_by_guid):
    candidates = [candidate for group in candidates_by_guid.values() for candidate in group]
    names = _conflict_candidate_names(candidates)
    if len(candidates_by_guid) > 1:
        detail = f"対象GUID {len(candidates_by_guid)}件、候補: {names}"
    else:
        detail = f"候補: {names}"
    return (
        "依存アセットの候補が複数あり、同じGUIDの内容が異なるため上書きせず停止しました"
        f"（{detail}）。"
        "このままでは衣装の依存関係を確定できないため改変を開始できません。"
        "対象パッケージの版を整理するか、Unityへ目的の依存アセットを手動導入して再同期してください。"
    )


def _make_dependency_resolver(
    booth, stack, archives, entries, archive_paths, entry_sources, mochifitter_sources, lookup_dependencies, scratch_dir
):
    product_roots = {package.relative_to(booth).parts[0] for package in archives}
    supplemental = {}

    def resolve_missing(guid):
        if lookup_dependencies is None:
            return False
        rows = sorted(lookup_dependencies(guid), key=lambda row: (row[0], row[1]))
        preferred = [row for row in rows if row[0].split("/", 1)[0] in product_roots]
        rows = preferred or rows
        matches = []
        for source, expected in rows:
            package = package_path(booth, source)
            if package in archives and package not in supplemental:
                continue
            if package not in supplemental:
                opened = _open_verified_archive(stack, package, expected, scratch_dir)
                if opened is None:
                    raise ValueError("依存するBOOTHパッケージが変更されました。再同期してください: " + source)
                stream, before, tf, (items, paths, prefabs) = opened
                if is_mochifitter_package(paths):
                    mochifitter_sources.add(source)
                archives[package] = (stream, before, expected, prefabs)
                supplemental[package] = (items, paths, tf)
            items, paths, tf = supplemental[package]
            if archives[package][2] != expected or guid not in items:
                raise ValueError("依存関係の対応情報がパッケージと一致しません。再同期してください: " + source)
            matches.append((items[guid], tf, paths, items, package, expected))
        if not matches:
            return False
        item, tf, paths, items, package, expected = matches[0]
        path, meta, asset = item
        for other, other_tf, _, _, _, _ in matches[1:]:
            other_path, other_meta, other_asset = other
            if (other_path != path or other_meta != meta
                    or member_hash(other_tf, other_asset) != member_hash(tf, asset)):
                candidates = _sorted_candidates([
                    {
                        "source": cand_pkg.relative_to(booth).as_posix(),
                        "sha256": cand_exp,
                        "path": cand_item[0],
                    }
                    for cand_item, _, _, _, cand_pkg, cand_exp in matches
                ])
                candidate_names = _conflict_candidate_names(candidates)
                raise ConflictingDependencyCandidates(
                    _conflicting_candidates_message({guid: candidates}),
                    error_code="conflicting_dependency_candidates",
                    target_guid=guid,
                    missing_guids=[guid],
                    missing_prerequisites=[{
                        "kind": "conflicting_dependency_candidates",
                        "target": guid,
                        "summary": f"GUID {guid} の依存候補が内容不一致: {candidate_names}",
                        "referrers": [],
                    }],
                    resume_condition=f"依存GUID {guid} の候補パッケージが複数あり内容が一致しません。対象パッケージの版を整理するか、Unityへ目的の依存アセットを手動導入して再同期してください。",
                    details={"candidates": candidates},
                )
        pkg_source = package.relative_to(booth).as_posix()

        def include(key):
            relative, metadata, payload = items[key]
            existing = entries.get(key)
            if existing:
                old_path, old_meta, old_asset, old_tf = existing
                if (old_path != relative or old_meta != metadata
                        or member_hash(old_tf, old_asset) != member_hash(tf, payload)):
                    raise ImportDependencyError(
                        "Conflicting dependency GUID: " + key,
                        error_code="conflicting_dependency_guid",
                        target_guid=key,
                        missing_guids=[key],
                        resume_condition=f"補完パッケージのGUID {key} ({relative}) が選択済みパッケージと衝突しています。",
                    )
                return
            previous = archive_paths.get(relative.casefold())
            if previous is not None and previous != key:
                raise ImportDependencyError(
                    "Conflicting dependency path: " + relative,
                    error_code="conflicting_dependency_path",
                    target_guid=key,
                    resume_condition=f"補完パッケージのパス '{relative}' が選択済みパッケージと衝突しています。",
                )
            entries[key] = (relative, metadata, payload, tf)
            archive_paths[relative.casefold()] = key
            entry_sources[key] = {"source": pkg_source, "sha256": expected}

        include(guid)
        for parent in Path(path).parents:
            key = paths.get(parent.as_posix().casefold())
            if key is not None:
                include(key)
        print("BOOTH dependency:", guid, "<-", pkg_source,
              "sha256:", expected, flush=True)
        return True

    return resolve_missing


def import_prefabs(
    booth,
    unity,
    data,
    selections,
    lookup_dependencies=None,
    *,
    before_write=None,
    lookup_existing_provenance=None,
    resolved_paths=None,
):
    if not selections:
        return []
    if unity_lock.unity_project_is_open(unity):
        raise ImportDependencyError(
            "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。",
            error_code="unity_editor_open",
            resume_condition="Unity Editor を閉じてから再実行してください。",
        )
    with ExitStack() as stack:
        archives, entries, archive_paths, entry_sources, mochifitter_sources = _open_selected_packages(
            booth, stack, [(filename, expected) for filename, _, expected in selections], data
        )
        selected = set()
        for filename, guid, _ in selections:
            package = package_path(booth, filename)
            _, _, _, prefabs = archives[package]
            guid = guid.lower()
            if guid not in prefabs:
                raise ValueError("選択したGUIDはパッケージ内のPrefabではありません")
            selected.add(guid)
        resolve_missing = _make_dependency_resolver(
            booth, stack, archives, entries, archive_paths, entry_sources, mochifitter_sources, lookup_dependencies, data
        )
        return import_archives(
            unity,
            data,
            entries,
            archive_paths,
            selected,
            archives,
            resolve_missing,
            entry_sources=entry_sources,
            allowed_mochifitter_sources=mochifitter_sources,
            before_write=before_write,
            lookup_existing_provenance=lookup_existing_provenance,
            resolved_paths=resolved_paths,
        )


def import_mochifitter_packages(
    booth,
    unity,
    data,
    package_specs,
    lookup_dependencies=None,
    *,
    before_write=None,
    lookup_existing_provenance=None,
    resolved_paths=None,
):
    """Safely import verified MochiFitter core and profile assets under Assets/OutfitRetargetingSystem."""
    if not package_specs:
        return []
    if unity_lock.unity_project_is_open(unity):
        raise ImportDependencyError(
            "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。",
            error_code="unity_editor_open",
            resume_condition="Unity Editor を閉じてから再実行してください。",
        )
    with ExitStack() as stack:
        archives, entries, archive_paths, entry_sources, mochifitter_sources = _open_selected_packages(
            booth, stack, package_specs, data
        )
        for filename, _ in package_specs:
            pkg_source = package_path(booth, filename).relative_to(booth).as_posix()
            if pkg_source not in mochifitter_sources:
                raise ImportDependencyError(
                    "Not a recognized MochiFitter package: " + pkg_source,
                    error_code="invalid_mochifitter_package",
                    resume_condition="選択されたMochiFitterプロファイル・本体パッケージの構成を確認してください。",
                )
        _, existing_paths = installed(unity)
        selected = {
            guid for guid, (path, _, _, _) in entries.items()
            if path.casefold().startswith(MOCHIFITTER_ROOT)
            and not (path.casefold() in existing_paths and existing_paths[path.casefold()].is_file())
        }
        if not selected:
            return []
        resolve_missing = _make_dependency_resolver(
            booth, stack, archives, entries, archive_paths, entry_sources, mochifitter_sources, lookup_dependencies, data
        )
        return import_archives(
            unity,
            data,
            entries,
            archive_paths,
            selected,
            archives,
            resolve_missing,
            entry_sources=entry_sources,
            allowed_mochifitter_sources=mochifitter_sources,
            before_write=before_write,
            lookup_existing_provenance=lookup_existing_provenance,
            resolved_paths=resolved_paths,
        )


def import_archives(
    unity,
    data,
    entries,
    archive_paths,
    selected,
    archives,
    resolve_missing=None,
    *,
    entry_sources=None,
    allowed_mochifitter_sources=(),
    before_write=None,
    lookup_existing_provenance=None,
    resolved_paths=None,
):
    guids, paths = installed(unity)
    entry_sources = entry_sources or {}
    allowed_mochifitter_sources = set(allowed_mochifitter_sources)
    with tempfile.TemporaryDirectory(dir=data, prefix="import-") as scratch:
        staged = Path(scratch)
        yaml_hashes, implicit_folders = {}, set()
        reused_yaml = []
        closure, visited, queue = set(), set(), sorted(selected)
        missing, referenced_by, script_referenced = set(), {}, set()
        conflict_errors, unsupported_assets = {}, []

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
                try:
                    resolved = resolve_missing is not None and resolve_missing(guid)
                except ConflictingDependencyCandidates as exc:
                    conflict_errors[guid] = exc
                    continue
                if not resolved:
                    missing.add(guid)
                    continue
            closure.add(guid)
            path, meta, asset, tf = entries[guid]
            # Reuse installed packages rather than copying their code into Assets.
            if guid in guids and package_asset(unity, guids[guid]):
                if guid in selected:
                    raise ValueError("選択したPrefabはAssets配下のPrefabではありません")
                continue
            enqueue(references(meta) - {guid}, path + ".meta")
            if asset:
                suffix = Path(path).suffix.lower()
                if suffix in YAML:
                    payload = read_member(tf, asset, 128 * 1024 * 1024)
                    if not payload.startswith(b"%YAML"):
                        raise ValueError("未対応の非テキストUnityアセットです: " + path)
                    enqueue(references(payload) - {guid}, path, script_references(payload))
                    # Reuse this payload instead of decompressing the same YAML again.
                    if guid in guids:
                        yaml_hashes[guid] = hashlib.sha256(payload).digest()
                    else:
                        with (staged / guid).open("xb") as out:
                            out.write(payload)
                    del payload
                elif suffix not in SAFE_RAW:
                    pkg_src = (entry_sources.get(guid) or {}).get("source")
                    if not (pkg_src in allowed_mochifitter_sources and _is_allowed_mochifitter_asset(path)):
                        unsupported_assets.append({
                            "guid": guid,
                            "path": path,
                            "suffix": suffix or "(no extension)",
                            "package": entry_sources.get(guid),
                        })
            for parent in Path(path).parents:
                key = parent.as_posix().casefold()
                if key in archive_paths:
                    queue.append(archive_paths[key])
                elif parent.as_posix() not in {"Assets", "."} and key not in paths:
                    implicit_folders.add(parent.as_posix())

        if conflict_errors:
            conflict_guids = sorted(conflict_errors)
            candidates_by_guid = {
                g: _sorted_candidates(conflict_errors[g].details.get("candidates", []))
                for g in conflict_guids
            }
            conflict_refs = {
                g: sorted(referenced_by.get(g, ())) for g in conflict_guids
            }
            prerequisites = []
            for g in conflict_guids:
                cands = candidates_by_guid[g]
                refs = conflict_refs[g]
                prerequisites.append({
                    "kind": "conflicting_dependency_candidates",
                    "target": g,
                    "summary": f"GUID {g} の依存候補が内容不一致: {_conflict_candidate_names(cands)}",
                    "referrers": refs,
                })
            raise ConflictingDependencyCandidates(
                _conflicting_candidates_message(candidates_by_guid),
                error_code="conflicting_dependency_candidates",
                target_guid=conflict_guids[0] if len(conflict_guids) == 1 else None,
                missing_guids=conflict_guids,
                referenced_by=conflict_refs,
                missing_prerequisites=prerequisites,
                resume_condition="依存GUIDの候補パッケージが複数あり内容が一致しません。対象パッケージの版を整理するか、Unityへ目的の依存アセットを手動導入して再同期してください。",
                details={"candidates_by_guid": candidates_by_guid},
            )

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

        if unsupported_assets:
            unsupported_assets.sort(key=lambda item: (item["path"].casefold(), item["guid"]))
            refs_map = {}
            prerequisites = []
            for item in unsupported_assets:
                refs = sorted(referenced_by.get(item["guid"], ()))
                item["referrers"] = refs
                refs_map[item["guid"]] = refs
                pkg = item.get("package")
                pkg_label = f" [{pkg['source']}]" if pkg and pkg.get("source") else ""
                prerequisites.append({
                    "kind": "unsupported_asset_type",
                    "target": item["guid"],
                    "summary": f"手動インポートが必要な形式 {item['suffix']}: {item['path']}{pkg_label}",
                    "referrers": refs,
                })
            suffix_list = ", ".join(sorted({item["suffix"] for item in unsupported_assets}))
            raise ImportDependencyError(
                "Manual import required for asset type: "
                + ", ".join(item["path"] for item in unsupported_assets),
                error_code="unsupported_asset_type",
                target_guid=unsupported_assets[0]["guid"] if len(unsupported_assets) == 1 else None,
                missing_guids=[item["guid"] for item in unsupported_assets],
                referenced_by=refs_map,
                missing_prerequisites=prerequisites,
                resume_condition=f"未対応形式のアセット（{suffix_list}）を該当BOOTHパッケージからUnityへ手動インポートして保存した後、再同期・再実行してください。",
                details={"unsupported_assets": unsupported_assets},
            )

        # An explicit folder from a supplemental package supersedes an implicit
        # folder discovered earlier in the same dependency traversal.
        implicit_folders = {path for path in implicit_folders if path.casefold() not in archive_paths}
        plan = []
        guid_path_collisions = []
        # Read asset payloads in archive order; commit directories before children.
        # Sorting by destination during extraction forces gzip to seek backwards.
        archive_order = {id(tf): index for index, tf in enumerate(
            dict.fromkeys(entries[g][3] for g in sorted(closure)))}
        for relative in sorted(implicit_folders, key=lambda value: (value.count("/"), value.casefold())):
            dest = safe(unity, relative)
            dest_meta = safe(unity, Path(str(dest) + ".meta"))
            if dest.exists() or dest_meta.exists():
                raise ValueError("管理外の親フォルダと競合しています: " + relative)
            guid = uuid.uuid5(IMPLICIT_FOLDER_NAMESPACE, relative.casefold()).hex
            if guid in guids or guid in entries:
                raise ValueError("生成した親フォルダのGUIDが競合しています: " + relative)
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
                existing_rel = existing.relative_to(unity).as_posix()
                req_prov = entry_sources.get(guid)
                existing_prov = (
                    lookup_existing_provenance(guid, existing_rel)
                    if lookup_existing_provenance is not None else None
                )
                referrers = sorted(referenced_by.get(guid, ())) or [path]
                guid_path_collisions.append({
                    "guid": guid,
                    "requested_path": path,
                    "existing_path": existing_rel,
                    "requested_package": req_prov,
                    "existing_provenance": existing_prov,
                    "referrers": referrers,
                })
                continue
            if guid_path_collisions:
                continue
            if (path.casefold() in paths and paths[path.casefold()] != dest
                or (path + ".meta").casefold() in paths and paths[(path + ".meta").casefold()] != dest_meta):
                raise ImportDependencyError(
                    "Case-insensitive destination collision: " + path,
                    error_code="case_insensitive_destination_collision",
                    target_guid=guid,
                    referenced_by={guid: sorted(referenced_by.get(guid, ())) or [path]},
                    resume_condition=f"大文字・小文字違いの同名パスが既に存在するため '{path}' を配置できません。Unityで既存資産のパスを確認してください。",
                )
            if existing is not None:
                if not dest_meta.is_file() or importer(dest_meta.read_bytes()) != importer(meta):
                    raise ImportDependencyError(
                        "Existing importer mismatch: " + path,
                        error_code="existing_importer_mismatch",
                        target_guid=guid,
                        referenced_by={guid: sorted(referenced_by.get(guid, ())) or [path]},
                        missing_prerequisites=[{
                            "kind": "existing_importer_mismatch",
                            "target": guid,
                            "summary": f"既存アセット '{path}' (GUID: {guid}) のImporter種別が一致しません",
                            "referrers": sorted(referenced_by.get(guid, ())) or [path],
                        }],
                        resume_condition=f"既存アセット '{path}' (GUID: {guid}) のImporter構成を確認して整理してください。",
                    )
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
                    req_prov = entry_sources.get(guid)
                    pkg_label = f" [{req_prov['source']}]" if req_prov and req_prov.get("source") else ""
                    raise ImportDependencyError(
                        "Existing asset content conflict: " + path,
                        error_code="existing_asset_content_conflict",
                        target_guid=guid,
                        referenced_by={guid: sorted(referenced_by.get(guid, ())) or [path]},
                        missing_prerequisites=[{
                            "kind": "existing_asset_content_conflict",
                            "target": guid,
                            "summary": f"既存アセット '{path}' (GUID: {guid}) と内容が一致しません{pkg_label}",
                            "referrers": sorted(referenced_by.get(guid, ())) or [path],
                        }],
                        resume_condition=f"既存アセット '{path}' とパッケージ内の同一GUID資産の内容が異なります。上書きしないため既存資産またはパッケージ版を確認してください。",
                    )
                if resolved_paths is not None:
                    resolved_paths.append(dest.relative_to(unity).as_posix())
                    resolved_paths.append(dest_meta.relative_to(unity).as_posix())
                continue
            if dest.exists() or dest_meta.exists():
                raise ValueError("管理外の保存先と競合しています: " + path)
            source = None
            if asset is not None:
                source = staged / guid
                if Path(path).suffix.lower() not in YAML:
                    with tf.extractfile(asset) as src, source.open("xb") as out:
                        shutil.copyfileobj(src, out)
            plan.append((dest, dest_meta, source, meta))
        if guid_path_collisions:
            refs_map = {c["guid"]: c["referrers"] for c in guid_path_collisions}
            prerequisites = []
            parts = []
            for c in guid_path_collisions:
                req_pkg = c.get("requested_package") or {}
                req_label = req_pkg.get("source") or "selected package"
                ex_prov = c.get("existing_provenance")
                ex_label = f" / existing: {ex_prov}" if ex_prov else ""
                parts.append(
                    f"{c['requested_path']} (guid={c['guid']}, existing={c['existing_path']}, package={req_label}{ex_label})"
                )
                prerequisites.append({
                    "kind": "guid_path_collision",
                    "target": c["guid"],
                    "summary": (
                        f"GUID {c['guid']} は既に '{c['existing_path']}'{ex_label} として存在するため "
                        f"'{c['requested_path']}' ({req_label}) へ配置できません"
                    ),
                    "referrers": c["referrers"],
                })
            raise ImportDependencyError(
                "GUID already exists at a different path: " + "; ".join(parts),
                error_code="guid_path_collision",
                target_guid=guid_path_collisions[0]["guid"] if len(guid_path_collisions) == 1 else None,
                missing_guids=[c["guid"] for c in guid_path_collisions],
                referenced_by=refs_map,
                missing_prerequisites=prerequisites,
                resume_condition="既存アセットと取り込み対象のGUID配置パスが衝突しています。重複するアセット・パッケージの整理後に再実行してください。",
                details={"collisions": guid_path_collisions},
            )
        if unity_lock.unity_project_is_open(unity):
            raise ImportDependencyError(
                "Unity Editorが開いているため処理できません。Unity Editorを閉じてから再実行してください。",
                error_code="unity_editor_open",
                resume_condition="Unity Editor を閉じてから再実行してください。",
            )
        for stream, before, _, _ in archives.values():
            after = os.fstat(stream.fileno())
            if (before.st_size, before.st_mtime_ns, before.st_ino) != (after.st_size, after.st_mtime_ns, after.st_ino):
                raise ValueError("取り込み中にパッケージの内容が変更されました")
        # Preflight is complete. No replacement, deletion, or automatic script import.
        sorted_plan = sorted(
            plan, key=lambda entry: (len(entry[0].parts), entry[0].as_posix())
        )
        if resolved_paths is not None:
            for dest, dest_meta, _, _ in sorted_plan:
                resolved_paths.append(dest.relative_to(unity).as_posix())
                resolved_paths.append(dest_meta.relative_to(unity).as_posix())
        if before_write is not None:
            before_write(sorted_plan)
        for dest, dest_meta, source, meta in sorted_plan:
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


INSPECT_ROOT_REL = "Assets/__KaihenInspect__"
INSPECT_ROOT_META_REL = "Assets/__KaihenInspect__.meta"
INSPECT_MARKER_NAME = "inspect-staging-owner.json"


def _retry_unlink(path):
    """Remove an owned temporary file, tolerating short Windows handle release lag."""
    for attempt in range(6):
        try:
            path.unlink()
            return
        except FileNotFoundError:
            return
        except OSError as exc:
            transient = exc.errno in (5, 13, 32, 33) or getattr(exc, "winerror", None) in (5, 32, 33)
            if not transient or attempt == 5:
                raise
            time.sleep(0.05 * (attempt + 1))


def _inspect_marker_path(unity, scratch_dir):
    if scratch_dir is None:
        return safe(unity, "Library/KaihenFactory/" + INSPECT_MARKER_NAME)
    root = Path(scratch_dir)
    if not no_links(root):
        raise ValueError("検査管理情報の保存先にリンクが含まれています: " + str(root))
    return root / INSPECT_MARKER_NAME


def _inspect_unity_key(unity):
    try:
        resolved = Path(unity).resolve()
    except OSError:
        resolved = Path(unity)
    return os.path.normcase(str(resolved))


def _write_inspect_marker(marker_path, unity, created_root, created_root_meta,
                          created_files, created_dirs):
    payload = {
        "schema_version": 1,
        "unity_project": _inspect_unity_key(unity),
        "root": INSPECT_ROOT_REL,
        "root_meta": INSPECT_ROOT_META_REL,
        "created_root": bool(created_root),
        "created_root_meta": bool(created_root_meta),
        "files": sorted({p.relative_to(unity).as_posix() for p in created_files}),
        "dirs": sorted({p.relative_to(unity).as_posix() for p in created_dirs}),
    }
    parent = marker_path.parent
    if not no_links(parent):
        raise ValueError("検査管理情報の保存先にリンクが含まれています: " + str(parent))
    tmp = marker_path.with_name(marker_path.name + ".tmp")
    if not no_links(tmp):
        raise ValueError("検査管理情報にリンクが含まれています: " + str(tmp))
    tmp.write_text(json.dumps(payload, ensure_ascii=False, sort_keys=True, indent=2), encoding="utf-8")
    os.replace(tmp, marker_path)


def _cleanup_previous_inspect_staging(unity, marker_path):
    """Recover only files explicitly recorded as ours by a prior inspection marker.

    Any user/unknown entry under Assets/__KaihenInspect__ is preserved; the caller
    fails closed if the directory is still non-empty afterwards.
    """
    marker_path = Path(marker_path)
    if not marker_path.exists():
        return
    if not no_links(marker_path) or not marker_path.is_file():
        raise ValueError("Assets/__KaihenInspect__ の管理情報が安全でないため保持してください")
    try:
        marker = json.loads(marker_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise ValueError("Assets/__KaihenInspect__ の管理情報を読めないため保持してください: " + str(exc)) from exc
    if (not isinstance(marker, dict)
            or marker.get("schema_version") != 1
            or marker.get("root") != INSPECT_ROOT_REL
            or marker.get("root_meta") != INSPECT_ROOT_META_REL
            or marker.get("unity_project") != _inspect_unity_key(unity)):
        raise ValueError("Assets/__KaihenInspect__ の管理情報が一致しないため保持してください")

    inspect_root = safe(unity, INSPECT_ROOT_REL)
    inspect_meta = safe(unity, INSPECT_ROOT_META_REL)
    marker_files_raw = marker.get("files")
    marker_dirs_raw = marker.get("dirs")
    if not isinstance(marker_files_raw, list) or not isinstance(marker_dirs_raw, list):
        raise ValueError("Assets/__KaihenInspect__ の管理情報が不正なため保持してください")
    prefix = INSPECT_ROOT_REL + "/"
    owned_files = set()
    owned_dirs = set()
    for bucket, values in ((owned_files, marker_files_raw), (owned_dirs, marker_dirs_raw)):
        for rel in values:
            if not isinstance(rel, str) or not rel.startswith(prefix) or "\\" in rel:
                raise ValueError("Assets/__KaihenInspect__ の管理情報が不正なため保持してください")
            if any(part in ("", ".", "..") for part in rel.split("/")):
                raise ValueError("Assets/__KaihenInspect__ の管理情報が不正なため保持してください")
            candidate = safe(unity, rel)
            if (not candidate.resolve().is_relative_to(inspect_root.resolve())
                    or rel in (INSPECT_ROOT_REL, INSPECT_ROOT_META_REL)):
                raise ValueError("Assets/__KaihenInspect__ の管理情報が不正なため保持してください")
            bucket.add(rel)

    # Remove only explicitly owned files. Unknown entries are never touched.
    failed_owned = False
    for rel in sorted(owned_files):
        path = safe(unity, rel)
        if not no_links(path):
            failed_owned = True
            continue
        try:
            if path.is_file():
                _retry_unlink(path)
        except OSError:
            failed_owned = True
    # Remove only owned directories when empty, deepest first.
    for rel in sorted(owned_dirs, key=lambda r: (r.count("/"), len(r)), reverse=True):
        path = safe(unity, rel)
        if not path.exists():
            continue
        if not no_links(path) or not path.is_dir():
            failed_owned = True
            continue
        try:
            if not any(path.iterdir()):
                path.rmdir()
        except OSError:
            failed_owned = True

    root_present = inspect_root.exists()
    if inspect_root.exists():
        if not no_links(inspect_root) or not inspect_root.is_dir():
            failed_owned = True
        elif not any(inspect_root.iterdir()):
            if marker.get("created_root"):
                try:
                    inspect_root.rmdir()
                    root_present = False
                except OSError:
                    failed_owned = True
        else:
            root_present = True
            # Keep any unknown entries; they make the caller fail closed.
    if (not failed_owned and marker.get("created_root_meta")
            and inspect_meta.is_file() and no_links(inspect_meta)
            and not inspect_root.exists()):
        try:
            _retry_unlink(inspect_meta)
        except OSError:
            failed_owned = True
    if not failed_owned and marker_path.is_file() and no_links(marker_path):
        try:
            _retry_unlink(marker_path)
        except OSError:
            pass
    if failed_owned:
        raise ValueError(
            "Assets/__KaihenInspect__ の管理対象を完全に削除できないため保持しました"
        )


@contextmanager
def stage_prefab_inspection_closures(booth, unity, items, *, scratch_dir=None):
    """Temporarily stage unimported non-script prefab closures with strict ownership tracking."""
    if not items:
        yield {}
        return
    inspect_root = safe(unity, INSPECT_ROOT_REL)
    inspect_meta = safe(unity, INSPECT_ROOT_META_REL)
    marker_path = _inspect_marker_path(unity, scratch_dir)

    for check_path in (unity / "Assets", inspect_root, inspect_meta):
        if not no_links(check_path):
            raise ValueError("一時保存先のパスにリンクが含まれています: " + str(check_path))

    # Recover managed leftovers from an interrupted/partially cleaned prior run
    # before staging into a run-scoped child directory. Unknown root entries stay
    # untouched and retain the create-new collision checks below.
    _cleanup_previous_inspect_staging(unity, marker_path)

    if inspect_root.exists() and not inspect_root.is_dir():
        raise ValueError("Assets/__KaihenInspect__ がディレクトリではないため保持してください")
    try:
        baseline_root_entries = set(inspect_root.iterdir()) if inspect_root.exists() else set()
    except OSError as exc:
        raise ValueError("Assets/__KaihenInspect__ の既存内容を確認できないため保持してください") from exc

    created_root = not inspect_root.exists()
    created_root_meta = not inspect_meta.exists()
    created_dirs = []
    created_files = []
    run_tag = uuid.uuid4().hex[:8]

    def _cleanup():
        unknown = []
        failed_owned = []
        root_resolved = inspect_root.resolve()
        for fpath in reversed(created_files):
            if not no_links(fpath):
                unknown.append(str(fpath))
                continue
            try:
                if fpath.is_file() and fpath.resolve().is_relative_to(root_resolved):
                    _retry_unlink(fpath)
            except OSError:
                failed_owned.append(str(fpath))
        for dpath in sorted(created_dirs, key=lambda p: len(p.parts), reverse=True):
            if not dpath.exists():
                continue
            if not no_links(dpath) or not dpath.is_dir():
                unknown.append(str(dpath))
                continue
            leftovers = list(dpath.iterdir())
            if leftovers:
                unknown.extend(p.relative_to(unity).as_posix() for p in leftovers)
                continue
            try:
                dpath.rmdir()
            except OSError:
                failed_owned.append(str(dpath))
        if inspect_root.exists():
            if not no_links(inspect_root) or not inspect_root.is_dir():
                unknown.append("Assets/__KaihenInspect__")
            else:
                leftovers = list(inspect_root.iterdir())
                new_leftovers = [p for p in leftovers if p not in baseline_root_entries]
                if new_leftovers:
                    unknown.extend(p.relative_to(unity).as_posix() for p in new_leftovers)
                elif created_root:
                    try:
                        inspect_root.rmdir()
                    except OSError:
                        failed_owned.append(str(inspect_root))
        if not unknown and not failed_owned and created_root_meta and inspect_meta.is_file() and no_links(inspect_meta):
            if not inspect_root.exists():
                try:
                    _retry_unlink(inspect_meta)
                except OSError:
                    failed_owned.append(str(inspect_meta))
        if not unknown and not failed_owned and marker_path.is_file() and no_links(marker_path):
            try:
                _retry_unlink(marker_path)
            except OSError:
                pass
        if unknown or failed_owned:
            remaining = sorted(set(unknown + failed_owned))[:10]
            raise ValueError(
                "Assets/__KaihenInspect__ に不明な内容が残ったため保持しました: "
                + ", ".join(remaining)
            )

    guids, _ = installed(unity)
    staged_paths = {}
    staged_guids = {}
    by_pkg = {}
    for it in items:
        pg = it["prefab_guid"].lower()
        if pg in guids and guids[pg].is_relative_to(unity / "Assets"):
            staged_paths[it["cache_key"]] = guids[pg].relative_to(unity).as_posix()
            continue
        by_pkg.setdefault((it["source"], it["sha256"]), []).append(it)

    if not by_pkg:
        try:
            yield staged_paths
        finally:
            _cleanup()
        return

    def _ensure_dir_chain(target_dir):
        current = inspect_root
        for part in target_dir.relative_to(inspect_root).parts:
            current = current / part
            if not no_links(current):
                raise ValueError("一時保存先のサブフォルダにリンクが含まれています: " + str(current))
            if not current.exists():
                current.mkdir(exist_ok=False)
                created_dirs.append(current)
                mpath = Path(str(current) + ".meta")
                if not no_links(mpath):
                    raise ValueError("一時保存先のフォルダメタ情報にリンクが含まれています: " + str(mpath))
                if mpath.exists():
                    raise ValueError("一時保存先に既存のフォルダメタ情報があります: " + str(mpath))
                fguid = uuid.uuid5(IMPLICIT_FOLDER_NAMESPACE, current.relative_to(unity).as_posix().casefold()).hex
                with mpath.open("xb") as out:
                    created_files.append(mpath)
                    out.write((
                        f"fileFormatVersion: 2\nguid: {fguid}\nfolderAsset: yes\n"
                        "DefaultImporter:\n  externalObjects: {}\n  userData: \n"
                        "  assetBundleName: \n  assetBundleVariant: \n"
                    ).encode("utf-8"))

    try:
        if created_root:
            inspect_root.mkdir(parents=False, exist_ok=False)
        if created_root_meta:
            root_folder_guid = uuid.uuid5(IMPLICIT_FOLDER_NAMESPACE, "assets/__kaiheninspect__").hex
            with inspect_meta.open("xb") as out:
                out.write((
                    f"fileFormatVersion: 2\nguid: {root_folder_guid}\nfolderAsset: yes\n"
                    "DefaultImporter:\n  externalObjects: {}\n  userData: \n"
                    "  assetBundleName: \n  assetBundleVariant: \n"
                ).encode("utf-8"))
        for (pkg_source, expected), pkg_items in sorted(by_pkg.items()):
            with ExitStack() as stack:
                pkg_file = package_path(booth, pkg_source)
                opened = _open_verified_archive(stack, pkg_file, expected, scratch_dir)
                if opened is None:
                    continue
                _, _, tf, (entries, _, prefabs) = opened
                scope_tag = f"{run_tag}_{expected[:12]}"
                for it in pkg_items:
                    pg = it["prefab_guid"].lower()
                    if pg not in prefabs:
                        continue
                    visited, queue = set(), [pg]
                    while queue:
                        g = queue.pop()
                        if g in visited or g in guids:
                            continue
                        visited.add(g)
                        if g not in entries:
                            continue
                        path, meta, asset = entries[g]
                        if g in staged_guids:
                            if g == pg:
                                staged_paths[it["cache_key"]] = staged_guids[g]
                            continue
                        if asset is None:
                            continue
                        suffix = Path(path).suffix.lower()
                        if suffix in YAML:
                            if asset.size <= 64 * 1024 * 1024:
                                payload = read_member(tf, asset, 64 * 1024 * 1024)
                                if payload.startswith(b"%YAML"):
                                    for dep in references(payload) - {g}:
                                        queue.append(dep)
                                else:
                                    payload = None
                            else:
                                payload = None
                        elif suffix in SAFE_RAW:
                            payload = None
                        else:
                            continue
                        rel_inside = path[len("Assets/"):] if path.startswith("Assets/") else path
                        dest = safe(inspect_root, f"{scope_tag}/{rel_inside}")
                        _ensure_dir_chain(dest.parent)
                        dest_meta = safe(inspect_root, f"{scope_tag}/{rel_inside}.meta")
                        if dest.exists() or dest_meta.exists():
                            raise ValueError("一時保存先に既存のファイルまたはメタ情報があります。上書きせず保持してください: " + str(dest))
                        if payload is not None:
                            with dest.open("xb") as out:
                                created_files.append(dest)
                                out.write(payload)
                        else:
                            with tf.extractfile(asset) as src, dest.open("xb") as out:
                                created_files.append(dest)
                                shutil.copyfileobj(src, out)
                        with dest_meta.open("xb") as out:
                            created_files.append(dest_meta)
                            out.write(meta)
                        rel_asset = dest.relative_to(unity).as_posix()
                        staged_guids[g] = rel_asset
                        if g == pg:
                            staged_paths[it["cache_key"]] = rel_asset
        _write_inspect_marker(
            marker_path, unity, created_root, created_root_meta,
            created_files, created_dirs,
        )
        yield staged_paths
    finally:
        _cleanup()
