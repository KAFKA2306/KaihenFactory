"""Bring a self-made outfit (not from BOOTH) into Unity and reserve a private trial avatar.

`import` copies only what the outfit Prefab references, with its .meta files.
`request` reserves a new private avatar named KF試験_<outfit>_<body>_<NN>; build it with
`kaihenfactory --task create-avatar` and upload it from Continuous Avatar Uploader.
"""
import argparse
import json
import os
import re
import sys
import uuid
from pathlib import Path

import kaihen
from unitypackage import META, fail_walk, meta_guid, no_links, references, safe

TRIAL_PREFIX = "KF試験"
# Files whose body (not only the .meta) can point at other assets.
TEXT_ASSETS = {".prefab", ".mat", ".asset", ".anim", ".controller", ".overridecontroller",
               ".mask", ".playable", ".unity"}


def _extended(path):
    """SDK .meta files inside a deep project exceed the 260-character Windows limit."""
    return Path("\\\\?\\" + os.path.abspath(path)) if os.name == "nt" else path


def _plain(path):
    """Links and entries Windows cannot stat (WSL symlinks) stay out of the index.

    A reference that only they could satisfy is then reported as missing.
    """
    try:
        return no_links(path)
    except OSError:
        return False


def _skip_wsl_link(error):
    # WinError 1920: a WSL symlink that Windows cannot open. Anything else still stops.
    if getattr(error, "winerror", None) != 1920:
        fail_walk(error)


def _meta_index(root):
    """guid -> asset path for every .meta below root."""
    index = {}
    if not root.is_dir():
        return index
    for directory, dirs, names in root.walk(on_error=_skip_wsl_link):
        dirs[:] = [d for d in dirs if _plain(directory / d)]
        for name in names:
            path = directory / name
            if not name.endswith(".meta") or not _plain(path):
                continue
            match = META.search(_extended(path).read_bytes())
            if match:
                index[match.group(1).decode().lower()] = path.with_name(name[:-5])
    return index


def outfit_closure(prefab, available_guids):
    """Return (source project root, files under Assets that the Prefab needs).

    A reference that exists neither in the source Assets nor in the target project stops the import.
    """
    prefab = prefab.resolve(strict=True)
    assets = next((p for p in prefab.parents if p.name == "Assets"), None)
    if assets is None or prefab.suffix.lower() != ".prefab":
        raise ValueError("Assets配下の .prefab を指定してください")
    source = _meta_index(assets)
    needed, pending, missing = set(), [prefab], set()
    while pending:
        asset = pending.pop()
        if asset in needed:
            continue
        meta = asset.with_name(asset.name + ".meta")
        if not asset.is_file() or not meta.is_file() or not no_links(asset) or not no_links(meta):
            raise ValueError(f"素材または.metaがありません: {asset.name}")
        needed.add(asset)
        meta_bytes = meta.read_bytes()
        refs = references(meta_bytes)
        if asset.suffix.lower() in TEXT_ASSETS:
            refs |= references(asset.read_bytes())
        for guid in refs - {meta_guid(meta_bytes)}:
            if guid in source:
                if source[guid].is_file():
                    pending.append(source[guid])
            elif guid not in available_guids:
                missing.add(guid)
    if missing:
        raise ValueError("取り込み先にもソースのAssetsにも無い参照があります: " + ", ".join(sorted(missing)))
    return assets.parent, sorted(needed)


def import_outfit(prefab, unity):
    """Copy the closure into the same Assets path. Existing different content is never overwritten."""
    target_assets = _meta_index(unity / "Assets")
    available = set(target_assets) | set(_meta_index(unity / "Packages")) | set(
        _meta_index(unity / "Library/PackageCache"))
    project, assets = outfit_closure(prefab, available)

    files = []
    for asset in assets:
        relative = asset.relative_to(project).as_posix()
        guid = meta_guid(asset.with_name(asset.name + ".meta").read_bytes())
        existing = target_assets.get(guid)
        if existing is not None and existing.relative_to(unity).as_posix().casefold() != relative.casefold():
            raise ValueError(f"同じGUIDが別の場所にあります: {relative}")
        files.append((asset, relative))
        files.append((asset.with_name(asset.name + ".meta"), relative + ".meta"))
        # Keep folder GUIDs from the source when the target folder is new.
        for folder in asset.parents:
            if folder == project / "Assets":
                break
            meta = folder.with_name(folder.name + ".meta")
            entry = (meta, meta.relative_to(project).as_posix())
            if meta.is_file() and not safe(unity, entry[1]).exists() and entry not in files:
                files.append(entry)

    writes = []
    for source, relative in files:
        destination = safe(unity, relative)
        data = source.read_bytes()
        if not destination.exists():
            writes.append((destination, data))
        elif destination.read_bytes() != data:
            raise ValueError(f"内容の違うファイルが既にあります。上書きしません: {relative}")
    for destination, data in writes:
        kaihen.write_atomic(destination, data)
    root = prefab.resolve()
    return {
        "prefab_path": root.relative_to(project).as_posix(),
        "prefab_guid": meta_guid(root.with_name(root.name + ".meta").read_bytes()),
        "written": len(writes),
        "unchanged": len(files) - len(writes),
    }


def next_trial_name(unity, outfit, body):
    """Item display name `<outfit>_<body>_<NN>`, numbered past every reservation and Prefab."""
    stem = kaihen.naming_sanitize_segment(f"{outfit}_{body}", "")
    if not stem:
        raise ValueError("衣装名と体名を指定してください")
    used = [item.get("display_name") or ""
            for row in kaihen.history_rows(safe(unity, ".kaihenfactory/requests"))
            for item in row.get("items") or ()]
    used += kaihen.existing_prefab_names(unity)
    numbers = [int(m.group(1)) for name in used
               if (m := re.search(re.escape(stem) + r"_(\d+)", name))]
    return f"{stem}_{max(numbers, default=0) + 1:02d}"


def _prefab_guid(unity, prefab_path, label):
    meta = safe(unity, prefab_path + ".meta")
    if not safe(unity, prefab_path).is_file() or not meta.is_file():
        raise ValueError(f"{label}Prefabが取り込まれていません。先に import を実行してください")
    return meta_guid(meta.read_bytes())


def request_outfit(unity, prefab_path, outfit, body, *, like=None, avatar_prefab=None,
                   source_character="", target_character=""):
    """Reserve a new private avatar on an existing reservation's body or on an avatar Prefab in Assets.

    With no characters the outfit was made for this body and is attached as is (native).
    """
    if bool(like) == bool(avatar_prefab):
        raise ValueError("--like と --avatar-prefab のどちらか一方を指定してください")
    if bool(source_character) != bool(target_character):
        raise ValueError("変換する場合は元の体と合わせる体の両方を指定してください")
    fit_mode = "mochifitter" if source_character else "native"
    if like:
        base = kaihen.read_json(safe(unity, f".kaihenfactory/requests/{uuid.UUID(like)}.json"))
    else:
        avatar_guid = _prefab_guid(unity, avatar_prefab, "アバター")
        base = {"avatar_package": None, "avatar_prefab_guid": avatar_guid,
                "avatar_product_key": f"asset:{avatar_guid}", "avatar_display_name": body}
    guid = _prefab_guid(unity, prefab_path, "衣装")
    selection_id = str(uuid.uuid4())
    avatar_keys = ("avatar_package", "avatar_prefab_guid", "avatar_product_key",
                   "mod_base_keep_objects", "mod_base_remove_objects", "strip_base_clothing")
    row = {key: base[key] for key in avatar_keys if key in base}
    row.update({
        "selection_id": selection_id,
        "decision": "accepted",
        "origin": "manual",
        "display_name_schema": 2,
        "avatar_display_name": TRIAL_PREFIX,
        # Shown in the app; the base reservation's own outfit must not carry over.
        "avatar_name": f"{base.get('avatar_display_name') or base['avatar_name']} + {outfit}",
        "items": [{
            "display_name": next_trial_name(unity, outfit, body),
            # No BOOTH package: the Prefab already lives in Assets.
            "product_key": f"asset:{guid}",
            "package": None,
            "prefab_guid": guid,
            "fit_mode": fit_mode,
            "source_character": source_character,
            "target_character": target_character,
            "profile_id": "",
        }],
        "fit_mode": fit_mode,
        "compatibility_confirmed": True,
        "compatibility_source": "mochifitter" if source_character else "manual",
        "platforms": ["windows"],
        "overrides": [],
        "upload_mode": "new",
        "visibility": "private",
        "public_confirmed": False,
        "blueprint_id": None,
        "upload_setting_id": None,
        "supersedes_selection_id": None,
        "update_from_selection_id": None,
    })
    job = kaihen.job_for(row, {"attempt_id": str(uuid.uuid4()), "selection_id": selection_id,
                               "request_hash": kaihen.request_hash(row)})
    kaihen.save(safe(unity, f".kaihenfactory/requests/{selection_id}.json"), row)
    return {"selection_id": selection_id, "avatar_name": job["output_name"]}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    importing = sub.add_parser("import", help="衣装Prefabと参照素材をUnityへ取り込む")
    importing.add_argument("prefab", type=Path)
    requesting = sub.add_parser("request", help="非公開の試験アバターを予約する")
    requesting.add_argument("prefab_path", help="取り込み先の Assets/... .prefab")
    avatar = requesting.add_mutually_exclusive_group(required=True)
    avatar.add_argument("--like", help="体を引き継ぐ既存予約の selection_id")
    avatar.add_argument("--avatar-prefab", help="着せる体の Assets/... .prefab（取り込み済み）")
    requesting.add_argument("--outfit", required=True)
    requesting.add_argument("--body", required=True)
    requesting.add_argument("--source-character", default="",
                            help="MochiFitter設定の元キャラ名（同じ体用の衣装なら省略し、変換しない）")
    requesting.add_argument("--target-character", default="", help="MochiFitter設定の変換先名")
    for command in (importing, requesting):
        command.add_argument("--unity", type=Path, required=True, help="取り込み先Unityプロジェクト")
    args = parser.parse_args(argv)

    unity = args.unity.resolve(strict=True)
    data = safe(unity, "Library/KaihenFactory")
    data.mkdir(parents=True, exist_ok=True)
    try:
        with kaihen.writer_lock(safe(data, "writer.lock"), command="local-outfit " + args.command):
            if kaihen.unity_lock.unity_project_is_open(unity):
                raise ValueError(kaihen.unity_lock.MESSAGE)
            if args.command == "import":
                result = import_outfit(args.prefab, unity)
            else:
                result = request_outfit(unity, args.prefab_path, args.outfit, args.body,
                                        like=args.like, avatar_prefab=args.avatar_prefab,
                                        source_character=args.source_character,
                                        target_character=args.target_character)
    except (kaihen.WriterBusy, OSError, ValueError) as exc:
        print(f"stopped: {exc}", file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
