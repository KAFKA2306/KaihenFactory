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

            _, _, ev1 = kaihen.approve_visual_review(unity, data, sel_id)
            _, _, ev2 = kaihen.approve_visual_review(unity, data, sel_id)
            self.assertEqual(ev1, ev2)
            ev_files = list(ev_dir.glob("*.json"))
            self.assertEqual(len(ev_files), 1)
            self.assertEqual(json.loads(ev_files[0].read_text())["event_type"], "visual_review_approved")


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
            ]) + "\n", encoding="utf-8")

            (sources / "prefab_inspections.ndjson").write_text(json.dumps({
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
            }) + "\n", encoding="utf-8")

            sel_legacy = str(uuid.uuid4())
            sel_review = str(uuid.uuid4())
            sel_pass = str(uuid.uuid4())
            (sources / "requests.ndjson").write_text("\n".join([
                json.dumps({"selection_id": sel_legacy, "decision": "accepted", "avatar_name": "Legacy", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid, "platforms": ["windows"], "compatibility_confirmed": True, "compatibility_source": "manual", "items": []}),
                json.dumps({"selection_id": sel_review, "decision": "accepted", "avatar_name": "ReviewReq", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid, "platforms": ["windows"], "compatibility_confirmed": True, "compatibility_source": "manual", "items": []}),
                json.dumps({"selection_id": sel_pass, "decision": "accepted", "avatar_name": "Passed", "avatar_product_key": "local:b1", "avatar_prefab_guid": av_guid, "platforms": ["windows"], "compatibility_confirmed": True, "compatibility_source": "manual", "items": []}),
            ]) + "\n", encoding="utf-8")
            (sources / "results.ndjson").write_text("\n".join([
                json.dumps({"selection_id": sel_legacy, "request_hash": "", "state": "cau_registered", "output_prefab_guid": "4" * 32, "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_legacy}.asset", "current_prefab_sha256": "dead", "current_cau_present": True, "preview_status": "skipped", "preview_paths": []}),
                json.dumps({"selection_id": sel_review, "request_hash": "", "state": "cau_registered", "output_prefab_guid": "5" * 32, "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_review}.asset", "current_prefab_sha256": "beef", "current_cau_present": True, "preview_status": "rendered", "preview_paths": ["a.png", "b.png", "c.png", "d.png"], "visual_qa_status": "review_required", "visual_qa_summary": "suspect", "visual_qa_checks": [], "mod_base_applied_removals": ["Cloth_Dress"], "mod_base_remaining_active": []}),
                json.dumps({"selection_id": sel_pass, "request_hash": "", "state": "cau_registered", "output_prefab_guid": "6" * 32, "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sel_pass}.asset", "current_prefab_sha256": "cafe", "current_cau_present": True, "preview_status": "rendered", "preview_paths": ["a.png", "b.png", "c.png", "d.png"], "visual_qa_status": "passed", "visual_qa_summary": "ok", "visual_qa_checks": [], "mod_base_applied_removals": ["Cloth_Dress"], "mod_base_remaining_active": []}),
            ]) + "\n", encoding="utf-8")
            (sources / "events.ndjson").write_text("", encoding="utf-8")
            (sources / "assets.ndjson").write_text("", encoding="utf-8")
            (sources / "mod_base_overrides.ndjson").write_text("", encoding="utf-8")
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

                mf_pairs = {r[0] for r in con.execute(
                    "select source_profile_id from main.mart_combinations where compatibility_tier = 'convertible' and avatar_product_key = 'local:b2'"
                ).fetchall()}
                self.assertEqual(mf_pairs, {"195", "196"})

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


if __name__ == "__main__":
    unittest.main()
