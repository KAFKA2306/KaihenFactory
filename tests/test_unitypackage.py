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
    ConflictingDependencyCandidates,
    ImportDependencyError,
    MissingDependencies,
    classify_missing_dependencies,
    import_archives,
    import_prefabs,
    installed_package_controller_scripts,
    scan_unity_assets,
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
                              existing_asset=b"%YAML 1.1\nMaterial:\n  serializedVersion: 8\n"):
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
            booth, unity, data, [("b12345/reuse.unitypackage", prefab_guid, expected)]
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


class StructuredDependencyErrorTests(unittest.TestCase):
    def test_guid_path_collision_reports_provenance_and_referrers(self):
        colliding_guid = "a" * 32
        prefab_guid = "b" * 32
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth, unity, data = root / "booth", root / "unity", root / "data"
            (unity / "Assets/Existing").mkdir(parents=True)
            (unity / "Packages").mkdir(parents=True)
            data.mkdir()
            (unity / "Assets/Existing/Old.mat").write_text("%YAML 1.1\nMaterial:\n", encoding="utf-8")
            (unity / "Assets/Existing/Old.mat.meta").write_text(
                f"fileFormatVersion: 2\nguid: {colliding_guid}\nNativeFormatImporter:\n",
                encoding="utf-8",
            )
            pkg_dir = booth / "b100"
            pkg_dir.mkdir(parents=True)
            pkg = pkg_dir / "item.unitypackage"
            _write_unitypackage(pkg, [
                (colliding_guid, "Assets/New/New.mat",
                 f"fileFormatVersion: 2\nguid: {colliding_guid}\nNativeFormatImporter:\n".encode(),
                 b"%YAML 1.1\nMaterial:\n"),
                (prefab_guid, "Assets/New/Avatar.prefab",
                 f"fileFormatVersion: 2\nguid: {prefab_guid}\nPrefabImporter:\n".encode(),
                 f"%YAML 1.1\nGameObject:\n  m_Mat: {{fileID: 2100000, guid: {colliding_guid}, type: 2}}\n".encode()),
            ])
            sha = hashlib.sha256(pkg.read_bytes()).hexdigest()
            with self.assertRaises(ImportDependencyError) as ctx:
                import_prefabs(
                    booth,
                    unity,
                    data,
                    [("b100/item.unitypackage", prefab_guid, sha)],
                    lookup_existing_provenance=lambda g, p: f"BOOTH取り込み (local:b999 at {p})",
                )
            exc = ctx.exception
            self.assertEqual(exc.error_code, "guid_path_collision")
            self.assertEqual(exc.target_guid, colliding_guid)
            self.assertIn("Assets/Existing/Old.mat", str(exc))
            self.assertIn("b100/item.unitypackage", str(exc))
            self.assertEqual(exc.referenced_by[colliding_guid], ["Assets/New/Avatar.prefab"])
            self.assertEqual(exc.details["collisions"][0]["existing_path"], "Assets/Existing/Old.mat")
            self.assertEqual(exc.details["collisions"][0]["requested_package"]["source"], "b100/item.unitypackage")
            self.assertTrue(exc.resume_condition)

    def test_conflicting_dependency_candidates_collects_all_candidates_and_referrers(self):
        dep_guid = "c" * 32
        mat1_guid = "d" * 32
        mat2_guid = "e" * 32
        prefab_guid = "f" * 32
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth, unity, data = root / "booth", root / "unity", root / "data"
            (unity / "Assets").mkdir(parents=True)
            (unity / "Packages").mkdir(parents=True)
            data.mkdir()
            (booth / "b201").mkdir(parents=True)
            (booth / "b202").mkdir(parents=True)
            (booth / "b203").mkdir(parents=True)

            cand1 = booth / "b202/dep1.unitypackage"
            _write_unitypackage(cand1, [
                (dep_guid, "Assets/Shared/Tex.png",
                 f"fileFormatVersion: 2\nguid: {dep_guid}\nTextureImporter:\n".encode(),
                 b"PNG_V1"),
            ])
            cand2 = booth / "b203/dep2.unitypackage"
            _write_unitypackage(cand2, [
                (dep_guid, "Assets/Shared/Tex.png",
                 f"fileFormatVersion: 2\nguid: {dep_guid}\nTextureImporter:\n".encode(),
                 b"PNG_V2"),
            ])
            main_pkg = booth / "b201/main.unitypackage"
            _write_unitypackage(main_pkg, [
                (mat1_guid, "Assets/Outfit/Mat1.mat",
                 f"fileFormatVersion: 2\nguid: {mat1_guid}\nNativeFormatImporter:\n".encode(),
                 f"%YAML 1.1\nMaterial:\n  m_Tex: {{fileID: 2800000, guid: {dep_guid}, type: 3}}\n".encode()),
                (mat2_guid, "Assets/Outfit/Mat2.mat",
                 f"fileFormatVersion: 2\nguid: {mat2_guid}\nNativeFormatImporter:\n".encode(),
                 f"%YAML 1.1\nMaterial:\n  m_Tex: {{fileID: 2800000, guid: {dep_guid}, type: 3}}\n".encode()),
                (prefab_guid, "Assets/Outfit/Dress.prefab",
                 f"fileFormatVersion: 2\nguid: {prefab_guid}\nPrefabImporter:\n".encode(),
                 (
                     "%YAML 1.1\nGameObject:\n"
                     f"  m_Mat1: {{fileID: 2100000, guid: {mat1_guid}, type: 2}}\n"
                     f"  m_Mat2: {{fileID: 2100000, guid: {mat2_guid}, type: 2}}\n"
                 ).encode()),
            ])
            sha1 = hashlib.sha256(cand1.read_bytes()).hexdigest()
            sha2 = hashlib.sha256(cand2.read_bytes()).hexdigest()
            main_sha = hashlib.sha256(main_pkg.read_bytes()).hexdigest()

            with self.assertRaises(ConflictingDependencyCandidates) as ctx:
                import_prefabs(
                    booth,
                    unity,
                    data,
                    [("b201/main.unitypackage", prefab_guid, main_sha)],
                    lookup_dependencies=lambda g: [
                        ("b202/dep1.unitypackage", sha1),
                        ("b203/dep2.unitypackage", sha2),
                    ] if g == dep_guid else [],
                )
            exc = ctx.exception
            self.assertEqual(exc.error_code, "conflicting_dependency_candidates")
            self.assertEqual(exc.target_guid, dep_guid)
            self.assertEqual(
                exc.referenced_by[dep_guid],
                ["Assets/Outfit/Mat1.mat", "Assets/Outfit/Mat2.mat"],
            )
            cands = exc.details["candidates_by_guid"][dep_guid]
            self.assertEqual({c["source"] for c in cands}, {"b202/dep1.unitypackage", "b203/dep2.unitypackage"})
            self.assertEqual({c["sha256"] for c in cands}, {sha1, sha2})
            self.assertTrue(exc.resume_condition)

    def test_unsupported_asset_type_collects_all_disallowed_paths_and_referrers(self):
        cs_guid = "1" * 32
        cginc_guid = "2" * 32
        prefab_guid = "3" * 32
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth, unity, data = root / "booth", root / "unity", root / "data"
            (unity / "Assets").mkdir(parents=True)
            (unity / "Packages").mkdir(parents=True)
            data.mkdir()
            (booth / "b300").mkdir(parents=True)
            pkg = booth / "b300/scripts.unitypackage"
            _write_unitypackage(pkg, [
                (cs_guid, "Assets/Custom/Helper.cs",
                 f"fileFormatVersion: 2\nguid: {cs_guid}\nMonoImporter:\n".encode(),
                 b"public class Helper {}"),
                (cginc_guid, "Assets/Custom/Common.cginc",
                 f"fileFormatVersion: 2\nguid: {cginc_guid}\nDefaultImporter:\n".encode(),
                 b"// shader include"),
                (prefab_guid, "Assets/Custom/Item.prefab",
                 f"fileFormatVersion: 2\nguid: {prefab_guid}\nPrefabImporter:\n".encode(),
                 (
                     "%YAML 1.1\nGameObject:\n"
                     f"  m_A: {{fileID: 11500000, guid: {cs_guid}, type: 3}}\n"
                     f"  m_B: {{fileID: 10900000, guid: {cginc_guid}, type: 3}}\n"
                 ).encode()),
            ])
            sha = hashlib.sha256(pkg.read_bytes()).hexdigest()
            with self.assertRaises(ImportDependencyError) as ctx:
                import_prefabs(booth, unity, data, [("b300/scripts.unitypackage", prefab_guid, sha)])
            exc = ctx.exception
            self.assertEqual(exc.error_code, "unsupported_asset_type")
            paths = {item["path"] for item in exc.details["unsupported_assets"]}
            self.assertEqual(paths, {"Assets/Custom/Common.cginc", "Assets/Custom/Helper.cs"})
            self.assertEqual(exc.referenced_by[cs_guid], ["Assets/Custom/Item.prefab"])
            self.assertEqual(exc.referenced_by[cginc_guid], ["Assets/Custom/Item.prefab"])
            self.assertTrue(exc.resume_condition)

    def test_scan_unity_assets_indexes_assets_packages_and_cache_incrementally(self):
        asset_guid = "4" * 32
        pkg_guid = "5" * 32
        cache_guid = "6" * 32
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            (unity / "Assets/Props").mkdir(parents=True)
            (unity / "Packages/com.example.vpm").mkdir(parents=True)
            (unity / "Library/PackageCache/com.example.reg@1.2.3").mkdir(parents=True)
            (unity / "Packages/packages-lock.json").write_text(
                '{"dependencies":{"com.example.reg":{"version":"1.2.3","source":"registry"}}}',
                encoding="utf-8",
            )
            (unity / "Packages/com.example.vpm/package.json").write_text(
                '{"name":"com.example.vpm","version":"2.0.0"}',
                encoding="utf-8",
            )
            (unity / "Library/PackageCache/com.example.reg@1.2.3/package.json").write_text(
                '{"name":"com.example.reg","version":"1.2.3"}',
                encoding="utf-8",
            )
            (unity / "Assets/Props/Body.mat").write_text(
                f"%YAML 1.1\nMaterial:\n  m_Shader: {{fileID: 4800000, guid: {cache_guid}, type: 3}}\n",
                encoding="utf-8",
            )
            (unity / "Assets/Props/Body.mat.meta").write_text(
                f"fileFormatVersion: 2\nguid: {asset_guid}\nNativeFormatImporter:\n",
                encoding="utf-8",
            )
            (unity / "Packages/com.example.vpm/Tool.prefab").write_text("%YAML 1.1\nGameObject:\n", encoding="utf-8")
            (unity / "Packages/com.example.vpm/Tool.prefab.meta").write_text(
                f"fileFormatVersion: 2\nguid: {pkg_guid}\nPrefabImporter:\n",
                encoding="utf-8",
            )
            (unity / "Library/PackageCache/com.example.reg@1.2.3/Lib.shader").write_text(
                "Shader \"Test\" {}", encoding="utf-8"
            )
            (unity / "Library/PackageCache/com.example.reg@1.2.3/Lib.shader.meta").write_text(
                f"fileFormatVersion: 2\nguid: {cache_guid}\nShaderImporter:\n",
                encoding="utf-8",
            )

            rows = scan_unity_assets(unity)
            by_guid = {r["guid"]: r for r in rows}
            self.assertEqual(by_guid[asset_guid]["asset_type"], "Material")
            self.assertEqual(by_guid[asset_guid]["dependency_guids"], [cache_guid])
            self.assertEqual(by_guid[pkg_guid]["source_scope"], "packages")
            self.assertEqual(by_guid[pkg_guid]["package_version"], "2.0.0")
            self.assertEqual(by_guid[cache_guid]["source_scope"], "package_cache")
            self.assertEqual(by_guid[cache_guid]["package_name"], "com.example.reg")

            prev_file = root / "assets.ndjson"
            import json
            prev_file.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            rows2 = scan_unity_assets(unity, prev_file)
            self.assertEqual(rows2, rows)

    def test_before_write_hook_runs_before_destination_files_exist(self):
        prefab_guid = "7" * 32
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth, unity, data = root / "booth", root / "unity", root / "data"
            (unity / "Assets").mkdir(parents=True)
            (unity / "Packages").mkdir(parents=True)
            data.mkdir()
            (booth / "b400").mkdir(parents=True)
            pkg = booth / "b400/hook.unitypackage"
            _write_unitypackage(pkg, [
                (prefab_guid, "Assets/Hook/Model.prefab",
                 f"fileFormatVersion: 2\nguid: {prefab_guid}\nPrefabImporter:\n".encode(),
                 b"%YAML 1.1\nGameObject:\n"),
            ])
            sha = hashlib.sha256(pkg.read_bytes()).hexdigest()
            observed_before = []

            def on_before(plan):
                for dest, dest_meta, _, _ in plan:
                    observed_before.append((dest.exists(), dest_meta.exists()))

            import_prefabs(
                booth, unity, data, [("b400/hook.unitypackage", prefab_guid, sha)],
                before_write=on_before,
            )
            self.assertTrue(observed_before)
            self.assertTrue(all(not d and not m for d, m in observed_before))
            self.assertTrue((unity / "Assets/Hook/Model.prefab").is_file())


if __name__ == "__main__":
    unittest.main()
