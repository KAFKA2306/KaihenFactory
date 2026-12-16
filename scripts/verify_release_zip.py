"""Check that a Windows distribution ZIP matches a reviewed SHA-256 inventory."""
import argparse
import hashlib
import json
import re
import stat
from pathlib import Path, PurePosixPath
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

REQUIRED = {"kaihenfactory.exe", "THIRD_PARTY_LICENSES.txt", "sbom.spdx.json"}
LICENSE_FILE = "LICENSE"
PRIVATE = {
    "config.json", "library", "assets", "packages", "projectsettings", "usersettings",
    "logs", "sources", "vault", "checkpoints", "python", "python.exe", "uv.exe",
    "mise.exe", "cargo.exe", "git.exe",
}
PATH = re.compile(r"[A-Za-z0-9_-][A-Za-z0-9_. /-]*\Z")
RESERVED = re.compile(r"con|prn|aux|nul|com[0-9]|lpt[0-9]", re.I)
SHA = re.compile(r"[0-9a-f]{64}\Z")


def unique_keys(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate inventory key")
    return result


def safe_name(name):
    return (
        PATH.fullmatch(name)
        and not name.casefold().endswith(
            (".unitypackage", ".duckdb", ".gguf", ".pem", ".pfx", ".py", ".pyc")
        )
        and all(
            part and part == part.strip(" .") and not part.startswith(".")
            and part.casefold() not in PRIVATE
            and not RESERVED.fullmatch(part.split(".")[0])
            for part in name.split("/")
        )
    )


def verify(archive, inventory, *, require_license=False):
    required = REQUIRED | ({LICENSE_FILE} if require_license else set())
    if not isinstance(inventory, dict) or not required <= inventory.keys():
        raise ValueError("missing required release files")
    if any(
        not safe_name(name) or not isinstance(digest, str) or not SHA.fullmatch(digest)
        for name, digest in inventory.items()
    ):
        raise ValueError("unsafe inventory path or invalid SHA-256")
    with ZipFile(archive) as zipped:
        entries = zipped.infolist()
        actual = {entry.filename for entry in entries}
        folded = {name.casefold() for name in actual}
        if actual != inventory.keys() or len(entries) != len(folded):
            raise ValueError("ZIP differs from inventory or has a Windows path collision")
        if any(str(p) in folded for name in folded for p in PurePosixPath(name).parents):
            raise ValueError("ZIP file and directory collision")
        if sum(entry.file_size for entry in entries) > 1 << 30 or len(entries) > 2048:
            raise ValueError("ZIP exceeds verification limits")
        for entry in entries:
            name = entry.filename
            mode = stat.S_IFMT(entry.external_attr >> 16)
            if (
                entry.orig_filename != name or not safe_name(name)
                or mode not in (0, stat.S_IFREG) or entry.flag_bits & 1
                or entry.compress_type not in (ZIP_STORED, ZIP_DEFLATED)
            ):
                raise ValueError(f"unsafe ZIP entry: {name}")
            with zipped.open(entry) as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != inventory[name]:
                    raise ValueError(f"SHA-256 mismatch: {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("inventory", type=Path, help="independently reviewed path-to-SHA-256 JSON")
    parser.add_argument(
        "--require-license",
        action="store_true",
        help="require root LICENSE file to be present in archive and inventory",
    )
    args = parser.parse_args()
    inventory = json.loads(args.inventory.read_text(encoding="utf-8"), object_pairs_hook=unique_keys)
    verify(args.archive, inventory, require_license=args.require_license)
    with args.archive.open("rb") as stream:
        print(hashlib.file_digest(stream, "sha256").hexdigest())


if __name__ == "__main__":
    main()
