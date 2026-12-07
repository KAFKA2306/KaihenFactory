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
                json.dumps({"file_name": "config_inaba2template.json", "config_kind": "to_template", "source_char_key": "inaba", "target_char_key": "template", "is_temp": False}) + "\n",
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
                    "select profile_id, (installed_locally, missing_local) from main.mart_mochifitter_free_targets"
                ).fetchall())
                self.assertEqual(targets["195"], (True, False))
                self.assertEqual(targets["368"], (False, True))


if __name__ == "__main__":
    unittest.main()
