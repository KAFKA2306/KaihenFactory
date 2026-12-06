import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
import uuid
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src" / "kaihenfactory"))

import kaihen


def _make_unity_project(root, *, editor_exe=None):
    unity = root / "unity"
    data = unity / "Library/KaihenFactory"
    (unity / "Assets").mkdir(parents=True, exist_ok=True)
    (unity / "Packages").mkdir(parents=True, exist_ok=True)
    (unity / "ProjectSettings").mkdir(parents=True, exist_ok=True)
    (unity / ".kaihenfactory/requests").mkdir(parents=True, exist_ok=True)
    (unity / ".kaihenfactory/results").mkdir(parents=True, exist_ok=True)
    (unity / ".kaihenfactory/events").mkdir(parents=True, exist_ok=True)
    data.mkdir(parents=True, exist_ok=True)
    (unity / "ProjectSettings/ProjectVersion.txt").write_text(
        "m_EditorVersion: 2022.3.22f1\n", encoding="utf-8"
    )
    (unity / "Packages/manifest.json").write_text('{"dependencies":{}}', encoding="utf-8")
    (unity / "Packages/packages-lock.json").write_text('{"dependencies":{}}', encoding="utf-8")
    (unity / "Packages/vpm-manifest.json").write_text('{"locked":{}}', encoding="utf-8")
    (unity / ".kaihenfactory/project.json").write_text('{"template":"test"}', encoding="utf-8")
    if editor_exe is not None:
        editor_exe.parent.mkdir(parents=True, exist_ok=True)
        editor_exe.write_bytes(b"fake-unity")
    return unity, data


def _accepted_request(selection_id):
    return {
        "schema_version": 1,
        "selection_id": selection_id,
        "origin": "manual",
        "decision": "accepted",
        "supersedes_selection_id": None,
        "update_from_selection_id": None,
        "upload_mode": "new",
        "visibility": "private",
        "platforms": ["windows"],
        "avatar_name": "TestAvatar",
        "avatar_product_key": "local:b1",
        "avatar_prefab_guid": "a" * 32,
        "avatar_package": None,
        "items": [],
        "compatibility_confirmed": False,
        "compatibility_source": "avatar_only",
        "remove_objects": [],
        "overrides": [],
    }


class PrerequisiteRetryAndCheckpointTests(unittest.TestCase):
    def test_lookup_issues_skips_unchanged_condition_and_retries_on_change(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            booth.mkdir()
            unity, data = _make_unity_project(root)
            (unity / "Temp").mkdir(parents=True, exist_ok=True)
            lockfile = unity / "Temp/UnityLockfile"
            lockfile.write_text("locked", encoding="utf-8")

            sid = str(uuid.uuid4())
            req = _accepted_request(sid)
            req_path = unity / ".kaihenfactory/requests" / f"{sid}.json"
            kaihen.save(req_path, req)
            rhash = kaihen.request_hash(req)

            def lookup_issues_from_events(sel_id, req_hash):
                rows = []
                for p in sorted((unity / ".kaihenfactory/events").glob("*.json")):
                    e = json.loads(p.read_text(encoding="utf-8"))
                    if (
                        e.get("event_type") in ("error", "crash")
                        and e.get("selection_id") == sel_id
                        and e.get("request_hash") == req_hash
                    ):
                        rows.append((
                            "issue-" + e["event_id"][:8],
                            e["event_id"],
                            e.get("stage"),
                            e.get("error_code"),
                            e.get("missing_guids") or [],
                            e.get("target_guid"),
                            e.get("condition_hash"),
                            e.get("resume_condition"),
                        ))
                return rows

            # Run 1: fails on UnityLockfile and records structured prerequisite + condition_hash
            ok1 = kaihen.run(booth, unity, data, lambda g: [], lookup_issues_from_events, lambda r: None)
            self.assertFalse(ok1)
            events_after_1 = list((unity / ".kaihenfactory/events").glob("*.json"))
            self.assertEqual(len(events_after_1), 1)
            err1 = json.loads(events_after_1[0].read_text(encoding="utf-8"))
            self.assertEqual(err1["error_code"], "unity_editor_open")
            self.assertTrue(err1["condition_hash"])
            self.assertTrue(err1["resume_condition"])

            # Run 2: nothing changed (UnityLockfile still present) -> skipped, NO duplicate event
            ok2 = kaihen.run(booth, unity, data, lambda g: [], lookup_issues_from_events, lambda r: None)
            self.assertFalse(ok2)
            events_after_2 = list((unity / ".kaihenfactory/events").glob("*.json"))
            self.assertEqual(len(events_after_2), 1)

            # Condition changes: Unity closes (UnityLockfile removed), and fake editor runs Batchmode cleanly
            lockfile.unlink()
            fake_editor = root / "Unity.exe"
            fake_editor.write_bytes(b"fake")
            out_rel, cau_rel = kaihen.output_paths(sid)

            def fake_run(cmd, **kwargs):
                out_p = unity / out_rel
                cau_p = unity / cau_rel
                out_p.parent.mkdir(parents=True, exist_ok=True)
                cau_p.parent.mkdir(parents=True, exist_ok=True)
                out_p.write_text("%YAML 1.1\n", encoding="utf-8")
                out_p.with_suffix(".prefab.meta").write_text(
                    "fileFormatVersion: 2\nguid: " + ("b" * 32) + "\n", encoding="utf-8"
                )
                cau_p.write_text("%YAML 1.1\n", encoding="utf-8")
                cau_p.with_suffix(".asset.meta").write_text(
                    "fileFormatVersion: 2\nguid: " + ("c" * 32) + "\n", encoding="utf-8"
                )
                attempt_id = json.loads((data / "upload-request.json").read_text(encoding="utf-8"))["attempt_id"]
                kaihen.save(data / "batch-result.json", {
                    "attempt_id": attempt_id,
                    "selection_id": sid,
                    "request_hash": rhash,
                    "state": "cau_registered",
                    "output_prefab_path": out_rel,
                    "output_prefab_guid": "b" * 32,
                    "upload_setting_id": cau_rel,
                    "output_sha256": kaihen.hash_file(out_p).hex(),
                    "output_meta_sha256": kaihen.hash_file(out_p.with_suffix(".prefab.meta")).hex(),
                    "setting_sha256": kaihen.hash_file(cau_p).hex(),
                    "setting_meta_sha256": kaihen.hash_file(cau_p.with_suffix(".asset.meta")).hex(),
                })
                return mock.Mock(returncode=0)

            with mock.patch.object(kaihen, "editor", return_value=fake_editor), \
                 mock.patch.object(kaihen, "deploy", return_value=None), \
                 mock.patch.object(kaihen.subprocess, "run", side_effect=fake_run):
                ok3 = kaihen.run(booth, unity, data, lambda g: [], lookup_issues_from_events, lambda r: None)

            self.assertTrue(ok3)
            self.assertTrue((unity / ".kaihenfactory/results" / f"{sid}.json").is_file())
            all_events = [json.loads(p.read_text(encoding="utf-8")) for p in (unity / ".kaihenfactory/events").glob("*.json")]
            resolutions = [e for e in all_events if e.get("event_type") == "resolution"]
            self.assertEqual(len(resolutions), 1)
            self.assertEqual(resolutions[0]["occurrence_event_id"], err1["event_id"])
            self.assertFalse((unity / ".kaihenfactory/checkpoints").exists() and any((unity / ".kaihenfactory/checkpoints").iterdir()))

    def test_checkpoint_restores_incomplete_import_and_preserves_preexisting(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            booth.mkdir()
            unity, data = _make_unity_project(root)
            existing = unity / "Assets/Existing.txt"
            existing.write_text("original", encoding="utf-8")

            sid = str(uuid.uuid4())
            attempt_id = str(uuid.uuid4())
            attempt = {"attempt_id": attempt_id, "selection_id": sid, "request_hash": "0" * 64}
            cp_dir = kaihen.checkpoint_dir(unity, attempt_id)

            new_file = unity / "Assets/NewImport/Part.mat"
            partial_bytes = b"partial-write"
            kaihen.create_checkpoint(unity, cp_dir, attempt, "import", [
                {"relative_path": "Assets/Existing.txt", "is_dir": False, "expected_after_sha256": hashlib.sha256(b"modified").hexdigest()},
                {"relative_path": "Assets/NewImport", "is_dir": True, "expected_after_sha256": None},
                {"relative_path": "Assets/NewImport/Part.mat", "is_dir": False, "expected_after_sha256": hashlib.sha256(partial_bytes).hexdigest()},
            ])
            new_file.parent.mkdir(parents=True, exist_ok=True)
            new_file.write_bytes(partial_bytes)
            existing.write_text("modified", encoding="utf-8")
            kaihen.save(data / "active-attempt.json", attempt)

            kaihen.run(booth, unity, data, lambda g: [], lambda s, h: [], lambda r: None)

            self.assertFalse(new_file.exists())
            self.assertFalse((unity / "Assets/NewImport").exists())
            self.assertEqual(existing.read_text(encoding="utf-8"), "original")
            self.assertFalse(cp_dir.exists())
            crashes = [
                json.loads(p.read_text(encoding="utf-8"))
                for p in (unity / ".kaihenfactory/events").glob("*.json")
            ]
            self.assertEqual(len(crashes), 1)
            self.assertEqual(crashes[0]["error_code"], "interrupted_attempt")

    def test_checkpoint_preserves_complete_import_and_rolls_back_incomplete_unity_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            booth.mkdir()
            unity, data = _make_unity_project(root)

            sid = str(uuid.uuid4())
            attempt_id = str(uuid.uuid4())
            attempt = {"attempt_id": attempt_id, "selection_id": sid, "request_hash": "0" * 64}
            cp_dir = kaihen.checkpoint_dir(unity, attempt_id)

            imported_dir = unity / "Assets/ImportedOutfit"
            imported_dir.mkdir(parents=True, exist_ok=True)
            imported_file = imported_dir / "Dress.prefab"
            imported_bytes = b"%YAML 1.1\nGameObject:\n"
            kaihen.create_checkpoint(unity, cp_dir, attempt, "import", [
                {"relative_path": "Assets/ImportedOutfit/Dress.prefab", "is_dir": False, "expected_after_sha256": hashlib.sha256(imported_bytes).hexdigest()},
            ])
            imported_file.write_bytes(imported_bytes)
            kaihen.mark_checkpoint_import_complete(cp_dir)

            out_rel, cau_rel = kaihen.output_paths(sid)
            mat_rel = f"Assets/KaihenFactory/Materials/{sid}"
            kaihen.create_checkpoint(unity, cp_dir, attempt, "unity_output", [
                {"relative_path": mat_rel, "is_dir": True},
                {"relative_path": out_rel, "is_dir": False},
                {"relative_path": cau_rel, "is_dir": False},
            ])
            (unity / mat_rel).mkdir(parents=True, exist_ok=True)
            (unity / mat_rel / "Copy.mat").write_text("%YAML 1.1\n", encoding="utf-8")
            (unity / out_rel).parent.mkdir(parents=True, exist_ok=True)
            (unity / out_rel).write_text("half-written", encoding="utf-8")
            kaihen.save(data / "active-attempt.json", attempt)

            kaihen.run(booth, unity, data, lambda g: [], lambda s, h: [], lambda r: None)

            self.assertTrue(imported_file.is_file())
            self.assertFalse((unity / out_rel).exists())
            self.assertFalse((unity / mat_rel).exists())
            self.assertFalse(cp_dir.exists())

    def test_checkpoint_stops_fail_closed_on_user_edit_since_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            booth.mkdir()
            unity, data = _make_unity_project(root)

            sid = str(uuid.uuid4())
            attempt_id = str(uuid.uuid4())
            attempt = {"attempt_id": attempt_id, "selection_id": sid, "request_hash": "0" * 64}
            cp_dir = kaihen.checkpoint_dir(unity, attempt_id)
            out_rel, _ = kaihen.output_paths(sid)
            (unity / out_rel).parent.mkdir(parents=True, exist_ok=True)
            kaihen.create_checkpoint(unity, cp_dir, attempt, "unity_output", [
                {"relative_path": out_rel, "is_dir": False},
            ])
            (unity / out_rel).write_text("partial-before-failure", encoding="utf-8")
            kaihen.record_checkpoint_failure_snapshot(unity, cp_dir)
            # Simulate user manually editing the partial file after failure
            (unity / out_rel).write_text("user-edited-content", encoding="utf-8")
            kaihen.save(data / "active-attempt.json", attempt)

            ok = kaihen.run(booth, unity, data, lambda g: [], lambda s, h: [], lambda r: None)
            self.assertFalse(ok)
            self.assertEqual((unity / out_rel).read_text(encoding="utf-8"), "user-edited-content")
            self.assertTrue(cp_dir.exists())
            crashes = [
                json.loads(p.read_text(encoding="utf-8"))
                for p in (unity / ".kaihenfactory/events").glob("*.json")
            ]
            self.assertEqual(len(crashes), 1)
            self.assertEqual(crashes[0]["error_code"], "checkpoint_user_modified")


    def test_completed_batch_resolves_all_superseded_open_issues(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            booth.mkdir()
            unity, data = _make_unity_project(root)
            sid = str(uuid.uuid4())
            req = _accepted_request(sid)
            kaihen.save(unity / ".kaihenfactory/requests" / f"{sid}.json", req)
            rhash = kaihen.request_hash(req)
            out_rel, cau_rel = kaihen.output_paths(sid)
            out_p, cau_p = unity / out_rel, unity / cau_rel
            out_p.parent.mkdir(parents=True, exist_ok=True)
            cau_p.parent.mkdir(parents=True, exist_ok=True)
            out_p.write_text("%YAML 1.1\n", encoding="utf-8")
            out_p.with_suffix(".prefab.meta").write_text(
                "fileFormatVersion: 2\nguid: " + ("b" * 32) + "\n", encoding="utf-8"
            )
            cau_p.write_text("%YAML 1.1\n", encoding="utf-8")
            cau_p.with_suffix(".asset.meta").write_text(
                "fileFormatVersion: 2\nguid: " + ("c" * 32) + "\n", encoding="utf-8"
            )
            attempt_id = str(uuid.uuid4())
            kaihen.save(unity / ".kaihenfactory/results" / f"{sid}.json", {
                "attempt_id": attempt_id,
                "selection_id": sid,
                "request_hash": rhash,
                "state": "cau_registered",
                "output_prefab_path": out_rel,
                "output_prefab_guid": "b" * 32,
                "upload_setting_id": cau_rel,
            })
            open_rows = [
                ("issue-1", "evt-1", "入力確認", "unity_editor_open", [], None, None, None),
                ("issue-2", "evt-2", "BOOTH資産の取り込み", "existing_asset_content_conflict", [], "d" * 32, "stale-hash", "整理"),
            ]
            ok = kaihen.run(
                booth,
                unity,
                data,
                lambda g: [],
                lambda s, h: open_rows if (s, h) == (sid, rhash) else [],
                lambda r: None,
            )
            self.assertTrue(ok)
            resolutions = [
                json.loads(p.read_text(encoding="utf-8"))
                for p in (unity / ".kaihenfactory/events").glob("*.json")
            ]
            self.assertEqual({r["issue_id"] for r in resolutions}, {"issue-1", "issue-2"})
            self.assertEqual({r["occurrence_event_id"] for r in resolutions}, {"evt-1", "evt-2"})


class DbtMartsAndVaultTests(unittest.TestCase):
    def test_mart_assets_mart_issues_stability_and_vault_output(self):
        import logging
        from dbt.cli.main import dbtRunner
        import duckdb

        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            db_dir = root / "test-db"
            sources = db_dir / "sources"
            sources.mkdir(parents=True)

            asset_guid = "1" * 32
            missing_dep_guid = "2" * 32
            booth_resolvable_guid = "3" * 32
            mismatch_guid = "4" * 32
            pkg_guid = "5" * 32

            products = [
                {
                    "product_key": "local:b101",
                    "booth_folder": "b101",
                    "product_id": "101",
                    "name": "Test Outfit",
                    "product_type": "3D衣装",
                    "purchased": True,
                    "saved": True,
                    "image_uri": None,
                    "source": "BLM",
                    "packages": [{
                        "package_path": "outfit.unitypackage",
                        "source": "b101/outfit.unitypackage",
                        "sha256": "a" * 64,
                        "prefabs": [{"guid": asset_guid, "path": "Assets/Outfit/Dress.prefab", "preview_png": False, "role_hint": "unknown"}],
                        "assets": [
                            {"guid": asset_guid, "path": "Assets/Outfit/Dress.prefab"},
                            {"guid": booth_resolvable_guid, "path": "Assets/Outfit/Extra.mat"},
                            {"guid": mismatch_guid, "path": "Assets/OldLocation/Shared.png"},
                        ],
                        "inspection_error": None,
                    }],
                },
            ]
            assets = [
                {
                    "guid": asset_guid,
                    "asset_path": "Assets/Outfit/Dress.prefab",
                    "asset_type": "Prefab",
                    "importer": "PrefabImporter",
                    "source_scope": "assets",
                    "package_name": None,
                    "package_version": None,
                    "asset_sha256": "b" * 64,
                    "dependency_guids": [missing_dep_guid, booth_resolvable_guid, pkg_guid],
                    "script_guids": [],
                },
                {
                    "guid": mismatch_guid,
                    "asset_path": "Assets/NewLocation/Shared.png",
                    "asset_type": "Texture",
                    "importer": "TextureImporter",
                    "source_scope": "assets",
                    "package_name": None,
                    "package_version": None,
                    "asset_sha256": "c" * 64,
                    "dependency_guids": [],
                    "script_guids": [],
                },
                {
                    "guid": pkg_guid,
                    "asset_path": "Library/PackageCache/com.unity.burst@1.8.12/Runtime/Burst.cs",
                    "asset_type": "Script",
                    "importer": "MonoImporter",
                    "source_scope": "package_cache",
                    "package_name": "com.unity.burst",
                    "package_version": "1.8.12",
                    "asset_sha256": "d" * 64,
                    "dependency_guids": [],
                    "script_guids": [],
                },
            ]
            sid = "11111111-1111-4111-8111-111111111111"
            sid_resolved = "22222222-2222-4222-8222-222222222222"
            requests = [
                {
                    "selection_id": sid,
                    "decision": "accepted",
                    "request_hash": "e" * 64,
                    "saved_at_ns": 1700000000000000000,
                    "avatar_name": "DemoAvatar",
                    "compatibility_confirmed": True,
                    "compatibility_source": "manual",
                    "platforms": ["windows"],
                    "supersedes_selection_id": None,
                    "update_from_selection_id": None,
                    "upload_mode": "new",
                    "remove_objects": [],
                    "floor_adjust_offset": None,
                    "overrides": [],
                    "avatar_product_key": "local:b101",
                    "avatar_prefab_guid": asset_guid,
                    "avatar_package": None,
                    "items": [],
                }
            ]
            # Legacy formatting + new formatting for missing_dependency_guids must share problem_key
            # Legacy resolved event must remain resolved under legacy_problem_key matching
            legacy_symptom = "BOOTH資産の取り込み: ValueError: Missing dependency GUID: " + missing_dep_guid
            with duckdb.connect(":memory:") as tmp_db:
                legacy_issue_id = tmp_db.execute(
                    """
                    select sha256(to_json(struct_pack(
                        kind := 'error',
                        scope := ?,
                        stage := 'BOOTH資産の取り込み',
                        target := cast(null as varchar),
                        platform := cast(null as varchar),
                        signature := ?
                    )))
                    """,
                    [sid_resolved, legacy_symptom],
                ).fetchone()[0]
            events = [
                {
                    "event_id": "evt-old-1",
                    "event_type": "error",
                    "attempt_id": "att-1",
                    "selection_id": sid,
                    "stage": "BOOTH資産の取り込み",
                    "symptom": "BOOTH資産の取り込み: ValueError: Missing dependency GUID: " + missing_dep_guid,
                    "occurred_at": "2026-12-06T01:00:00+00:00",
                    "request_hash": "e" * 64,
                },
                {
                    "event_id": "evt-new-2",
                    "event_type": "error",
                    "attempt_id": "att-2",
                    "selection_id": sid,
                    "stage": "BOOTH資産の取り込み",
                    "symptom": "BOOTH資産の取り込み: MissingDependencies: Missing script dependency GUIDs (1): " + missing_dep_guid,
                    "error_code": "missing_dependency_guids",
                    "missing_guids": [missing_dep_guid, booth_resolvable_guid],
                    "referenced_by": [
                        {"guid": missing_dep_guid, "referrers": ["Assets/Outfit/Dress.prefab", "Assets/Outfit/Other.prefab"]},
                        {"guid": booth_resolvable_guid, "referrers": ["Assets/Outfit/Mat.mat"]},
                    ],
                    "missing_prerequisites": [{
                        "kind": "missing_dependency",
                        "target": missing_dep_guid,
                        "summary": "不足依存",
                        "referrers": ["Assets/Outfit/Dress.prefab", "Assets/Outfit/Other.prefab"],
                    }],
                    "resume_condition": "不足依存を追加してください",
                    "condition_hash": "f" * 64,
                    "occurred_at": "2026-12-06T02:00:00+00:00",
                    "request_hash": "e" * 64,
                },
                {
                    "event_id": "evt-legacy-res-src",
                    "event_type": "error",
                    "attempt_id": "att-legacy",
                    "selection_id": sid_resolved,
                    "stage": "BOOTH資産の取り込み",
                    "symptom": legacy_symptom,
                    "occurred_at": "2026-12-06T01:00:00+00:00",
                    "request_hash": "9" * 64,
                },
                {
                    "event_id": "evt-legacy-res-fix",
                    "event_type": "resolution",
                    "selection_id": sid_resolved,
                    "request_hash": "9" * 64,
                    "issue_id": legacy_issue_id,
                    "occurrence_event_id": "evt-legacy-res-src",
                    "resolution": "Resolved on retry",
                    "resolution_result": "success",
                    "source": "completed_batch",
                    "evidence": "results/demo.json",
                    "occurred_at": "2026-12-06T02:00:00+00:00",
                },
            ]

            kaihen.ndjson(sources / "products.ndjson", products)
            kaihen.ndjson(sources / "assets.ndjson", assets)
            kaihen.ndjson(sources / "requests.ndjson", requests)
            kaihen.ndjson(sources / "results.ndjson", [])
            kaihen.ndjson(sources / "events.ndjson", events)
            kaihen.ndjson(sources / "mochifitter_profiles.ndjson", [])
            kaihen.ndjson(sources / "free_candidates.ndjson", [])

            env_backup = os.environ.copy()
            try:
                os.environ["KAIHEN_DATA_ROOT"] = db_dir.as_posix()
                os.environ["KAIHEN_VRCATALOGUE_ROOT"] = db_dir.as_posix()
                os.environ["KAIHEN_VRCATALOGUE_READY"] = "0"
                os.environ["KAIHEN_COMPATIBILITY_READY"] = "0"
                os.environ["DBT_SEND_ANONYMOUS_USAGE_STATS"] = "false"
                os.environ["DBT_USE_COLORS"] = "false"
                os.environ["DBT_TARGET_PATH"] = str(db_dir / "target")
                os.environ["DBT_LOG_PATH"] = str(db_dir / "logs")

                res = dbtRunner().invoke([
                    "run",
                    "--project-dir", str(ROOT / "dbt"),
                    "--profiles-dir", str(ROOT / "dbt"),
                    "--no-send-anonymous-usage-stats",
                ])
                self.assertTrue(res.success, res.exception)

                with duckdb.connect(str(db_dir / "kaihen.duckdb")) as db:
                    asset_rows = {
                        r[0]: r
                        for r in db.execute("""
                            select asset_guid, origin_kind, booth_product_key,
                                   missing_dependency_guids, resolvable_from_booth_guids,
                                   len(guid_path_mismatch_packages)
                            from main.mart_assets
                        """).fetchall()
                    }
                    self.assertEqual(asset_rows[asset_guid][1], "booth_imported")
                    self.assertEqual(asset_rows[asset_guid][2], "local:b101")
                    self.assertEqual(sorted(asset_rows[asset_guid][3]), sorted([booth_resolvable_guid, missing_dep_guid]))
                    self.assertEqual(asset_rows[asset_guid][4], [booth_resolvable_guid])
                    self.assertEqual(asset_rows[mismatch_guid][1], "booth_guid_path_mismatch")
                    self.assertEqual(asset_rows[mismatch_guid][5], 1)
                    self.assertEqual(asset_rows[pkg_guid][1], "unity_package_cache")

                    issue_rows = {
                        r[2]: r
                        for r in db.execute("""
                            select issue_id, occurrences, selection_id, resume_condition, condition_hash, referenced_by, state
                            from main.mart_issues
                        """).fetchall()
                    }
                    # evt-old-1 and evt-new-2 collapsed into a single stable problem_key!
                    self.assertEqual(len(issue_rows), 2)
                    self.assertEqual(issue_rows[sid][1], 2)
                    self.assertEqual(issue_rows[sid][3], "不足依存を追加してください")
                    self.assertEqual(issue_rows[sid][4], "f" * 64)
                    self.assertEqual(issue_rows[sid][6], "open")
                    self.assertEqual(issue_rows[sid_resolved][6], "resolved")

                    docs = dict(db.execute("select path, content from main.mart_vault_files").fetchall())
                    self.assertIn("Assets/Outfit/Dress.prefab", docs["wiki/issues.md"])
                    self.assertIn("Assets/Outfit/Other.prefab", docs["wiki/issues.md"])
                    self.assertIn("Assets/Outfit/Mat.mat", docs["wiki/issues.md"])
                    self.assertIn("不足依存を追加してください", docs["wiki/issues.md"])
                    self.assertIn("mart_assets", docs["wiki/assets.md"])
                    self.assertIn("booth_imported", docs["wiki/assets.md"])
                    self.assertIn("com.unity.burst", docs["wiki/assets.md"])
                    self.assertIn('okf_version: "0.3"', docs["index.md"])
            finally:
                for logger_name in ("", "dbt"):
                    logger = logging.getLogger(logger_name)
                    for h in list(logger.handlers):
                        if hasattr(h, "baseFilename"):
                            h.close()
                            logger.removeHandler(h)
                os.environ.clear()
                os.environ.update(env_backup)


if __name__ == "__main__":
    unittest.main()
