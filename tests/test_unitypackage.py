import hashlib
import io
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src" / "kaihenfactory"))

from unitypackage import (
    MissingDependencies,
    classify_missing_dependencies,
    import_prefabs,
    installed_package_controller_scripts,
    script_references,
)


def _write_unitypackage(path, assets):
    """Build a synthetic .unitypackage tar.gz for isolated tests."""
    with tarfile.open(path, "w:gz") as tf:
        for guid, rel_path, meta_bytes, data_bytes in assets:
            for suffix, payload in (
                ("pathname", rel_path.encode("utf-8")),
                ("asset.meta", meta_bytes),
                ("asset", data_bytes),
            ):
                if payload is None:
                    continue
                info = tarfile.TarInfo(f"{guid}/{suffix}")
                info.size = len(payload)
                tf.addfile(info, io.BytesIO(payload))


class MissingDependencyClassificationTests(unittest.TestCase):
    def test_non_script_missing_dependencies_are_warnings(self):
        missing = {"a" * 32, "b" * 32, "c" * 32}
        script_refs = {"b" * 32}

        strict, warnings = classify_missing_dependencies(missing, script_refs)

        self.assertEqual(strict, {"b" * 32})
        self.assertEqual(warnings, {"a" * 32, "c" * 32})

    def test_only_unresolved_monoscript_fields_are_strict(self):
        payload = b"""%YAML 1.1
MonoBehaviour:
  m_Script: {fileID: 11500000, guid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, type: 3}
AnimatorState:
  m_Motion: {fileID: 7400000, guid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, type: 2}
  m_DstState: {fileID: 110200000, guid: cccccccccccccccccccccccccccccccc, type: 2}
"""

        self.assertEqual(script_references(payload), {"a" * 32})

    def test_no_missing_dependencies_produces_no_warning_or_error(self):
        self.assertEqual(classify_missing_dependencies(set(), set()), (set(), set()))

    def test_installed_package_controller_legacy_scripts_become_warnings(self):
        legacy_ctrl_script = "1" * 32
        custom_ctrl_script = "2" * 32
        prefab_shared_script = "3" * 32
        referenced_by = {
            legacy_ctrl_script: {"Assets/Avatar/Action.controller"},
            custom_ctrl_script: {"Assets/Avatar/FX.controller"},
            prefab_shared_script: {"Assets/Avatar/Action.controller", "Assets/Avatar/Model.prefab"},
        }

        strict, warnings = classify_missing_dependencies(
            {legacy_ctrl_script, custom_ctrl_script, prefab_shared_script},
            {legacy_ctrl_script, custom_ctrl_script, prefab_shared_script},
            referenced_by,
            {legacy_ctrl_script, prefab_shared_script},
        )

        self.assertEqual(strict, {custom_ctrl_script, prefab_shared_script})
        self.assertEqual(warnings, {legacy_ctrl_script})

    def test_import_prefabs_allows_installed_package_controller_legacy_scripts_only(self):
        legacy_script = "1fd687a8b78918546a663b526eaa9622"
        unknown_script = "deadbeef" * 4
        assets_ctrl_only_script = "cafe" * 8
        ctrl_guid = "a" * 32
        prefab_guid = "b" * 32
        folder_guid = "c" * 32

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            data = root / "data"
            pkg_root = unity / "Packages" / "com.vrchat.avatars" / "Samples"
            pkg_root.mkdir(parents=True)
            (unity / "Assets" / "Existing").mkdir(parents=True)
            data.mkdir()

            # Package sample controller contains legacy_script; Assets controller must NOT whitelist.
            (pkg_root / "vrc_Action.controller").write_text(
                "%YAML 1.1\nMonoBehaviour:\n  m_Script: {fileID: 11500000, guid: "
                + legacy_script
                + ", type: 3}\n",
                encoding="utf-8",
            )
            (unity / "Assets" / "Existing" / "Ignore.controller").write_text(
                "%YAML 1.1\nMonoBehaviour:\n  m_Script: {fileID: 11500000, guid: "
                + assets_ctrl_only_script
                + ", type: 3}\n",
                encoding="utf-8",
            )
            (unity / "Assets" / "Existing" / "Ignore.controller.meta").write_text(
                "fileFormatVersion: 2\nguid: " + ("9" * 32) + "\nDefaultImporter:\n",
                encoding="utf-8",
            )
            self.assertEqual(installed_package_controller_scripts(unity), {legacy_script})

            prod_dir = booth / "b12345"
            prod_dir.mkdir(parents=True)
            folder_meta = f"fileFormatVersion: 2\nguid: {folder_guid}\nfolderAsset: yes\nDefaultImporter:\n".encode()
            ctrl_meta = f"fileFormatVersion: 2\nguid: {ctrl_guid}\nNativeFormatImporter:\n".encode()
            prefab_meta = f"fileFormatVersion: 2\nguid: {prefab_guid}\nPrefabImporter:\n".encode()

            ok_pkg = prod_dir / "ok.unitypackage"
            _write_unitypackage(ok_pkg, [
                (folder_guid, "Assets/TestAvatar", folder_meta, None),
                (ctrl_guid, "Assets/TestAvatar/Action.controller", ctrl_meta,
                 f"%YAML 1.1\nMonoBehaviour:\n  m_Script: {{fileID: 11500000, guid: {legacy_script}, type: 3}}\n".encode()),
                (prefab_guid, "Assets/TestAvatar/Avatar.prefab", prefab_meta,
                 f"%YAML 1.1\nGameObject:\n  m_Controller: {{fileID: 9100000, guid: {ctrl_guid}, type: 2}}\n".encode()),
            ])
            ok_sha = hashlib.sha256(ok_pkg.read_bytes()).hexdigest()
            warnings = import_prefabs(booth, unity, data, [("b12345/ok.unitypackage", prefab_guid, ok_sha)])
            self.assertEqual(len(warnings), 1)
            self.assertEqual(warnings[0]["guids"], [legacy_script])
            self.assertTrue((unity / "Assets/TestAvatar/Avatar.prefab").is_file())

            bad_pkg = prod_dir / "bad.unitypackage"
            bad_ctrl_guid = "d" * 32
            bad_prefab_guid = "e" * 32
            _write_unitypackage(bad_pkg, [
                (bad_ctrl_guid, "Assets/TestAvatar/Bad.controller",
                 f"fileFormatVersion: 2\nguid: {bad_ctrl_guid}\nNativeFormatImporter:\n".encode(),
                 f"%YAML 1.1\nMonoBehaviour:\n  m_Script: {{fileID: 11500000, guid: {unknown_script}, type: 3}}\n".encode()),
                (bad_prefab_guid, "Assets/TestAvatar/Bad.prefab",
                 f"fileFormatVersion: 2\nguid: {bad_prefab_guid}\nPrefabImporter:\n".encode(),
                 f"%YAML 1.1\nGameObject:\n  m_Controller: {{fileID: 9100000, guid: {bad_ctrl_guid}, type: 2}}\n".encode()),
            ])
            bad_sha = hashlib.sha256(bad_pkg.read_bytes()).hexdigest()
            with self.assertRaises(MissingDependencies) as ctx:
                import_prefabs(booth, unity, data, [("b12345/bad.unitypackage", bad_prefab_guid, bad_sha)])
            self.assertEqual(ctx.exception.strict_guids, [unknown_script])


def _import_existing_material(existing_path, existing_importer="NativeFormatImporter",
                              existing_asset=b"%YAML 1.1\nMaterial:\n  serializedVersion: 8\n",
                              resolved_paths=None):
    material_guid = "d" * 32
    prefab_guid = "e" * 32
    package_material = b"%YAML 1.1\nMaterial:\n  serializedVersion: 6\n"
    prefab = (
        "%YAML 1.1\nGameObject:\n  m_Material: {fileID: 2100000, guid: "
        + material_guid + ", type: 2}\n"
    ).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        booth = root / "booth"
        unity = root / "unity"
        data = root / "data"
        existing = unity / existing_path
        existing.parent.mkdir(parents=True)
        (unity / "Packages").mkdir(parents=True)
        data.mkdir()
        existing.write_bytes(existing_asset)
        existing.with_suffix(existing.suffix + ".meta").write_text(
            f"fileFormatVersion: 2\nguid: {material_guid}\n{existing_importer}:\n",
            encoding="utf-8",
        )
        package_dir = booth / "b12345"
        package_dir.mkdir(parents=True)
        package = package_dir / "reuse.unitypackage"
        _write_unitypackage(package, [
            (material_guid, "Assets/TestAvatar/Materials/Body.mat",
             f"fileFormatVersion: 2\nguid: {material_guid}\nNativeFormatImporter:\n".encode(),
             package_material),
            (prefab_guid, "Assets/TestAvatar/Avatar.prefab",
             f"fileFormatVersion: 2\nguid: {prefab_guid}\nPrefabImporter:\n".encode(),
             prefab),
        ])
        expected = hashlib.sha256(package.read_bytes()).hexdigest()
        warnings = import_prefabs(
            booth, unity, data, [("b12345/reuse.unitypackage", prefab_guid, expected)],
            resolved_paths=resolved_paths,
        )
        return warnings, existing.read_bytes(), (unity / "Assets/TestAvatar/Avatar.prefab").is_file()


class ExistingYamlAssetReuseTests(unittest.TestCase):
    def test_same_guid_path_and_importer_reuses_existing_yaml_with_warning(self):
        existing_yaml = b"%YAML 1.1\nMaterial:\n  serializedVersion: 8\n  m_Parent: {fileID: 0}\n"

        warnings, actual, prefab_created = _import_existing_material(
            "Assets/TestAvatar/Materials/Body.mat", existing_asset=existing_yaml
        )

        self.assertEqual(actual, existing_yaml)
        self.assertTrue(prefab_created)
        self.assertEqual(warnings, [{
            "error_code": "existing_yaml_asset_reused",
            "reused_assets": [{
                "guid": "d" * 32,
                "path": "Assets/TestAvatar/Materials/Body.mat",
                "importer": "NativeFormatImporter",
            }],
        }])

    def test_same_guid_at_different_path_remains_strict(self):
        with self.assertRaisesRegex(ValueError, "GUID already exists at a different path"):
            _import_existing_material("Assets/TestAvatar/Materials/Other.mat")

    def test_importer_mismatch_remains_strict(self):
        with self.assertRaisesRegex(ValueError, "Existing importer mismatch"):
            _import_existing_material(
                "Assets/TestAvatar/Materials/Body.mat", existing_importer="TextureImporter"
            )

    def test_non_yaml_content_mismatch_remains_strict(self):
        with self.assertRaisesRegex(ValueError, "Existing asset content conflict"):
            _import_existing_material(
                "Assets/TestAvatar/Materials/Body.mat", existing_asset=b"\x00binary"
            )

    def test_resolved_paths_record_reused_and_new_assets_for_unity_resume(self):
        resolved = []
        warnings, _actual, prefab_created = _import_existing_material(
            "Assets/TestAvatar/Materials/Body.mat", resolved_paths=resolved
        )
        self.assertEqual(len(warnings), 1)
        self.assertTrue(prefab_created)
        self.assertIn("Assets/TestAvatar/Materials/Body.mat", resolved)
        self.assertIn("Assets/TestAvatar/Materials/Body.mat.meta", resolved)
        self.assertIn("Assets/TestAvatar/Avatar.prefab", resolved)
        self.assertIn("Assets/TestAvatar/Avatar.prefab.meta", resolved)


if __name__ == "__main__":
    unittest.main()
