import contextlib
import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
import uuid
from pathlib import Path
from unittest import mock


ROOT = Path(__file__).resolve().parents[1]
SRC_PKG = ROOT / "src" / "kaihenfactory"
CLI = SRC_PKG / "kaihen.py"
if str(SRC_PKG) not in sys.path:
    sys.path.insert(0, str(SRC_PKG))

import kaihen  # noqa: E402


class CliHelpTests(unittest.TestCase):
    def test_create_avatar_help_prints_usage_without_running_the_job(self):
        result = subprocess.run(
            [sys.executable, str(CLI), "create-avatar", "--help"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=20,
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("create-avatar [--review]", result.stdout)
        self.assertIn("open-review", result.stdout)
        self.assertIn("reconcile-uploads", result.stdout)
        self.assertIn("save-combination-rule <id>", result.stdout)
        self.assertIn("archive-stopped-requests", result.stdout)
        self.assertIn("--selection-id", result.stdout)
        self.assertIn("--unity-only", result.stdout)
        self.assertNotIn("Unknown command", result.stderr)


class WriterLockAndSelectionScopeTests(unittest.TestCase):
    def test_writer_lock_preserves_one_byte_compat_and_reports_live_owner(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock_path = Path(tmp) / "writer.lock"
            lock_path.write_bytes(b"\x00")
            ready_file = Path(tmp) / "ready.txt"
            release_file = Path(tmp) / "release.txt"
            holder_code = (
                "import os, sys, time\n"
                "from pathlib import Path\n"
                f"sys.path.insert(0, {str(SRC_PKG)!r})\n"
                "import kaihen\n"
                f"lock_path = Path({str(lock_path)!r})\n"
                f"ready = Path({str(ready_file)!r})\n"
                f"release = Path({str(release_file)!r})\n"
                "with kaihen.writer_lock(lock_path, command='refresh-catalog'):\n"
                "    ready.write_text(str(os.getpid()), encoding='utf-8')\n"
                "    deadline = time.monotonic() + 15.0\n"
                "    while not release.exists() and time.monotonic() < deadline:\n"
                "        time.sleep(0.05)\n"
            )
            proc = subprocess.Popen(
                [sys.executable, "-c", holder_code],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            try:
                import time
                deadline = time.monotonic() + 10.0
                while not ready_file.exists() and time.monotonic() < deadline:
                    if proc.poll() is not None:
                        self.fail(f"lock holder exited early ({proc.returncode}): {proc.stderr.read()}")
                    time.sleep(0.05)
                self.assertTrue(ready_file.exists(), "lock holder did not acquire lock in time")
                holder_pid = int(ready_file.read_text(encoding="utf-8").strip())
                with self.assertRaises(kaihen.WriterBusy) as ctx, kaihen.writer_lock(
                    lock_path, command="create-avatar"
                ):
                    pass
                busy = ctx.exception
                self.assertEqual(busy.owner.get("pid"), holder_pid)
                self.assertEqual(busy.owner.get("command"), "refresh-catalog")
                self.assertTrue(busy.owner.get("started_at_utc"))
                self.assertTrue(busy.alive)
                self.assertEqual(str(busy), "別の処理が実行中です。完了してから再試行してください。")
                self.assertNotIn("pid=", str(busy))
                self.assertNotIn("command=", str(busy))
                self.assertNotIn("refresh-catalog", str(busy))
                self.assertNotIn(str(holder_pid), str(busy))
            finally:
                release_file.write_text("go", encoding="utf-8")
                proc.wait(timeout=10)
            self.assertEqual(proc.returncode, 0)
            self.assertEqual(lock_path.stat().st_size, 1)
            with kaihen.writer_lock(lock_path, command="check-setup"):
                self.assertGreater(lock_path.stat().st_size, 1)
            self.assertEqual(lock_path.stat().st_size, 1)

    def test_create_avatar_lock_loss_records_event_and_winner_completes(self):
        import time
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            db_dir = root / "db"
            target = root / "vault"
            data = unity / "Library/KaihenFactory"
            req_dir = unity / ".kaihenfactory/requests"
            ev_dir = unity / ".kaihenfactory/events"
            for d in (booth, unity, db_dir, target, data, req_dir, ev_dir):
                d.mkdir(parents=True, exist_ok=True)
            (db_dir / "kaihen.duckdb").write_bytes(b"stub")
            sid = str(uuid.uuid4())
            req = {
                "selection_id": sid,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": "a" * 32,
                "avatar_package": None,
                "items": [],
                "avatar_name": "Lock Race Avatar",
                "platforms": ["windows"],
                "upload_mode": "new",
                "visibility": "private",
                "public_confirmed": False,
                "fit_mode": "native",
                "compatibility_confirmed": False,
                "compatibility_source": "avatar_only",
            }
            (req_dir / f"{sid}.json").write_text(json.dumps(req), encoding="utf-8")

            lock_path = data / "writer.lock"
            ready_file = root / "ready.txt"
            release_file = root / "release.txt"
            holder_code = (
                "import os, sys, time\n"
                "from pathlib import Path\n"
                f"sys.path.insert(0, {str(SRC_PKG)!r})\n"
                "import kaihen\n"
                f"lock_path = Path({str(lock_path)!r})\n"
                f"ready = Path({str(ready_file)!r})\n"
                f"release = Path({str(release_file)!r})\n"
                "with kaihen.writer_lock(lock_path, command='refresh-catalog'):\n"
                "    ready.write_text(str(os.getpid()), encoding='utf-8')\n"
                "    deadline = time.monotonic() + 20.0\n"
                "    while not release.exists() and time.monotonic() < deadline:\n"
                "        time.sleep(0.05)\n"
            )
            holder = subprocess.Popen(
                [sys.executable, "-c", holder_code],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            try:
                deadline = time.monotonic() + 10.0
                while not ready_file.exists() and time.monotonic() < deadline:
                    time.sleep(0.05)
                self.assertTrue(ready_file.exists(), "lock holder did not acquire lock")
                holder_pid = ready_file.read_text(encoding="utf-8").strip()

                err = StringIO()
                out = StringIO()
                with mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, target)), \
                     mock.patch.object(sys, "stderr", err), \
                     mock.patch.object(sys, "stdout", out):
                    rc_blocked = kaihen.main(["create-avatar", "--selection-id", sid, "--unity-only"])
                self.assertEqual(rc_blocked, 75)
                self.assertIn("blocked:", err.getvalue())
                self.assertIn("別の処理が実行中", err.getvalue())
                self.assertNotIn("pid=", err.getvalue())
                self.assertNotIn("command=", err.getvalue())
                self.assertNotIn(holder_pid, err.getvalue())

                events = [json.loads(p.read_text(encoding="utf-8")) for p in ev_dir.glob("*.json")]
                self.assertEqual(len(events), 1)
                event = events[0]
                self.assertEqual(event["event_type"], "error")
                self.assertEqual(event["error_code"], "writer_lock_busy")
                self.assertEqual(event["selection_id"], sid)
                self.assertEqual(event["request_hash"], kaihen.request_hash(req))
                self.assertNotIn("condition_hash", event)
                self.assertEqual(event["stage"], "入力確認")
                self.assertIn("別の処理が実行中", event["symptom"])
                self.assertIn("保存済みを実行", event["resume_condition"])
                self.assertEqual(len(list(req_dir.glob("*.json"))), 1)
                self.assertFalse((unity / ".kaihenfactory/results" / f"{sid}.json").exists())
            finally:
                release_file.write_text("go", encoding="utf-8")
                holder.wait(timeout=10)
            self.assertEqual(holder.returncode, 0)

            class FakeDuckConn:
                def close(self):
                    pass

            fake_duckdb = mock.MagicMock()
            fake_duckdb.connect.return_value = FakeDuckConn()
            winner_calls = []

            def fake_run(*_args, **kwargs):
                winner_calls.append(kwargs.get("selection_ids"))
                kwargs["mutated_out"]["mutated"] = True
                return True

            out_ok = StringIO()
            with mock.patch.dict(sys.modules, {"duckdb": fake_duckdb}), \
                 mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, target)), \
                 mock.patch.object(kaihen, "refresh_locked") as mock_refresh, \
                 mock.patch.object(kaihen, "run", side_effect=fake_run), \
                 mock.patch.object(sys, "stdout", out_ok):
                rc_winner = kaihen.main(["create-avatar", "--selection-id", sid, "--unity-only"])
            self.assertEqual(rc_winner, 0)
            self.assertIn("KAIHEN_SYNC_COMPLETE", out_ok.getvalue())
            self.assertEqual(winner_calls, [[sid]])
            mock_refresh.assert_not_called()

    def test_parse_create_avatar_args_supports_review_and_selection_ids(self):
        id1 = str(uuid.uuid4())
        id2 = str(uuid.uuid4())
        self.assertEqual(kaihen.parse_create_avatar_args(["create-avatar"]), (False, []))
        self.assertEqual(
            kaihen.parse_create_avatar_args(["create-avatar", "--review", "--selection-id", id1, f"--selection-id={id2}"]),
            (True, [id1, id2]),
        )
        with self.assertRaises(ValueError):
            kaihen.parse_create_avatar_args(["create-avatar", "--selection-id", "not-a-uuid"])
        with self.assertRaises(ValueError):
            kaihen.parse_create_avatar_args(["create-avatar", "--selection-id"])
        self.assertEqual(
            kaihen.parse_create_avatar_request_args(
                ["create-avatar", "--selection-id", id1, "--unity-only"]
            ),
            (False, [id1], True),
        )
        with self.assertRaises(ValueError):
            kaihen.parse_create_avatar_request_args(["create-avatar", "--unity-only"])
        with self.assertRaises(ValueError):
            kaihen.parse_create_avatar_request_args([
                "create-avatar", "--selection-id", id1, "--selection-id", id2, "--unity-only"
            ])

    def test_unity_only_resume_prerequisites_fail_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            data.mkdir(parents=True)
            sid = str(uuid.uuid4())
            req_hash = "a" * 64
            unity_stop = [
                ("issue-1", "evt-1", "Unity Batchmode", "unity_batchmode_failed", (), None, None, None),
            ]
            reason = kaihen.check_unity_resume_prerequisites(unity, data, sid, req_hash, unity_stop)
            self.assertIn("再利用情報がありません", reason)
            self.assertEqual(
                kaihen.check_unity_resume_prerequisites(
                    unity, data, sid, req_hash, unity_stop, lambda: "missing legacy assets"
                ),
                "missing legacy assets",
            )
            self.assertIsNone(
                kaihen.check_unity_resume_prerequisites(
                    unity, data, sid, req_hash, unity_stop, lambda: None
                )
            )

            attempt = {
                "attempt_id": str(uuid.uuid4()),
                "selection_id": sid,
                "request_hash": req_hash,
            }
            kaihen.save_unity_resume_receipt(
                data,
                attempt,
                ["Assets/Avatar/Avatar.prefab", "Assets/Avatar/Avatar.prefab.meta"],
            )
            reason = kaihen.check_unity_resume_prerequisites(unity, data, sid, req_hash, unity_stop)
            self.assertIn("インポート済み資産が不足しています", reason)
            self.assertIn("Assets/Avatar/Avatar.prefab", reason)

            (unity / "Assets/Avatar").mkdir(parents=True)
            for rel in ("Assets/Avatar/Avatar.prefab", "Assets/Avatar/Avatar.prefab.meta"):
                (unity / rel).write_text("fixture", encoding="utf-8")
            self.assertIsNone(
                kaihen.check_unity_resume_prerequisites(unity, data, sid, req_hash, unity_stop)
            )
            stale = kaihen.check_unity_resume_prerequisites(unity, data, sid, "b" * 64, unity_stop)
            self.assertIn("一致しません", stale)
            early = kaihen.check_unity_resume_prerequisites(
                unity,
                data,
                sid,
                req_hash,
                [("issue-2", "evt-2", "BOOTH資産の取り込み", "missing_script_dependency_guids", (), None, None, None)],
            )
            self.assertIn("BOOTH資産の取り込み", early)
            none = kaihen.check_unity_resume_prerequisites(unity, data, sid, req_hash, [])
            self.assertIn("停止中の失敗が記録されていない", none)

    def test_run_selection_id_ignores_unrelated_unconfirmed_requests_and_tracks_mutation(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            data = unity / "Library" / "KaihenFactory"
            reqs = unity / ".kaihenfactory" / "requests"
            results = unity / ".kaihenfactory" / "results"
            booth.mkdir(parents=True)
            data.mkdir(parents=True)
            reqs.mkdir(parents=True)
            results.mkdir(parents=True)

            stale_id = str(uuid.uuid4())
            target_id = str(uuid.uuid4())
            stale_req = {
                "selection_id": stale_id,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": "a" * 32,
                "avatar_package": None,
                "items": [{"product_key": "local:b2", "prefab_guid": "b" * 32, "package": None}],
                "avatar_name": "Stale Unconfirmed",
                "platforms": ["windows"],
                "compatibility_confirmed": False,
                "compatibility_source": "proposal",
            }
            target_req = {
                "selection_id": target_id,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": "a" * 32,
                "avatar_package": None,
                "items": [],
                "avatar_name": "Already Built Target",
                "platforms": ["windows"],
                "compatibility_confirmed": True,
                "compatibility_source": "manual",
            }
            (reqs / f"{stale_id}.json").write_text(json.dumps(stale_req), encoding="utf-8")
            (reqs / f"{target_id}.json").write_text(json.dumps(target_req), encoding="utf-8")

            out_prefab, out_cau = kaihen.output_paths(target_id)
            for rel in (out_prefab, out_prefab + ".meta", out_cau, out_cau + ".meta"):
                p = unity / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("ok", encoding="utf-8")
            (results / f"{target_id}.json").write_text(
                json.dumps({
                    "attempt_id": str(uuid.uuid4()),
                    "selection_id": target_id,
                    "request_hash": kaihen.request_hash(target_req),
                    "state": "cau_registered",
                    "upload_setting_id": out_cau,
                }),
                encoding="utf-8",
            )

            mutated_scoped = {"mutated": False}
            ok_scoped = kaihen.run(
                booth,
                unity,
                data,
                lambda _g: [],
                lambda _s, _h: [],
                lambda _r: None,
                selection_ids=[target_id],
                mutated_out=mutated_scoped,
            )
            self.assertTrue(ok_scoped)
            self.assertFalse(mutated_scoped["mutated"])

            # Without selection_ids, the unrelated stale unconfirmed request causes failure.
            mutated_all = {"mutated": False}
            ok_all = kaihen.run(
                booth,
                unity,
                data,
                lambda _g: [],
                lambda _s, _h: [],
                lambda _r: None,
                mutated_out=mutated_all,
            )
            self.assertFalse(ok_all)
            self.assertFalse(mutated_all["mutated"])

            # Missing selection_id fails closed.
            ok_missing = kaihen.run(
                booth,
                unity,
                data,
                lambda _g: [],
                lambda _s, _h: [],
                lambda _r: None,
                selection_ids=[str(uuid.uuid4())],
            )
            self.assertFalse(ok_missing)

    def test_unity_only_run_skips_booth_import_and_completes_with_saved_receipt(self):
        import hashlib

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            reqs = unity / ".kaihenfactory/requests"
            results = unity / ".kaihenfactory/results"
            for directory in (booth, data, reqs, results, unity / ".kaihenfactory/events", unity / "Assets/Avatar"):
                directory.mkdir(parents=True, exist_ok=True)
            (unity / "Assets/Avatar/Avatar.prefab").write_text("prefab", encoding="utf-8")
            sid = str(uuid.uuid4())
            req = {
                "selection_id": sid,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": "a" * 32,
                "avatar_package": None,
                "items": [],
                "avatar_name": "Avatar A",
                "platforms": ["windows"],
                "upload_mode": "new",
                "visibility": "private",
                "public_confirmed": False,
                "fit_mode": "native",
                "compatibility_confirmed": False,
                "compatibility_source": "avatar_only",
            }
            (reqs / f"{sid}.json").write_text(json.dumps(req), encoding="utf-8")
            req_hash = kaihen.request_hash(req)
            kaihen.save_unity_resume_receipt(
                data,
                {"attempt_id": str(uuid.uuid4()), "selection_id": sid, "request_hash": req_hash},
                ["Assets/Avatar/Avatar.prefab"],
            )
            _legacy_prefab, out_cau = kaihen.output_paths(sid)
            systematic_prefab = kaihen.prefab_path_for_output_name("Avatar_A")
            output_guid = "c" * 32

            def fake_subprocess_run(cmd, **kwargs):
                active = json.loads((data / "active-attempt.json").read_text(encoding="utf-8"))
                self.assertEqual(active["output_prefab_path"], systematic_prefab)
                # Item 203: new Unity output uses the systematic name (CAU setting stays selection_id-based).
                output_prefab = active["output_prefab_path"]
                prefab = unity / output_prefab
                prefab_meta = unity / (output_prefab + ".meta")
                cau = unity / out_cau
                cau_meta = unity / (out_cau + ".meta")
                for path in (prefab, prefab_meta, cau, cau_meta):
                    path.parent.mkdir(parents=True, exist_ok=True)
                prefab.write_bytes(b"prefab-bytes")
                prefab_meta.write_text(f"fileFormatVersion: 2\nguid: {output_guid}\n", encoding="utf-8")
                cau.write_bytes(b"cau-bytes")
                cau_meta.write_text(f"fileFormatVersion: 2\nguid: {'d' * 32}\n", encoding="utf-8")
                response = {
                    "attempt_id": active["attempt_id"],
                    "selection_id": sid,
                    "request_hash": active["request_hash"],
                    "state": "cau_registered",
                    "output_name": active["output_name"],
                    "output_prefab_path": output_prefab,
                    "upload_setting_id": out_cau,
                    "output_prefab_guid": output_guid,
                    "output_sha256": hashlib.sha256(prefab.read_bytes()).hexdigest(),
                    "output_meta_sha256": hashlib.sha256(prefab_meta.read_bytes()).hexdigest(),
                    "setting_sha256": hashlib.sha256(cau.read_bytes()).hexdigest(),
                    "setting_meta_sha256": hashlib.sha256(cau_meta.read_bytes()).hexdigest(),
                }
                (data / "batch-result.json").write_text(json.dumps(response), encoding="utf-8")
                return mock.Mock(returncode=0)

            mutated = {"mutated": False}
            def lookup_issues(_selection_id, _request_hash):
                return [("issue-1", "evt-1", "Unity Batchmode", "unity_batchmode_failed", (), None, "hash", "再開")]
            with mock.patch.object(kaihen, "editor", return_value=Path("Unity.exe")), \
                 mock.patch.object(kaihen, "check_platform_support", return_value={"windows": True}), \
                 mock.patch.object(kaihen, "deploy"), \
                 mock.patch.object(kaihen, "import_prefabs") as mock_import, \
                 mock.patch.object(kaihen.subprocess, "run", side_effect=fake_subprocess_run):
                ok = kaihen.run(
                    booth,
                    unity,
                    data,
                    lambda _g: [],
                    lookup_issues,
                    lambda _r: None,
                    db_dir=root / "db",
                    selection_ids=[sid],
                    unity_only=True,
                    mutated_out=mutated,
                )
            self.assertTrue(ok)
            self.assertTrue(mutated["mutated"])
            mock_import.assert_not_called()
            self.assertTrue((results / f"{sid}.json").is_file())
            self.assertFalse(kaihen.unity_resume_receipt_path(data, sid).exists())

    def test_unity_only_run_accepts_legacy_failed_reservation_via_imported_assets(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            reqs = unity / ".kaihenfactory/requests"
            results = unity / ".kaihenfactory/results"
            for directory in (booth, data, reqs, results, unity / ".kaihenfactory/events"):
                directory.mkdir(parents=True, exist_ok=True)
            sid = str(uuid.uuid4())
            req = {
                "selection_id": sid, "decision": "accepted",
                "avatar_product_key": "local:b1", "avatar_prefab_guid": "a" * 32,
                "avatar_package": None, "items": [], "avatar_name": "Legacy A",
                "platforms": ["windows"], "upload_mode": "new", "visibility": "private",
                "public_confirmed": False, "fit_mode": "native",
                "compatibility_confirmed": False, "compatibility_source": "avatar_only",
            }
            (reqs / f"{sid}.json").write_text(json.dumps(req), encoding="utf-8")
            # No unity-resume receipt: the legacy catalog asset record must be verified instead.
            seen_row = {}
            def verify_legacy(row):
                seen_row.update(row)
                return "legacy assets missing"
            mutated = {"mutated": False}
            with mock.patch.object(kaihen, "editor") as mock_editor, \
                 mock.patch.object(kaihen.subprocess, "run") as mock_run:
                ok = kaihen.run(
                    booth, unity, data, lambda _g: [],
                    lambda _s, _h: [("issue-1", "evt-1", "Unity Batchmode", "unity_batchmode_failed", (), None, "hash", "再開")],
                    lambda _r: None,
                    db_dir=root / "db",
                    selection_ids=[sid],
                    unity_only=True,
                    verify_imported_assets=verify_legacy,
                    mutated_out=mutated,
                )
            self.assertFalse(ok)
            self.assertFalse(mutated["mutated"])
            self.assertEqual(seen_row.get("selection_id"), sid)
            mock_editor.assert_not_called()
            mock_run.assert_not_called()

    def test_run_batch_selection_ids_isolates_failure_and_continues_remaining_cases(self):
        import hashlib

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            reqs = unity / ".kaihenfactory/requests"
            results = unity / ".kaihenfactory/results"
            events_dir = unity / ".kaihenfactory/events"
            for directory in (booth, data, reqs, results, events_dir):
                directory.mkdir(parents=True, exist_ok=True)
            fail_id = "00000000-0000-4000-8000-000000000001"
            ok_id = "00000000-0000-4000-8000-000000000002"

            def make_req(sid, name):
                return {
                    "selection_id": sid,
                    "decision": "accepted",
                    "avatar_product_key": "local:b1",
                    "avatar_prefab_guid": "a" * 32,
                    "avatar_package": None,
                    "items": [],
                    "avatar_name": name,
                    "avatar_display_name": name,
                    "platforms": ["windows"],
                    "upload_mode": "new",
                    "visibility": "private",
                    "public_confirmed": False,
                    "fit_mode": "native",
                    "compatibility_confirmed": False,
                    "compatibility_source": "avatar_only",
                }

            fail_req = make_req(fail_id, "First Fail")
            ok_req = make_req(ok_id, "Second Ok")
            (reqs / f"{fail_id}.json").write_text(json.dumps(fail_req), encoding="utf-8")
            (reqs / f"{ok_id}.json").write_text(json.dumps(ok_req), encoding="utf-8")

            # Make the first selection fail deterministically at the output-collision
            # guard while the second selection can complete through mocked Unity.
            _legacy_fail, fail_cau = kaihen.output_paths(fail_id)
            fail_cau_path = unity / fail_cau
            fail_cau_path.parent.mkdir(parents=True, exist_ok=True)
            fail_cau_path.write_text("existing-output", encoding="utf-8")

            output_guid = "c" * 32
            subprocess_calls = []

            def fake_subprocess_run(cmd, **kwargs):
                subprocess_calls.append(cmd)
                active = json.loads((data / "active-attempt.json").read_text(encoding="utf-8"))
                output_prefab = active["output_prefab_path"]
                _, active_cau = kaihen.output_paths(active["selection_id"])
                prefab = unity / output_prefab
                prefab_meta = unity / (output_prefab + ".meta")
                cau = unity / active_cau
                cau_meta = unity / (active_cau + ".meta")
                for path in (prefab, prefab_meta, cau, cau_meta):
                    path.parent.mkdir(parents=True, exist_ok=True)
                prefab.write_bytes(b"prefab-bytes")
                prefab_meta.write_text(f"fileFormatVersion: 2\nguid: {output_guid}\n", encoding="utf-8")
                cau.write_bytes(b"cau-bytes")
                cau_meta.write_text(f"fileFormatVersion: 2\nguid: {'d' * 32}\n", encoding="utf-8")
                response = {
                    "attempt_id": active["attempt_id"],
                    "selection_id": active["selection_id"],
                    "request_hash": active["request_hash"],
                    "state": "cau_registered",
                    "output_name": active["output_name"],
                    "output_prefab_path": output_prefab,
                    "upload_setting_id": active_cau,
                    "output_prefab_guid": output_guid,
                    "output_sha256": hashlib.sha256(prefab.read_bytes()).hexdigest(),
                    "output_meta_sha256": hashlib.sha256(prefab_meta.read_bytes()).hexdigest(),
                    "setting_sha256": hashlib.sha256(cau.read_bytes()).hexdigest(),
                    "setting_meta_sha256": hashlib.sha256(cau_meta.read_bytes()).hexdigest(),
                }
                (data / "batch-result.json").write_text(json.dumps(response), encoding="utf-8")
                return mock.Mock(returncode=0)

            mutated = {"mutated": False}
            with mock.patch.object(kaihen, "editor", return_value=Path("Unity.exe")), \
                 mock.patch.object(kaihen, "check_platform_support", return_value={"windows": True}), \
                 mock.patch.object(kaihen, "deploy"), \
                 mock.patch.object(kaihen, "import_prefabs", return_value=[]), \
                 mock.patch.object(kaihen.subprocess, "run", side_effect=fake_subprocess_run):
                ok = kaihen.run(
                    booth,
                    unity,
                    data,
                    lambda _g: [],
                    lambda _s, _h: [],
                    lambda _r: None,
                    db_dir=root / "db",
                    selection_ids=[fail_id, ok_id],
                    mutated_out=mutated,
                )

            self.assertFalse(ok, "overall batch must report failure when one selection fails")
            self.assertEqual(len(subprocess_calls), 1, "only the succeeding selection runs Unity")
            self.assertTrue(mutated["mutated"])
            self.assertFalse((results / f"{fail_id}.json").exists())
            self.assertTrue((results / f"{ok_id}.json").is_file(), "remaining selection must complete")
            events = [json.loads(p.read_text(encoding="utf-8")) for p in events_dir.glob("*.json")]
            fail_events = [
                event for event in events
                if event.get("selection_id") == fail_id and event.get("event_type") == "error"
            ]
            self.assertEqual(len(fail_events), 1)
            self.assertIn("既存の部分生成物", fail_events[0]["symptom"])
            self.assertIn("再同期", fail_events[0]["symptom"])
            self.assertEqual(fail_events[0]["stage"], "入力確認")

    def test_archive_stopped_requests_cancels_only_unstarted_and_resolves_issues(self):
        import duckdb

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            db_dir = root / "db"
            req_dir = unity / ".kaihenfactory/requests"
            ev_dir = unity / ".kaihenfactory/events"
            res_dir = unity / ".kaihenfactory/results"
            for d in (data, db_dir, req_dir, ev_dir, res_dir):
                d.mkdir(parents=True, exist_ok=True)
            stopped_id = str(uuid.uuid4())
            generated_id = str(uuid.uuid4())
            stopped_req = {"selection_id": stopped_id, "decision": "accepted"}
            (req_dir / f"{stopped_id}.json").write_text(json.dumps(stopped_req), encoding="utf-8")
            (req_dir / f"{generated_id}.json").write_text(
                json.dumps({"selection_id": generated_id, "decision": "accepted"}), encoding="utf-8"
            )
            (res_dir / f"{generated_id}.json").write_text(
                json.dumps({"selection_id": generated_id, "state": "cau_registered"}), encoding="utf-8"
            )
            stopped_hash = kaihen.request_hash(stopped_req)
            with duckdb.connect(str(db_dir / "kaihen.duckdb")) as db:
                db.execute("create table mart_uploads(selection_id varchar, state varchar)")
                db.execute(
                    "create table mart_issues(issue_id varchar, last_event_id varchar, state varchar, "
                    "event_type varchar, selection_id varchar, request_hash varchar)"
                )
                db.execute(
                    "insert into mart_uploads values (?, 'stopped'), (?, 'stopped')",
                    [stopped_id, generated_id],
                )
                db.execute(
                    "insert into mart_issues values ('issue-1', 'evt-1', 'open', 'error', ?, ?)",
                    [stopped_id, stopped_hash],
                )
            archived = kaihen.archive_stopped_requests(unity, data, db_dir)
            self.assertEqual(archived, 1)
            events = [json.loads(p.read_text(encoding="utf-8")) for p in ev_dir.glob("*.json")]
            self.assertTrue(any(
                e.get("event_type") == "resolution"
                and e.get("issue_id") == "issue-1"
                and e.get("source") == "cancelled_unstarted_selection"
                for e in events
            ))
            requests = [json.loads(p.read_text(encoding="utf-8")) for p in req_dir.glob("*.json")]
            self.assertTrue(any(
                r.get("decision") == "cancelled" and r.get("supersedes_selection_id") == stopped_id
                for r in requests
            ))
            self.assertFalse(any(
                r.get("decision") == "cancelled" and r.get("supersedes_selection_id") == generated_id
                for r in requests
            ))


class OpenReviewGuardAndSubcommandTests(unittest.TestCase):
    def _make_workspace(self, root: Path):
        booth = root / "booth"
        unity = root / "unity"
        db_dir = root / "db"
        target = root / "vault"
        data = unity / "Library" / "KaihenFactory"
        for p in (booth, unity, db_dir, target, data):
            p.mkdir(parents=True, exist_ok=True)
        return booth, unity, db_dir, target, data

    def test_create_avatar_review_skips_open_review_on_failure_or_noop(self):
        self.assertFalse(kaihen.should_open_review_after_create(True, False, True))
        self.assertFalse(kaihen.should_open_review_after_create(True, False, False))
        self.assertFalse(kaihen.should_open_review_after_create(True, True, False))
        self.assertFalse(kaihen.should_open_review_after_create(False, True, True))
        self.assertTrue(kaihen.should_open_review_after_create(True, True, True))

        with tempfile.TemporaryDirectory() as tmp:
            booth, unity, db_dir, target, _data = self._make_workspace(Path(tmp))

            class FakeDuckConn:
                def close(self):
                    pass

            fake_duckdb = mock.MagicMock()
            fake_duckdb.connect.return_value = FakeDuckConn()

            def fake_run_fail(*_args, **kwargs):
                kwargs["mutated_out"]["mutated"] = True
                return False

            def fake_run_noop(*_args, **kwargs):
                kwargs["mutated_out"]["mutated"] = False
                return True

            def fake_run_ok(*_args, **kwargs):
                kwargs["mutated_out"]["mutated"] = True
                return True

            with mock.patch.dict(sys.modules, {"duckdb": fake_duckdb}), \
                 mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, target)), \
                 mock.patch.object(kaihen, "refresh_locked", return_value={}), \
                 mock.patch.object(kaihen, "open_review") as mock_open:
                with mock.patch.object(kaihen, "run", side_effect=fake_run_fail):
                    rc_fail = kaihen.main(["create-avatar", "--review"])
                self.assertEqual(rc_fail, 2)
                mock_open.assert_not_called()

                with mock.patch.object(kaihen, "run", side_effect=fake_run_noop):
                    rc_noop = kaihen.main(["create-avatar", "--review"])
                self.assertEqual(rc_noop, 0)
                mock_open.assert_not_called()

                with mock.patch.object(kaihen, "run", side_effect=fake_run_ok):
                    rc_ok = kaihen.main(["create-avatar", "--review"])
                self.assertEqual(rc_ok, 0)
                mock_open.assert_called_once_with(unity, unity / "Library" / "KaihenFactory", selection_ids=[])

    def test_create_avatar_unity_only_skips_catalog_refresh_and_forwards_flag(self):
        with tempfile.TemporaryDirectory() as tmp:
            booth, unity, db_dir, target, _data = self._make_workspace(Path(tmp))
            (db_dir / "kaihen.duckdb").write_bytes(b"stub")
            sid = str(uuid.uuid4())
            reqs = unity / ".kaihenfactory" / "requests"
            reqs.mkdir(parents=True, exist_ok=True)
            (reqs / f"{sid}.json").write_text(
                json.dumps({"selection_id": sid, "decision": "accepted"}),
                encoding="utf-8",
            )

            class FakeDuckConn:
                def close(self):
                    pass

            fake_duckdb = mock.MagicMock()
            fake_duckdb.connect.return_value = FakeDuckConn()
            seen = {}

            def fake_run(*_args, **kwargs):
                seen["unity_only"] = kwargs.get("unity_only")
                seen["selection_ids"] = kwargs.get("selection_ids")
                kwargs["mutated_out"]["mutated"] = True
                return True

            with mock.patch.dict(sys.modules, {"duckdb": fake_duckdb}), \
                 mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, target)), \
                 mock.patch.object(kaihen, "refresh_locked") as mock_refresh, \
                 mock.patch.object(kaihen, "run", side_effect=fake_run):
                rc = kaihen.main(["create-avatar", "--selection-id", sid, "--unity-only"])
            self.assertEqual(rc, 0)
            self.assertEqual(seen, {"unity_only": True, "selection_ids": [sid]})
            mock_refresh.assert_not_called()

    def test_reconcile_uploads_cli_refreshes_without_unity_or_upload(self):
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            db_dir = root / "db"
            vault = root / "vault"
            booth.mkdir()
            unity.mkdir()
            buf = StringIO()
            with (
                mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, vault)),
                mock.patch.object(kaihen, "refresh_locked") as mock_refresh,
                mock.patch.object(kaihen, "editor", side_effect=AssertionError("reconcile must not launch Unity")),
                mock.patch.object(kaihen.subprocess, "Popen", side_effect=AssertionError("reconcile must not spawn upload")),
                mock.patch.object(sys, "stdout", buf),
            ):
                rc = kaihen.main(["reconcile-uploads"])
            self.assertEqual(rc, 0)
            self.assertIn("KAIHEN_SYNC_COMPLETE", buf.getvalue())
            mock_refresh.assert_called_once()
            args = mock_refresh.call_args.args
            self.assertEqual(args[:5], (booth, unity, unity / "Library" / "KaihenFactory", db_dir, vault))

    def test_open_review_subcommand_checks_pending_lock_and_process(self):
        with tempfile.TemporaryDirectory() as tmp:
            booth, unity, db_dir, target, data = self._make_workspace(Path(tmp))
            catalog_path = data / "catalog.json"
            selection = str(uuid.uuid4())
            guid = "a" * 32
            catalog_row = {
                "state": "cau_registered",
                "selection_id": selection,
                "upload_setting_id": f"Assets/Uploader/KaihenFactory/{selection}.asset",
                "output_prefab_guid": guid,
                "platform": "windows",
                "avatar_name": "Fixture Avatar",
                "visibility": "private",
            }
            previews = [f".kaihenfactory/previews/{selection}/{angle}.png"
                        for angle in ("front", "diagonal", "back", "feet")]
            (unity / previews[0]).parent.mkdir(parents=True)
            for preview in previews:
                (unity / preview).write_bytes(b"fixture")
            result = unity / ".kaihenfactory/results" / f"{selection}.json"
            result.parent.mkdir(parents=True, exist_ok=True)
            result.write_text(json.dumps({
                "selection_id": selection, "preview_status": "rendered", "preview_paths": previews,
                "state": "cau_registered", "output_prefab_guid": guid,
                "upload_setting_id": f"Assets/Uploader/KaihenFactory/{selection}.asset",
            }), encoding="utf-8")

            with mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, target)), \
                 mock.patch.object(kaihen, "editor", return_value=Path("Unity.exe")), \
                 mock.patch.object(kaihen.subprocess, "Popen") as mock_popen:
                # No catalog yet -> exit 2, never spawns Unity.
                rc_missing = kaihen.main(["open-review", "--selection-id", selection])
                self.assertEqual(rc_missing, 2)
                mock_popen.assert_not_called()

                # Catalog with no cau_registered uploads -> exit 2, never spawns Unity.
                catalog_path.write_text(json.dumps({"uploads": [{"state": "stopped"}]}), encoding="utf-8")
                rc_empty = kaihen.main(["open-review", "--selection-id", selection])
                self.assertEqual(rc_empty, 2)
                mock_popen.assert_not_called()

                # Empty selection -> fail closed even when a CAU-ready upload exists.
                catalog_path.write_text(json.dumps({"uploads": [catalog_row]}), encoding="utf-8")
                rc_no_selection = kaihen.main(["open-review"])
                self.assertEqual(rc_no_selection, 2)
                mock_popen.assert_not_called()
                self.assertFalse((data / "review-selection.json").exists())

                # A stale catalog can still say CAU-ready after a preview is removed.
                (unity / previews[-1]).unlink()
                with mock.patch.object(kaihen, "_unity_project_is_open", return_value=False), \
                     mock.patch("builtins.print") as message:
                    self.assertEqual(kaihen.main(["open-review", "--selection-id", selection]), 2)
                    mock_popen.assert_not_called()
                    self.assertTrue(any("再同期" in str(call) for call in message.call_args_list))
                (unity / previews[-1]).write_bytes(b"fixture")

                # With all four views restored, an actually held editor lock stays guarded.
                lockfile = unity / "Temp" / "UnityLockfile"
                lockfile.parent.mkdir(parents=True, exist_ok=True)
                lockfile.write_text("", encoding="utf-8")
                with lockfile.open("r+b") as held_lock:
                    rc_lockfile = kaihen.main(["open-review", "--selection-id", selection])
                    self.assertEqual(rc_lockfile, 0)
                    mock_popen.assert_not_called()
                    self.assertTrue(lockfile.exists())
                    self.assertIsNotNone(held_lock)
                lockfile.unlink()

                # A stale lock with no Unity process is recovered, then review launches.
                if sys.platform == "win32":
                    lockfile.write_bytes(b"")
                    with (
                        mock.patch.object(
                            kaihen.unity_lock,
                            "_windows_unity_process_state",
                            return_value="not_running",
                        ),
                        mock.patch("builtins.print"),
                    ):
                        rc_stale = kaihen.main(["open-review", "--selection-id", selection])
                    self.assertEqual(rc_stale, 0)
                    mock_popen.assert_called_once()
                    self.assertFalse(lockfile.exists())
                    mock_popen.reset_mock()
                    lockfile.unlink(missing_ok=True)

                # Active Unity process detected -> exit 0, no duplicate launch.
                with mock.patch.object(kaihen, "_unity_project_is_open", return_value=True):
                    rc_running = kaihen.main(["open-review", "--selection-id", selection])
                self.assertEqual(rc_running, 0)
                mock_popen.assert_not_called()

                # Clean state -> launches Unity with OpenReview method and the selection manifest.
                with mock.patch.object(kaihen, "_unity_project_is_open", return_value=False):
                    rc_launch = kaihen.main(["open-review", "--selection-id", selection])
                self.assertEqual(rc_launch, 0)
                mock_popen.assert_called_once()
                launched_cmd = mock_popen.call_args[0][0]
                self.assertIn("-executeMethod", launched_cmd)
                self.assertIn("KaihenFactory.Batch.OpenReview", launched_cmd)
                self.assertIn("-kaihenReviewSelection", launched_cmd)
                manifest_path = Path(launched_cmd[launched_cmd.index("-kaihenReviewSelection") + 1])
                self.assertEqual(manifest_path.resolve(), (data / "review-selection.json").resolve())
                manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
                self.assertEqual(manifest["schema_version"], 1)
                self.assertEqual(manifest["selection_ids"], [selection])
                self.assertEqual(manifest["catalog_sha256"], hashlib.sha256(catalog_path.read_bytes()).hexdigest())
                self.assertEqual([t["selection_id"] for t in manifest["targets"]], [selection])

                # Writer lock busy -> returns exit 75 cleanly.
                with mock.patch.object(kaihen, "writer_lock", side_effect=kaihen.WriterBusy("busy")):
                    rc_busy = kaihen.main(["open-review", "--selection-id", selection])
                self.assertEqual(rc_busy, 75)

    def test_open_review_limits_to_explicit_selection_and_fails_closed_preserving_old_assets(self):
        with tempfile.TemporaryDirectory() as tmp:
            booth, unity, db_dir, target, data = self._make_workspace(Path(tmp))
            catalog_path = data / "catalog.json"
            manifest_path = data / "review-selection.json"
            new_id = str(uuid.uuid4())
            old1 = str(uuid.uuid4())
            old2 = str(uuid.uuid4())
            ids = [new_id, old1, old2]
            guids = {sid: str(i) * 32 for i, sid in enumerate(ids, start=1)}

            def row(sid, state="cau_registered", name=None, guid=None, platform="windows"):
                return {
                    "selection_id": sid,
                    "state": state,
                    "platform": platform,
                    "avatar_name": name or f"Avatar {sid[:4]}",
                    "visibility": "private",
                    "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sid}.asset",
                    "output_prefab_guid": guid or guids[sid],
                }

            def write_catalog(rows):
                payload = json.dumps({"schema_version": 1, "uploads": rows}, ensure_ascii=False).encode("utf-8")
                catalog_path.write_bytes(payload)
                return hashlib.sha256(payload).hexdigest()

            # Existing old reservations, saved prefabs and CAU settings must stay intact.
            preserved = {}
            for sid in ids:
                previews = [f".kaihenfactory/previews/{sid}/{angle}.png"
                            for angle in ("front", "diagonal", "back", "feet")]
                (unity / previews[0]).parent.mkdir(parents=True)
                for preview in previews:
                    (unity / preview).write_bytes(b"preview-" + sid.encode())
                result = unity / ".kaihenfactory/results" / f"{sid}.json"
                result.parent.mkdir(parents=True, exist_ok=True)
                result.write_text(json.dumps({
                    "selection_id": sid,
                    "state": "cau_registered",
                    "preview_status": "rendered",
                    "preview_paths": previews,
                    "output_prefab_guid": guids[sid],
                    "upload_setting_id": f"Assets/Uploader/KaihenFactory/{sid}.asset",
                }), encoding="utf-8")
                prefab = unity / "Assets/KaihenFactory/Prefabs" / f"{sid}.prefab"
                setting = unity / "Assets/Uploader/KaihenFactory" / f"{sid}.asset"
                prefab.parent.mkdir(parents=True, exist_ok=True)
                setting.parent.mkdir(parents=True, exist_ok=True)
                prefab.write_bytes(f"prefab-{sid}".encode())
                setting.write_bytes(f"setting-{sid}".encode())
                preserved[prefab] = prefab.read_bytes()
                preserved[setting] = setting.read_bytes()

            rows = [
                row(new_id, name="New Outfit"),
                row(old1, name="Old Outfit 1"),
                row(old2, name="Old Outfit 2"),
            ]
            with mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, target)), \
                 mock.patch.object(kaihen, "editor", return_value=Path("Unity.exe")), \
                 mock.patch.object(kaihen.subprocess, "Popen") as mock_popen, \
                 mock.patch.object(kaihen, "_unity_project_is_open", return_value=False):
                # Single selection among 3 pending -> only the chosen one is handed to CAU.
                digest = write_catalog(rows)
                rc = kaihen.main(["open-review", "--selection-id", new_id])
                self.assertEqual(rc, 0)
                mock_popen.assert_called_once()
                manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
                self.assertEqual(manifest["selection_ids"], [new_id])
                self.assertEqual([t["selection_id"] for t in manifest["targets"]], [new_id])
                self.assertEqual(manifest["targets"][0]["avatar_name"], "New Outfit")
                self.assertEqual(manifest["catalog_sha256"], digest)
                self.assertNotIn(old1, manifest["selection_ids"])
                self.assertNotIn(old2, manifest["selection_ids"])
                mock_popen.reset_mock()

                # Explicit two selection -> exactly those two are handed to CAU.
                digest = write_catalog(rows)
                rc = kaihen.main(["open-review", "--selection-id", old1, "--selection-id", new_id])
                self.assertEqual(rc, 0)
                mock_popen.assert_called_once()
                manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
                self.assertEqual(manifest["selection_ids"], [old1, new_id])
                self.assertEqual([t["selection_id"] for t in manifest["targets"]], [old1, new_id])
                self.assertNotIn(old2, manifest["selection_ids"])
                mock_popen.reset_mock()
                good_manifest = manifest_path.read_bytes()

                # Empty selection fails closed and does not overwrite the manifest.
                rc = kaihen.main(["open-review"])
                self.assertEqual(rc, 2)
                mock_popen.assert_not_called()
                self.assertEqual(manifest_path.read_bytes(), good_manifest)

                # Invalid / non-existent ID fails closed.
                missing_id = str(uuid.uuid4())
                rc = kaihen.main(["open-review", "--selection-id", missing_id])
                self.assertEqual(rc, 2)
                mock_popen.assert_not_called()
                rc_invalid = kaihen.main(["open-review", "--selection-id", "not-a-uuid"])
                self.assertEqual(rc_invalid, 1)
                mock_popen.assert_not_called()
                rc = kaihen.main(["open-review", "--selection-id", new_id, "--selection-id", new_id])
                self.assertEqual(rc, 2)
                mock_popen.assert_not_called()
                self.assertEqual(manifest_path.read_bytes(), good_manifest)

                # Selected reservation was dismissed/cancelled -> stale selection stops.
                stale_rows = [row(new_id, state="dismissed", name="New Outfit"), rows[1], rows[2]]
                write_catalog(stale_rows)
                rc = kaihen.main(["open-review", "--selection-id", new_id])
                self.assertEqual(rc, 2)
                mock_popen.assert_not_called()
                self.assertEqual(manifest_path.read_bytes(), good_manifest)

                # Selected output changed under the same ID -> stale selection stops.
                changed_rows = [row(new_id, name="New Outfit", guid="f" * 32), rows[1], rows[2]]
                write_catalog(changed_rows)
                rc = kaihen.main(["open-review", "--selection-id", new_id])
                self.assertEqual(rc, 2)
                mock_popen.assert_not_called()
                self.assertEqual(manifest_path.read_bytes(), good_manifest)

                # Target set changes before launch (manifest catalog hash no longer matches current catalog).
                stale_catalog_digest = json.loads(good_manifest)["catalog_sha256"]
                write_catalog(changed_rows)
                self.assertNotEqual(
                    stale_catalog_digest,
                    hashlib.sha256(catalog_path.read_bytes()).hexdigest(),
                )
                write_catalog(rows)

            # Old reservations/prefabs/settings remained byte-for-byte intact.
            for path, data_bytes in preserved.items():
                self.assertTrue(path.is_file(), path)
                self.assertEqual(path.read_bytes(), data_bytes)
            self.assertEqual(len(json.loads(catalog_path.read_text(encoding="utf-8"))["uploads"]), 3)

    def test_review_selection_requires_explicit_metadata_and_japanese_errors(self):
        sid = str(uuid.uuid4())
        setting = f"Assets/Uploader/KaihenFactory/{sid}.asset"

        def row(**overrides):
            value = {
                "selection_id": sid,
                "state": "cau_registered",
                "platform": "windows",
                "avatar_name": "Aster",
                "visibility": "private",
                "upload_setting_id": setting,
                "output_prefab_guid": "a" * 32,
            }
            value.update(overrides)
            return value

        target = kaihen.resolve_review_selection([row()], [sid])
        self.assertEqual(target[0]["avatar_name"], "Aster")
        self.assertEqual(target[0]["visibility"], "private")
        self.assertEqual(target[0]["platforms"], ["windows"])

        cases = [
            ("missing platform", row(platform=""), "プラットフォーム"),
            ("invalid platform", row(platform="android"), "プラットフォーム"),
            ("missing visibility", row(visibility=""), "公開範囲"),
            ("invalid visibility", row(visibility="friends"), "公開範囲"),
            ("missing avatar", row(avatar_name="   "), "アバター名"),
            ("uuid avatar", row(avatar_name=str(uuid.uuid4())), "アバター名"),
            ("punctuation avatar", row(avatar_name="___"), "アバター名"),
        ]
        for label, bad_row, needle in cases:
            with self.subTest(label):
                with self.assertRaises(ValueError) as ctx:
                    kaihen.resolve_review_selection([bad_row], [sid])
                message = str(ctx.exception)
                self.assertIn(needle, message)
                self.assertRegex(message, r"[\u3040-\u30ff\u4e00-\u9fff]")
                self.assertNotIn("Invalid", message)

        with self.subTest("inconsistent visibility"):
            rows = [
                row(platform="windows"),
                row(platform="quest", visibility="public"),
            ]
            with self.assertRaises(ValueError) as ctx:
                kaihen.resolve_review_selection(rows, [sid])
            self.assertIn("公開範囲", str(ctx.exception))
            self.assertIn("一致しません", str(ctx.exception))

        with self.subTest("inconsistent avatar name"):
            rows = [
                row(platform="windows", avatar_name="Aster"),
                row(platform="quest", avatar_name="Other Avatar"),
            ]
            with self.assertRaises(ValueError) as ctx:
                kaihen.resolve_review_selection(rows, [sid])
            self.assertIn("アバター名", str(ctx.exception))
            self.assertIn("一致しません", str(ctx.exception))

    def test_propose_edit_emits_schema2_display_names_and_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            requests = unity / ".kaihenfactory/requests"
            for directory in (data, requests):
                directory.mkdir(parents=True, exist_ok=True)
            sid = str(uuid.uuid4())
            base = {
                "selection_id": sid,
                "decision": "accepted",
                "avatar_product_key": "local:av",
                "avatar_prefab_guid": "a" * 32,
                "avatar_package": {"source": "booth/av.zip", "sha256": "a" * 64},
                "avatar_name": "Aster + Dress A",
                "avatar_display_name": "Aster",
                "items": [{
                    "product_key": "local:item",
                    "prefab_guid": "b" * 32,
                    "display_name": "Dress A",
                }],
                "platforms": ["windows"],
                "fit_mode": "native",
            }
            (requests / f"{sid}.json").write_text(json.dumps(base), encoding="utf-8")
            catalog = {
                "products": [{
                    "product_key": "local:av",
                    "packages": [{
                        "source": "booth/av.zip",
                        "sha256": "a" * 64,
                        "prefabs": [{
                            "guid": "a" * 32,
                            "inspected": True,
                            "blendshapes": ["Smile"],
                            "attachable_paths": [],
                            "renderer_nodes": [],
                        }],
                    }],
                }],
            }
            (data / "catalog.json").write_text(json.dumps(catalog), encoding="utf-8")

            response_payload = json.dumps({
                "choices": [{
                    "message": {
                        "content": json.dumps({"edits": [{"id": 0, "value": 40}]})
                    }
                }]
            }).encode("utf-8")

            class FakeResponse:
                status = 200

                def read(self, _limit):
                    return response_payload

            class FakeConnection:
                def __init__(self, *_args, **_kwargs):
                    pass

                def request(self, *_args, **_kwargs):
                    pass

                def getresponse(self):
                    return FakeResponse()

                def close(self):
                    pass

            with mock.patch.dict(os.environ, {
                "KAIHEN_LOCAL_LLM_URL": "http://127.0.0.1:9/v1",
                "KAIHEN_LOCAL_LLM_MODEL": "local-model",
            }), mock.patch("http.client.HTTPConnection", FakeConnection):
                kaihen.propose_edit(unity, data, sid, "笑顔を40にしてください")

                saved = [
                    json.loads(path.read_text(encoding="utf-8"))
                    for path in requests.glob("*.json")
                    if path.stem != sid
                ]
                self.assertEqual(len(saved), 1)
                proposal = saved[0]
                self.assertEqual(proposal["display_name_schema"], 2)
                self.assertEqual(proposal["avatar_display_name"], "Aster")
                self.assertEqual([item["display_name"] for item in proposal["items"]], ["Dress A"])
                self.assertEqual(proposal["overrides"][0]["kind"], "blendshape")
                self.assertEqual(proposal["overrides"][0]["value"], 40)

                # A legacy base without explicit display names stops in Japanese.
                legacy_sid = str(uuid.uuid4())
                legacy = {
                    **base,
                    "selection_id": legacy_sid,
                    "avatar_name": legacy_sid,
                }
                legacy.pop("avatar_display_name")
                legacy["items"] = [{
                    "product_key": "local:item",
                    "prefab_guid": "b" * 32,
                }]
                (requests / f"{legacy_sid}.json").write_text(
                    json.dumps(legacy), encoding="utf-8"
                )
                with self.assertRaises(ValueError) as ctx:
                    kaihen.propose_edit(unity, data, legacy_sid, "笑顔を40にしてください")
                message = str(ctx.exception)
                self.assertIn("表示名", message)
                self.assertIn("再同期", message)

    def test_missing_unity_build_support_error_is_japanese(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            reqs = unity / ".kaihenfactory/requests"
            results = unity / ".kaihenfactory/results"
            for directory in (booth, data, reqs, results, unity / ".kaihenfactory/events"):
                directory.mkdir(parents=True, exist_ok=True)
            sid = str(uuid.uuid4())
            req = {
                "selection_id": sid,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": "a" * 32,
                "avatar_package": None,
                "items": [],
                "avatar_name": "Avatar A",
                "platforms": ["windows"],
                "upload_mode": "new",
                "visibility": "private",
                "public_confirmed": False,
                "fit_mode": "native",
                "compatibility_confirmed": False,
                "compatibility_source": "avatar_only",
            }
            (reqs / f"{sid}.json").write_text(json.dumps(req), encoding="utf-8")
            stderr = io.StringIO()
            with mock.patch.object(kaihen, "editor", return_value=Path("Unity.exe")), \
                 mock.patch.object(kaihen, "check_platform_support", return_value={"windows": False}), \
                 mock.patch.object(kaihen, "_unity_project_is_open", return_value=False), \
                 contextlib.redirect_stderr(stderr):
                ok = kaihen.run(
                    booth,
                    unity,
                    data,
                    lambda _g: [],
                    lambda _s, _h: [],
                    lambda _r: None,
                    db_dir=root / "db",
                    selection_ids=[sid],
                )
            self.assertFalse(ok)
            error = stderr.getvalue()
            self.assertIn("Unity Build Supportが未導入のプラットフォームがあります", error)
            self.assertIn("windows", error)
            self.assertNotIn("Missing Unity Build Support", error)

    def test_save_combination_rule_cli_persists_rules_and_refreshes_catalog(self):
        with tempfile.TemporaryDirectory() as tmp:
            booth, unity, db_dir, target, _data = self._make_workspace(Path(tmp))
            req_dir = unity / ".kaihenfactory" / "requests"
            req_dir.mkdir(parents=True, exist_ok=True)
            sel_id = str(uuid.uuid4())
            av_guid = "a" * 32
            it_guid = "b" * 32
            req_row = {
                "selection_id": sel_id,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": av_guid,
                "avatar_name": "ComboSaved",
                "items": [{
                    "product_key": "local:b2",
                    "prefab_guid": it_guid,
                    "remove_objects": ["ItemHat"],
                }],
                "strip_base_clothing": True,
                "mod_base_remove_objects": ["Cloth_Dress"],
                "mod_base_keep_objects": ["Hair_Ribbon"],
                "remove_objects": ["OldAcc"],
                "overrides": [
                    {"kind": "toggle", "target_path": "Horn_L", "enabled": False},
                    {"kind": "blendshape", "target_path": "", "name": "Shrink_Shoulder", "value": 30.0},
                ],
                "floor_adjust_offset": 0.02,
            }
            (req_dir / f"{sel_id}.json").write_text(json.dumps(req_row), encoding="utf-8")

            with mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, target)), \
                 mock.patch.object(kaihen, "refresh_locked", return_value={}) as mock_refresh:
                rc = kaihen.main(["save-combination-rule", sel_id])
            self.assertEqual(rc, 0)
            mock_refresh.assert_called_once()

            loaded = kaihen.load_combination_rule_rows(unity)
            self.assertEqual(len(loaded), 1)
            rule = loaded[0]
            self.assertEqual(rule["rule_id"], f"{av_guid}__{it_guid}")
            self.assertEqual(rule["avatar_product_key"], "local:b1")
            self.assertEqual(rule["avatar_prefab_guid"], av_guid)
            self.assertEqual(rule["item_product_key"], "local:b2")
            self.assertEqual(rule["item_prefab_guid"], it_guid)
            self.assertTrue(rule["strip_base_clothing"])
            self.assertEqual(rule["mod_base_remove_objects"], ["Cloth_Dress"])
            self.assertEqual(rule["mod_base_keep_objects"], ["Hair_Ribbon"])
            self.assertEqual(rule["remove_objects"], ["OldAcc"])
            self.assertEqual(rule["item_remove_objects"], ["ItemHat"])
            self.assertEqual(rule["floor_adjust_offset"], 0.02)
            self.assertEqual(rule["source"], "user_saved")
            self.assertEqual(len(rule["overrides"]), 2)

            # Avatar-only selection without items fails closed.
            av_only_id = str(uuid.uuid4())
            (req_dir / f"{av_only_id}.json").write_text(json.dumps({
                "selection_id": av_only_id,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": av_guid,
                "items": [],
            }), encoding="utf-8")
            with mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, target)), \
                 mock.patch.object(kaihen, "refresh_locked", return_value={}):
                rc_fail = kaihen.main(["save-combination-rule", av_only_id])
            self.assertEqual(rc_fail, 1)

    def test_check_setup_cau_playmode_settings_inspect_and_fix(self):
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            data = unity / "Library" / "KaihenFactory"
            (unity / "Packages").mkdir(parents=True)
            (unity / "ProjectSettings").mkdir(parents=True)
            data.mkdir(parents=True)
            fake_editor = root / "Unity.exe"
            fake_editor.write_text("stub", encoding="utf-8")

            editor_settings = unity / "ProjectSettings" / "EditorSettings.asset"
            editor_settings.write_text(
                "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!159 &1\n"
                "EditorSettings:\n"
                "  m_SerializationMode: 2\n"
                "  m_EnterPlayModeOptionsEnabled: 0\n"
                "  m_EnterPlayModeOptions: 2\n",
                encoding="utf-8",
            )

            with (
                mock.patch.object(kaihen, "vpm_missing", return_value=[]),
                mock.patch.object(kaihen, "editor", return_value=fake_editor),
                mock.patch.object(kaihen, "check_platform_support", return_value={"windows": True, "quest": False, "ios": False}),
                mock.patch.object(kaihen, "deploy") as mock_deploy,
            ):
                # Read-only check warns when EnterPlayModeOptions / ReloadDomain is not disabled.
                buf = StringIO()
                err = StringIO()
                with mock.patch.object(sys, "stdout", buf), mock.patch.object(sys, "stderr", err):
                    ok = kaihen.run_check_setup(unity, data, fix=False)
                self.assertTrue(ok)
                payload = json.loads(buf.getvalue())
                pm = payload["cau_playmode_settings"]
                self.assertTrue(pm["editor_settings_found"])
                self.assertEqual(pm["enter_play_mode_options_enabled"], 0)
                self.assertEqual(pm["enter_play_mode_options"], 2)
                self.assertFalse(pm["reload_domain_disabled"])
                self.assertFalse(pm["repaired"])
                self.assertTrue(payload["warnings"])
                mock_deploy.assert_not_called()

                # check-setup --fix enables EnterPlayModeOptions and sets DisableDomainReload bit (preserving bit 1 -> 3).
                buf_fix = StringIO()
                err_fix = StringIO()
                with mock.patch.object(sys, "stdout", buf_fix), mock.patch.object(sys, "stderr", err_fix):
                    ok_fix = kaihen.run_check_setup(unity, data, fix=True)
                self.assertTrue(ok_fix)
                mock_deploy.assert_called_once()
                payload_fix = json.loads(buf_fix.getvalue())
                pm_fix = payload_fix["cau_playmode_settings"]
                self.assertTrue(pm_fix["reload_domain_disabled"])
                self.assertEqual(pm_fix["enter_play_mode_options_enabled"], 1)
                self.assertEqual(pm_fix["enter_play_mode_options"], 3)
                self.assertTrue(pm_fix["repaired"])
                self.assertEqual(payload_fix["warnings"], [])

            # Repair also inserts missing keys safely under EditorSettings:.
            editor_settings.write_text(
                "%YAML 1.1\n--- !u!159 &1\nEditorSettings:\n  m_SerializationMode: 2\n",
                encoding="utf-8",
            )
            before_missing = kaihen.inspect_cau_playmode_settings(unity)
            self.assertFalse(before_missing["reload_domain_disabled"])
            self.assertTrue(kaihen.repair_cau_playmode_settings(unity))
            after_missing = kaihen.inspect_cau_playmode_settings(unity)
            self.assertTrue(after_missing["reload_domain_disabled"])
            self.assertEqual(after_missing["enter_play_mode_options_enabled"], 1)
            self.assertEqual(after_missing["enter_play_mode_options"], 1)

            # Binary EditorSettings.asset is never corrupted.
            editor_settings.write_bytes(b"\x00\x01binary-unity-asset")
            binary_info = kaihen.inspect_cau_playmode_settings(unity)
            self.assertFalse(binary_info["reload_domain_disabled"])
            self.assertFalse(kaihen.repair_cau_playmode_settings(unity))

    def test_unity_batch_cs_cau_review_and_headless_sdk_invariants(self):
        batch_cs = (Path(__file__).resolve().parents[1] / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        # 1. OpenReview / SelectPendingUploads opens Control Panel + CAU and populates settingsOrGroups without uploading.
        self.assertIn('EditorApplication.ExecuteMenuItem("VRChat SDK/Show Control Panel")', batch_cs)
        self.assertIn("ContinuousAvatarUploader.OpenWindow()", batch_cs)
        self.assertIn('so.FindProperty("settingsOrGroups")', batch_cs)
        self.assertIn("cauWindow.Focus()", batch_cs)
        self.assertNotIn("StartUpload(", batch_cs)
        self.assertNotIn("DoStartUpload(", batch_cs)
        self.assertIn("attempt_id = result.attempt_id", batch_cs)
        self.assertIn("attempt_id, output_prefab_guid, prefab_sha256", batch_cs)
        # Item 201: fail-closed explicit selection is validated before touching the CAU window.
        self.assertIn("review-selection.json", batch_cs)
        self.assertIn("-kaihenReviewSelection", batch_cs)
        self.assertIn("KaihenReviewSelection.Validate", batch_cs)
        self.assertIn("var selectedGroups = readyGroups.Where(group => selectedSet.Contains(group.Key))", batch_cs)
        self.assertNotIn("foreach (var group in readyGroups)", batch_cs)
        self.assertNotIn("Selection.objects = Array.Empty", batch_cs)
        self.assertLess(
            batch_cs.index("var selectedIds = KaihenReviewSelection.Validate"),
            batch_cs.index("PopulateCauWindow(loadedSettings.ToArray())"),
        )
        selection_cs = (Path(__file__).resolve().parents[1] / "unity" / "Editor" / "KaihenReviewSelection.cs").read_text(encoding="utf-8")
        self.assertIn("public static List<string> Validate(", selection_cs)
        self.assertIn("送信対象が選択されていません", selection_cs)
        self.assertIn("manifest.catalog_sha256", selection_cs)
        self.assertIn("row.state != \"cau_registered\"", selection_cs)
        # 2. Non-destructive Scene inspection helper and Prefab Mode warning.
        self.assertIn('[MenuItem("Assets/KaihenFactory/Inspect in Scene for SDK Builder")]', batch_cs)
        self.assertIn("HideFlags.DontSaveInEditor", batch_cs)
        # 3. Headless batchmode VRChat SDK & Performance diagnostics.
        self.assertIn("VRC.SDKBase.Validation.Performance.AvatarPerformance", batch_cs)
        self.assertIn("CalculatePerformanceStats", batch_cs)
        self.assertIn("Physics Collider Count", batch_cs)
        self.assertIn("Phys Bone Transform Count", batch_cs)
        self.assertIn("floor_adjust_offset", batch_cs)
        self.assertIn("VisemeSkinnedMesh", batch_cs)
        self.assertIn("Headless VRChat SDK diagnostics ran in batchmode", batch_cs)
        # 4. SyncCompatibleNativeBodyBlendshapes avoids head "Body" collision and zeros chest shapes across all avatar body SMRs.
        self.assertIn("HasChestOrShrinkBlendshape", batch_cs)
        self.assertIn('!string.Equals(r.name, "Body", StringComparison.Ordinal)', batch_cs)
        self.assertIn("foreach (var smr in avatarBodySmrs)", batch_cs)
        # 5. Zero-reset of body deformation blendshapes, 400-cap InspectPrefabs, and ApplyOverrides disambiguation.
        self.assertIn("IsProtectedNonBodyBlendshape", batch_cs)
        self.assertIn("Mathf.Abs(cur) <= 0.01f", batch_cs)
        self.assertIn("above: cur > 0f, isZeroReset: true", batch_cs)
        self.assertIn('$"body_reset_zero: {smr.name}.{entry}"', batch_cs)
        self.assertIn('$"Auto-reset \'{smr.name}\' blendshapes to 0: "', batch_cs)
        self.assertIn("const int maxBlendShapes = 400;", batch_cs)
        self.assertNotIn("bshapes.Count < 200", batch_cs)
        self.assertIn("var nonOutfit = active.Where(r => !IsInsideAnyOutfit(r.transform)).ToArray();", batch_cs)

    def test_unity_batch_cs_always_applies_ma_setup_outfit_and_faceemo_setup(self):
        root = Path(__file__).resolve().parents[1]
        batch_cs = (root / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        asmdef = json.loads(
            (root / "unity" / "Editor" / "KaihenFactory.Editor.asmdef").read_text(encoding="utf-8")
        )
        refs = set(asmdef.get("references", []))
        self.assertIn("jp.suzuryg.face-emo.appmain.Editor", refs)
        self.assertIn("jp.suzuryg.face-emo.components.Runtime", refs)
        self.assertIn("jp.suzuryg.face-emo.usecase.Runtime", refs)

        # MA Setup Outfit runs whenever Merge Armature is absent or incomplete,
        # preserving valid author-supplied configuration without the old MA/VRCFury skip.
        self.assertIn("static bool HasValidMergeArmature(", batch_cs)
        self.assertIn("if (HasValidMergeArmature(root, outfit, out _)) return;", batch_cs)
        self.assertIn("SetupOutfit.SetupOutfitUI(outfit)", batch_cs)
        self.assertIn('throw new InvalidOperationException("Modular Avatar did not configure the outfit")', batch_cs)
        self.assertNotIn("if (!configured && animator != null && animator.isHuman &&", batch_cs)
        self.assertNotIn("Preserve supplied MA/VRCFury configuration. For explicitly compatible", batch_cs)

        # FaceEmo initialization creates launcher/components/menu via upstream FaceEmo APIs,
        # preserves existing FaceEmo setup, and registers generated assets for rollback.
        self.assertIn("EnsureFaceEmoSetup(instance, job.selection_id, createdAssets)", batch_cs)
        self.assertIn("static bool HasExistingFaceEmoSetup(GameObject root)", batch_cs)
        self.assertIn("Existing FaceEmo setup preserved; automatic FaceEmo initialization skipped.", batch_cs)
        self.assertIn("new FaceEmoInstaller(launcherObject)", batch_cs)
        self.assertIn("launcher.AV3Setting.TargetAvatar = descriptor;", batch_cs)
        self.assertIn("installer.Container.Resolve<IMenuRepository>()", batch_cs)
        self.assertIn("installer.Container.Resolve<IFxGenerator>().Generate(menu, new HashSet<string>())", batch_cs)
        self.assertIn("FaceEmo generated components are incomplete", batch_cs)
        self.assertIn("AddFaceEmoSubAsset(launcher.AV3Setting, project, \"AV3Setting\")", batch_cs)
        self.assertIn("AssetDatabase.CreateAsset(project, projectFolder + \"/FaceEmoProject.asset\")", batch_cs)
        self.assertIn("WaitForUniqueFaceEmoGeneratedSlot()", batch_cs)
        binding_cs = (root / "unity" / "Editor" / "KaihenFaceEmoBinding.cs").read_text(encoding="utf-8")
        self.assertIn("[InitializeOnLoad]", binding_cs)
        self.assertIn("CloneIfPersistent(launcher.AV3Setting)", binding_cs)
        self.assertIn("launcher.AV3Setting.TargetAvatar = descriptor;", binding_cs)
        self.assertIn("PrefabStage.prefabStageOpened", binding_cs)
        self.assertIn("EditorApplication.hierarchyChanged", binding_cs)
        self.assertIn("Deactivated duplicate FaceEmoLauncherComponent object", batch_cs)

    def test_unity_blendshape_pipeline_reads_ma_sync_and_detects_size_mismatch(self):
        root = Path(__file__).resolve().parents[1]
        batch_cs = (root / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        helper_cs = (root / "unity" / "Editor" / "KaihenBlendshape.cs").read_text(encoding="utf-8")

        # Modular Avatar 1.18 serializes Blendshape (reference) and m_shapes (ShapeChanger).
        self.assertNotIn("ReferenceBlendshape", batch_cs)
        self.assertNotIn('FindProperty("Shapes")', batch_cs)
        self.assertNotIn("if (!hasNoBraSync)", batch_cs)
        self.assertNotIn("allSyncedLocalShapes", batch_cs)
        self.assertIn('GetString(el, "Blendshape")', helper_cs)
        self.assertIn('so.FindProperty("m_shapes")', helper_cs)
        self.assertIn("KaihenBlendshape.ReadSyncBindings", batch_cs)
        self.assertIn("KaihenBlendshape.CollectShapeChangerShapeNames", batch_cs)
        self.assertIn("KaihenBlendshape.OutfitSupportsShape", batch_cs)

        # (Wear bra)/(No bra) must stay distinct and Milltina+Chérie Maid's
        # (No bra) sync must not preserve the preset (Wear bra)Breasts_Cow=100.
        self.assertIn("public static string BraMode", helper_cs)
        self.assertIn("public static string CanonicalBlendShapeKey", helper_cs)
        self.assertIn("public static bool OutfitSupportsShape", helper_cs)
        self.assertIn("blendshape_size_unmatched", helper_cs)
        self.assertIn("blendshape_size_mismatch", helper_cs)
        self.assertIn("blendshape_sync_mismatch", helper_cs)
        self.assertIn("KaihenBlendshape.NamesEquivalent(ov.name, shapeName)", batch_cs)

        # The final pass materializes MA BlendshapeSync values and checks consistency
        # deterministically before CAU registration, independent of 4-angle metrics.
        self.assertIn("KaihenBlendshape.FinalizeOutfitBlendshapes(", batch_cs)
        self.assertIn("KaihenBlendshape.EvaluateConsistency(", batch_cs)
        self.assertIn("blendshape_ma_sync:", helper_cs)
        self.assertIn("blendshape_match:", helper_cs)
        self.assertIn("blendshape_outfit_reset_zero:", helper_cs)

    def test_sync_prefab_inspections_v2_to_v3_only_requeues_200_capped_entries(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            data = unity / "Library" / "KaihenFactory"
            db_dir = root / "db"
            sources = root / "sources"
            for d in (booth, unity, data, db_dir, sources):
                d.mkdir(parents=True, exist_ok=True)

            # Case 1: v2 cache with only <200 blendshapes upgrades seamlessly to v3 without Unity.
            cache_path = sources / "prefab_inspection_cache.json"
            small_entry = {
                "cache_key": "asset:small",
                "source_kind": "asset",
                "prefab_guid": "a" * 32,
                "prefab_path": "Assets/Small.prefab",
                "preview_png": False,
                "preview_source": "none",
                "preview_reason": "skip",
                "error": "",
                "blendshapes": ["Breasts_Big", "Shrink_Waist"],
            }
            kaihen.save(cache_path, {"inspector_version": 2, "entries": {"asset:small": small_entry}})
            targets_small = {
                "asset:small": {
                    "cache_key": "asset:small",
                    "source_kind": "asset",
                    "prefab_guid": "a" * 32,
                    "prefab_path": "Assets/Small.prefab",
                    "preview_output_path": str(sources / "small.png"),
                    "need_preview": False,
                    "priority": 0,
                }
            }
            ndjson_path, digest = kaihen.sync_prefab_inspections(booth, unity, data, db_dir, sources, targets_small)
            self.assertEqual(len(digest), 64)
            rows_small = [json.loads(line) for line in Path(ndjson_path).read_text(encoding="utf-8").splitlines() if line.strip()]
            self.assertEqual(len(rows_small), 1)
            upgraded = kaihen.read_json(cache_path)
            self.assertEqual(upgraded["inspector_version"], kaihen.INSPECTOR_VERSION)
            self.assertEqual(upgraded["entries"]["asset:small"]["blendshapes"], ["Breasts_Big", "Shrink_Waist"])

            # Case 2: v2 cache containing a 200-capped avatar entry keeps the cached row while Unity is locked
            # and leaves inspector_version at 2 so it will re-inspect once Unity closes.
            capped_entry = {
                "cache_key": "asset:capped",
                "source_kind": "asset",
                "prefab_guid": "b" * 32,
                "prefab_path": "Assets/Milltina.prefab",
                "preview_png": False,
                "preview_source": "none",
                "preview_reason": "skip",
                "error": "",
                "blendshapes": [f"vrc.shape_{i}" for i in range(200)],
            }
            kaihen.save(cache_path, {
                "inspector_version": 2,
                "entries": {"asset:small": small_entry, "asset:capped": capped_entry},
            })
            (unity / "Temp").mkdir(parents=True, exist_ok=True)
            (unity / "Temp" / "UnityLockfile").write_text("locked", encoding="utf-8")
            targets_both = {
                **targets_small,
                "asset:capped": {
                    "cache_key": "asset:capped",
                    "source_kind": "asset",
                    "prefab_guid": "b" * 32,
                    "prefab_path": "Assets/Milltina.prefab",
                    "preview_output_path": str(sources / "capped.png"),
                    "need_preview": False,
                    "priority": 0,
                },
            }
            with mock.patch.object(kaihen, "_unity_project_is_open", return_value=True):
                ndjson_both, _ = kaihen.sync_prefab_inspections(booth, unity, data, db_dir, sources, targets_both)
            rows_both = [json.loads(line) for line in Path(ndjson_both).read_text(encoding="utf-8").splitlines() if line.strip()]
            self.assertEqual(len(rows_both), 2)
            still_v2 = kaihen.read_json(cache_path)
            self.assertEqual(still_v2["inspector_version"], 2)


class BackgroundSyncAndDownloadQueueTests(unittest.TestCase):
    def test_build_and_write_download_queue(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            data = root / "unity" / "Library" / "KaihenFactory"
            booth.mkdir(parents=True)
            data.mkdir(parents=True)

            # b100: fetched (contains a nested .unitypackage)
            fetched_sub = booth / "b100" / "v1"
            fetched_sub.mkdir(parents=True)
            (fetched_sub / "outfit.unitypackage").write_bytes(b"pkg")

            # b200: folder present, no .unitypackage (準備中)
            pending_dir = booth / "b200"
            pending_dir.mkdir(parents=True)
            (pending_dir / "README.txt").write_text("docs", encoding="utf-8")

            # b300 & b400: absent from booth directory
            metadata = {
                "b100": {"product_id": "100", "name": "Fetched Outfit", "product_type": "3D衣装"},
                "b200": {"product_id": "200", "name": "Pending Hair", "product_type": "3D髪型"},
                "b300": {"product_id": "300", "name": "Missing Dress", "product_type": "3D衣装"},
                "b400": {"product_id": "400", "name": "TRPG Book", "product_type": "TRPG"},
            }
            catalog = {
                "free_booth_candidates": [
                    {
                        "product_id": "5001",
                        "title": "Matched Free Coat",
                        "booth_url": "https://booth.pm/ja/items/5001",
                        "discovery_class": "matched_owned_avatar",
                        "matched_avatar_names": ["SampleAvatar"],
                    },
                    {
                        "product_id": "5002",
                        "title": "Free Base Avatar",
                        "booth_url": "https://booth.pm/ja/items/5002",
                        "discovery_class": "free_avatar",
                        "matched_avatar_names": [],
                    },
                    {
                        "product_id": "5003",
                        "title": "General Unmatched Item",
                        "booth_url": "https://booth.pm/ja/items/5003",
                        "discovery_class": "general",
                        "matched_avatar_names": [],
                    },
                ],
                "mochifitter_free_targets": [
                    {
                        "profile_id": "mf-owned-missing",
                        "avatar_name": "SampleAvatar",
                        "download_url": "https://booth.pm/ja/items/7001",
                        "priority_reason": "所持アバター",
                        "owned_avatar": True,
                        "missing_local": True,
                    },
                    {
                        "profile_id": "mf-owned-installed",
                        "avatar_name": "SampleAvatar",
                        "download_url": "https://booth.pm/ja/items/7002",
                        "priority_reason": "所持アバター",
                        "owned_avatar": True,
                        "missing_local": False,
                    },
                    {
                        "profile_id": "mf-unowned-missing",
                        "avatar_name": "OtherAvatar",
                        "download_url": "https://booth.pm/ja/items/7003",
                        "priority_reason": "無料",
                        "owned_avatar": False,
                        "missing_local": True,
                    },
                ],
            }

            written = kaihen.write_download_queue(booth, data, catalog, metadata=metadata)
            queue_path = data / "download-queue.json"
            self.assertTrue(queue_path.is_file())
            loaded = json.loads(queue_path.read_text(encoding="utf-8"))
            self.assertEqual(written, loaded)

            # b100 excluded; remaining sorted outfit -> other 3D -> non-3D
            self.assertEqual([item["product_id"] for item in loaded["unfetched_registered"]], ["300", "200", "400"])
            self.assertEqual(loaded["unfetched_registered"][0]["reason"], "not_in_booth_dir")
            self.assertEqual(loaded["unfetched_registered"][0]["booth_url"], "https://booth.pm/ja/items/300")
            self.assertEqual(loaded["unfetched_registered"][1]["reason"], "no_unitypackage")
            self.assertEqual(loaded["unfetched_registered"][2]["category"], "TRPG")

            # Free candidates keep matched_owned_avatar + free_avatar only
            self.assertEqual([c["product_id"] for c in loaded["free_candidates"]], ["5001", "5002"])
            self.assertEqual(loaded["free_candidates"][0]["matched_avatar_names"], ["SampleAvatar"])

            # MochiFitter recommended keeps owned_avatar=True and missing_local=True only
            self.assertEqual([m["profile_id"] for m in loaded["mochifitter_recommended"]], ["mf-owned-missing"])
            self.assertEqual(loaded["mochifitter_recommended"][0]["priority_reason"], "所持アバター")

            summary = loaded["summary"]
            self.assertEqual(summary["unfetched_registered_total"], 3)
            self.assertEqual(summary["unfetched_registered_3d"], 2)
            self.assertEqual(summary["unfetched_registered_outfit"], 1)
            self.assertEqual(summary["free_candidates_total"], 2)
            self.assertEqual(summary["mochifitter_recommended_total"], 1)
            self.assertTrue(summary["generated_at_utc"])

    def test_parse_booth_item_url_valid_and_invalid(self):
        self.assertEqual(
            kaihen.parse_booth_item_url("  https://booth.pm/ja/items/12345/  "),
            ("12345", "https://booth.pm/ja/items/12345"),
        )
        self.assertEqual(
            kaihen.parse_booth_item_url("https://booth.pm/en/items/0099"),
            ("0099", "https://booth.pm/ja/items/0099"),
        )
        for bad in (
            None,
            12345,
            "",
            "12345",
            "http://booth.pm/ja/items/12345",
            "https://booth.pm/ja/items/",
            "https://booth.pm/ja/items/abc",
            "https://booth.pm/ja/items/123/extra",
            "https://booth.pm/ja/items/123?x=1",
            "https://booth.pm/fr/items/123",
            "https://evil.example/ja/items/123",
        ):
            with self.assertRaises(ValueError) as ctx:
                kaihen.parse_booth_item_url(bad)
            self.assertIn("BOOTHの商品URLではありません", str(ctx.exception))
            self.assertIn("次の操作", str(ctx.exception))

    def test_reserve_download_reuses_existing_queue_and_reconciles_progress(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            data = root / "unity" / "Library" / "KaihenFactory"
            (booth / "b100").mkdir(parents=True)
            (booth / "b100" / "outfit.unitypackage").write_bytes(b"pkg")
            (booth / "b200").mkdir(parents=True)
            (booth / "b200" / "README.txt").write_text("docs", encoding="utf-8")
            data.mkdir(parents=True)
            metadata = {
                "b100": {"product_id": "100", "name": "Fetched Outfit", "product_type": "3D衣装"},
                "b200": {"product_id": "200", "name": "Pending Hair", "product_type": "3D髪型"},
                "b300": {"product_id": "300", "name": "Missing Outfit", "product_type": "3D衣装"},
            }
            queue_path = data / "download-queue.json"
            existing = {
                "schema_version": 1,
                "unfetched_registered": [
                    {"product_id": "777", "name": "Keep Me", "booth_url": "https://booth.pm/ja/items/777", "reason": "not_in_booth_dir"}
                ],
                "free_candidates": [{"product_id": "888"}],
                "summary": {"unfetched_registered_total": 1, "custom_field": "keep"},
            }
            queue_path.write_text(json.dumps(existing, ensure_ascii=False), encoding="utf-8")

            result = kaihen.reserve_download(
                booth,
                data,
                " https://booth.pm/en/items/100/ ",
                title="  Dress 100  ",
                metadata=metadata,
            )
            self.assertTrue(result["ok"])
            entry = result["entry"]
            self.assertEqual(entry["product_id"], "100")
            self.assertEqual(entry["title"], "Dress 100")
            self.assertEqual(entry["booth_url"], "https://booth.pm/ja/items/100")
            self.assertEqual(entry["state"], "downloaded")
            self.assertIn("ダウンロード済み", entry["reason"])
            self.assertIn("再同期", entry["next_action"])
            self.assertTrue(entry["reserved_at_utc"])

            loaded = json.loads(queue_path.read_text(encoding="utf-8"))
            self.assertEqual(loaded["unfetched_registered"][0]["name"], "Keep Me")
            self.assertEqual(loaded["free_candidates"][0]["product_id"], "888")
            self.assertEqual(loaded["summary"]["unfetched_registered_total"], 1)
            self.assertEqual(loaded["summary"]["custom_field"], "keep")
            self.assertEqual(loaded["summary"]["reserved_downloads_total"], 1)
            self.assertEqual(loaded["summary"]["reserved_downloads_waiting"], 0)
            self.assertEqual(loaded["summary"]["reserved_downloads_needs_repair"], 0)
            self.assertEqual(loaded["summary"]["reserved_downloads_downloaded"], 1)

            pending = kaihen.reserve_download(booth, data, "https://booth.pm/ja/items/200", metadata=metadata)
            self.assertEqual(pending["entry"]["state"], "needs_repair")
            self.assertEqual(pending["entry"]["title"], "BOOTH商品 200")
            self.assertIn(".unitypackage", pending["entry"]["reason"])
            waiting = kaihen.reserve_download(booth, data, "https://booth.pm/ja/items/300", title="Outfit 300", metadata=metadata)
            self.assertEqual(waiting["entry"]["state"], "waiting_for_download")
            self.assertIn("まだダウンロード", waiting["entry"]["reason"])

            # Re-reserving preserves the previous title when omitted and never duplicates rows.
            again = kaihen.reserve_download(booth, data, "https://booth.pm/en/items/100/", metadata=metadata)
            self.assertEqual(again["entry"]["title"], "Dress 100")
            loaded = json.loads(queue_path.read_text(encoding="utf-8"))
            reserved = loaded["reserved_downloads"]
            self.assertEqual([row["product_id"] for row in reserved], ["100", "200", "300"])
            self.assertEqual(
                [(row["product_id"], row["state"]) for row in reserved],
                [("100", "downloaded"), ("200", "needs_repair"), ("300", "waiting_for_download")],
            )
            self.assertEqual(loaded["summary"]["reserved_downloads_total"], 3)
            self.assertEqual(loaded["summary"]["reserved_downloads_waiting"], 1)
            self.assertEqual(loaded["summary"]["reserved_downloads_needs_repair"], 1)
            self.assertEqual(loaded["summary"]["reserved_downloads_downloaded"], 1)

            # Sync queue rebuild preserves reservations and keeps the stored unfetched data fresh.
            rebuilt = kaihen.write_download_queue(booth, data, {}, metadata=metadata)
            self.assertEqual([row["product_id"] for row in rebuilt["reserved_downloads"]], ["100", "200", "300"])
            self.assertEqual([row["product_id"] for row in rebuilt["unfetched_registered"]], ["300", "200"])

            # Invalid URL is rejected without touching the existing queue file.
            before = queue_path.read_bytes()
            with self.assertRaises(ValueError):
                kaihen.reserve_download(booth, data, "https://example.com/ja/items/1", metadata=metadata)
            self.assertEqual(queue_path.read_bytes(), before)

    def test_reserve_download_never_touches_network_browser_or_subprocess(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            data = root / "unity" / "Library" / "KaihenFactory"
            booth.mkdir(parents=True)
            data.mkdir(parents=True)
            metadata = {"b500": {"product_id": "500", "name": "Local Only", "product_type": "3D衣装"}}
            forbidden = AssertionError("reserve_download must stay local and never access network/browser/subprocess")
            with (
                mock.patch("urllib.request.urlopen", side_effect=forbidden),
                mock.patch("http.client.HTTPConnection.request", side_effect=forbidden),
                mock.patch("socket.create_connection", side_effect=forbidden),
                mock.patch("subprocess.Popen", side_effect=forbidden),
                mock.patch("subprocess.run", side_effect=forbidden),
                mock.patch("webbrowser.open", side_effect=forbidden),
            ):
                result = kaihen.reserve_download(
                    booth,
                    data,
                    "https://booth.pm/ja/items/500",
                    title="Local Only",
                    metadata=metadata,
                )
                self.assertEqual(result["entry"]["state"], "waiting_for_download")
                self.assertEqual(kaihen.parse_booth_item_url("https://booth.pm/ja/items/500")[0], "500")
            self.assertEqual([p.name for p in data.iterdir()], ["download-queue.json"])

    def test_background_sync_busy_noop_on_unity_lockfile(self):
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            db_dir = root / "db"
            vault = root / "vault"
            booth.mkdir()
            (unity / "Temp").mkdir(parents=True)
            (unity / "Temp" / "UnityLockfile").write_bytes(b"")

            buf = StringIO()
            with (
                mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, vault)),
                mock.patch.object(kaihen, "_unity_project_is_open", return_value=True),
                mock.patch.object(kaihen, "_running_blocking_processes", return_value=[]),
                mock.patch.object(kaihen, "refresh_locked") as mock_refresh,
                mock.patch.object(sys, "stdout", buf),
            ):
                rc = kaihen.main(["background-sync"])
            self.assertEqual(rc, 0)
            self.assertIn("noop: busy", buf.getvalue())
            mock_refresh.assert_not_called()
            self.assertFalse((unity / "Library" / "KaihenFactory" / "writer.lock").exists())

    def test_background_sync_recovers_stale_unity_lockfile_without_process(self):
        from io import StringIO

        if sys.platform != "win32":
            self.skipTest("Windows lockfile handle probe")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            db_dir = root / "db"
            vault = root / "vault"
            booth.mkdir()
            (unity / "Temp").mkdir(parents=True)
            lockfile = unity / "Temp" / "UnityLockfile"
            lockfile.write_bytes(b"")

            buf = StringIO()
            with (
                mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, vault)),
                mock.patch.object(
                    kaihen.unity_lock,
                    "_windows_unity_process_state",
                    return_value="not_running",
                ),
                mock.patch.object(kaihen, "_running_blocking_processes", return_value=[]),
                mock.patch.object(kaihen, "refresh_locked") as mock_refresh,
                mock.patch.object(sys, "stdout", buf),
            ):
                rc = kaihen.main(["background-sync"])
            self.assertEqual(rc, 0)
            self.assertNotIn("noop: busy", buf.getvalue())
            self.assertIn("KAIHEN_SYNC_COMPLETE", buf.getvalue())
            mock_refresh.assert_called_once()
            self.assertFalse(lockfile.exists())

    def test_background_sync_busy_noop_on_running_process(self):
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            db_dir = root / "db"
            vault = root / "vault"
            booth.mkdir()
            unity.mkdir()

            buf = StringIO()
            with (
                mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, vault)),
                mock.patch.object(kaihen, "_running_blocking_processes", return_value=["kaihenfactory.exe"]),
                mock.patch.object(kaihen, "refresh_locked") as mock_refresh,
                mock.patch.object(sys, "stdout", buf),
            ):
                rc = kaihen.main(["background-sync"])
            self.assertEqual(rc, 0)
            self.assertIn("noop: busy", buf.getvalue())
            self.assertIn("kaihenfactory.exe", buf.getvalue())
            mock_refresh.assert_not_called()
            self.assertFalse((unity / "Library" / "KaihenFactory" / "writer.lock").exists())

    def test_background_sync_busy_noop_on_writer_lock(self):
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            db_dir = root / "db"
            vault = root / "vault"
            booth.mkdir()
            unity.mkdir()

            buf = StringIO()
            with (
                mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, vault)),
                mock.patch.object(kaihen, "_running_blocking_processes", return_value=[]),
                mock.patch.object(kaihen, "writer_lock", side_effect=kaihen.WriterBusy(owner={"pid": 9999, "command": "refresh-catalog"}, alive=True)),
                mock.patch.object(kaihen, "refresh_locked") as mock_refresh,
                mock.patch.object(sys, "stdout", buf),
            ):
                rc = kaihen.main(["background-sync"])
            self.assertEqual(rc, 0)
            self.assertIn("noop: busy", buf.getvalue())
            mock_refresh.assert_not_called()

    def test_background_sync_runs_refresh_when_idle(self):
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            db_dir = root / "db"
            vault = root / "vault"
            booth.mkdir()
            unity.mkdir()

            buf = StringIO()
            with (
                mock.patch.object(kaihen, "paths", return_value=(booth, unity, db_dir, vault)),
                mock.patch.object(kaihen, "_running_blocking_processes", return_value=[]),
                mock.patch.object(kaihen, "refresh_locked") as mock_refresh,
                mock.patch.object(sys, "stdout", buf),
            ):
                rc = kaihen.main(["background-sync"])
            self.assertEqual(rc, 0)
            mock_refresh.assert_called_once()
            self.assertIn("KAIHEN_SYNC_COMPLETE", buf.getvalue())

    def test_build_windows_task_xml_is_valid_hidden_logon_and_hourly(self):
        import xml.etree.ElementTree as ET

        xml_text = kaihen.build_windows_task_xml(
            repo_root=Path(r"C:\Work\Kaihen's Factory"),
            mise_bin=Path(r"C:\Tools\mise.exe"),
            uv_bin=Path(r"C:\Tools\uv.exe"),
            user_id=r"DESKTOP\tester",
            interval_minutes=60,
            start_boundary="2026-12-13T23:00:00",
        )
        root = ET.fromstring(xml_text)
        ns = {"t": "http://schemas.microsoft.com/windows/2004/02/mit/task"}
        self.assertEqual(root.findtext(".//t:LogonTrigger/t:Repetition/t:Interval", namespaces=ns), "PT60M")
        self.assertEqual(root.findtext(".//t:LogonTrigger/t:UserId", namespaces=ns), r"DESKTOP\tester")
        self.assertEqual(root.findtext(".//t:TimeTrigger/t:Repetition/t:Interval", namespaces=ns), "PT60M")
        self.assertEqual(root.findtext(".//t:Principal/t:RunLevel", namespaces=ns), "LeastPrivilege")
        self.assertEqual(root.findtext(".//t:Settings/t:MultipleInstancesPolicy", namespaces=ns), "IgnoreNew")
        self.assertEqual(root.findtext(".//t:Settings/t:Hidden", namespaces=ns), "true")
        args = root.findtext(".//t:Actions/t:Exec/t:Arguments", namespaces=ns)
        self.assertEqual(root.findtext(".//t:Actions/t:Exec/t:Command", namespaces=ns), "conhost.exe")
        self.assertTrue(args.startswith("--headless powershell.exe "))
        self.assertIn("-WindowStyle Hidden", args)
        self.assertIn("run background-sync", args)
        self.assertIn("Kaihen''s Factory", args)

    def test_outfit_suggestion_cards_sql_handles_multi_prefab_and_multi_route_mochifitter(self):
        import duckdb

        with duckdb.connect(":memory:") as db:
            db.execute("""
                create table main.mart_combinations (
                    avatar_product_key varchar,
                    item_product_key varchar,
                    compatibility_tier varchar,
                    compatibility_label varchar,
                    used_before boolean,
                    fit_mode varchar,
                    source_character varchar,
                    target_character varchar,
                    profile_id varchar,
                    item_prefab_guid varchar,
                    item_package_source varchar,
                    item_package_sha256 varchar,
                    mochifitter_profiles_owned boolean,
                    source_profile_free boolean,
                    target_profile_free boolean,
                    evidence varchar
                )
            """)
            rows = [
                # Multi-prefab convertible outfit with owned profiles (3 prefabs -> route is NULL, default_route is owned)
                ("local:av1", "local:multi_owned", "convertible", "変換可能", False, "mochifitter", "shinano", "milltina", "520->232", "bbbb" * 8, "pkg/swim_b.unitypackage", "2" * 64, True, True, True, "MochiFitter変換可能 (しなの → ミルティナ, Profile #520→#232)"),
                ("local:av1", "local:multi_owned", "convertible", "変換可能", False, "mochifitter", "shinano", "milltina", "520->232", "aaaa" * 8, "pkg/swim_a.unitypackage", "1" * 64, True, True, True, "MochiFitter変換可能 (しなの → ミルティナ, Profile #520→#232)"),
                ("local:av1", "local:multi_owned", "convertible", "変換可能", False, "mochifitter", "shinano", "milltina", "520->232", "cccc" * 8, "pkg/swim_c.unitypackage", "3" * 64, True, True, True, "MochiFitter変換可能 (しなの → ミルティナ, Profile #520→#232)"),
                # Multi-route convertible outfit mixing an unowned route (alphabetically earlier) and an owned route
                ("local:av1", "local:mixed_routes", "convertible", "変換可能", False, "mochifitter", "aoi", "milltina", "100->232", "1111" * 8, "pkg/a.unitypackage", "4" * 64, False, False, True, "MochiFitter変換可能 (アオイ → ミルティナ, Profile #100→#232)"),
                ("local:av1", "local:mixed_routes", "convertible", "変換可能", False, "mochifitter", "shinano", "milltina", "520->232", "2222" * 8, "pkg/b.unitypackage", "5" * 64, True, True, True, "MochiFitter変換可能 (しなの → ミルティナ, Profile #520→#232)"),
                # Single-route convertible outfit (route populated & backward-compatible)
                ("local:av1", "local:single_owned", "convertible", "変換可能", False, "mochifitter", "shinano", "milltina", "520->232", "3333" * 8, "pkg/s.unitypackage", "6" * 64, True, True, True, "MochiFitter変換可能 (しなの → ミルティナ, Profile #520→#232)"),
                # Multi-prefab convertible outfit with unowned paid profiles
                ("local:av1", "local:multi_unowned", "convertible", "変換可能", False, "mochifitter", "kikyo", "milltina", "400->232", "4444" * 8, "pkg/u1.unitypackage", "7" * 64, False, False, False, "MochiFitter変換可能 (桔梗 → ミルティナ, Profile #400→#232)"),
                ("local:av1", "local:multi_unowned", "convertible", "変換可能", False, "mochifitter", "kikyo", "milltina", "400->232", "5555" * 8, "pkg/u2.unitypackage", "8" * 64, False, False, False, "MochiFitter変換可能 (桔梗 → ミルティナ, Profile #400→#232)"),
            ]
            db.executemany(
                "insert into main.mart_combinations values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                rows,
            )
            cursor = db.execute(kaihen.OUTFIT_SUGGESTION_CARDS_SQL)
            columns = [c[0] for c in cursor.description]
            cards = {row["item_product_key"]: row for row in (dict(zip(columns, r)) for r in cursor.fetchall())}

        # Multi-prefab owned: route stays None for backward compat, profiles_owned=True, deterministic default_route & evidence kept.
        multi_owned = cards["local:multi_owned"]
        self.assertIsNone(multi_owned["route"])
        self.assertEqual(multi_owned["route_count"], 3)
        self.assertTrue(multi_owned["profiles_owned"])
        self.assertTrue(multi_owned["profiles_free"])
        self.assertEqual(multi_owned["default_route"]["prefab"]["guid"], "aaaa" * 8)
        self.assertEqual(multi_owned["default_route"]["prefab"]["source"], "pkg/swim_a.unitypackage")
        self.assertTrue(multi_owned["default_route"]["profiles_owned"])
        self.assertIn("Profile #520→#232", multi_owned["evidence"])

        # Mixed routes: owned route beats alphabetically-earlier unowned route.
        mixed = cards["local:mixed_routes"]
        self.assertIsNone(mixed["route"])
        self.assertEqual(mixed["route_count"], 2)
        self.assertTrue(mixed["profiles_owned"])
        self.assertTrue(mixed["profiles_free"])
        self.assertEqual(mixed["default_route"]["source_character"], "shinano")
        self.assertEqual(mixed["default_route"]["profile_id"], "520->232")
        self.assertTrue(mixed["default_route"]["profiles_owned"])
        self.assertIn("しなの → ミルティナ", mixed["evidence"])

        # Single-route: route populated and matches default_route.
        single = cards["local:single_owned"]
        self.assertIsNotNone(single["route"])
        self.assertEqual(single["route_count"], 1)
        self.assertEqual(single["route"], single["default_route"])
        self.assertTrue(single["profiles_owned"])

        # Multi-prefab unowned: profiles_owned=False, profiles_free=False, evidence kept.
        multi_unowned = cards["local:multi_unowned"]
        self.assertIsNone(multi_unowned["route"])
        self.assertEqual(multi_unowned["route_count"], 2)
        self.assertFalse(multi_unowned["profiles_owned"])
        self.assertFalse(multi_unowned["profiles_free"])
        self.assertFalse(multi_unowned["default_route"]["profiles_owned"])
        self.assertIn("Profile #400→#232", multi_unowned["evidence"])


class StandaloneRuntimeTests(unittest.TestCase):
    def test_initialize_unity_downloads_template_zip_without_git(self):
        import io
        import stat
        import urllib.request
        import zipfile
        from io import StringIO

        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as zf:
            prefix = f"template-avatar-{kaihen.TEMPLATE_REV}"
            zf.writestr(f"{prefix}/ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 2022.3.22f1\n")
            zf.writestr(f"{prefix}/Packages/vpm-manifest.json", '{"dependencies": {}}\n')
            zf.writestr(f"{prefix}/Assets/Sample.txt", "ok\n")
            zf.writestr(f"{prefix}/README.md", "ignored\n")
        good_zip = buf.getvalue()

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "KaihenFactory" / "default"
            with (
                mock.patch.object(urllib.request, "urlopen", return_value=io.BytesIO(good_zip)),
                mock.patch.object(kaihen.subprocess, "run") as mock_run,
            ):
                kaihen.initialize_unity(unity)
            mock_run.assert_not_called()
            self.assertTrue((unity / "ProjectSettings" / "ProjectVersion.txt").is_file())
            self.assertTrue((unity / "Packages" / "vpm-manifest.json").is_file())
            self.assertTrue((unity / "Assets" / "Sample.txt").is_file())
            self.assertFalse((unity / "README.md").exists())
            meta = json.loads((unity / ".kaihenfactory" / "project.json").read_text(encoding="utf-8"))
            self.assertEqual(meta["template"], kaihen.TEMPLATE_REV)

            # Traversal and symlink entries inside template archive must fail closed.
            bad_trav = root / "trav.zip"
            with zipfile.ZipFile(bad_trav, "w") as zf:
                zf.writestr("root/Assets/../escape.txt", "nope")
            with self.assertRaises(ValueError):
                kaihen._extract_template_zip(bad_trav, root / "out_trav")

            bad_link = root / "link.zip"
            with zipfile.ZipFile(bad_link, "w") as zf:
                zi = zipfile.ZipInfo("root/Assets/sym")
                zi.external_attr = (stat.S_IFLNK | 0o777) << 16
                zf.writestr(zi, "target")
            with self.assertRaises(ValueError):
                kaihen._extract_template_zip(bad_link, root / "out_link")

            # Silence unused StringIO warning if not needed.
            _ = StringIO

    def test_check_setup_emits_progress_to_stderr_and_keeps_stdout_json(self):
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            data = unity / "Library" / "KaihenFactory"
            (unity / "Packages").mkdir(parents=True)
            (unity / "ProjectSettings").mkdir(parents=True)
            data.mkdir(parents=True)
            fake_editor = root / "Unity.exe"
            fake_editor.write_text("stub", encoding="utf-8")
            with (
                mock.patch.object(kaihen, "vpm_missing", return_value=[]),
                mock.patch.object(kaihen, "editor", return_value=fake_editor),
                mock.patch.object(kaihen, "check_platform_support", return_value={"windows": True, "quest": False, "ios": False}),
                mock.patch.object(kaihen, "deploy") as mock_deploy,
            ):
                buf = StringIO()
                err = StringIO()
                with mock.patch.object(sys, "stdout", buf), mock.patch.object(sys, "stderr", err):
                    ok = kaihen.run_check_setup(unity, data, fix=False)
                self.assertTrue(ok)
                payload = json.loads(buf.getvalue())
                self.assertTrue(payload["ok"])
                self.assertNotIn("KAIHEN_PROGRESS:", buf.getvalue())
                for step in range(1, 6):
                    self.assertIn(f"KAIHEN_PROGRESS: ({step}/5)", err.getvalue())
                mock_deploy.assert_not_called()

                buf_fix = StringIO()
                err_fix = StringIO()
                with mock.patch.object(sys, "stdout", buf_fix), mock.patch.object(sys, "stderr", err_fix):
                    ok_fix = kaihen.run_check_setup(unity, data, fix=True)
                self.assertTrue(ok_fix)
                json.loads(buf_fix.getvalue())
                self.assertNotIn("KAIHEN_PROGRESS:", buf_fix.getvalue())
                self.assertIn(
                    "KAIHEN_PROGRESS: (2/5) VPM依存とUnityパッケージを自動修復中...",
                    err_fix.getvalue(),
                )
                mock_deploy.assert_called_once_with(unity, data, progress_prefix="(2/5)")

    def test_run_check_setup_preinit_when_booth_root_unset(self):
        from io import StringIO

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_ed = root / "Unity.exe"
            fake_ed.write_text("stub", encoding="utf-8")
            with (
                mock.patch.object(kaihen, "ROOT", root),
                mock.patch.object(kaihen, "_find_unity_executable", return_value=fake_ed),
                mock.patch.object(kaihen, "check_platform_support", return_value={"windows": True, "quest": False, "ios": False}),
                mock.patch.object(kaihen.shutil, "which", return_value="C:/Tools/vrc-get.exe"),
            ):
                buf = StringIO()
                err = StringIO()
                with mock.patch.object(sys, "stdout", buf), mock.patch.object(sys, "stderr", err):
                    ok = kaihen.run_check_setup_preinit()
                self.assertFalse(ok)
                payload = json.loads(buf.getvalue())
                self.assertFalse(payload["workspace_initialized"])
                self.assertFalse(payload["booth_root_configured"])
                self.assertTrue(payload["vrc_get_available"])
                self.assertEqual(payload["unity_editor"], str(fake_ed))
                self.assertTrue(payload["platform_support"]["windows"])
                self.assertNotIn("KAIHEN_PROGRESS:", buf.getvalue())
                self.assertIn("KAIHEN_PROGRESS: (1/2)", err.getvalue())
                self.assertIn("KAIHEN_PROGRESS: (2/2)", err.getvalue())

    def test_vpm_core_vs_conditional_and_gesture_manager_excluded(self):
        pkg_json = json.loads((Path(__file__).resolve().parents[1] / "unity" / "package.json").read_text(encoding="utf-8"))
        core_deps = pkg_json["vpmDependencies"]
        cond_deps = pkg_json["kaihenConditionalVpmDependencies"]

        self.assertNotIn("vrchat.blackstartx.gesture-manager", core_deps)
        self.assertNotIn("vrchat.blackstartx.gesture-manager", cond_deps)
        self.assertIn("dev.limitex.avatar-compressor", core_deps)
        self.assertEqual(core_deps.get("jp.suzuryg.face-emo"), "1.7.0")
        self.assertEqual(
            set(cond_deps),
            {"com.vrcfury.vrcfury", "com.github.kurotu.vrc-quest-tools"},
        )
        for cond_id in cond_deps:
            self.assertNotIn(cond_id, core_deps)
        self.assertIn(
            "https://suzuryg.github.io/vpm-repos/vpm.json",
            kaihen.CORE_VPM_REPOSITORIES,
        )
        self.assertNotIn(
            "https://suzuryg.github.io/vpm-repos/vpm.json",
            kaihen.CONDITIONAL_VPM_REPOSITORIES.values(),
        )

        self.assertEqual(kaihen.required_conditional_vpm({"platforms": ["windows"]}, {}), [])
        self.assertEqual(
            kaihen.required_conditional_vpm(
                {"platforms": ["windows"]},
                {
                    "avatar_meta": {"has_vrcfury": False, "renderer_nodes": [], "asset_paths": []},
                    "items_meta": [{"has_vrcfury": False, "renderer_nodes": ["FaceEmoLauncherComponent"], "asset_paths": []}],
                },
            ),
            [],
        )
        self.assertEqual(
            kaihen.required_conditional_vpm(
                {"platforms": ["windows", "quest"]},
                {
                    "avatar_meta": {"has_vrcfury": True, "renderer_nodes": [], "asset_paths": []},
                    "items_meta": [{"has_vrcfury": False, "renderer_nodes": ["FaceEmoLauncherComponent"], "asset_paths": []}],
                },
            ),
            ["com.github.kurotu.vrc-quest-tools", "com.vrcfury.vrcfury"],
        )

        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp) / "unity"
            (unity / "Packages").mkdir(parents=True)
            (unity / ".kaihenfactory").mkdir(parents=True)
            (unity / ".kaihenfactory" / "project.json").write_text('{"template": true}', encoding="utf-8")
            core_expected, _ = kaihen.vpm_package_specs()
            locked = {k: {"version": v} for k, v in core_expected.items()}
            for k in core_expected:
                (unity / "Packages" / k).mkdir(parents=True)
                (unity / "Packages" / k / "package.json").write_text("{}", encoding="utf-8")
            (unity / "Packages" / "vpm-manifest.json").write_text(json.dumps({"locked": locked}), encoding="utf-8")

            with mock.patch.object(kaihen, "vrc_get") as mock_vrc_get:
                kaihen.resolve_vpm(unity)
                mock_vrc_get.assert_not_called()

                added_repos = []
                def fake_vrc_get(_unity, *args, check=True):
                    if args[:2] == ("repo", "list"):
                        return (0, "")
                    if args[:2] == ("repo", "add"):
                        added_repos.append(args[2])
                        return (0, "")
                    if args[:1] == ("resolve",):
                        for pkg_id, ver in cond_deps.items():
                            if pkg_id == "com.github.kurotu.vrc-quest-tools":
                                locked[pkg_id] = {"version": ver}
                                (unity / "Packages" / pkg_id).mkdir(parents=True, exist_ok=True)
                                (unity / "Packages" / pkg_id / "package.json").write_text("{}", encoding="utf-8")
                        (unity / "Packages" / "vpm-manifest.json").write_text(json.dumps({"locked": locked}), encoding="utf-8")
                        return (0, "")
                    return (0, "")

                mock_vrc_get.side_effect = fake_vrc_get
                kaihen.resolve_vpm(unity, extra_packages=["com.github.kurotu.vrc-quest-tools"])
                self.assertIn("https://kurotu.github.io/vpm-repos/vpm.json", added_repos)
                self.assertIn("https://suzuryg.github.io/vpm-repos/vpm.json", added_repos)
                self.assertNotIn("https://vcc.vrcfury.com/", added_repos)

            # Fresh managed workspace missing the core FaceEmo package installs it
            # and ensures the FaceEmo VPM repository is registered.
            with tempfile.TemporaryDirectory() as tmp:
                unity = Path(tmp) / "unity"
                (unity / "Packages").mkdir(parents=True)
                (unity / ".kaihenfactory").mkdir(parents=True)
                (unity / ".kaihenfactory" / "project.json").write_text('{"template": true}', encoding="utf-8")
                core_expected, _ = kaihen.vpm_package_specs()
                locked = {k: {"version": v} for k, v in core_expected.items() if k != "jp.suzuryg.face-emo"}
                for k in locked:
                    (unity / "Packages" / k).mkdir(parents=True)
                    (unity / "Packages" / k / "package.json").write_text("{}", encoding="utf-8")
                (unity / "Packages" / "vpm-manifest.json").write_text(
                    json.dumps({"locked": locked}), encoding="utf-8"
                )
                added_repos = []
                dependencies = []

                def fake_resolve(_unity, *args, check=True):
                    if args[:2] == ("repo", "list"):
                        return (0, "")
                    if args[:2] == ("repo", "add"):
                        added_repos.append(args[2])
                        return (0, "")
                    if args[:1] == ("resolve",):
                        manifest = json.loads((unity / "Packages" / "vpm-manifest.json").read_text(encoding="utf-8"))
                        dependencies.extend(manifest.get("dependencies", {}).keys())
                        for pkg_id, ver in core_expected.items():
                            manifest.setdefault("locked", {})[pkg_id] = {"version": ver}
                            (unity / "Packages" / pkg_id).mkdir(parents=True, exist_ok=True)
                            (unity / "Packages" / pkg_id / "package.json").write_text("{}", encoding="utf-8")
                        (unity / "Packages" / "vpm-manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
                        return (0, "")
                    return (0, "")

                with mock.patch.object(kaihen, "vrc_get", side_effect=fake_resolve):
                    kaihen.resolve_vpm(unity)
                self.assertIn("jp.suzuryg.face-emo", dependencies)
                self.assertIn("https://suzuryg.github.io/vpm-repos/vpm.json", added_repos)


class ProposalActionableFormulaTests(unittest.TestCase):
    def test_actionable_now_matches_item_208_contract(self):
        self.assertTrue(kaihen.proposal_actionable_now(True, False, False))
        self.assertTrue(kaihen.proposal_actionable_now(True, True, False))
        self.assertTrue(kaihen.proposal_actionable_now(False, True, True))
        self.assertFalse(kaihen.proposal_actionable_now(False, False, False))
        self.assertFalse(kaihen.proposal_actionable_now(False, False, True))
        self.assertFalse(kaihen.proposal_actionable_now(False, True, False))
        self.assertTrue(kaihen.proposal_conversion_prepared(True, True))
        self.assertFalse(kaihen.proposal_conversion_prepared(False, True))

    def test_mochifitter_package_downloaded_is_not_installed_status(self):
        self.assertEqual(kaihen.mochifitter_status_label(True, True), "installed")
        self.assertEqual(kaihen.mochifitter_status_label(False, True), "downloaded")
        self.assertEqual(kaihen.mochifitter_status_label(False, False), "missing")
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            booth = root / "booth"
            booth.mkdir()
            (root / "config.json").write_text(
                json.dumps({
                    "paths": {"BOOTH_ROOT": str(booth)},
                    "booth_library_db": str(root / "missing-booth-metadata.db"),
                }),
                encoding="utf-8",
            )
            with mock.patch.object(kaihen, "ROOT", root):
                self.assertFalse(kaihen.mochifitter_package_downloaded(None))
                (booth / "MochiFitter_v2.zip").write_bytes(b"pkg")
                self.assertTrue(kaihen.mochifitter_package_downloaded(None))


if __name__ == "__main__":
    unittest.main()
