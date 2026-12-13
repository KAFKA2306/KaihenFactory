import json
import subprocess
import sys
import tempfile
import unittest
import uuid
from pathlib import Path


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
        self.assertIn("--selection-id", result.stdout)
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
                self.assertIn(f"pid={holder_pid} (running)", str(busy))
                self.assertIn("command=refresh-catalog", str(busy))
            finally:
                release_file.write_text("go", encoding="utf-8")
                proc.wait(timeout=10)
            self.assertEqual(proc.returncode, 0)
            self.assertEqual(lock_path.stat().st_size, 1)
            with kaihen.writer_lock(lock_path, command="check-setup"):
                self.assertGreater(lock_path.stat().st_size, 1)
            self.assertEqual(lock_path.stat().st_size, 1)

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


if __name__ == "__main__":
    unittest.main()
