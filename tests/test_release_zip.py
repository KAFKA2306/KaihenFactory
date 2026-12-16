import hashlib
import json
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from zipfile import ZipFile, ZipInfo

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from verify_release_zip import LICENSE_FILE, REQUIRED, unique_keys, verify


class ReleaseZipTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.zip = Path(tmp.name) / "candidate.zip"
        self.files = {name: name.encode() for name in REQUIRED}
        self.inventory = {name: hashlib.sha256(data).hexdigest() for name, data in self.files.items()}

    def check(self, expected, extra=None, *, require_license=False):
        with ZipFile(self.zip, "w") as zipped:
            for name, data in self.files.items():
                zipped.writestr(name, data)
            if extra:
                zipped.writestr(*extra)
        verify(self.zip, expected, require_license=require_license)

    def test_reviewed_bytes_pass(self):
        self.check(self.inventory)
        license_digest = hashlib.sha256(b"license").hexdigest()
        self.files[LICENSE_FILE] = b"license"
        self.check(self.inventory | {LICENSE_FILE: license_digest}, require_license=True)

    def test_missing_license_fails_when_required(self):
        with self.assertRaisesRegex(ValueError, "missing required"):
            self.check(self.inventory, require_license=True)

    def test_unknown_or_mutated_bytes_fail(self):
        with self.assertRaisesRegex(ValueError, "differs"):
            self.check(self.inventory, ("surprise.txt", b"x"))
        self.files["kaihenfactory.exe"] = b"changed"
        with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
            self.check(self.inventory)

    def test_windows_and_private_names_fail(self):
        for name in ("../file", "config.json", "foo/Assets/file", "con.txt",
                     "python.exe", "out.unitypackage", "release.pfx", "foo /bar"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "unsafe inventory"):
                self.check(self.inventory | {name: "0" * 64}, (name, b"x"))

    def test_collisions_fail(self):
        with self.assertRaisesRegex(ValueError, "collision"):
            self.check(self.inventory | {"KaihenFactory.exe": "0" * 64}, ("KaihenFactory.exe", b"x"))
        with self.assertRaisesRegex(ValueError, "directory collision"):
            self.check(
                self.inventory | {"kaihenfactory.exe/child": "0" * 64},
                ("kaihenfactory.exe/child", b"x"),
            )

    def test_symlink_fails(self):
        info = ZipInfo("link")
        info.create_system = 3
        info.external_attr = (stat.S_IFLNK | 0o777) << 16
        with self.assertRaisesRegex(ValueError, "unsafe ZIP"):
            self.check(self.inventory | {"link": "0" * 64}, (info, b"x"))

    def test_duplicate_inventory_key_fails(self):
        with self.assertRaisesRegex(ValueError, "duplicate"):
            json.loads('{"file":"a","file":"b"}', object_pairs_hook=unique_keys)
