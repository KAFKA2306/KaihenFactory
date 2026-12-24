import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
import uuid
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]


def _write_owned_source_placeholders(sources):
    """Owned-avatar sources that sync always writes. Fixtures write them empty and not ready,
    so the dbt project resolves every source file without claiming any owned avatar data."""
    for name in ("booth_library_items", "mochifitter_community_sheet", "booth_item_demand", "booth_profile_search"):
        (sources / f"{name}.ndjson").write_text("", encoding="utf-8")
    status = [
        {"source": name, "ready": False, "error": "test fixture", "row_count": 0, "checked_on": "2026-01-01"}
        for name in ("booth_library_items", "mochifitter_community_sheet", "booth_item_demand", "booth_profile_search")
    ]
    (sources / "owned_source_status.ndjson").write_text(
        "\n".join(json.dumps(row, ensure_ascii=False, sort_keys=True) for row in status) + "\n",
        encoding="utf-8",
    )
SRC_PKG = ROOT / "src" / "kaihenfactory"
sys.path.insert(0, str(SRC_PKG))

import kaihen  # noqa: E402


class MochiFitterDirectoryAndConfigsTests(unittest.TestCase):
    def test_mochifitter_rows_preserves_booth_and_external_https_urls(self):
        payload = json.dumps({
            "profiles": [
                {
                    "id": "195",
                    "avatarName": "INABA",
                    "avatarNameUrl": "https://shop.booth.pm/items/100001",
                    "downloadLocation": "https://shop.booth.pm/items/100001",
                    "pricing": "無料",
                    "price": "0",
                    "official": True,
                    "forwardSupport": True,
                    "reverseSupport": True,
                    "profileVersion": "1.0",
                },
                {
                    "id": "196",
                    "avatarName": "椎名",
                    "avatarNameUrl": "https://shop.booth.pm/items/100001",
                    "downloadLocation": "https://shop.booth.pm/items/100001",
                    "pricing": "無料",
                    "price": "0",
                    "official": True,
                    "forwardSupport": True,
                    "reverseSupport": True,
                    "profileVersion": "1.0",
                },
                {
                    "id": "262",
                    "avatarName": "Example Avatar",
                    "avatarNameUrl": "https://shop.booth.pm/items/200002",
                    "downloadLocation": "https://docs.google.com/spreadsheets/d/example123",
                    "pricing": "無料",
                    "price": "0",
                    "official": True,
                    "forwardSupport": True,
                    "reverseSupport": True,
                    "profileVersion": "1.0",
                },
                {
                    "id": "999",
                    "avatarName": "Insecure",
                    "avatarNameUrl": "https://shop.booth.pm/items/300003",
                    "downloadLocation": "http://insecure.example/item",
                    "pricing": "無料",
                    "price": "0",
                    "official": False,
                    "forwardSupport": True,
                    "reverseSupport": False,
                    "profileVersion": "1.0",
                },
            ]
        }).encode("utf-8")
        expected_sha1 = kaihen.hashlib.sha1(
            b"blob " + str(len(payload)).encode() + b"\0" + payload
        ).hexdigest()
        with tempfile.TemporaryDirectory() as tmp:
            db_dir = Path(tmp)
            (db_dir / "mochifitter-profiles.json").write_bytes(payload)
            with mock.patch.object(kaihen, "MOCHIFITTER_BLOB", expected_sha1):
                rows, err = kaihen.mochifitter_rows(db_dir)
        self.assertIsNone(err)
        by_id = {r["profile_id"]: r for r in rows}
        self.assertEqual(by_id["195"]["url_kind"], "booth")
        self.assertEqual(by_id["195"]["download_product_id"], "100001")
        self.assertEqual(by_id["262"]["url_kind"], "external")
        self.assertEqual(by_id["262"]["download_host"], "docs.google.com")
        self.assertEqual(
            by_id["262"]["download_url"],
            "https://docs.google.com/spreadsheets/d/example123",
        )
        self.assertEqual(by_id["999"]["url_kind"], "none")
        self.assertIsNone(by_id["999"]["download_url"])

    def test_local_mochifitter_configs_normalizes_pairs_and_typos(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp)
            ed = unity / "Assets/OutfitRetargetingSystem/Editor"
            ed.mkdir(parents=True)
            for fname in (
                "config_template2inaba.json",
                "config_inaba2template.json",
                "config_templatel2beryl.json",
                "config_template2inaba_temp.json",
                "avatar_data_shiina.json",
            ):
                (ed / fname).write_text("{}", encoding="utf-8")
            rows = kaihen.local_mochifitter_configs(unity)
        by_file = {r["file_name"]: r for r in rows}
        self.assertEqual(by_file["config_template2inaba.json"]["config_kind"], "from_template")
        self.assertEqual(by_file["config_template2inaba.json"]["target_char_key"], "inaba")
        self.assertEqual(by_file["config_inaba2template.json"]["config_kind"], "to_template")
        self.assertEqual(by_file["config_inaba2template.json"]["source_char_key"], "inaba")
        self.assertEqual(by_file["config_templatel2beryl.json"]["target_char_key"], "beryl")
        self.assertTrue(by_file["config_template2inaba_temp.json"]["is_temp"])
        self.assertEqual(by_file["avatar_data_shiina.json"]["config_kind"], "avatar_data")


class ModBaseAndVisualQaPythonTests(unittest.TestCase):
    def _base_row(self):
        sel_id = str(uuid.uuid4())
        return {
            "selection_id": sel_id,
            "avatar_name": "TestAvatar",
            "avatar_prefab_guid": "a" * 32,
            "items": [{"product_key": "local:b1", "prefab_guid": "b" * 32}],
            "compatibility_confirmed": True,
            "compatibility_source": "manual",
            "platforms": ["windows"],
            "upload_mode": "new",
            "visibility": "private",
        }

    def test_job_for_mod_base_applies_plan_and_respects_keep_overrides(self):
        row = self._base_row()
        attempt = {"attempt_id": str(uuid.uuid4()), "selection_id": row["selection_id"], "request_hash": "h" * 64}
        plan = {
            "strip_base_clothing": True,
            "remove_objects": ["Dress", "Shoes", "Hair_Ribbon"],
            "keep_objects": ["Hair_Ribbon"],
        }
        job = kaihen.job_for(row, attempt, mod_base_plan=plan)
        self.assertTrue(job["strip_base_clothing"])
        self.assertEqual(job["mod_base_remove_objects"], ["Dress", "Shoes"])
        self.assertEqual(job["mod_base_keep_objects"], ["Hair_Ribbon"])

        no_strip_job = kaihen.job_for(
            row, attempt, mod_base_plan={"strip_base_clothing": False, "remove_objects": ["Dress"], "keep_objects": []}
        )
        self.assertFalse(no_strip_job["strip_base_clothing"])
        self.assertEqual(no_strip_job["mod_base_remove_objects"], [])

    def test_approve_visual_review_requires_four_previews_and_is_idempotent(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp)
            data = unity / "Library/KaihenFactory"
            data.mkdir(parents=True)
            sel_id = str(uuid.uuid4())
            req_dir = unity / ".kaihenfactory/requests"
            res_dir = unity / ".kaihenfactory/results"
            ev_dir = unity / ".kaihenfactory/events"
            prefabs_dir = unity / "Assets/KaihenFactory/Prefabs"
            cau_dir = unity / "Assets/Uploader/KaihenFactory"
            prev_dir = unity / ".kaihenfactory/previews" / sel_id
            for d in (req_dir, res_dir, ev_dir, prefabs_dir, cau_dir, prev_dir):
                d.mkdir(parents=True)

            req_row = {
                "selection_id": sel_id,
                "decision": "accepted",
                "avatar_name": "Test",
            }
            (req_dir / f"{sel_id}.json").write_text(json.dumps(req_row), encoding="utf-8")
            p_guid = "c" * 32
            prefab_file = prefabs_dir / f"{sel_id}.prefab"
            prefab_file.write_text("%YAML 1.1\n", encoding="utf-8")
            (prefabs_dir / f"{sel_id}.prefab.meta").write_text(f"guid: {p_guid}\n", encoding="utf-8")
            (cau_dir / f"{sel_id}.asset").write_text("cau", encoding="utf-8")
            (cau_dir / f"{sel_id}.asset.meta").write_text("guid: " + "d" * 32 + "\n", encoding="utf-8")

            res_obj = {
                "selection_id": sel_id,
                "request_hash": kaihen.request_hash(req_row),
                "state": "cau_registered",
                "output_prefab_guid": p_guid,
                "output_prefab_path": f"Assets/KaihenFactory/Prefabs/{sel_id}.prefab",
                "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_id}.asset",
                "visual_qa_status": "review_required",
                "preview_status": "skipped",
                "preview_paths": [],
            }
            (res_dir / f"{sel_id}.json").write_text(json.dumps(res_obj), encoding="utf-8")
            with self.assertRaises(ValueError):
                kaihen.approve_visual_review(unity, data, sel_id)

            previews = []
            for angle in ("front.png", "diagonal.png", "back.png", "feet.png"):
                (prev_dir / angle).write_bytes(b"PNGDATA")
                previews.append(f".kaihenfactory/previews/{sel_id}/{angle}")
            res_obj["preview_status"] = "rendered"
            res_obj["preview_paths"] = previews
            (res_dir / f"{sel_id}.json").write_text(json.dumps(res_obj), encoding="utf-8")

            self.assertTrue(next(kaihen.current_results(unity, res_dir))["has_complete_previews"])
            _, _, ev1 = kaihen.approve_visual_review(unity, data, sel_id)
            _, _, ev2 = kaihen.approve_visual_review(unity, data, sel_id)
            self.assertEqual(ev1, ev2)
            ev_files = list(ev_dir.glob("*.json"))
            self.assertEqual(len(ev_files), 1)
            self.assertEqual(json.loads(ev_files[0].read_text())["event_type"], "visual_review_approved")
            (prev_dir / "feet.png").unlink()
            self.assertFalse(next(kaihen.current_results(unity, res_dir))["has_complete_previews"])
            with self.assertRaisesRegex(ValueError, "プレビューが揃っていません"):
                kaihen.approve_visual_review(unity, data, sel_id)


class DbtModBaseAndVisualGateIntegrationTests(unittest.TestCase):
    def test_dbt_models_classify_modbase_split_multiavatar_and_gate_uploads(self):
        try:
            import duckdb  # noqa: F401
        except ImportError:
            self.skipTest("duckdb module not installed in current test python")

        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            db_dir = root / "db"
            sources = db_dir / "sources"
            public = db_dir / "public"
            sources.mkdir(parents=True)
            _write_owned_source_placeholders(sources)
            public.mkdir(parents=True)

            # Minimal synthetic public VRCatalogue parquet fixtures (0 real user data).
            with duckdb.connect(":memory:") as pq_db:
                pq_db.execute(
                    "COPY (SELECT 1::INT AS avatar_id, '100001'::VARCHAR AS booth_item_id, 'inaba'::VARCHAR AS slug, 'INABA'::VARCHAR AS name_en, 'イナバ'::VARCHAR AS name_ja "
                    "UNION ALL SELECT 2, '100002', 'target_av', 'TargetAv', 'TargetAv') TO ?",
                    [str(public / "avatars.parquet")],
                )
                pq_db.execute(
                    "COPY (SELECT 1::INT AS category_id, 'clothing'::VARCHAR AS slug) TO ?",
                    [str(public / "categories.parquet")],
                )
                pq_db.execute(
                    "COPY (SELECT '200001'::VARCHAR AS item_id, 1::INT AS category_id, true AS is_primary) TO ?",
                    [str(public / "item_categories.parquet")],
                )
                pq_db.execute(
                    "COPY (SELECT '200001'::VARCHAR AS item_id, 1::INT AS avatar_id, true AS verified) TO ?",
                    [str(public / "item_avatar_compatibility.parquet")],
                )

            av_guid = "1" * 32
            item_guid = "2" * 32
            sha = "a" * 64
            (sources / "products.ndjson").write_text("\n".join([
                json.dumps({
                    "product_key": "local:b1", "booth_folder": "b1", "product_id": "100001",
                    "name": "Bundle Multi Avatar", "product_type": "3Dキャラクター",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "av.unitypackage", "source": "synthetic/av.unitypackage",
                        "sha256": sha, "inspection_error": None,
                        "prefabs": [{"guid": av_guid, "path": "Assets/Multi/INABA.prefab", "preview_png": True,
                                     "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True}],
                        "assets": [{"guid": av_guid, "path": "Assets/Multi/INABA.prefab"}],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b2", "booth_folder": "b2", "product_id": "100002",
                    "name": "Target Avatar", "product_type": "3Dキャラクター",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "t.unitypackage", "source": "synthetic/t.unitypackage",
                        "sha256": "b" * 64, "inspection_error": None,
                        "prefabs": [{"guid": "3" * 32, "path": "Assets/Target/TargetAv.prefab", "preview_png": True,
                                     "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True}],
                        "assets": [{"guid": "3" * 32, "path": "Assets/Target/TargetAv.prefab"}],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b3", "booth_folder": "b3", "product_id": "200001",
                    "name": "Test Outfit", "product_type": "3D衣装",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "o.unitypackage", "source": "synthetic/o.unitypackage",
                        "sha256": "c" * 64, "inspection_error": None,
                        "prefabs": [{"guid": item_guid, "path": "Assets/Outfit/Dress.prefab", "preview_png": True,
                                     "role_hint": "wearable", "has_mesh_hint": True, "has_ma_or_vf_hint": True}],
                        "assets": [{"guid": item_guid, "path": "Assets/Outfit/Dress.prefab"}],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b4", "booth_folder": "b4", "product_id": "200002",
                    "name": "Test Hair", "product_type": "3D髪型",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "h.unitypackage", "source": "synthetic/h.unitypackage",
                        "sha256": "d" * 64, "inspection_error": None,
                        "prefabs": [{"guid": "7" * 32, "path": "Assets/Hair/LongHair.prefab", "preview_png": True,
                                     "role_hint": "wearable", "has_mesh_hint": True, "has_ma_or_vf_hint": True}],
                        "assets": [{"guid": "7" * 32, "path": "Assets/Hair/LongHair.prefab"}],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b5", "booth_folder": "b5", "product_id": "100005",
                    "name": "Multi Prefab Avatar", "product_type": "3Dキャラクター",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "m.unitypackage", "source": "synthetic/m.unitypackage",
                        "sha256": "e" * 64, "inspection_error": None,
                        "prefabs": [
                            {"guid": "8" * 32, "path": "Assets/MultiAv/A_Normal.prefab", "preview_png": True,
                             "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True},
                            {"guid": "9" * 32, "path": "Assets/MultiAv/B_Mukuchi_kisekae.prefab", "preview_png": True,
                             "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True},
                            {"guid": "a" * 32, "path": "Assets/MultiAv/C_Av_kisekae.prefab", "preview_png": True,
                             "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True},
                        ],
                        "assets": [
                            {"guid": "8" * 32, "path": "Assets/MultiAv/A_Normal.prefab"},
                            {"guid": "9" * 32, "path": "Assets/MultiAv/B_Mukuchi_kisekae.prefab"},
                            {"guid": "a" * 32, "path": "Assets/MultiAv/C_Av_kisekae.prefab"},
                        ],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b6", "booth_folder": "b6", "product_id": "200006",
                    "name": "Denwa Outfit Pack", "product_type": "3D衣装",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "denwa.unitypackage", "source": "synthetic/denwa.unitypackage",
                        "sha256": "f" * 64, "inspection_error": None,
                        "prefabs": [
                            {"guid": "11" * 16, "path": "Assets/#Section6/Denwa/Hitodama/Hitodama_Blue.prefab", "preview_png": True,
                             "role_hint": "wearable", "has_mesh_hint": False, "has_ma_or_vf_hint": False},
                            {"guid": "22" * 16, "path": "Assets/#Section6/Denwa/Prefab/Denwa_Milltina_Opaque.prefab", "preview_png": True,
                             "role_hint": "wearable", "has_mesh_hint": True, "has_ma_or_vf_hint": True},
                        ],
                        "assets": [
                            {"guid": "11" * 16, "path": "Assets/#Section6/Denwa/Hitodama/Hitodama_Blue.prefab"},
                            {"guid": "22" * 16, "path": "Assets/#Section6/Denwa/Prefab/Denwa_Milltina_Opaque.prefab"},
                        ],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b7", "booth_folder": "b7", "product_id": "200007",
                    "name": "Higasa Parasol", "product_type": "3D衣装",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "higasa.unitypackage", "source": "synthetic/higasa.unitypackage",
                        "sha256": "0" * 64, "inspection_error": None,
                        "prefabs": [
                            {"guid": "33" * 16, "path": "Assets/Higasa/Higasa.prefab", "preview_png": True,
                             "role_hint": "wearable", "has_mesh_hint": True, "has_ma_or_vf_hint": False},
                        ],
                        "assets": [
                            {"guid": "33" * 16, "path": "Assets/Higasa/Higasa.prefab"},
                        ],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b8", "booth_folder": "b8", "product_id": "100008",
                    "name": "Duplicate Archive Avatar", "product_type": "3Dキャラクター",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [
                        {
                            "package_path": "dup_av.unitypackage", "source": "synthetic/v1/dup_av.unitypackage",
                            "sha256": "8" * 64, "inspection_error": None,
                            "prefabs": [
                                {"guid": "44" * 16, "path": "Assets/DupAv/DupAv.prefab", "preview_png": True,
                                 "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True},
                                {"guid": "55" * 16, "path": "Assets/DupAv/DupAv_kisekae.prefab", "preview_png": True,
                                 "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True},
                            ],
                            "assets": [
                                {"guid": "44" * 16, "path": "Assets/DupAv/DupAv.prefab"},
                                {"guid": "55" * 16, "path": "Assets/DupAv/DupAv_kisekae.prefab"},
                            ],
                        },
                        {
                            "package_path": "dup_av.unitypackage", "source": "synthetic/v1 (1)/dup_av.unitypackage",
                            "sha256": "8" * 64, "inspection_error": None,
                            "prefabs": [
                                {"guid": "44" * 16, "path": "Assets/DupAv/DupAv.prefab", "preview_png": True,
                                 "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True},
                                {"guid": "55" * 16, "path": "Assets/DupAv/DupAv_kisekae.prefab", "preview_png": True,
                                 "role_hint": "avatar", "has_mesh_hint": True, "has_ma_or_vf_hint": True},
                            ],
                            "assets": [
                                {"guid": "44" * 16, "path": "Assets/DupAv/DupAv.prefab"},
                                {"guid": "55" * 16, "path": "Assets/DupAv/DupAv_kisekae.prefab"},
                            ],
                        },
                    ],
                }),
            ]) + "\n", encoding="utf-8")

            (sources / "prefab_inspections.ndjson").write_text("\n".join([
                json.dumps({
                    "cache_key": f"pkg:{sha}:{av_guid}",
                    "source_kind": "package",
                    "package_sha256": sha,
                    "prefab_guid": av_guid,
                    "prefab_path": "Assets/Multi/INABA.prefab",
                    "prefab_asset_type": "Regular",
                    "has_avatar_descriptor": True,
                    "has_pipeline_manager": True,
                    "has_animator": True,
                    "is_humanoid": True,
                    "has_skinned_mesh": True,
                    "has_mesh_renderer": False,
                    "has_modular_avatar": False,
                    "has_vrcfury": False,
                    "preview_png": True,
                    "missing_scripts": 0,
                    "preview_source": "unity_asset_preview",
                    "preview_reason": "",
                    "error": "",
                    "source_prefab_chain": [],
                    "nested_prefabs": [],
                    "blendshapes": [],
                    "materials": [],
                    "attachable_paths": [],
                    "renderer_nodes": [
                        {"path": "Body", "name": "Body", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M1"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Face", "name": "Face", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M2"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Hair", "name": "Hair", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M3"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Kemomimi_Ears", "name": "Kemomimi_Ears", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M4"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Tail", "name": "Tail", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M5"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Tail_Ribbon", "name": "Tail_Ribbon", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M6"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Cloth_Dress", "name": "Cloth_Dress", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M7"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Cloth_Bra", "name": "Cloth_Bra", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M8"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Cloth_Panties", "name": "Cloth_Panties", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M9"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                        {"path": "Boots", "name": "Boots", "renderer_type": "SkinnedMeshRenderer", "active": True, "material_names": ["M10"], "shader_names": ["lilToon"], "vertex_count": 100, "bone_count": 10, "null_bone_count": 0, "missing_material_slots": 0, "bounds_center": [0, 1, 0], "bounds_size": [1, 1, 1]},
                    ],
                }),
                json.dumps({
                    "cache_key": f"pkg:{'f' * 64}:{'11' * 16}",
                    "source_kind": "package",
                    "package_sha256": "f" * 64,
                    "prefab_guid": "11" * 16,
                    "prefab_path": "Assets/#Section6/Denwa/Hitodama/Hitodama_Blue.prefab",
                    "prefab_asset_type": "Regular",
                    "has_avatar_descriptor": False,
                    "has_pipeline_manager": False,
                    "has_animator": False,
                    "is_humanoid": False,
                    "has_skinned_mesh": False,
                    "has_mesh_renderer": False,
                    "has_modular_avatar": False,
                    "has_vrcfury": False,
                    "preview_png": True,
                    "missing_scripts": 0,
                    "preview_source": "unity_asset_preview",
                    "preview_reason": "",
                    "error": "",
                    "source_prefab_chain": [],
                    "nested_prefabs": [],
                    "blendshapes": [],
                    "materials": [],
                    "attachable_paths": [],
                    "renderer_nodes": [],
                }),
                json.dumps({
                    "cache_key": f"pkg:{'f' * 64}:{'22' * 16}",
                    "source_kind": "package",
                    "package_sha256": "f" * 64,
                    "prefab_guid": "22" * 16,
                    "prefab_path": "Assets/#Section6/Denwa/Prefab/Denwa_Milltina_Opaque.prefab",
                    "prefab_asset_type": "Regular",
                    "has_avatar_descriptor": False,
                    "has_pipeline_manager": False,
                    "has_animator": True,
                    "is_humanoid": True,
                    "has_skinned_mesh": True,
                    "has_mesh_renderer": False,
                    "has_modular_avatar": True,
                    "has_vrcfury": False,
                    "preview_png": False,
                    "missing_scripts": 0,
                    "preview_source": "none",
                    "preview_reason": "",
                    "error": "",
                    "source_prefab_chain": [],
                    "nested_prefabs": [],
                    "blendshapes": ["Breasts_Big"],
                    "materials": [],
                    "attachable_paths": [],
                    "renderer_nodes": [],
                }),
                json.dumps({
                    "cache_key": f"pkg:{'0' * 64}:{'33' * 16}",
                    "source_kind": "package",
                    "package_sha256": "0" * 64,
                    "prefab_guid": "33" * 16,
                    "prefab_path": "Assets/Higasa/Higasa.prefab",
                    "prefab_asset_type": "Regular",
                    "has_avatar_descriptor": False,
                    "has_pipeline_manager": False,
                    "has_animator": False,
                    "is_humanoid": False,
                    "has_skinned_mesh": False,
                    "has_mesh_renderer": True,
                    "has_modular_avatar": False,
                    "has_vrcfury": False,
                    "preview_png": True,
                    "missing_scripts": 0,
                    "preview_source": "unity_asset_preview",
                    "preview_reason": "",
                    "error": "",
                    "source_prefab_chain": [],
                    "nested_prefabs": [],
                    "blendshapes": [],
                    "materials": [],
                    "attachable_paths": [],
                    "renderer_nodes": [],
                }),
                json.dumps({
                    "cache_key": f"pkg:{'8' * 64}:{'55' * 16}",
                    "source_kind": "package",
                    "package_sha256": "8" * 64,
                    "prefab_guid": "55" * 16,
                    "prefab_path": "Assets/DupAv/DupAv_kisekae.prefab",
                    "prefab_asset_type": "Variant",
                    "has_avatar_descriptor": True,
                    "has_pipeline_manager": True,
                    "has_animator": True,
                    "is_humanoid": True,
                    "has_skinned_mesh": True,
                    "has_mesh_renderer": False,
                    "has_modular_avatar": False,
                    "has_vrcfury": False,
                    "preview_png": True,
                    "missing_scripts": 0,
                    "preview_source": "unity_asset_preview",
                    "preview_reason": "",
                    "error": "",
                    "source_prefab_chain": [],
                    "nested_prefabs": [],
                    "blendshapes": ["Belly_Big", "Thigh_small", "(Wear bra)Breasts_Big"],
                    "materials": [],
                    "attachable_paths": ["DupAv_body"],
                    "renderer_nodes": [],
                }),
            ]) + "\n", encoding="utf-8")

            sel_legacy = str(uuid.uuid4())
            sel_review = str(uuid.uuid4())
            sel_pass = str(uuid.uuid4())
            sel_missing_preview = str(uuid.uuid4())
            sel_mf_per_item = str(uuid.uuid4())
            sel_mf_from_res = str(uuid.uuid4())
            sel_old_failed = str(uuid.uuid4())
            sel_old_retry = str(uuid.uuid4())
            sel_current_failed = str(uuid.uuid4())
            old_failed_req = {
                "selection_id": sel_old_failed, "decision": "accepted", "saved_at_ns": 400,
                "avatar_name": "Old Failed Candidate", "avatar_product_key": "local:b1",
                "avatar_prefab_guid": av_guid, "platforms": ["windows"],
                "compatibility_confirmed": True, "compatibility_source": "manual", "items": [],
            }
            old_failed_hash = kaihen.request_hash(old_failed_req)
            old_failed_req["request_hash"] = old_failed_hash
            old_retry_req = {
                "selection_id": sel_old_retry, "decision": "accepted", "saved_at_ns": 500,
                "supersedes_selection_id": sel_old_failed,
                "avatar_name": "Latest Retried Candidate", "avatar_product_key": "local:b1",
                "avatar_prefab_guid": av_guid, "platforms": ["windows"],
                "compatibility_confirmed": True, "compatibility_source": "manual", "items": [],
            }
            old_retry_req["request_hash"] = kaihen.request_hash(old_retry_req)
            current_failed_req = {
                "selection_id": sel_current_failed, "decision": "accepted", "saved_at_ns": 600,
                "avatar_name": "Current Failed Candidate", "avatar_product_key": "local:b1",
                "avatar_prefab_guid": av_guid, "platforms": ["windows"],
                "compatibility_confirmed": True, "compatibility_source": "manual", "items": [],
            }
            current_failed_hash = kaihen.request_hash(current_failed_req)
            current_failed_req["request_hash"] = current_failed_hash
            (sources / "requests.ndjson").write_text("\n".join([
                json.dumps({"selection_id": sel_legacy, "decision": "accepted", "avatar_name": "Legacy", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid, "platforms": ["windows"], "compatibility_confirmed": True, "compatibility_source": "manual", "items": []}),
                json.dumps({"selection_id": sel_review, "decision": "accepted", "avatar_name": "ReviewReq", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid, "platforms": ["windows"], "compatibility_confirmed": True, "compatibility_source": "manual", "items": []}),
                json.dumps({"selection_id": sel_missing_preview, "decision": "accepted", "avatar_name": "MissingPreview", "platforms": ["windows"], "items": []}),
                json.dumps({
                    "selection_id": sel_pass, "decision": "accepted", "saved_at_ns": 100,
                    "avatar_name": "Passed", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                    "platforms": ["windows"], "compatibility_confirmed": True, "compatibility_source": "manual",
                    "items": [{"product_key": "local:b3", "prefab_guid": item_guid, "remove_objects": []}],
                    "overrides": [{"kind": "blendshape", "target_path": "", "name": "Shrink_Chest_1", "value": 80.0, "enabled": False, "rgba": []}],
                }),
                json.dumps({
                    "selection_id": sel_mf_per_item, "decision": "accepted", "saved_at_ns": 200,
                    "avatar_name": "MochiPerItem", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                    "platforms": ["windows"], "compatibility_confirmed": True, "compatibility_source": "mochifitter",
                    "fit_mode": "mochifitter", "source_character": "", "target_character": "", "profile_id": "",
                    "items": [{
                        "product_key": "local:b3", "prefab_guid": item_guid,
                        "fit_mode": "mochifitter", "source_character": "shinano", "target_character": "inaba",
                        "profile_id": "520->195", "remove_objects": [],
                    }],
                }),
                json.dumps({
                    "selection_id": sel_mf_from_res, "decision": "accepted", "saved_at_ns": 300,
                    "avatar_name": "MochiFromRes", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                    "platforms": ["windows"], "compatibility_confirmed": True, "compatibility_source": "mochifitter",
                    "fit_mode": "mochifitter", "source_character": "", "target_character": "", "profile_id": "",
                    "items": [{
                        "product_key": "local:b3", "prefab_guid": item_guid,
                        "fit_mode": "mochifitter", "source_character": "", "target_character": "",
                        "profile_id": "", "remove_objects": [],
                    }],
                }),
                json.dumps(old_failed_req),
                json.dumps(old_retry_req),
                json.dumps(current_failed_req),
            ]) + "\n", encoding="utf-8")
            (sources / "results.ndjson").write_text("\n".join([
                json.dumps({"selection_id": sel_missing_preview, "state": "cau_registered",
                            "current_prefab_sha256": "face", "current_cau_present": True,
                            "preview_status": "rendered", "preview_paths": ["a.png", "b.png", "c.png", "d.png"],
                            "has_complete_previews": False, "visual_qa_status": "passed"}),
                json.dumps({"selection_id": sel_legacy, "request_hash": "", "state": "cau_registered", "output_prefab_guid": "4" * 32, "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_legacy}.asset", "current_prefab_sha256": "dead", "current_cau_present": True, "preview_status": "skipped", "preview_paths": []}),
                json.dumps({"selection_id": sel_review, "request_hash": "", "state": "cau_registered", "output_prefab_guid": "5" * 32, "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_review}.asset", "current_prefab_sha256": "beef", "current_cau_present": True, "preview_status": "rendered", "preview_paths": ["a.png", "b.png", "c.png", "d.png"], "has_complete_previews": True, "visual_qa_status": "review_required", "visual_qa_summary": "suspect", "visual_qa_checks": [], "mod_base_applied_removals": ["Cloth_Dress"], "mod_base_remaining_active": []}),
                json.dumps({"selection_id": sel_pass, "request_hash": "", "state": "cau_registered", "output_prefab_guid": "6" * 32, "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_pass}.asset", "current_prefab_sha256": "cafe", "current_cau_present": True, "preview_status": "rendered", "preview_paths": ["a.png", "b.png", "c.png", "d.png"], "face_preview_path": ".kaihenfactory/previews/" + sel_pass + "/face.png", "expression_status": "rendered", "expression_reason": "", "expression_skipped_reasons": ["スキップ理由"], "expression_presets": [{"id": "mode_smile", "display_name": "Smile", "preview_path": ".kaihenfactory/previews/" + sel_pass + "/expression_1.png", "overrides": [{"kind": "blendshape", "target_path": "Body", "name": "Fcl_ALL_Joy", "value": 80.0, "enabled": True}]}], "has_complete_previews": True, "visual_qa_status": "passed", "visual_qa_summary": "ok", "visual_qa_checks": [], "mod_base_applied_removals": ["Cloth_Dress"], "mod_base_remaining_active": []}),
                json.dumps({"selection_id": sel_mf_per_item, "request_hash": "", "state": "cau_registered", "output_prefab_guid": "7" * 32, "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_mf_per_item}.asset", "current_prefab_sha256": "face", "current_cau_present": True, "fit_mode": "mochifitter", "source_character": "", "target_character": "", "profile_id": "", "preview_status": "rendered", "preview_paths": ["a.png", "b.png", "c.png", "d.png"], "has_complete_previews": True, "visual_qa_status": "passed", "visual_qa_summary": "ok", "visual_qa_checks": [], "mod_base_applied_removals": ["Cloth_Dress"], "mod_base_remaining_active": []}),
                json.dumps({"selection_id": sel_mf_from_res, "request_hash": "", "state": "cau_registered", "output_prefab_guid": "8" * 32, "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_mf_from_res}.asset", "current_prefab_sha256": "feed", "current_cau_present": True, "fit_mode": "mochifitter", "source_character": "milltina", "target_character": "inaba", "profile_id": "911->195", "preview_status": "rendered", "preview_paths": ["a.png", "b.png", "c.png", "d.png"], "has_complete_previews": True, "visual_qa_status": "passed", "visual_qa_summary": "ok", "visual_qa_checks": [], "mod_base_applied_removals": ["Cloth_Dress"], "mod_base_remaining_active": []}),
            ]) + "\n", encoding="utf-8")
            old_error_event = {
                "event_id": "old-candidate-error", "event_type": "error", "attempt_id": "old-attempt-1",
                "selection_id": sel_old_failed, "stage": "入力確認",
                "symptom": "Binder Error: Referenced table \"a\" not found in FROM clause!",
                "occurred_at": "2026-12-01T02:00:00Z", "request_hash": old_failed_hash,
                "source": "logs", "occurred_at_epoch_ms": 1764554400000,
                "resume_condition": "最新候補で再実行してください", "condition_hash": "c" * 64,
                "dependency_hashes": [],
            }
            current_error_event = {
                "event_id": "current-candidate-error", "event_type": "error", "attempt_id": "current-attempt-1",
                "selection_id": sel_current_failed, "stage": "入力確認",
                "symptom": "Binder Error: Referenced table \"a\" not found in FROM clause!",
                "occurred_at": "2026-12-01T03:00:00Z", "request_hash": current_failed_hash,
                "source": "logs", "occurred_at_epoch_ms": 1764558000000,
                "resume_condition": "原因を解消して再実行してください", "condition_hash": "d" * 64,
                "dependency_hashes": [],
            }
            (sources / "events.ndjson").write_text(
                "\n".join([json.dumps(old_error_event), json.dumps(current_error_event)]) + "\n",
                encoding="utf-8",
            )
            (sources / "assets.ndjson").write_text("", encoding="utf-8")
            (sources / "mod_base_overrides.ndjson").write_text("", encoding="utf-8")
            (sources / "combination_rules.ndjson").write_text("\n".join([
                json.dumps({
                    "rule_id": "rule_product_pair",
                    "avatar_product_key": "local:b1",
                    "avatar_prefab_guid": "",
                    "item_product_key": "local:b6",
                    "item_prefab_guid": "",
                    "strip_base_clothing": True,
                    "mod_base_remove_objects": None,
                    "mod_base_keep_objects": None,
                    "remove_objects": None,
                    "item_remove_objects": None,
                    "overrides": [{"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 25.0, "enabled": False, "rgba": []}],
                    "floor_adjust_offset": None,
                    "note": "product pair",
                    "source": "user_saved",
                    "updated_at": "2026-12-01T00:00:00Z",
                }),
                json.dumps({
                    "rule_id": "rule_guid_pair",
                    "avatar_product_key": "local:b1",
                    "avatar_prefab_guid": av_guid,
                    "item_product_key": "local:b6",
                    "item_prefab_guid": "22" * 16,
                    "strip_base_clothing": True,
                    "mod_base_remove_objects": None,
                    "mod_base_keep_objects": ["Tail_Ribbon"],
                    "remove_objects": None,
                    "item_remove_objects": None,
                    "overrides": [{"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 40.0, "enabled": False, "rgba": []}],
                    "floor_adjust_offset": 0.02,
                    "note": "exact guid pair",
                    "source": "user_saved",
                    "updated_at": "2026-12-02T00:00:00Z",
                }),
            ]) + "\n", encoding="utf-8")
            (sources / "local_mochifitter_configs.ndjson").write_text(
                "\n".join([
                    json.dumps({"file_name": "config_inaba2template.json", "config_kind": "to_template", "source_char_key": "inaba", "target_char_key": "template", "is_temp": False}),
                    json.dumps({"file_name": "config_template2shiina.json", "config_kind": "from_template", "source_char_key": "template", "target_char_key": "shiina", "is_temp": False}),
                    json.dumps({"file_name": "avatar_data_targetav.json", "config_kind": "avatar_data", "source_char_key": "targetav", "target_char_key": "targetav", "is_temp": False}),
                    json.dumps({"file_name": "pose_basis_targetav.json", "config_kind": "pose_basis", "source_char_key": "targetav", "target_char_key": "targetav", "is_temp": False}),
                ]) + "\n",
                encoding="utf-8",
            )
            (sources / "mochifitter_profiles.ndjson").write_text("\n".join([
                json.dumps({"avatar_product_id": "100001", "avatar_name": "INABA", "avatar_name_key": "inaba", "profile_id": "195", "profile_version": "1", "download_product_id": "100001", "download_url": "https://booth.pm/ja/items/100001", "download_host": "booth.pm", "url_kind": "booth", "free": True, "official": True, "forward": True, "reverse": True, "source": "s"}),
                json.dumps({"avatar_product_id": "100001", "avatar_name": "椎名", "avatar_name_key": "", "profile_id": "196", "profile_version": "1", "download_product_id": "100001", "download_url": "https://booth.pm/ja/items/100001", "download_host": "booth.pm", "url_kind": "booth", "free": True, "official": True, "forward": True, "reverse": True, "source": "s"}),
                json.dumps({"avatar_product_id": "100002", "avatar_name": "TargetAv", "avatar_name_key": "targetav", "profile_id": "368", "profile_version": "1", "download_product_id": "777777", "download_url": "https://booth.pm/ja/items/777777", "download_host": "booth.pm", "url_kind": "booth", "free": True, "official": True, "forward": True, "reverse": True, "source": "s"}),
            ]) + "\n", encoding="utf-8")
            (sources / "free_candidates.ndjson").write_text("", encoding="utf-8")
            (sources / "public_knowledge.ndjson").write_text("", encoding="utf-8")

            env = os.environ.copy()
            env["KAIHEN_DATA_ROOT"] = db_dir.as_posix()
            env["KAIHEN_VRCATALOGUE_ROOT"] = public.as_posix()
            env["KAIHEN_VRCATALOGUE_READY"] = "1"
            env["KAIHEN_COMPATIBILITY_READY"] = "1"
            env["DBT_SEND_ANONYMOUS_USAGE_STATS"] = "false"
            env["DBT_TARGET_PATH"] = str(db_dir / "target")
            env["DBT_LOG_PATH"] = str(db_dir / "logs")

            from dbt.cli.main import dbtRunner
            from dbt.adapters.factory import reset_adapters
            old_env = os.environ.copy()
            try:
                os.environ.update(env)
                res = dbtRunner().invoke([
                    "run", "--project-dir", str(ROOT / "dbt"), "--profiles-dir", str(ROOT / "dbt"),
                ])
                reset_adapters()
            finally:
                os.environ.clear()
                os.environ.update(old_env)
            self.assertTrue(res.success, str(res.exception))

            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                rem, keep = con.execute(
                    "select recommended_remove_objects, recommended_keep_objects from main.mart_avatar_mod_bases where prefab_guid = ?",
                    [av_guid],
                ).fetchone()
                self.assertEqual(set(rem), {"Tail_Ribbon", "Cloth_Dress", "Cloth_Bra", "Cloth_Panties", "Boots"})
                self.assertEqual(set(keep), {"Body", "Face", "Hair", "Kemomimi_Ears", "Tail"})

                uploads = dict(con.execute(
                    "select selection_id, (state, can_approve_visual) from main.mart_uploads"
                ).fetchall())
                self.assertEqual(uploads[sel_legacy], ("upload_review_required", False))
                self.assertEqual(uploads[sel_review], ("upload_review_required", True))
                self.assertEqual(uploads[sel_pass], ("cau_registered", False))
                self.assertEqual(uploads[sel_missing_preview], ("upload_review_required", False))
                expr_row = con.execute(
                    "select face_preview_path, expression_status, expression_reason, "
                    "len(expression_skipped_reasons), expression_presets[1].id, "
                    "expression_presets[1].display_name, expression_presets[1].preview_path, "
                    "expression_presets[1].overrides[1].kind, expression_presets[1].overrides[1].name, "
                    "expression_presets[1].overrides[1].value "
                    "from main.mart_uploads where selection_id = ?",
                    [sel_pass],
                ).fetchone()
                self.assertEqual(expr_row[0], ".kaihenfactory/previews/" + sel_pass + "/face.png")
                self.assertEqual(expr_row[1], "rendered")
                self.assertEqual(expr_row[2], "")
                self.assertEqual(expr_row[3], 1)
                self.assertEqual(expr_row[4], "mode_smile")
                self.assertEqual(expr_row[5], "Smile")
                self.assertEqual(expr_row[6], ".kaihenfactory/previews/" + sel_pass + "/expression_1.png")
                self.assertEqual(expr_row[7], "blendshape")
                self.assertEqual(expr_row[8], "Fcl_ALL_Joy")
                self.assertEqual(expr_row[9], 80.0)
                # Legacy result rows without expression fields fail closed to unavailable.
                legacy_expr = con.execute(
                    "select expression_status, expression_reason, len(expression_skipped_reasons), "
                    "len(expression_presets) from main.mart_uploads where selection_id = ?",
                    [sel_review],
                ).fetchone()
                self.assertEqual(legacy_expr, ("unavailable", "", 0, 0))
                resume_flags = dict(con.execute(
                    "select selection_id, (can_resume_unity, stopped_stage) from main.mart_uploads where state = 'stopped'"
                ).fetchall())
                self.assertEqual(resume_flags.get(sel_current_failed), (False, "入力確認"))

                # Retired-candidate failures are history, not current actionable errors.
                issue_states = dict(con.execute(
                    "select selection_id, state from main.mart_issues where selection_id in (?, ?)",
                    [sel_old_failed, sel_current_failed],
                ).fetchall())
                self.assertEqual(issue_states[sel_old_failed], "superseded")
                self.assertEqual(issue_states[sel_current_failed], "open")
                self.assertEqual(con.execute(
                    "select count from main.mart_overview where metric = 'issue_kind' and category = 'actionable'"
                ).fetchone()[0], 1)
                self.assertEqual(con.execute(
                    "select count from main.mart_overview where metric = 'issue_state' and category = 'superseded'"
                ).fetchone()[0], 1)
                self.assertEqual(con.execute(
                    "select count(*) from main.mart_uploads where selection_id = ?", [sel_old_failed]
                ).fetchone()[0], 0)
                old_candidate_md, = con.execute(
                    "select content from main.mart_vault_files where path = 'wiki/issues.md'"
                ).fetchone()
                open_part, history_part = old_candidate_md.split("## 過去の候補の失敗履歴", 1)
                self.assertIn(sel_current_failed, open_part)
                self.assertNotIn(sel_old_failed, open_part)
                self.assertIn(sel_old_failed, history_part)
                self.assertIn("`superseded`", history_part)

                mf_pairs = {r[0] for r in con.execute(
                    "select source_profile_id from main.mart_combinations where compatibility_tier = 'convertible' and avatar_product_key = 'local:b2'"
                ).fetchall()}
                self.assertEqual(mf_pairs, {"195", "196"})

                # Verify outfit_suggestion_cards SQL against real dbt mart_combinations schema (multi-route convertible card).
                card_cur = con.execute(kaihen.OUTFIT_SUGGESTION_CARDS_SQL)
                card_cols = [c[0] for c in card_cur.description]
                card_rows = [dict(zip(card_cols, r)) for r in card_cur.fetchall()]
                conv_cards = [
                    c for c in card_rows
                    if c["avatar_product_key"] == "local:b2" and c["compatibility_tier"] == "convertible"
                ]
                self.assertTrue(conv_cards, "expected convertible suggestion cards for local:b2")
                multi_conv = [c for c in conv_cards if c["route_count"] > 1]
                self.assertTrue(multi_conv, "expected multi-route convertible card with route_count > 1")
                for c in multi_conv:
                    self.assertIsNone(c["route"])
                    self.assertIsNotNone(c["default_route"])
                    self.assertIn("profiles_owned", c)
                    self.assertIn("profiles_free", c)
                    self.assertTrue(c["evidence"])

                targets = dict(con.execute(
                    "select profile_id, (installed_locally, missing_local, forward_config_found, reverse_config_found) "
                    "from main.mart_mochifitter_free_targets"
                ).fetchall())
                self.assertEqual(targets["195"], (True, False, False, True))
                self.assertEqual(targets["196"], (True, False, True, False))
                self.assertEqual(targets["368"], (False, True, False, False))
                projected_profile_ids = {p[0] for p in con.execute(
                    "select profile_id from main.stg_mochifitter__profiles"
                ).fetchall()}
                self.assertEqual(projected_profile_ids, {"195", "196", "368"})

                vault, = con.execute(
                    "select content from main.mart_vault_files where path = 'wiki/combinations.md'"
                ).fetchone()
                target_row, = [line for line in vault.splitlines() if "| `368` |" in line]
                self.assertIn("未導入", target_row)
                self.assertNotIn("Unity導入済", target_row)
                source_row, = [line for line in vault.splitlines() if "| `195` |" in line]
                self.assertIn("逆方向の設定あり", source_row)
                self.assertNotIn("順方向の設定あり", source_row)
                forward_row, = [line for line in vault.splitlines() if "| `196` |" in line]
                self.assertIn("順方向の設定あり", forward_row)
                self.assertNotIn("逆方向の設定あり", forward_row)

                req_mf_item_md, = con.execute(
                    "select content from main.mart_vault_files where path = ?",
                    [f"wiki/requests/{sel_mf_per_item}.md"],
                ).fetchone()
                self.assertIn("`mochifitter` (shinano → inaba, Profile `520->195`)", req_mf_item_md)
                self.assertIn("- 変換方向: `shinano → inaba` · Profile ID: `520->195`", req_mf_item_md)
                self.assertNotIn("? → ?", req_mf_item_md)
                self.assertNotIn("- → -", req_mf_item_md)

                req_mf_res_md, = con.execute(
                    "select content from main.mart_vault_files where path = ?",
                    [f"wiki/requests/{sel_mf_from_res}.md"],
                ).fetchone()
                self.assertIn("`mochifitter` (milltina → inaba, Profile `911->195`)", req_mf_res_md)
                self.assertIn("- 変換方向: `milltina → inaba` · Profile ID: `911->195`", req_mf_res_md)
                self.assertNotIn("? → ?", req_mf_res_md)
                self.assertNotIn("- → -", req_mf_res_md)

                prod_defaults = {
                    row[0]: (row[1], row[2], row[3], list(row[4] or ()))
                    for row in con.execute(
                        "select product_key, default_avatar_prefab, default_item_prefab, "
                        "triggers_base_clothing_strip, strip_trigger_prefab_guids from main.mart_products"
                    ).fetchall()
                }
                self.assertEqual(prod_defaults["local:b5"][0]["guid"], "a" * 32)
                self.assertEqual(prod_defaults["local:b3"][1]["guid"], item_guid)
                self.assertTrue(prod_defaults["local:b3"][2])
                self.assertIn(item_guid.lower(), prod_defaults["local:b3"][3])
                self.assertFalse(prod_defaults["local:b4"][2])
                self.assertEqual(prod_defaults["local:b4"][3], [])
                self.assertFalse(prod_defaults["local:b1"][2])

                # Finding #1: Denwa_Milltina_Opaque (has_skinned_mesh=true, is_humanoid=true) beats Hitodama_Blue even with alphabetical advantage.
                self.assertEqual(prod_defaults["local:b6"][1]["guid"], "22" * 16)
                self.assertTrue(prod_defaults["local:b6"][2])
                self.assertEqual(prod_defaults["local:b6"][3], ["22" * 16])
                # Finding #2: Non-skinned prop/parasol (Higasa) does NOT trigger ModBase base-clothing stripping.
                self.assertFalse(prod_defaults["local:b7"][2])
                self.assertEqual(prod_defaults["local:b7"][3], [])

                # Duplicate archives with identical sha256 must NOT duplicate prefabs or double-count selectable_prefab_count.
                dup_pkgs, dup_count = con.execute(
                    "select packages, selectable_prefab_count from main.mart_products where product_key = 'local:b8'"
                ).fetchone()
                self.assertEqual(dup_count, 2)
                self.assertEqual(len(dup_pkgs), 2)
                for pkg in dup_pkgs:
                    pf_guids = [pf["guid"] for pf in pkg["prefabs"]]
                    self.assertEqual(len(pf_guids), 2, f"expected 2 unique prefabs per package, got {pf_guids}")
                    self.assertEqual(sorted(pf_guids), ["44" * 16, "55" * 16])
                    kisekae = next(pf for pf in pkg["prefabs"] if pf["guid"] == "55" * 16)
                    self.assertEqual(kisekae["blendshapes"], ["Belly_Big", "Thigh_small", "(Wear bra)Breasts_Big"])

                # mart_combination_rules unifies user_saved + history_promoted ranked by specificity.
                combo_rules = con.execute(
                    "select rule_id, source, specificity_rank from main.mart_combination_rules"
                ).fetchall()
                by_rid = {r[0]: (r[1], r[2]) for r in combo_rules}
                self.assertEqual(by_rid["rule_guid_pair"], ("user_saved", 4))
                self.assertEqual(by_rid["rule_product_pair"], ("user_saved", 1))
                hist_rule_id = f"history:{av_guid}__{item_guid}"
                self.assertEqual(by_rid[hist_rule_id], ("history_promoted", 4))
                self.assertEqual(combo_rules[0][2], 4)
                self.assertEqual(combo_rules[-1][2], 1)

    def test_compiled_dbt_pipeline_json_matches_dbt_sources(self):
        import compile_dbt

        compiled_path = ROOT / "dbt" / "compiled" / "pipeline.json"
        self.assertTrue(compiled_path.is_file(), "dbt/compiled/pipeline.json must exist")
        compiled = json.loads(compiled_path.read_text(encoding="utf-8"))
        self.assertEqual(compiled.get("schema_version"), 1)
        self.assertEqual(
            compiled.get("dbt_source_sha256"),
            compile_dbt.compute_dbt_source_sha256(ROOT / "dbt"),
            "dbt/compiled/pipeline.json is stale relative to dbt/ sources; run mise run compile-dbt",
        )
        self.assertEqual(len(compiled.get("models") or []), 30)

    def test_rust_duckdb_pipeline_is_strictly_equivalent_to_python_dbt(self):
        try:
            import duckdb
            from dbt.cli.main import dbtRunner
            from dbt.adapters.factory import reset_adapters
        except ImportError:
            self.skipTest("duckdb or dbt-duckdb not installed in current test python")

        exe_path = kaihen._find_kaihen_exe()
        if exe_path is None:
            self.skipTest("kaihenfactory binary not built")

        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            sources_src = root / "sources_seed"
            public = root / "public"
            sources_src.mkdir(parents=True)
            _write_owned_source_placeholders(sources_src)
            public.mkdir(parents=True)

            with duckdb.connect(":memory:") as pq_db:
                pq_db.execute(
                    "COPY (SELECT 1::INT AS avatar_id, '100001'::VARCHAR AS booth_item_id, 'inaba'::VARCHAR AS slug, 'INABA'::VARCHAR AS name_en, 'イナバ'::VARCHAR AS name_ja "
                    "UNION ALL SELECT 2, '100002', 'shinano', 'Shinano', 'しなの') TO ?",
                    [str(public / "avatars.parquet")],
                )
                pq_db.execute(
                    "COPY (SELECT 1::INT AS category_id, 'clothing'::VARCHAR AS slug UNION ALL SELECT 2, 'hair') TO ?",
                    [str(public / "categories.parquet")],
                )
                pq_db.execute(
                    "COPY (SELECT '200001'::VARCHAR AS item_id, 1::INT AS category_id, true AS is_primary "
                    "UNION ALL SELECT '200002', 2, true) TO ?",
                    [str(public / "item_categories.parquet")],
                )
                pq_db.execute(
                    "COPY (SELECT '200001'::VARCHAR AS item_id, 1::INT AS avatar_id, true AS verified) TO ?",
                    [str(public / "item_avatar_compatibility.parquet")],
                )

            av_guid = "1" * 32
            item_guid = "2" * 32
            hair_guid = "3" * 32
            sha = "a" * 64
            sel_ok = "11111111-1111-4111-8111-111111111111"
            sel_err = "22222222-2222-4222-8222-222222222222"

            (sources_src / "products.ndjson").write_text("\n".join([
                json.dumps({
                    "product_key": "local:b1", "booth_folder": "b1", "product_id": "100001",
                    "name": "INABA Avatar", "product_type": "3Dキャラクター",
                    "purchased": True, "saved": True, "image_uri": "https://booth.pximg.net/test.png", "source": "synthetic",
                    "packages": [{
                        "package_path": "av.unitypackage", "source": "b1/av.unitypackage",
                        "sha256": sha, "inspection_error": None,
                        "prefabs": [{"guid": av_guid, "path": "Assets/Inaba/Inaba_kisekae.prefab", "preview_png": True,
                                     "role_hint": "descriptor_candidate", "has_mesh_hint": True, "has_ma_or_vf_hint": False}],
                        "assets": [{"guid": av_guid, "path": "Assets/Inaba/Inaba_kisekae.prefab"}],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b2", "booth_folder": "b2", "product_id": "200001",
                    "name": "Dress For INABA", "product_type": "3D衣装",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "dress.unitypackage", "source": "b2/dress.unitypackage",
                        "sha256": "b" * 64, "inspection_error": None,
                        "prefabs": [{"guid": item_guid, "path": "Assets/Dress/Dress.prefab", "preview_png": False,
                                     "role_hint": "wearable_candidate", "has_mesh_hint": True, "has_ma_or_vf_hint": True}],
                        "assets": [{"guid": item_guid, "path": "Assets/Dress/Dress.prefab"}],
                    }],
                }),
                json.dumps({
                    "product_key": "local:b3", "booth_folder": "b3", "product_id": "200002",
                    "name": "Fluffy Hair", "product_type": "3D装飾品",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic",
                    "packages": [{
                        "package_path": "hair.unitypackage", "source": "b3/hair.unitypackage",
                        "sha256": "c" * 64, "inspection_error": None,
                        "prefabs": [{"guid": hair_guid, "path": "Assets/Hair/Hair.prefab", "preview_png": False,
                                     "role_hint": "wearable_candidate", "has_mesh_hint": True, "has_ma_or_vf_hint": False}],
                        "assets": [{"guid": hair_guid, "path": "Assets/Hair/Hair.prefab"}],
                    }],
                }),
            ]) + "\n", encoding="utf-8")

            (sources_src / "prefab_inspections.ndjson").write_text("\n".join([
                json.dumps({
                    "source_kind": "package", "source": "b1/av.unitypackage", "sha256": sha,
                    "prefab_guid": av_guid, "prefab_path": "Assets/Inaba/Inaba_kisekae.prefab",
                    "inspected": True, "inspection_error": None, "has_avatar_descriptor": True,
                    "is_humanoid": True, "has_skinned_mesh": True, "has_mesh_renderer": False,
                    "has_modular_avatar": False, "has_vrcfury": False, "preview_png": True,
                    "renderer_nodes": [
                        {"path": "Body", "name": "Body", "renderer_type": "SkinnedMeshRenderer", "active": True},
                        {"path": "Cloth_Dress", "name": "Cloth_Dress", "renderer_type": "SkinnedMeshRenderer", "active": True},
                    ],
                    "attachable_paths": ["Armature/Hips"], "blendshapes": ["Chest_Small"],
                    "material_targets": [{"target_path": "Body", "slot_index": 0, "material_name": "BodyMat", "shader_name": "lilToon", "color_properties": ["_Color"]}],
                }),
                json.dumps({
                    "source_kind": "package", "source": "b2/dress.unitypackage", "sha256": "b" * 64,
                    "prefab_guid": item_guid, "prefab_path": "Assets/Dress/Dress.prefab",
                    "inspected": True, "inspection_error": None, "has_avatar_descriptor": False,
                    "is_humanoid": True, "has_skinned_mesh": True, "has_mesh_renderer": False,
                    "has_modular_avatar": True, "has_vrcfury": False, "preview_png": False,
                    "renderer_nodes": [{"path": "Skirt", "name": "Skirt", "renderer_type": "SkinnedMeshRenderer", "active": True}],
                    "attachable_paths": [], "blendshapes": [], "material_targets": [],
                }),
            ]) + "\n", encoding="utf-8")

            (sources_src / "assets.ndjson").write_text(json.dumps({
                "guid": av_guid, "asset_path": "Assets/Inaba/Inaba_kisekae.prefab", "asset_type": "prefab",
                "importer": "PrefabImporter", "source_scope": "assets", "package_name": None,
                "package_version": None, "asset_sha256": sha, "dependency_guids": [], "script_guids": [],
            }) + "\n", encoding="utf-8")

            (sources_src / "requests.ndjson").write_text("\n".join([
                json.dumps({
                    "selection_id": sel_ok, "origin": "manual", "decision": "accepted",
                    "request_hash": "r1" * 32, "saved_at_ns": 1700000000000000000,
                    "avatar_name": "INABA Dress", "compatibility_confirmed": True, "compatibility_source": "listed",
                    "platforms": ["windows"], "supersedes_selection_id": None, "update_from_selection_id": None,
                    "upload_mode": "new", "visibility": "private", "public_confirmed": False,
                    "fit_mode": "native", "source_character": None, "target_character": None, "profile_id": None,
                    "strip_base_clothing": True, "mod_base_remove_objects": ["Cloth_Dress"], "mod_base_keep_objects": ["Body"],
                    "remove_objects": [], "floor_adjust_offset": 0.0, "overrides": [],
                    "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                    "avatar_package": {"source": "b1/av.unitypackage", "sha256": sha},
                    "items": [{"product_key": "local:b2", "prefab_guid": item_guid, "fit_mode": "native",
                               "source_character": None, "target_character": None, "profile_id": None,
                               "remove_objects": [], "attach_target": None,
                               "package": {"source": "b2/dress.unitypackage", "sha256": "b" * 64}}],
                    "proposal_key": None, "proposal_score": None, "proposal_budget_jpy": None,
                    "extra_cost_jpy": None, "conversion_required": False, "actionable_now": True,
                    "external_product_id": None, "external_booth_url": None, "external_thumbnail_url": None,
                    "caveats": [], "proposal_reason": None, "condition_hash": None,
                }),
                json.dumps({
                    "selection_id": sel_err, "origin": "manual", "decision": "accepted",
                    "request_hash": "r2" * 32, "saved_at_ns": 1700000001000000000,
                    "avatar_name": "INABA Error", "compatibility_confirmed": True, "compatibility_source": "listed",
                    "platforms": ["windows"], "supersedes_selection_id": None, "update_from_selection_id": None,
                    "upload_mode": "new", "visibility": "private", "public_confirmed": False,
                    "fit_mode": "native", "source_character": None, "target_character": None, "profile_id": None,
                    "strip_base_clothing": False, "mod_base_remove_objects": [], "mod_base_keep_objects": [],
                    "remove_objects": [], "floor_adjust_offset": None, "overrides": [],
                    "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                    "avatar_package": {"source": "b1/av.unitypackage", "sha256": sha},
                    "items": [], "proposal_key": None, "proposal_score": None, "proposal_budget_jpy": None,
                    "extra_cost_jpy": None, "conversion_required": False, "actionable_now": True,
                    "external_product_id": None, "external_booth_url": None, "external_thumbnail_url": None,
                    "caveats": [], "proposal_reason": None, "condition_hash": None,
                }),
            ]) + "\n", encoding="utf-8")

            (sources_src / "results.ndjson").write_text(json.dumps({
                "selection_id": sel_ok, "request_hash": "r1" * 32, "state": "cau_registered",
                "output_prefab_guid": "9" * 32, "upload_setting_id": "8" * 32,
                "current_prefab_sha256": "p" * 64, "current_cau_present": True,
                "fit_mode": "native", "source_character": None, "target_character": None, "profile_id": None,
                "mochifitter_stage1_config": None, "mochifitter_stage2_config": None,
                "converted_outfit_prefab_paths": [], "converted_outfit_prefab_guids": [],
                "requested_visibility": "private", "visibility_note": "private", "scale_compensation": None,
                "retarget_max_pos_delta": None, "retarget_max_rot_delta": None, "sdk_autofix_applied": False,
                "preview_status": "rendered", "preview_reason": None,
                "preview_paths": [
                    f"sources/previews/variants/{sel_ok}/front.png",
                    f"sources/previews/variants/{sel_ok}/angle.png",
                    f"sources/previews/variants/{sel_ok}/back.png",
                    f"sources/previews/variants/{sel_ok}/feet.png",
                ],
                "has_complete_previews": True, "visual_qa_status": "pass",
                "visual_qa_summary": "4 angles ok", "visual_qa_checks": [],
                "mod_base_applied_removals": ["Cloth_Dress"], "mod_base_remaining_active": ["Body"],
                "combination_rule_hits": [], "auto_combination_adjustments": [],
                "validation_warnings": [], "validation_errors": [],
            }) + "\n", encoding="utf-8")

            (sources_src / "events.ndjson").write_text("\n".join([
                json.dumps({
                    "event_id": "e1", "event_type": "upload", "attempt_id": "a1", "selection_id": sel_ok,
                    "stage": "upload", "symptom": None, "occurred_at": "2026-12-01T00:00:00Z",
                    "request_hash": "r1" * 32, "output_prefab_guid": "9" * 32, "prefab_sha256": "p" * 64,
                    "upload_setting_id": "8" * 32, "platform": "windows", "upload_result": "success",
                    "blueprint_id": "avtr_12345678-1234-1234-1234-123456789012", "source": "cau",
                    "occurred_at_epoch_ms": 1764547200000, "error_code": None, "missing_guids": [],
                    "script_guids": [], "target_guid": None, "issue_id": None, "occurrence_event_id": None,
                    "cause": None, "resolution": None, "evidence": None, "resolution_result": None,
                    "resume_condition": None, "condition_hash": None,
                    "referenced_by": [], "missing_prerequisites": [],
                    "dependency_hashes": [{"expected": "x", "actual": "x"}],
                }),
                json.dumps({
                    "event_id": "e2", "event_type": "error", "attempt_id": "a2", "selection_id": sel_err,
                    "stage": "Unity Batchmode", "symptom": "Missing script", "occurred_at": "2026-12-01T01:00:00Z",
                    "request_hash": "r2" * 32, "output_prefab_guid": None, "prefab_sha256": None,
                    "upload_setting_id": None, "platform": None, "upload_result": None,
                    "blueprint_id": None, "source": "logs", "occurred_at_epoch_ms": 1764550800000,
                    "error_code": "missing_script_dependency_guids", "missing_guids": ["f" * 32],
                    "script_guids": ["f" * 32], "target_guid": av_guid, "issue_id": None,
                    "occurrence_event_id": None, "cause": None, "resolution": None, "evidence": None,
                    "resolution_result": None, "resume_condition": "Install script",
                    "condition_hash": "c" * 64,
                    "referenced_by": [{"guid": "f" * 32, "referrers": ["Assets/Inaba/Inaba_kisekae.prefab"]}],
                    "missing_prerequisites": [{"kind": "script", "target": "f" * 32, "summary": "missing script", "referrers": ["Assets/Inaba/Inaba_kisekae.prefab"]}],
                    "dependency_hashes": [],
                }),
            ]) + "\n", encoding="utf-8")

            (sources_src / "local_mochifitter_configs.ndjson").write_text(json.dumps({
                "file_name": "Inaba_to_Shinano.asset", "config_kind": "forward",
                "source_char_key": "inaba", "target_char_key": "shinano", "is_temp": False,
            }) + "\n", encoding="utf-8")
            (sources_src / "mod_base_overrides.ndjson").write_text("", encoding="utf-8")
            (sources_src / "combination_rules.ndjson").write_text(json.dumps({
                "rule_id": "rule1", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                "item_product_key": "local:b2", "item_prefab_guid": item_guid,
                "strip_base_clothing": True, "mod_base_remove_objects": ["Cloth_Dress"],
                "mod_base_keep_objects": ["Body"], "remove_objects": [], "item_remove_objects": [],
                "overrides": [], "floor_adjust_offset": 0.0, "note": "saved rule",
                "source": "user_saved", "updated_at": "2026-12-01T00:00:00Z",
            }) + "\n", encoding="utf-8")
            (sources_src / "mochifitter_profiles.ndjson").write_text(json.dumps({
                "profile_id": "195", "avatar_name": "INABA", "avatar_name_key": "inaba",
                "avatar_product_id": "100001", "booth_url": "https://booth.pm/ja/items/100001",
                "download_url": "https://booth.pm/ja/items/100001", "download_product_id": "100001",
                "download_host": "booth.pm", "url_kind": "booth_item", "official": True,
                "free": True, "forward": True, "reverse": True, "profile_version": "v1",
                "note": "official",
            }) + "\n", encoding="utf-8")
            (sources_src / "free_candidates.ndjson").write_text(json.dumps({
                "product_id": "300001", "title": "Free Ribbon", "category": "Accessory",
                "selection_role": "item", "price": 0, "like_count": 42,
                "compatible_avatars": ["INABA"], "tags": ["VRChat"],
                "quest_compatible": True, "author": "Author",
                "thumbnail_url": "https://booth.pximg.net/free.png", "booth_url": "https://booth.pm/ja/items/300001",
            }) + "\n", encoding="utf-8")
            (sources_src / "public_knowledge.ndjson").write_text(json.dumps({
                "entry_id": "k1", "kind": "product_compatibility",
                "source_url": "https://example.com/compat", "source_title": "Compat Note",
                "published_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z",
                "tool_name": "nadena.dev.modular-avatar", "tool_version": "1.18.7",
                "installed_version": "1.18.7", "update_available": False,
                "symptom": "Verified pairing", "apply_condition": "Always",
                "remedy_candidates": ["Use native"], "error_codes": [], "keywords": [],
                "stage": None, "evidence_type": "public_knowledge_note",
                "outfit_product_id": "200002", "avatar_product_id": "100001",
                "content_hash": "h1" * 32,
            }) + "\n", encoding="utf-8")

            def dump_python_duckdb(db_path: Path) -> dict:
                with duckdb.connect(str(db_path)) as con:
                    rels = con.execute(
                        "SELECT table_name, table_type FROM information_schema.tables "
                        "WHERE table_schema = 'main' ORDER BY table_name"
                    ).fetchall()
                    out = {}
                    for name, table_type in rels:
                        cols = [
                            {"name": c[0], "type": c[1]}
                            for c in con.execute(
                                "SELECT column_name, data_type FROM information_schema.columns "
                                "WHERE table_schema = 'main' AND table_name = ? ORDER BY ordinal_position",
                                [name],
                            ).fetchall()
                        ]
                        count = con.execute(f'SELECT count(*) FROM "main"."{name}"').fetchone()[0]
                        rows = [
                            json.loads(r[0])
                            for r in con.execute(
                                f'SELECT to_json(t)::varchar FROM (SELECT * FROM "main"."{name}" ORDER BY ALL) t'
                            ).fetchall()
                        ]
                        out[name] = {
                            "table_type": table_type,
                            "row_count": count,
                            "columns": cols,
                            "rows": rows,
                        }
                    return out

            for vr, cr in [("1", "1"), ("1", "0"), ("0", "0")]:
                with self.subTest(vrcatalogue_ready=vr, compatibility_ready=cr):
                    py_dir = root / f"py_{vr}_{cr}"
                    rs_dir = root / f"rs_{vr}_{cr}"
                    shutil.copytree(sources_src, py_dir / "sources")
                    shutil.copytree(sources_src, rs_dir / "sources")

                    old_env = os.environ.copy()
                    try:
                        os.environ["KAIHEN_DATA_ROOT"] = py_dir.as_posix()
                        os.environ["KAIHEN_VRCATALOGUE_ROOT"] = public.as_posix()
                        os.environ["KAIHEN_VRCATALOGUE_READY"] = vr
                        os.environ["KAIHEN_COMPATIBILITY_READY"] = cr
                        os.environ["DBT_SEND_ANONYMOUS_USAGE_STATS"] = "false"
                        os.environ["DBT_TARGET_PATH"] = str(py_dir / "target")
                        os.environ["DBT_LOG_PATH"] = str(py_dir / "logs")
                        res = dbtRunner().invoke([
                            "run", "--project-dir", str(ROOT / "dbt"), "--profiles-dir", str(ROOT / "dbt"),
                        ])
                        reset_adapters()
                    finally:
                        os.environ.clear()
                        os.environ.update(old_env)
                    self.assertTrue(res.success, str(res.exception))

                    proc = subprocess.run(
                        [
                            str(exe_path),
                            "--run-dbt-pipeline",
                            "--data-root", rs_dir.as_posix(),
                            "--vrcatalogue-root", public.as_posix(),
                            "--vrcatalogue-ready", vr,
                            "--compatibility-ready", cr,
                        ],
                        capture_output=True,
                        text=True,
                        encoding="utf-8",
                    )
                    self.assertEqual(proc.returncode, 0, proc.stderr)

                    py_snap = dump_python_duckdb(py_dir / "kaihen.duckdb")
                    dump_proc = subprocess.run(
                        [str(exe_path), "--dump-duckdb-json", str(rs_dir / "kaihen.duckdb")],
                        capture_output=True,
                        text=True,
                        encoding="utf-8",
                    )
                    self.assertEqual(dump_proc.returncode, 0, dump_proc.stderr)
                    rs_snap = json.loads(dump_proc.stdout)

                    self.assertEqual(set(rs_snap.keys()), set(py_snap.keys()))
                    self.assertEqual(len(rs_snap), 30)
                    for tbl in sorted(py_snap):
                        self.assertEqual(rs_snap[tbl]["table_type"], py_snap[tbl]["table_type"], f"{tbl} table_type")
                        self.assertEqual(rs_snap[tbl]["columns"], py_snap[tbl]["columns"], f"{tbl} schema")
                        self.assertEqual(rs_snap[tbl]["row_count"], py_snap[tbl]["row_count"], f"{tbl} row_count")
                        self.assertEqual(rs_snap[tbl]["rows"], py_snap[tbl]["rows"], f"{tbl} rows")

    def test_run_check_setup_surfaces_optional_unipeek_without_failing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            data = unity / "Library" / "KaihenFactory"
            (unity / "Packages").mkdir(parents=True)
            data.mkdir(parents=True)
            fake_editor = root / "Unity.exe"
            fake_editor.write_text("stub", encoding="utf-8")
            fake_unipeek = root / "unipeek.exe"
            fake_unipeek.write_text("stub", encoding="utf-8")

            with (
                mock.patch.object(kaihen, "vpm_missing", return_value=[]),
                mock.patch.object(kaihen, "editor", return_value=fake_editor),
                mock.patch.object(kaihen, "check_platform_support", return_value={"windows": True, "quest": False, "ios": False}),
                mock.patch.object(kaihen.shutil, "which", return_value=None),
                mock.patch.dict(os.environ, {}, clear=False),
            ):
                os.environ.pop("KAIHEN_UNIPEEK_BIN", None)
                from io import StringIO
                buf = StringIO()
                with mock.patch.object(sys, "stdout", buf):
                    ok_absent = kaihen.run_check_setup(unity, data, fix=False)
                self.assertTrue(ok_absent)
                payload_absent = json.loads(buf.getvalue())
                self.assertEqual(payload_absent["unipeek"]["available"], False)
                self.assertEqual(payload_absent["unipeek"]["optional"], True)

                buf2 = StringIO()
                with (
                    mock.patch.dict(os.environ, {"KAIHEN_UNIPEEK_BIN": str(fake_unipeek)}),
                    mock.patch.object(sys, "stdout", buf2),
                ):
                    ok_present = kaihen.run_check_setup(unity, data, fix=False)
                self.assertTrue(ok_present)
                payload_present = json.loads(buf2.getvalue())
                self.assertEqual(payload_present["unipeek"]["available"], True)
                self.assertEqual(payload_present["unipeek"]["source"], "KAIHEN_UNIPEEK_BIN")
                self.assertEqual(payload_present["unipeek"]["optional"], True)


class UploadResultReconciliationTests(unittest.TestCase):
    def test_normalize_event_rows_dedupes_and_excludes_conflicting_event_ids(self):
        rows = [
            {"event_id": "dup", "event_type": "error", "symptom": "same"},
            {"symptom": "same", "event_type": "error", "event_id": "dup"},
            {"event_id": "conflict", "event_type": "error", "symptom": "one"},
            {"event_id": "conflict", "event_type": "error", "symptom": "two"},
            {"event_id": "unique", "event_type": "error", "symptom": "only"},
            {"event_type": "error", "symptom": "no id"},
        ]
        normalized = list(kaihen.normalize_event_rows(rows))
        self.assertEqual(
            [r.get("event_id") for r in normalized],
            ["dup", "unique", None],
        )

    def _run_dbt(self, db_dir: Path, public: Path) -> None:
        try:
            import duckdb  # noqa: F401
            from dbt.cli.main import dbtRunner
            from dbt.adapters.factory import reset_adapters
        except ImportError:
            self.skipTest("duckdb/dbt-duckdb not installed in current test python")
        old_env = os.environ.copy()
        try:
            os.environ.update({
                "KAIHEN_DATA_ROOT": db_dir.as_posix(),
                "KAIHEN_VRCATALOGUE_ROOT": public.as_posix(),
                "KAIHEN_VRCATALOGUE_READY": "0",
                "KAIHEN_COMPATIBILITY_READY": "0",
                "DBT_SEND_ANONYMOUS_USAGE_STATS": "false",
                "DBT_USE_COLORS": "false",
                "DBT_TARGET_PATH": str(db_dir / "target"),
                "DBT_LOG_PATH": str(db_dir / "logs"),
            })
            res = dbtRunner().invoke([
                "run", "--project-dir", str(ROOT / "dbt"), "--profiles-dir", str(ROOT / "dbt"),
            ])
            reset_adapters()
        finally:
            os.environ.clear()
            os.environ.update(old_env)
        self.assertTrue(res.success, str(res.exception))

    def _upload_rows(self, db_dir: Path) -> dict:
        import duckdb
        with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
            cur = con.execute(
                "select selection_id, display_name, state, attempt_id, confirmation_status, "
                "confirmation_label, blueprint_id, matched_upload_event_count, confirmed_event_count "
                "from main.mart_uploads order by selection_id"
            )
            cols = [c[0] for c in cur.description]
            return {row[0]: dict(zip(cols, row)) for row in cur.fetchall()}

    def test_dbt_uses_explicit_display_names_and_marks_missing_metadata_unconfirmed(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            db_dir = root / "db"
            sources = db_dir / "sources"
            public = db_dir / "public"
            sources.mkdir(parents=True)
            _write_owned_source_placeholders(sources)
            public.mkdir(parents=True)
            explicit_id = "11111111-1111-4111-8111-111111111111"
            missing_id = "22222222-2222-4222-8222-222222222222"
            proposal_id = "33333333-3333-4333-8333-333333333333"

            def req(sid, decision, **overrides):
                value = {
                    "selection_id": sid, "origin": "manual", "decision": decision,
                    "request_hash": "a" * 64, "saved_at_ns": 1, "avatar_name": "legacy",
                    "display_name_schema": 2, "avatar_display_name": "",
                    "compatibility_confirmed": True, "compatibility_source": "manual",
                    "platforms": ["windows"], "supersedes_selection_id": None,
                    "update_from_selection_id": None, "upload_mode": "new", "visibility": "private",
                    "public_confirmed": False, "fit_mode": "native", "source_character": None,
                    "target_character": None, "profile_id": None, "strip_base_clothing": False,
                    "mod_base_remove_objects": [], "mod_base_keep_objects": [], "remove_objects": [],
                    "floor_adjust_offset": None, "overrides": [], "avatar_product_key": "local:av",
                    "avatar_prefab_guid": "a" * 32,
                    "avatar_package": {"source": "av.unitypackage", "sha256": "a" * 64},
                    "items": [{
                        "product_key": "local:item", "prefab_guid": "b" * 32,
                        "display_name": "Dress Custom", "fit_mode": "native",
                        "source_character": None, "target_character": None, "profile_id": None,
                        "remove_objects": [],
                    }],
                    "proposal_key": None, "proposal_score": None, "proposal_budget_jpy": None,
                    "extra_cost_jpy": None, "conversion_required": False, "actionable_now": True,
                    "external_product_id": None, "external_booth_url": None,
                    "external_thumbnail_url": None, "caveats": [], "proposal_reason": None,
                    "condition_hash": None,
                }
                value.update(overrides)
                return value

            requests = [
                req(explicit_id, "accepted", avatar_display_name="Aster Custom"),
                req(
                    missing_id,
                    "accepted",
                    avatar_name="",
                    avatar_display_name="",
                    avatar_product_key="",
                    platforms=[""],
                    visibility=None,
                    items=[{
                        "product_key": "local:unknown", "prefab_guid": "c" * 32,
                        "display_name": "", "fit_mode": "native",
                        "source_character": None, "target_character": None, "profile_id": None,
                        "remove_objects": [],
                    }],
                ),
                req(
                    proposal_id,
                    "proposed",
                    avatar_display_name="Proposal Avatar",
                    items=[{
                        "product_key": "local:item", "prefab_guid": "b" * 32,
                        "display_name": "Proposal Outfit", "fit_mode": "native",
                        "source_character": None, "target_character": None, "profile_id": None,
                        "remove_objects": [],
                    }],
                    proposal_key="local:av::local:item::native",
                    proposal_score=10.0,
                ),
            ]
            for name, rows in {
                "products": [], "requests": requests, "results": [], "events": [], "assets": [],
                "combination_rules": [], "free_candidates": [], "local_mochifitter_configs": [],
                "mod_base_overrides": [], "mochifitter_profiles": [], "prefab_inspections": [],
                "public_knowledge": [],
            }.items():
                (sources / f"{name}.ndjson").write_text(
                    "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + ("\n" if rows else ""),
                    encoding="utf-8",
                )
            self._run_dbt(db_dir, public)

            import duckdb
            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                uploads = {
                    row[0]: {"display_name": row[1], "visibility": row[2]}
                    for row in con.execute(
                        "select selection_id, display_name, visibility from main.mart_uploads"
                    ).fetchall()
                }
                proposal = con.execute(
                    "select avatar_display_name, item_display_name from main.mart_proposals "
                    "where selection_id = ?", [proposal_id]
                ).fetchone()
                vault_rows = con.execute(
                    "select content from main.mart_vault_files "
                    "where path like 'wiki/requests/%'"
                ).fetchall()
            self.assertEqual(
                uploads[explicit_id]["display_name"],
                "Aster Custom / Dress Custom (WINDOWS)",
            )
            self.assertEqual(uploads[explicit_id]["visibility"], "private")
            self.assertEqual(
                uploads[missing_id]["display_name"],
                "アバター名未確認 / 衣装名未確認 (未確認)",
            )
            self.assertEqual(uploads[missing_id]["visibility"], "未確認")
            self.assertEqual(proposal, ("Proposal Avatar", "Proposal Outfit"))
            missing_pages = [content for (content,) in vault_rows if missing_id in content]
            self.assertTrue(missing_pages)
            self.assertTrue(any(
                "| 公開設定 (Visibility) | `未確認` |" in content for content in missing_pages
            ))

    def test_writer_lock_busy_event_marks_stopped_while_winner_completes(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            db_dir = root / "db"
            sources = db_dir / "sources"
            public = db_dir / "public"
            sources.mkdir(parents=True)
            _write_owned_source_placeholders(sources)
            public.mkdir(parents=True)

            avatar_guid = "a" * 32
            lock_sid = "11111111-1111-4111-8111-111111111111"
            win_sid = "22222222-2222-4222-8222-222222222222"
            lock_hash = "1" * 64
            win_hash = "2" * 64

            def req(sid, name, rhash):
                return {
                    "selection_id": sid, "origin": "manual", "decision": "accepted",
                    "request_hash": rhash, "saved_at_ns": 1, "avatar_name": name,
                    "compatibility_confirmed": True, "compatibility_source": "manual",
                    "platforms": ["windows"], "supersedes_selection_id": None,
                    "update_from_selection_id": None, "upload_mode": "new", "visibility": "private",
                    "public_confirmed": False, "fit_mode": "native", "source_character": None,
                    "target_character": None, "profile_id": None, "strip_base_clothing": False,
                    "mod_base_remove_objects": [], "mod_base_keep_objects": [], "remove_objects": [],
                    "floor_adjust_offset": None, "overrides": [], "avatar_product_key": "local:av",
                    "avatar_prefab_guid": avatar_guid,
                    "avatar_package": {"source": "av.unitypackage", "sha256": "a" * 64},
                    "items": [], "proposal_key": None, "proposal_score": None,
                    "proposal_budget_jpy": None, "extra_cost_jpy": None, "conversion_required": False,
                    "actionable_now": True, "external_product_id": None, "external_booth_url": None,
                    "external_thumbnail_url": None, "caveats": [], "proposal_reason": None,
                    "condition_hash": None,
                }

            out_guid = "3" * 32
            prefab_sha = "4" * 64
            result = {
                "selection_id": win_sid, "request_hash": win_hash, "state": "cau_registered",
                "attempt_id": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                "output_prefab_guid": out_guid,
                "upload_setting_id": f"Assets/Uploader/KaihenFactory/{win_sid}.asset",
                "current_prefab_sha256": prefab_sha, "current_cau_present": True,
                "fit_mode": "native", "source_character": None, "target_character": None,
                "profile_id": None, "mochifitter_stage1_config": None,
                "mochifitter_stage2_config": None, "converted_outfit_prefab_paths": [],
                "converted_outfit_prefab_guids": [], "requested_visibility": "private",
                "visibility_note": "private", "scale_compensation": None,
                "retarget_max_pos_delta": None, "retarget_max_rot_delta": None,
                "sdk_autofix_applied": False, "preview_status": "rendered", "preview_reason": None,
                "preview_paths": [f"sources/previews/variants/{win_sid}/{angle}.png" for angle in ("front", "diagonal", "back", "feet")],
                "has_complete_previews": True, "visual_qa_status": "passed", "visual_qa_summary": "ok",
                "visual_qa_checks": [], "mod_base_applied_removals": [], "mod_base_remaining_active": [],
                "combination_rule_hits": [], "auto_combination_adjustments": [],
                "validation_warnings": [], "validation_errors": [],
            }
            event = {
                "event_id": "evt-lock", "event_type": "error",
                "attempt_id": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", "selection_id": lock_sid,
                "stage": "入力確認", "symptom": "別の処理が実行中のため、改変を開始できませんでした。",
                "occurred_at": "2026-12-01T02:00:00Z", "request_hash": lock_hash,
                "output_prefab_guid": None, "prefab_sha256": None, "upload_setting_id": None,
                "platform": None, "upload_result": None, "blueprint_id": None, "source": "writer_lock",
                "occurred_at_epoch_ms": 1764554400000, "error_code": "writer_lock_busy",
                "missing_guids": [], "script_guids": [], "target_guid": None, "issue_id": None,
                "occurrence_event_id": None, "cause": None, "resolution": None, "evidence": None,
                "resolution_result": None,
                "resume_condition": "実行中の処理が完了してから「保存済みを実行」で再開してください。",
                "condition_hash": None, "referenced_by": [], "missing_prerequisites": [],
                "dependency_hashes": [],
            }
            payloads = {
                "products": [], "requests": [req(lock_sid, "Locked", lock_hash), req(win_sid, "Winner", win_hash)],
                "results": [result], "events": [event], "assets": [], "combination_rules": [],
                "free_candidates": [], "local_mochifitter_configs": [], "mod_base_overrides": [],
                "mochifitter_profiles": [], "prefab_inspections": [], "public_knowledge": [],
            }
            for name, rows in payloads.items():
                (sources / f"{name}.ndjson").write_text(
                    "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + ("\n" if rows else ""),
                    encoding="utf-8",
                )
            self._run_dbt(db_dir, public)

            import duckdb
            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                uploads = dict(con.execute(
                    "select selection_id, state from main.mart_uploads where selection_id in (?, ?)",
                    [lock_sid, win_sid],
                ).fetchall())
                issue = con.execute(
                    "select event_type, error_code, symptom_summary, condition_hash from main.mart_issues where selection_id = ?",
                    [lock_sid],
                ).fetchone()
            self.assertEqual(uploads[lock_sid], "stopped")
            self.assertEqual(uploads[win_sid], "cau_registered")
            self.assertIsNotNone(issue)
            self.assertEqual(issue[0], "error")
            self.assertEqual(issue[1], "writer_lock_busy")
            self.assertIn("別の処理が実行中", issue[2])
            self.assertIsNone(issue[3])

    def test_upload_reconciliation_is_order_independent_idempotent_and_relinks_late_events(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            db_dir = root / "db"
            sources = db_dir / "sources"
            public = db_dir / "public"
            sources.mkdir(parents=True)
            _write_owned_source_placeholders(sources)
            public.mkdir(parents=True)

            avatar_guid = "0" * 32
            request_specs = [
                ("11111111-1111-4111-8111-111111111111", "local:item-a", "Dress A", "A" * 64, "1" * 32, "p" * 64, "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "22222222-2222-4222-8222-222222222222"),
                ("33333333-3333-4333-8333-333333333333", "local:item-b", "Dress B", "B" * 64, "2" * 32, "q" * 64, "avtr_bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", "44444444-4444-4444-8444-444444444444"),
                ("55555555-5555-4555-8555-555555555555", "local:item-c", "Dress C", "C" * 64, "3" * 32, "r" * 64, "avtr_cccccccc-cccc-4ccc-8ccc-cccccccccccc", "66666666-6666-4666-8666-666666666666"),
            ]
            products = [{
                "product_key": "local:av", "booth_folder": "av", "product_id": "100001",
                "name": "Aster", "product_type": "3Dキャラクター",
                "purchased": True, "saved": True, "image_uri": None, "source": "synthetic", "packages": [],
            }]
            requests = []
            results = []
            for sid, item_key, item_name, req_hash, out_guid, prefab_sha, _bp, attempt in request_specs:
                products.append({
                    "product_key": item_key, "booth_folder": item_key, "product_id": item_key,
                    "name": item_name, "product_type": "3D衣装",
                    "purchased": True, "saved": True, "image_uri": None, "source": "synthetic", "packages": [],
                })
                setting = f"Assets/Uploader/KaihenFactory/{sid}.asset"
                requests.append({
                    "selection_id": sid, "origin": "manual", "decision": "accepted",
                    "request_hash": req_hash.lower(), "saved_at_ns": 1,
                    "avatar_name": "Aster", "compatibility_confirmed": True, "compatibility_source": "manual",
                    "platforms": ["windows"], "supersedes_selection_id": None, "update_from_selection_id": None,
                    "upload_mode": "new", "visibility": "private", "public_confirmed": False,
                    "fit_mode": "native", "source_character": None, "target_character": None, "profile_id": None,
                    "strip_base_clothing": False, "mod_base_remove_objects": [], "mod_base_keep_objects": [],
                    "remove_objects": [], "floor_adjust_offset": None, "overrides": [],
                    "avatar_product_key": "local:av", "avatar_prefab_guid": avatar_guid,
                    "avatar_package": {"source": "av.unitypackage", "sha256": "a" * 64},
                    "items": [{
                        "product_key": item_key, "prefab_guid": "9" * 32, "fit_mode": "native",
                        "source_character": None, "target_character": None, "profile_id": None,
                        "remove_objects": [], "attach_target": None,
                        "package": {"source": "item.unitypackage", "sha256": "b" * 64},
                    }],
                    "proposal_key": None, "proposal_score": None, "proposal_budget_jpy": None,
                    "extra_cost_jpy": None, "conversion_required": False, "actionable_now": True,
                    "external_product_id": None, "external_booth_url": None, "external_thumbnail_url": None,
                    "caveats": [], "proposal_reason": None, "condition_hash": None,
                })
                results.append({
                    "selection_id": sid, "request_hash": req_hash.lower(), "state": "cau_registered",
                    "attempt_id": attempt, "output_prefab_guid": out_guid, "upload_setting_id": setting,
                    "current_prefab_sha256": prefab_sha, "current_cau_present": True,
                    "fit_mode": "native", "source_character": None, "target_character": None, "profile_id": None,
                    "mochifitter_stage1_config": None, "mochifitter_stage2_config": None,
                    "converted_outfit_prefab_paths": [], "converted_outfit_prefab_guids": [],
                    "requested_visibility": "private", "visibility_note": "private",
                    "scale_compensation": None, "retarget_max_pos_delta": None, "retarget_max_rot_delta": None,
                    "sdk_autofix_applied": False, "preview_status": "rendered", "preview_reason": None,
                    "preview_paths": [
                        f"sources/previews/variants/{sid}/front.png",
                        f"sources/previews/variants/{sid}/diagonal.png",
                        f"sources/previews/variants/{sid}/back.png",
                        f"sources/previews/variants/{sid}/feet.png",
                    ],
                    "has_complete_previews": True, "visual_qa_status": "passed", "visual_qa_summary": "ok",
                    "visual_qa_checks": [], "mod_base_applied_removals": [], "mod_base_remaining_active": [],
                    "combination_rule_hits": [], "auto_combination_adjustments": [],
                    "validation_warnings": [], "validation_errors": [],
                })

            def event(event_id, index, blueprint=None, attempt=None, prefab_sha=None):
                sid, _item_key, _name, req_hash, out_guid, default_sha, default_bp, default_attempt = request_specs[index]
                return {
                    "event_id": event_id, "event_type": "upload",
                    "attempt_id": attempt or default_attempt, "selection_id": sid,
                    "stage": "upload", "symptom": None, "occurred_at": "2026-12-01T00:00:00Z",
                    "request_hash": req_hash.lower(), "output_prefab_guid": out_guid,
                    "prefab_sha256": prefab_sha or default_sha,
                    "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sid}.asset",
                    "platform": "windows", "upload_result": "success",
                    "blueprint_id": blueprint or default_bp, "source": "cau_0_3_12",
                    "occurred_at_epoch_ms": 1764547200000, "error_code": None, "missing_guids": [],
                    "script_guids": [], "target_guid": None, "issue_id": None, "occurrence_event_id": None,
                    "cause": None, "resolution": None, "evidence": None, "resolution_result": None,
                    "resume_condition": None, "condition_hash": None,
                    "referenced_by": [], "missing_prerequisites": [],
                    "dependency_hashes": [{"expected": "h", "actual": "h"}],
                }

            e1, e2, e3 = event("e1", 0), event("e2", 1), event("e3", 2)
            for name, rows in {
                "products": products, "requests": requests, "results": results,
                "events": [], "assets": [], "combination_rules": [],
                "free_candidates": [], "local_mochifitter_configs": [],
                "mod_base_overrides": [], "mochifitter_profiles": [],
                "prefab_inspections": [], "public_knowledge": [],
            }.items():
                (sources / f"{name}.ndjson").write_text(
                    "\n".join(json.dumps(row) for row in rows) + ("\n" if rows else ""),
                    encoding="utf-8",
                )

            def publish(rows):
                (sources / "events.ndjson").write_text(
                    "\n".join(json.dumps(row) for row in rows) + "\n", encoding="utf-8"
                )
                self._run_dbt(db_dir, public)
                return self._upload_rows(db_dir)

            # Order reversal 3 -> 1 -> 2: every upload still lands on its own selection/attempt.
            rows = publish([e3, e1, e2])
            self.assertEqual(len(rows), 3)
            self.assertEqual(rows[request_specs[0][0]]["display_name"], "Aster / Dress A (WINDOWS)")
            for sid, _item_key, _name, _rh, _og, _sha, bp, attempt in request_specs:
                row = rows[sid]
                self.assertEqual(row["state"], "upload_confirmed_cau")
                self.assertEqual(row["attempt_id"], attempt)
                self.assertEqual(row["confirmation_status"], "confirmed")
                self.assertEqual(row["blueprint_id"], bp)
                self.assertEqual(row["confirmation_label"], bp)
                self.assertEqual(row["confirmed_event_count"], 1)

            # Missing e2: two confirmed, B stays pending ("確認中") with no leaked blueprint id.
            rows = publish([e1, e3])
            pending = rows[request_specs[1][0]]
            self.assertEqual(pending["attempt_id"], request_specs[1][7])
            self.assertEqual(pending["confirmation_status"], "pending")
            self.assertEqual(pending["confirmation_label"], "確認中")
            self.assertIsNone(pending["blueprint_id"])
            self.assertEqual(pending["state"], "cau_registered")
            self.assertEqual(pending["confirmed_event_count"], 0)
            self.assertEqual(rows[request_specs[0][0]]["confirmation_status"], "confirmed")
            self.assertEqual(rows[request_specs[2][0]]["confirmation_status"], "confirmed")
            import duckdb
            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                pending_ledger, = con.execute(
                    "select content from main.mart_vault_files where path = 'wiki/avatars.md'"
                ).fetchone()
            pending_line = next(line for line in pending_ledger.splitlines() if "Aster / Dress B (WINDOWS)" in line)
            self.assertIn("確認中", pending_line)
            self.assertNotIn(request_specs[1][6], pending_ledger)

            # Exact duplicates count once; conflicting copies of one event_id are ignored.
            conflict_a = event("conflict-1", 0, blueprint="avtr_dddddddd-dddd-4ddd-8ddd-dddddddddddd")
            conflict_b = event("conflict-1", 0, blueprint="avtr_eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee")
            rows = publish([e3, e1, e1, e1, conflict_a, conflict_b, e2])
            confirmed_a = rows[request_specs[0][0]]
            self.assertEqual(confirmed_a["confirmation_status"], "confirmed")
            self.assertEqual(confirmed_a["blueprint_id"], request_specs[0][6])
            self.assertEqual(confirmed_a["blueprint_id"] not in ("avtr_dddddddd-dddd-4ddd-8ddd-dddddddddddd", "avtr_eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee"), True)
            self.assertEqual(confirmed_a["matched_upload_event_count"], 1)
            self.assertEqual(confirmed_a["confirmed_event_count"], 1)

            # Persist events as files, restore through Python current_events (restart), then append a late event.
            unity = root / "unity"
            events_dir = unity / ".kaihenfactory" / "events"
            events_dir.mkdir(parents=True)
            required_snapshot = lambda sid: [{"path": path, "sha256": ""} for path in (
                "Packages/manifest.json", "Packages/packages-lock.json", "Packages/vpm-manifest.json",
                "ProjectSettings/ProjectVersion.txt",
                f"Assets/KaihenFactory/Prefabs/{sid}.prefab.meta",
                f"Assets/Uploader/KaihenFactory/{sid}.asset",
                f"Assets/Uploader/KaihenFactory/{sid}.asset.meta",
            )]

            def persist(filename, ev):
                stored = dict(ev)
                stored.pop("dependency_hashes", None)
                stored["dependencies"] = required_snapshot(ev["selection_id"])
                (events_dir / filename).write_text(json.dumps(stored), encoding="utf-8")

            persist("e1.json", e1)
            persist("e1-duplicate.json", e1)
            persist("e3.json", e3)
            restored_before = list(kaihen.current_events(unity, events_dir))
            self.assertEqual(sorted(r["event_id"] for r in restored_before), ["e1", "e3"])
            self.assertTrue(all(r["dependency_hashes"] for r in restored_before))
            rows = publish(restored_before)
            self.assertEqual(rows[request_specs[1][0]]["confirmation_status"], "pending")

            persist("e2-late.json", e2)
            restored_after = list(kaihen.current_events(unity, events_dir))
            self.assertEqual(sorted(r["event_id"] for r in restored_after), ["e1", "e2", "e3"])
            rows = publish(restored_after)
            relinked = rows[request_specs[1][0]]
            self.assertEqual(relinked["confirmation_status"], "confirmed")
            self.assertEqual(relinked["confirmation_label"], request_specs[1][6])
            self.assertEqual(relinked["blueprint_id"], request_specs[1][6])
            self.assertEqual(relinked["attempt_id"], request_specs[1][7])
            self.assertEqual(relinked["state"], "upload_confirmed_cau")

            # Vault ledger uses display_name + blueprint/確認中, and request pages never leak blueprint ids.
            import duckdb
            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                avatars_md, = con.execute(
                    "select content from main.mart_vault_files where path = 'wiki/avatars.md'"
                ).fetchone()
                self.assertIn("Aster / Dress A (WINDOWS)", avatars_md)
                self.assertIn(request_specs[0][6], avatars_md)
                ledger_line = next(
                    line for line in avatars_md.splitlines() if "Aster / Dress A (WINDOWS)" in line
                )
                self.assertTrue(ledger_line.startswith("| Aster / Dress A (WINDOWS)"))
                self.assertNotIn(f"| `{request_specs[0][0]}` |", avatars_md)
                req_md, = con.execute(
                    "select content from main.mart_vault_files where path = ?",
                    [f"wiki/requests/{request_specs[0][0]}.md"],
                ).fetchone()
                self.assertNotIn(request_specs[0][6], req_md)
                self.assertIn("確認済み", req_md)
                self.assertIn(request_specs[0][7], req_md)

    def test_upload_confirmation_survives_workspace_relocation_and_control_manifest_rewrite(self):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            old_unity = root / "old" / "unity"
            new_unity = root / "relocated" / "unity"
            db_dir = root / "db"
            sources = db_dir / "sources"
            public = db_dir / "public"
            sources.mkdir(parents=True)
            _write_owned_source_placeholders(sources)
            public.mkdir(parents=True)

            sid = "11111111-1111-4111-8111-111111111111"
            req_hash = "A" * 64
            out_guid = "1" * 32
            blueprint = "avtr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
            attempt = "22222222-2222-4222-8222-222222222222"
            prefab_rel = f"Assets/KaihenFactory/Prefabs/{sid}.prefab"
            setting_rel = f"Assets/Uploader/KaihenFactory/{sid}.asset"
            prefab_bytes = b"%YAML 1.1\nGameObject:\n  m_Name: Relocated\n"
            prefab_sha = kaihen.hashlib.sha256(prefab_bytes).hexdigest()

            files = {
                prefab_rel: prefab_bytes,
                f"{prefab_rel}.meta": f"fileFormatVersion: 2\nguid: {out_guid}\nPrefabImporter:\n".encode(),
                setting_rel: b"%YAML 1.1\nMonoBehaviour:\n  m_Name: upload\n",
                f"{setting_rel}.meta": b"fileFormatVersion: 2\nguid: " + (b"2" * 32) + b"\nTextScriptImporter:\n",
                "Assets/Shared/Outfit.mat": b"%YAML 1.1\nMaterial:\n  m_Name: Outfit\n",
                "Packages/manifest.json": b'{"dependencies": {}}\n',
                "Packages/packages-lock.json": b'{"dependencies": {}}\n',
                "Packages/vpm-manifest.json": b'{"dependencies": {}, "locked": {}}\n',
                "ProjectSettings/ProjectVersion.txt": b"m_EditorVersion: 2022.3.22f1\n",
            }
            for relative, payload in files.items():
                path = old_unity / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(payload)
            previews = old_unity / ".kaihenfactory" / "previews" / sid
            previews.mkdir(parents=True)
            preview_paths = []
            for angle in ("front", "diagonal", "back", "feet"):
                relative = f".kaihenfactory/previews/{sid}/{angle}.png"
                preview_paths.append(relative)
                (old_unity / relative).write_bytes(b"\x89PNG\r\n\x1a\n" + angle.encode())

            dependencies = [
                {
                    "path": relative,
                    "sha256": kaihen.hashlib.sha256(payload).hexdigest(),
                }
                for relative, payload in sorted(files.items())
            ]
            event = {
                "event_id": "upload-relocated",
                "event_type": "upload",
                "attempt_id": attempt,
                "selection_id": sid,
                "stage": "upload",
                "symptom": None,
                "occurred_at": "2026-12-01T00:00:00Z",
                "request_hash": req_hash.lower(),
                "output_prefab_guid": out_guid,
                "prefab_sha256": prefab_sha,
                "upload_setting_id": setting_rel,
                "platform": "windows",
                "upload_result": "success",
                "blueprint_id": blueprint,
                "source": "cau_0_3_12",
                "occurred_at_epoch_ms": 1764547200000,
                "error_code": None,
                "missing_guids": [],
                "script_guids": [],
                "target_guid": None,
                "issue_id": None,
                "occurrence_event_id": None,
                "cause": None,
                "resolution": None,
                "evidence": None,
                "resolution_result": None,
                "resume_condition": None,
                "condition_hash": None,
                "referenced_by": [],
                "missing_prerequisites": [],
                "dependencies": dependencies,
            }
            event_path = old_unity / ".kaihenfactory" / "events" / "upload-relocated.json"
            event_path.parent.mkdir(parents=True)
            event_path.write_text(json.dumps(event), encoding="utf-8")
            result = {
                "selection_id": sid,
                "request_hash": req_hash.lower(),
                "state": "cau_registered",
                "attempt_id": attempt,
                "output_prefab_path": prefab_rel,
                "output_prefab_guid": out_guid,
                "upload_setting_id": setting_rel,
                "fit_mode": "native",
                "source_character": None,
                "target_character": None,
                "profile_id": None,
                "mochifitter_stage1_config": None,
                "mochifitter_stage2_config": None,
                "converted_outfit_prefab_paths": [],
                "converted_outfit_prefab_guids": [],
                "requested_visibility": "private",
                "visibility_note": "private",
                "scale_compensation": None,
                "retarget_max_pos_delta": None,
                "retarget_max_rot_delta": None,
                "sdk_autofix_applied": False,
                "preview_status": "rendered",
                "preview_reason": None,
                "preview_paths": preview_paths,
                "visual_qa_status": "passed",
                "visual_qa_summary": "ok",
                "visual_qa_checks": [],
                "mod_base_applied_removals": [],
                "mod_base_remaining_active": [],
                "combination_rule_hits": [],
                "auto_combination_adjustments": [],
                "validation_warnings": [],
                "validation_errors": [],
            }
            result_path = old_unity / ".kaihenfactory" / "results" / f"{sid}.json"
            result_path.parent.mkdir(parents=True)
            result_path.write_text(json.dumps(result), encoding="utf-8")

            request = {
                "selection_id": sid,
                "origin": "manual",
                "decision": "accepted",
                "request_hash": req_hash.lower(),
                "saved_at_ns": 1,
                "avatar_name": "Relocated",
                "compatibility_confirmed": True,
                "compatibility_source": "manual",
                "platforms": ["windows"],
                "supersedes_selection_id": None,
                "update_from_selection_id": None,
                "upload_mode": "new",
                "visibility": "private",
                "public_confirmed": False,
                "fit_mode": "native",
                "source_character": None,
                "target_character": None,
                "profile_id": None,
                "strip_base_clothing": False,
                "mod_base_remove_objects": [],
                "mod_base_keep_objects": [],
                "remove_objects": [],
                "floor_adjust_offset": None,
                "overrides": [],
                "avatar_product_key": "local:av",
                "avatar_prefab_guid": out_guid,
                "avatar_package": {"source": "av.unitypackage", "sha256": "a" * 64},
                "items": [],
                "proposal_key": None,
                "proposal_score": None,
                "proposal_budget_jpy": None,
                "extra_cost_jpy": None,
                "conversion_required": False,
                "actionable_now": True,
                "external_product_id": None,
                "external_booth_url": None,
                "external_thumbnail_url": None,
                "caveats": [],
                "proposal_reason": None,
                "condition_hash": None,
            }
            product = {
                "product_key": "local:av",
                "booth_folder": "av",
                "product_id": "100001",
                "name": "Relocated Avatar",
                "product_type": "3Dキャラクター",
                "purchased": True,
                "saved": True,
                "image_uri": None,
                "source": "synthetic",
                "packages": [],
            }

            def publish(unity):
                results = list(kaihen.current_results(unity, unity / ".kaihenfactory" / "results"))
                events = list(kaihen.current_events(unity, unity / ".kaihenfactory" / "events"))
                payloads = {
                    "products": [product],
                    "requests": [request],
                    "results": results,
                    "events": events,
                    "assets": [],
                    "combination_rules": [],
                    "free_candidates": [],
                    "local_mochifitter_configs": [],
                    "mod_base_overrides": [],
                    "mochifitter_profiles": [],
                    "prefab_inspections": [],
                    "public_knowledge": [],
                }
                for name, rows in payloads.items():
                    (sources / f"{name}.ndjson").write_text(
                        "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + ("\n" if rows else ""),
                        encoding="utf-8",
                    )
                self._run_dbt(db_dir, public)

            shutil.copytree(old_unity, new_unity)
            for relative, payload in {
                "Packages/manifest.json": b'{"dependencies": {"reordered": true}}\n',
                "Packages/packages-lock.json": b'{"dependencies": {"locked": true}}\n',
                "Packages/vpm-manifest.json": b'{"dependencies": {"vpm": true}, "locked": {}}\n',
            }.items():
                (new_unity / relative).write_bytes(payload)

            restored_results = list(kaihen.current_results(new_unity, new_unity / ".kaihenfactory" / "results"))
            self.assertEqual(restored_results[0]["current_prefab_sha256"], prefab_sha)
            restored_events = list(kaihen.current_events(new_unity, new_unity / ".kaihenfactory" / "events"))
            hashes = restored_events[0]["dependency_hashes"]
            self.assertIsNotNone(hashes)
            self.assertEqual(len(hashes), len(dependencies) - 3)
            self.assertTrue(all(pair["expected"] == pair["actual"] for pair in hashes))

            publish(new_unity)
            import duckdb
            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                upload = con.execute(
                    "select state, blueprint_id, confirmation_status from main.mart_uploads where selection_id = ?",
                    [sid],
                ).fetchone()
                target = con.execute(
                    "select blueprint_id, platforms, pending_updates from main.mart_update_targets where selection_id = ?",
                    [sid],
                ).fetchone()
            self.assertEqual(upload, ("upload_confirmed_cau", blueprint, "confirmed"))
            self.assertEqual(target, (blueprint, ["windows"], 0))

            # Any real dependency content change still invalidates confirmation and update target.
            (new_unity / "Assets/Shared/Outfit.mat").write_bytes(b"%YAML 1.1\nMaterial:\n  m_Name: Changed\n")
            publish(new_unity)
            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as con:
                upload = con.execute(
                    "select state, blueprint_id from main.mart_uploads where selection_id = ?",
                    [sid],
                ).fetchone()
                target = con.execute(
                    "select count(*) from main.mart_update_targets where selection_id = ?",
                    [sid],
                ).fetchone()
            self.assertEqual(upload[0], "upload_review_required")
            self.assertIsNone(upload[1])
            self.assertEqual(target[0], 0)


class MixedMochiFitterRoutingTests(unittest.TestCase):
    def _base_request(self, items, **extra):
        req = {
            "selection_id": "11111111-1111-4111-8111-111111111111",
            "origin": "manual",
            "avatar_product_key": "local:b100",
            "avatar_prefab_guid": "a" * 32,
            "avatar_package": {"source": "b100/av.unitypackage", "sha256": "1" * 64},
            "items": items,
            "avatar_name": "Mixed Avatar",
            "platforms": ["windows"],
            "visibility": "private",
            "upload_mode": "new",
            "compatibility_confirmed": True,
            "compatibility_source": "mochifitter",
            "decision": "accepted",
        }
        req.update(extra)
        return req

    def test_job_for_mixed_request_isolates_per_item_routes_and_preserves_legacy_requests(self):
        mixed_req = self._base_request(
            [
                {
                    "product_key": "local:b201",
                    "prefab_guid": "b" * 32,
                    "package": {"source": "b201/a.unitypackage", "sha256": "2" * 64},
                    "remove_objects": [],
                    "fit_mode": "mochifitter",
                    "source_character": "shinano",
                    "target_character": "inaba",
                    "profile_id": "520->195",
                },
                {
                    "product_key": "local:b202",
                    "prefab_guid": "c" * 32,
                    "package": {"source": "b202/b.unitypackage", "sha256": "3" * 64},
                    "remove_objects": [],
                    "fit_mode": "mochifitter",
                    "source_character": "manuka",
                    "target_character": "inaba",
                    "profile_id": "",
                },
                {
                    "product_key": "local:b203",
                    "prefab_guid": "d" * 32,
                    "package": {"source": "b203/c.unitypackage", "sha256": "4" * 64},
                    "remove_objects": [],
                    "fit_mode": "native",
                },
            ],
            fit_mode="mochifitter",
            source_character="shinano",
            target_character="inaba",
            profile_id="520->195",
        )
        attempt = {"attempt_id": "22222222-2222-4222-8222-222222222222", "selection_id": mixed_req["selection_id"], "request_hash": "e" * 64}
        job = kaihen.job_for(mixed_req, attempt, None)
        self.assertEqual(job["source_character"], "")
        self.assertEqual(job["target_character"], "")
        self.assertEqual(job["profile_id"], "")
        self.assertEqual(job["item_fits"][0]["profile_id"], "520->195")
        self.assertEqual(job["item_fits"][1]["profile_id"], "")
        self.assertEqual(job["item_fits"][1]["source_character"], "manuka")
        self.assertEqual(job["item_fits"][2], {"item_index": 2, "fit_mode": "native", "source_character": "", "target_character": "", "profile_id": ""})

        # Legacy request without per-item fit_mode still falls back to top-level route fields.
        legacy_req = self._base_request(
            [{
                "product_key": "local:b201",
                "prefab_guid": "b" * 32,
                "package": {"source": "b201/a.unitypackage", "sha256": "2" * 64},
                "remove_objects": [],
            }],
            fit_mode="mochifitter",
            source_character="shinano",
            target_character="milltina",
            profile_id="520->911",
        )
        legacy_job = kaihen.job_for(legacy_req, attempt, None)
        self.assertEqual(legacy_job["profile_id"], "520->911")
        self.assertEqual(legacy_job["item_fits"][0]["profile_id"], "520->911")
        self.assertEqual(legacy_job["item_fits"][0]["source_character"], "shinano")

        for invalid_pair in ("->", "520->195->911"):
            with self.subTest(profile_id=invalid_pair):
                mixed_req["items"][1]["profile_id"] = invalid_pair
                with self.assertRaises(kaihen.ImportDependencyError) as ctx:
                    kaihen.job_for(mixed_req, attempt, None)
                self.assertEqual(ctx.exception.error_code, "mochifitter_route_unconfirmed")
                self.assertIn("衣装 #2", str(ctx.exception))
                self.assertIn("Profile ID", ctx.exception.resume_condition)
        for valid_pair in ("", "195", "520->", "->195", "520->195"):
            with self.subTest(profile_id=valid_pair):
                mixed_req["items"][1]["profile_id"] = valid_pair
                self.assertEqual(kaihen.job_for(mixed_req, attempt, None)["item_fits"][1]["profile_id"], valid_pair)

    def test_verify_mochifitter_item_routes_requires_unique_linked_configs(self):
        import duckdb

        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp) / "unity"
            ed = unity / "Assets/OutfitRetargetingSystem/Editor"
            ed.mkdir(parents=True, exist_ok=True)
            for name in ("pose.json", "field.npz"):
                (ed / name).write_text("ok", encoding="utf-8")
            for cfg_name in (
                "config_milltina2template.json",
                "config_template2inaba.json",
                "config_manuka2template.json",
            ):
                (ed / cfg_name).write_text(
                    json.dumps({"poseDataPath": "pose.json", "fieldDataPath": "field.npz"}),
                    encoding="utf-8",
                )

            con = duckdb.connect(":memory:")
            con.execute("""
                create table stg_mochifitter__profiles (
                    avatar_product_id varchar, profile_id varchar, profile_version varchar,
                    download_product_id varchar, download_url varchar, free boolean,
                    official boolean, forward boolean, reverse boolean, source varchar
                )
            """)
            con.execute("""
                create table mart_mochifitter_free_targets (
                    profile_id varchar, avatar_name_key varchar
                )
            """)
            con.execute("""
                create table mart_products (
                    product_key varchar, product_id varchar, saved boolean,
                    packages struct(source varchar, sha256 varchar, inspection_error varchar, assets struct(path varchar)[])[]
                )
            """)
            con.execute("""
                insert into stg_mochifitter__profiles values
                ('6538026', '911', '1.0', '7903191', 'https://booth.pm/ja/items/7903191', true, false, false, true, 's'),
                ('4213786', '195', '1.0', '4213786', 'https://booth.pm/ja/items/4213786', true, true, true, true, 's'),
                ('6283622', '262', '1.0', null, 'https://docs.google.com/spreadsheets/d/x', true, true, true, true, 's')
            """)
            con.execute("""
                insert into mart_mochifitter_free_targets values
                ('911', 'milltina'), ('195', 'inaba'), ('262', 'manuka')
            """)
            con.execute("""
                insert into mart_products values
                ('local:b7903191', '7903191', true, [
                    {'source': 'b7903191/mf.unitypackage', 'sha256': '111', 'inspection_error': null,
                     'assets': [{'path': 'Assets/OutfitRetargetingSystem/Editor/config_milltina2template.json'}]}
                ]),
                ('local:b4213786', '4213786', true, [
                    {'source': 'b4213786/inaba.unitypackage', 'sha256': '222', 'inspection_error': null,
                     'assets': [{'path': 'Assets/OutfitRetargetingSystem/Editor/config_template2inaba.json'}]}
                ])
            """)

            # The automatic resolver explains how to continue without referring to a nonexistent button.
            with self.assertRaises(kaihen.ImportDependencyError) as setup:
                kaihen.resolve_mochifitter_package_specs(unity, con, "not_installed_from", "not_installed_to")
            self.assertEqual(setup.exception.error_code, "missing_mochifitter_profile")
            self.assertIn("「再同期」", setup.exception.resume_condition)
            self.assertIn("「保存済みを再開（再試行）」", setup.exception.resume_condition)

            req_ok = self._base_request([
                {
                    "product_key": "local:b201",
                    "prefab_guid": "b" * 32,
                    "package": {"source": "b201/a.unitypackage", "sha256": "2" * 64},
                    "remove_objects": [],
                    "fit_mode": "mochifitter",
                    "source_character": "milltina",
                    "target_character": "inaba",
                    "profile_id": "911->195",
                },
                {
                    "product_key": "local:b202",
                    "prefab_guid": "c" * 32,
                    "package": {"source": "b202/b.unitypackage", "sha256": "3" * 64},
                    "remove_objects": [],
                    "fit_mode": "mochifitter",
                    "source_character": "manuka",
                    "target_character": "inaba",
                    "profile_id": "",
                },
                {
                    "product_key": "local:b203",
                    "prefab_guid": "d" * 32,
                    "package": {"source": "b203/c.unitypackage", "sha256": "4" * 64},
                    "remove_objects": [],
                    "fit_mode": "native",
                },
            ])
            attempt = {"attempt_id": "22222222-2222-4222-8222-222222222222", "selection_id": req_ok["selection_id"], "request_hash": "e" * 64}
            job = kaihen.job_for(req_ok, attempt, None)
            kaihen.verify_mochifitter_item_routes(unity, con, job, req_ok)
            self.assertEqual(job["item_fits"][0]["expected_stage1_config"], "Assets/OutfitRetargetingSystem/Editor/config_milltina2template.json")
            self.assertEqual(job["item_fits"][0]["expected_stage2_config"], "Assets/OutfitRetargetingSystem/Editor/config_template2inaba.json")
            self.assertEqual(job["item_fits"][1]["expected_stage1_config"], "Assets/OutfitRetargetingSystem/Editor/config_manuka2template.json")
            self.assertEqual(job["item_fits"][1]["expected_stage2_config"], "Assets/OutfitRetargetingSystem/Editor/config_template2inaba.json")

            # A nested copy is still visible to MochiFitter when the bridge matches by filename.
            sub = ed / "profiles"
            sub.mkdir()
            for name in ("config_manuka2template.json", "config_milltina2template.json"):
                dup = sub / name
                dup.write_bytes((ed / name).read_bytes())
                try:
                    with self.subTest(duplicate=name):
                        with self.assertRaises(kaihen.ImportDependencyError) as duplicate:
                            kaihen.verify_mochifitter_item_routes(unity, con, kaihen.job_for(req_ok, attempt, None), req_ok)
                        self.assertEqual(duplicate.exception.error_code, "mochifitter_route_ambiguous")
                        self.assertIn(name, str(duplicate.exception))
                        self.assertIn("変換オプションを再スキャン", duplicate.exception.resume_condition)
                finally:
                    dup.unlink()
            kaihen.verify_mochifitter_item_routes(unity, con, kaihen.job_for(req_ok, attempt, None), req_ok)

            for side, character, human_direction in (
                ("source_character", "not_installed_from", "衣装元からTemplateへの逆方向"),
                ("target_character", "not_installed_to", "Templateから変換先への順方向"),
            ):
                with self.subTest(missing_side=side):
                    missing_entry = dict(job["item_fits"][1], item_index=0, **{side: character})
                    with self.assertRaises(kaihen.ImportDependencyError) as missing:
                        kaihen.verify_mochifitter_item_routes(unity, con, {"item_fits": [missing_entry]}, req_ok)
                    self.assertEqual(missing.exception.error_code, "missing_mochifitter_profile")
                    self.assertIn(human_direction, str(missing.exception))

            # Unlinked external profile ID (#262 has no download_product_id) must fail closed without guessing by name.
            req_unlinked = self._base_request([{
                "product_key": "local:b202",
                "prefab_guid": "c" * 32,
                "package": {"source": "b202/b.unitypackage", "sha256": "3" * 64},
                "remove_objects": [],
                "fit_mode": "mochifitter",
                "source_character": "manuka",
                "target_character": "inaba",
                "profile_id": "262->195",
            }])
            job_unlinked = kaihen.job_for(req_unlinked, attempt, None)
            with self.assertRaises(kaihen.ImportDependencyError) as ctx_unlinked:
                kaihen.verify_mochifitter_item_routes(unity, con, job_unlinked, req_unlinked)
            self.assertEqual(ctx_unlinked.exception.error_code, "mochifitter_route_unconfirmed")
            self.assertIn("262", str(ctx_unlinked.exception))

            # Wrong direction (#911 is reverse-only, used as stage2 target) must fail cleanly.
            req_wrong_dir = self._base_request([{
                "product_key": "local:b201",
                "prefab_guid": "b" * 32,
                "package": {"source": "b201/a.unitypackage", "sha256": "2" * 64},
                "remove_objects": [],
                "fit_mode": "mochifitter",
                "source_character": "milltina",
                "target_character": "milltina",
                "profile_id": "911->911",
            }])
            job_wrong_dir = kaihen.job_for(req_wrong_dir, attempt, None)
            with self.assertRaises(kaihen.ImportDependencyError) as ctx_dir:
                kaihen.verify_mochifitter_item_routes(unity, con, job_wrong_dir, req_wrong_dir)
            self.assertEqual(ctx_dir.exception.error_code, "mochifitter_route_unconfirmed")

            # Ambiguous local configs without disambiguating Profile ID must fail instead of picking index 0.
            (ed / "config_manuka_alt2template.json").write_text(
                json.dumps({"poseDataPath": "pose.json", "fieldDataPath": "field.npz"}),
                encoding="utf-8",
            )
            req_amb = self._base_request([{
                "product_key": "local:b202",
                "prefab_guid": "c" * 32,
                "package": {"source": "b202/b.unitypackage", "sha256": "3" * 64},
                "remove_objects": [],
                "fit_mode": "mochifitter",
                "source_character": "manuka",
                "target_character": "inaba",
                "profile_id": "",
            }])
            job_amb = kaihen.job_for(req_amb, attempt, None)
            with self.assertRaises(kaihen.ImportDependencyError) as ctx_amb:
                kaihen.verify_mochifitter_item_routes(unity, con, job_amb, req_amb)
            self.assertEqual(ctx_amb.exception.error_code, "mochifitter_route_ambiguous")

            # A broken character index must not silently drop the selected Profile ID's character check.
            con.execute("drop table mart_mochifitter_free_targets")
            (ed / "config_manuka_alt2template.json").unlink()
            with self.assertRaises(duckdb.CatalogException):
                kaihen.verify_mochifitter_item_routes(unity, con, kaihen.job_for(req_ok, attempt, None), req_ok)

            # An automatic route with neither ID only needs unambiguous local configs.
            job_auto = kaihen.job_for(req_amb, attempt, None)
            kaihen.verify_mochifitter_item_routes(unity, con, job_auto, req_amb)
            self.assertTrue(job_auto["item_fits"][0]["expected_stage1_config"].endswith("/config_manuka2template.json"))


class CombinationRulesAndZeroTokenResolverTests(unittest.TestCase):
    def _base_row(self, items, **extra):
        row = {
            "selection_id": str(uuid.uuid4()),
            "avatar_name": "ComboTest",
            "avatar_product_key": "local:b1",
            "avatar_prefab_guid": "1" * 32,
            "items": items,
            "compatibility_confirmed": True,
            "compatibility_source": "manual",
            "platforms": ["windows"],
            "upload_mode": "new",
            "visibility": "private",
        }
        row.update(extra)
        return row

    def test_load_combination_rule_rows_supports_object_and_rules_list_and_validates(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp)
            kf = unity / ".kaihenfactory"
            kf.mkdir(parents=True)

            # Object-by-rule_id format
            (kf / "combination_rules.json").write_text(json.dumps({
                "pair_a": {
                    "avatar_product_key": "local:b1",
                    "avatar_prefab_guid": "A" * 32,
                    "item_product_key": "local:b2",
                    "item_prefab_guid": "",
                    "strip_base_clothing": False,
                    "mod_base_keep_objects": ["Hair"],
                    "overrides": [{"kind": "toggle", "target_path": "Cloth_Hat", "enabled": False}],
                    "floor_adjust_offset": 0.015,
                    "source": "user_saved",
                }
            }), encoding="utf-8")
            rows = kaihen.load_combination_rule_rows(unity)
            self.assertEqual(len(rows), 1)
            self.assertEqual(rows[0]["rule_id"], "pair_a")
            self.assertEqual(rows[0]["avatar_prefab_guid"], "a" * 32)
            self.assertEqual(rows[0]["mod_base_keep_objects"], ["Hair"])
            self.assertEqual(rows[0]["floor_adjust_offset"], 0.015)

            # { "rules": [...] } format
            (kf / "combination_rules.json").write_text(json.dumps({
                "rules": [{
                    "avatar_product_key": "local:b1",
                    "item_product_key": "local:b2",
                    "overrides": [{"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 30}],
                }]
            }), encoding="utf-8")
            rows_list = kaihen.load_combination_rule_rows(unity)
            self.assertEqual(len(rows_list), 1)
            self.assertEqual(rows_list[0]["rule_id"], "local:b1__local:b2")

            # Invalid traversal path fails closed
            (kf / "combination_rules.json").write_text(json.dumps({
                "bad": {
                    "avatar_product_key": "local:b1",
                    "item_product_key": "local:b2",
                    "remove_objects": ["../escape"],
                }
            }), encoding="utf-8")
            with self.assertRaises(ValueError):
                kaihen.load_combination_rule_rows(unity)

    def test_resolve_combination_adjustments_specificity_and_explicit_precedence(self):
        av_guid = "1" * 32
        it_guid = "2" * 32
        row = self._base_row(
            [{"product_key": "local:b2", "prefab_guid": it_guid, "remove_objects": ["ExplicitItemRem"]}],
            overrides=[{"kind": "blendshape", "target_path": "", "name": "ExplicitShape", "value": 90.0}],
            floor_adjust_offset=0.05,
        )
        rules = [
            {
                "rule_id": "r_prod_prod",
                "avatar_product_key": "local:b1", "avatar_prefab_guid": "",
                "item_product_key": "local:b2", "item_prefab_guid": "",
                "strip_base_clothing": False,
                "overrides": [
                    {"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 10.0},
                    {"kind": "blendshape", "target_path": "", "name": "ExplicitShape", "value": 15.0},
                ],
                "floor_adjust_offset": 0.01,
                "source": "user_saved",
            },
            {
                "rule_id": "r_av_guid_it_pk",
                "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                "item_product_key": "local:b2", "item_prefab_guid": "",
                "overrides": [
                    {"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 20.0},
                ],
                "source": "user_saved",
            },
            {
                "rule_id": "r_av_pk_it_guid",
                "avatar_product_key": "local:b1", "avatar_prefab_guid": "",
                "item_product_key": "local:b2", "item_prefab_guid": it_guid,
                "overrides": [
                    {"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 30.0},
                ],
                "source": "user_saved",
            },
            {
                "rule_id": "r_exact_hist",
                "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                "item_product_key": "local:b2", "item_prefab_guid": it_guid,
                "strip_base_clothing": True,
                "overrides": [
                    {"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 35.0},
                ],
                "source": "history_promoted",
            },
            {
                "rule_id": "r_exact_user",
                "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid,
                "item_product_key": "local:b2", "item_prefab_guid": it_guid,
                "strip_base_clothing": True,
                "item_remove_objects": ["RuleItemRem"],
                "overrides": [
                    {"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 45.0},
                ],
                "floor_adjust_offset": 0.03,
                "source": "user_saved",
            },
        ]
        attempt = {"attempt_id": str(uuid.uuid4()), "selection_id": row["selection_id"], "request_hash": "a" * 64}
        job = kaihen.job_for(row, attempt, combination_context={"combination_rules": rules})
        by_shape = {ov["name"]: ov["value"] for ov in job["overrides"] if ov["kind"] == "blendshape"}
        # Exact user_saved (spec=4) wins over all lower-specificity and history_promoted rules.
        self.assertEqual(by_shape["Shrink_Shoulder"], 45.0)
        # Explicit row override and floor_adjust_offset ALWAYS win over saved rules.
        self.assertEqual(by_shape["ExplicitShape"], 90.0)
        self.assertEqual(job["floor_adjust_offset"], 0.05)
        self.assertTrue(job["strip_base_clothing"])
        self.assertEqual(
            [r["target"] for r in job["item_removals"]],
            ["RuleItemRem", "ExplicitItemRem"],
        )
        self.assertTrue(any("r_exact_user" in hit for hit in job["combination_rule_hits"]))

    def test_zero_token_structural_rules_hair_headwear_footwear_and_prop_guard(self):
        avatar_meta = {
            "product_key": "local:b1",
            "prefab_guid": "1" * 32,
            "renderer_nodes": [
                {"path": "Body", "name": "Body", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Hair", "name": "Hair", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Hair_Bang", "name": "Hair_Bang", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Kemomimi_Ears", "name": "Kemomimi_Ears", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Horn_L", "name": "Horn_L", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Tail", "name": "Tail", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Hair_Ribbon", "name": "Hair_Ribbon", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Tail_Ribbon", "name": "Tail_Ribbon", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Cloth_Hat", "name": "Cloth_Hat", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Cloth_Dress", "name": "Cloth_Dress", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Cloth_Shoes", "name": "Cloth_Shoes", "renderer_type": "SkinnedMeshRenderer", "active": True},
                {"path": "Socks", "name": "Socks", "renderer_type": "SkinnedMeshRenderer", "active": True},
            ],
        }
        mod_base_plan = {
            "strip_base_clothing": True,
            "remove_objects": ["Cloth_Dress", "Cloth_Shoes", "Socks"],
            "keep_objects": [],
        }

        # 1. Hair swap: disables base Hair & Hair_Bang, preserves Kemomimi_Ears/Horn_L/Tail & mod_base_keep_objects, preserves base clothing.
        hair_row = self._base_row(
            [{"product_key": "local:hair1", "prefab_guid": "a" * 32}],
            mod_base_keep_objects=["Hair_Bang"],
        )
        hair_res = kaihen.resolve_combination_adjustments(
            hair_row,
            mod_base_plan=mod_base_plan,
            avatar_meta=avatar_meta,
            items_meta=[{"product_key": "local:hair1", "prefab_guid": "a" * 32, "selection_role": "hair", "product_type": "3D髪型", "inspected": True, "has_skinned_mesh": True}],
        )
        self.assertFalse(hair_res["strip_base_clothing"])
        toggled_off = {ov["target_path"] for ov in hair_res["overrides"] if ov["kind"] == "toggle" and ov["enabled"] is False}
        self.assertIn("Hair", toggled_off)
        self.assertNotIn("Hair_Bang", toggled_off)  # kept in mod_base_keep_objects
        self.assertNotIn("Kemomimi_Ears", toggled_off)
        self.assertNotIn("Horn_L", toggled_off)
        self.assertNotIn("Tail", toggled_off)

        # 2. Headwear conflict: beret/hat disables Horn_L, Hair_Ribbon, Cloth_Hat (not Tail_Ribbon), preserves kept nodes.
        hat_row = self._base_row(
            [{"product_key": "local:hat1", "prefab_guid": "b" * 32}],
            mod_base_keep_objects=["Horn_L"],
        )
        hat_res = kaihen.resolve_combination_adjustments(
            hat_row,
            mod_base_plan=mod_base_plan,
            avatar_meta=avatar_meta,
            items_meta=[{"product_key": "local:hat1", "prefab_guid": "b" * 32, "name": "Autumn Beret Hat", "selection_role": "accessory", "inspected": True, "has_skinned_mesh": False}],
        )
        self.assertFalse(hat_res["strip_base_clothing"])
        hat_off = {ov["target_path"] for ov in hat_res["overrides"] if ov["kind"] == "toggle" and ov["enabled"] is False}
        self.assertIn("Hair_Ribbon", hat_off)
        self.assertIn("Cloth_Hat", hat_off)
        self.assertNotIn("Horn_L", hat_off)  # kept in mod_base_keep_objects
        self.assertNotIn("Tail_Ribbon", hat_off)

        # 3. Footwear swap: 3D靴 toggles off Cloth_Shoes & Socks without stripping full dress.
        shoe_row = self._base_row([{"product_key": "local:shoe1", "prefab_guid": "c" * 32}])
        shoe_res = kaihen.resolve_combination_adjustments(
            shoe_row,
            mod_base_plan=mod_base_plan,
            avatar_meta=avatar_meta,
            items_meta=[{"product_key": "local:shoe1", "prefab_guid": "c" * 32, "name": "Leather Boots", "product_type": "3D靴", "selection_role": "clothing", "inspected": True, "has_skinned_mesh": True}],
        )
        self.assertFalse(shoe_res["strip_base_clothing"])
        shoe_off = {ov["target_path"] for ov in shoe_res["overrides"] if ov["kind"] == "toggle" and ov["enabled"] is False}
        self.assertIn("Cloth_Shoes", shoe_off)
        self.assertIn("Socks", shoe_off)
        self.assertNotIn("Cloth_Dress", shoe_off)

        # 4. Prop / Non-Skinned Attachment Guard: Hitodama_Blue / Higasa preserves base clothing unless explicitly requested.
        prop_row = self._base_row([{"product_key": "local:prop1", "prefab_guid": "d" * 32}])
        prop_res = kaihen.resolve_combination_adjustments(
            prop_row,
            mod_base_plan=mod_base_plan,
            avatar_meta=avatar_meta,
            items_meta=[{"product_key": "local:prop1", "prefab_guid": "d" * 32, "name": "Hitodama_Blue", "selection_role": "clothing", "inspected": True, "has_skinned_mesh": False, "triggers_base_clothing_strip": False}],
        )
        self.assertFalse(prop_res["strip_base_clothing"])
        self.assertEqual(prop_res["mod_base_remove_objects"], [])
        self.assertTrue(any("prop_guard" in a for a in prop_res["auto_combination_adjustments"]))

        explicit_strip_row = self._base_row(
            [{"product_key": "local:prop1", "prefab_guid": "d" * 32}],
            strip_base_clothing=True,
        )
        explicit_strip_res = kaihen.resolve_combination_adjustments(
            explicit_strip_row,
            mod_base_plan=mod_base_plan,
            avatar_meta=avatar_meta,
            items_meta=[{"product_key": "local:prop1", "prefab_guid": "d" * 32, "name": "Hitodama_Blue", "selection_role": "clothing", "inspected": True, "has_skinned_mesh": False, "triggers_base_clothing_strip": False}],
        )
        self.assertTrue(explicit_strip_res["strip_base_clothing"])


if __name__ == "__main__":
    unittest.main()
