import io
import json
import sys
import tempfile
import unittest
import uuid
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SRC_PKG = ROOT / "src" / "kaihenfactory"
if str(SRC_PKG) not in sys.path:
    sys.path.insert(0, str(SRC_PKG))

import kaihen  # noqa: E402
import unitypackage  # noqa: E402


class LifecycleHygieneTests(unittest.TestCase):
    def test_light_limit_changer_upstream_crash_doc_is_linked_from_support(self):
        doc = ROOT / "docs" / "light-limit-changer-batchmode-crash.md"
        support = (ROOT / "SUPPORT.md").read_text(encoding="utf-8")
        self.assertTrue(doc.is_file())
        self.assertIn("docs/light-limit-changer-batchmode-crash.md", support)
        text = doc.read_text(encoding="utf-8")
        for expected in (
            "io.github.azukimochi.light-limit-changer",
            "1.14.4",
            "99d564dc03bc7412064a94708ee8e008d1f764d5ec62ba2e40eeeb9b7b4ac9b0",
            "Editor/Utils.cs:13",
            "EditorStyles.foldout",
            "UUM-3423",
            "上流への引き継ぎ",
        ):
            self.assertIn(expected, text)

    def test_invalid_create_selection_is_rejected_before_lock_refresh_or_recovery(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            db_dir = root / "db"
            target = root / "vault"
            for path in (booth, unity, db_dir, target):
                path.mkdir()
            reqs = unity / ".kaihenfactory" / "requests"
            reqs.mkdir(parents=True)
            stale_id = str(uuid.uuid4())
            cancelled = {
                "selection_id": stale_id,
                "decision": "cancelled",
                "avatar_name": "Cancelled",
            }
            (reqs / f"{stale_id}.json").write_text(
                json.dumps(cancelled), encoding="utf-8"
            )
            data = unity / "Library" / "KaihenFactory"
            data.mkdir(parents=True)
            active = data / "active-attempt.json"
            active_payload = json.dumps({"attempt_id": str(uuid.uuid4()), "sentinel": True})
            active.write_text(active_payload, encoding="utf-8")

            err = io.StringIO()
            with (
                mock.patch.object(
                    kaihen, "paths", return_value=(booth, unity, db_dir, target)
                ),
                mock.patch.object(
                    kaihen, "refresh_locked", side_effect=AssertionError("must not refresh")
                ),
                mock.patch.object(
                    kaihen, "writer_lock", side_effect=AssertionError("must not lock")
                ),
                redirect_stderr(err),
                redirect_stdout(io.StringIO()),
            ):
                rc = kaihen.main(
                    ["create-avatar", "--selection-id", stale_id, "--unity-only"]
                )
            self.assertEqual(rc, 2)
            self.assertIn("stopped:", err.getvalue())
            self.assertIn("指定された有効な改変予約が見つかりません", err.getvalue())
            self.assertFalse((data / "writer.lock").exists())

            err_bad = io.StringIO()
            with (
                mock.patch.object(
                    kaihen, "paths", return_value=(booth, unity, db_dir, target)
                ),
                mock.patch.object(
                    kaihen, "refresh_locked", side_effect=AssertionError("must not refresh")
                ),
                redirect_stderr(err_bad),
                redirect_stdout(io.StringIO()),
            ):
                rc_bad = kaihen.main(
                    ["create-avatar", "--selection-id", "not-a-uuid", "--unity-only"]
                )
            self.assertEqual(rc_bad, 2)
            self.assertIn("stopped:", err_bad.getvalue())

            # Direct run() must fail closed without recovering the active attempt.
            err_run = io.StringIO()
            with redirect_stderr(err_run), redirect_stdout(io.StringIO()):
                ok = kaihen.run(
                    booth,
                    unity,
                    data,
                    lambda _g: [],
                    lambda _s, _h: [],
                    lambda _r: None,
                    selection_ids=[stale_id],
                    unity_only=True,
                )
            self.assertFalse(ok)
            self.assertIn("指定された有効な改変予約が見つかりません", err_run.getvalue())
            self.assertEqual(active.read_text(encoding="utf-8"), active_payload)

    def test_orphan_previews_removed_only_without_result(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            sid = str(uuid.uuid4())
            preview_dir = unity / ".kaihenfactory" / "previews" / sid
            preview_dir.mkdir(parents=True)
            for angle in ("front", "diagonal", "back", "feet"):
                (preview_dir / f"{angle}.png").write_bytes(b"preview")
            (preview_dir / "keep.png").write_bytes(b"unmanaged")
            result_path = unity / ".kaihenfactory" / "results" / f"{sid}.json"
            result_path.parent.mkdir(parents=True)

            self.assertTrue(kaihen.cleanup_orphan_previews(unity, sid, result_path))
            for angle in ("front", "diagonal", "back", "feet"):
                self.assertFalse((preview_dir / f"{angle}.png").exists())
            self.assertTrue((preview_dir / "keep.png").is_file())

            result_path.write_text("{}", encoding="utf-8")
            for angle in ("front", "diagonal", "back", "feet"):
                (preview_dir / f"{angle}.png").write_bytes(b"preview")
            self.assertFalse(kaihen.cleanup_orphan_previews(unity, sid, result_path))
            for angle in ("front", "diagonal", "back", "feet"):
                self.assertTrue((preview_dir / f"{angle}.png").is_file())

            # A precheck/prerequisite stop with no result cleans its orphan previews.
            for angle in ("front", "diagonal", "back", "feet"):
                (preview_dir / f"{angle}.png").write_bytes(b"preview")
            result_path.unlink()
            reqs = unity / ".kaihenfactory" / "requests"
            reqs.mkdir(parents=True, exist_ok=True)
            (reqs / f"{sid}.json").write_text(
                json.dumps({"selection_id": sid, "decision": "accepted"}),
                encoding="utf-8",
            )
            data = unity / "Library" / "KaihenFactory"
            data.mkdir(parents=True)
            with redirect_stderr(io.StringIO()), redirect_stdout(io.StringIO()):
                ok = kaihen.run(
                    root / "booth",
                    unity,
                    data,
                    lambda _g: [],
                    lambda _s, _h: [],
                    lambda _r: None,
                    selection_ids=[sid],
                    unity_only=True,
                )
            self.assertFalse(ok)
            for angle in ("front", "diagonal", "back", "feet"):
                self.assertFalse((preview_dir / f"{angle}.png").exists())

    def _installed_item(self, unity):
        asset = unity / "Assets" / "Existing.prefab"
        asset.parent.mkdir(parents=True, exist_ok=True)
        (unity / "Packages").mkdir(parents=True, exist_ok=True)
        asset.write_text("prefab", encoding="utf-8")
        guid = "a" * 32
        (unity / "Assets" / "Existing.prefab.meta").write_text(
            f"fileFormatVersion: 2\nguid: {guid}\n", encoding="utf-8"
        )
        return {
            "prefab_guid": guid,
            "cache_key": "existing",
            "source": "unused",
            "sha256": "0" * 64,
        }

    def _owned_inspection_fixture(self, unity, scratch):
        inspect_root = unity / "Assets" / "__KaihenInspect__"
        tag = inspect_root / "run_tag"
        tag.mkdir(parents=True)
        files = [
            inspect_root / "run_tag.meta",
            tag / "Avatar.prefab",
            tag / "Avatar.prefab.meta",
        ]
        for path in files:
            path.write_text("owned", encoding="utf-8")
        meta = unity / "Assets" / "__KaihenInspect__.meta"
        meta.write_text(
            "fileFormatVersion: 2\nguid: 11111111111111111111111111111111\n"
            "folderAsset: yes\nDefaultImporter:\n  externalObjects: {}\n",
            encoding="utf-8",
        )
        marker = scratch / unitypackage.INSPECT_MARKER_NAME
        marker.write_text(
            json.dumps(
                {
                    "schema_version": 1,
                    "unity_project": unitypackage._inspect_unity_key(unity),
                    "root": unitypackage.INSPECT_ROOT_REL,
                    "root_meta": unitypackage.INSPECT_ROOT_META_REL,
                    "created_root": True,
                    "created_root_meta": True,
                    "files": [
                        path.relative_to(unity).as_posix() for path in files
                    ],
                    "dirs": [tag.relative_to(unity).as_posix()],
                }
            ),
            encoding="utf-8",
        )
        return inspect_root, tag, files, meta, marker

    def test_inspect_staging_recovers_marked_owned_assets_and_preserves_unmanaged(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            unity = root / "unity"
            scratch = unity / "Library" / "KaihenFactory"
            scratch.mkdir(parents=True)
            item = self._installed_item(unity)
            inspect_root, tag, files, meta, marker = self._owned_inspection_fixture(
                unity, scratch
            )
            with unitypackage.stage_prefab_inspection_closures(
                root / "booth", unity, [item], scratch_dir=scratch
            ) as staged:
                self.assertEqual(staged, {"existing": "Assets/Existing.prefab"})
            self.assertFalse(inspect_root.exists())
            self.assertFalse(tag.exists())
            self.assertFalse(meta.exists())
            self.assertFalse(marker.exists())
            for path in files:
                self.assertFalse(path.exists())

            # Existing unmarked root assets are preserved during inspection.
            inspect_root.mkdir()
            user_file = inspect_root / "User.prefab"
            user_file.write_text("user", encoding="utf-8")
            with unitypackage.stage_prefab_inspection_closures(
                root / "booth", unity, [item], scratch_dir=scratch
            ) as staged:
                self.assertEqual(staged, {"existing": "Assets/Existing.prefab"})
            self.assertTrue(user_file.is_file())
            late_file = inspect_root / "Concurrent.prefab"
            with self.assertRaises(ValueError):
                with unitypackage.stage_prefab_inspection_closures(
                    root / "booth", unity, [item], scratch_dir=scratch
                ):
                    late_file.write_text("new user file", encoding="utf-8")
            self.assertTrue(late_file.is_file())
            late_file.unlink()

            # Marker recovery removes only ownership-recorded files.
            user_file.unlink()
            inspect_root.rmdir()
            inspect_root, tag, files, meta, marker = self._owned_inspection_fixture(
                unity, scratch
            )
            extra = inspect_root / "User.prefab"
            extra.write_text("user", encoding="utf-8")
            marker_before = marker.read_text(encoding="utf-8")
            with unitypackage.stage_prefab_inspection_closures(
                root / "booth", unity, [item], scratch_dir=scratch
            ) as staged:
                self.assertEqual(staged, {"existing": "Assets/Existing.prefab"})
            self.assertTrue(extra.is_file())
            for path in files:
                self.assertFalse(path.exists())
            self.assertTrue(marker_before)

            # Failed owned cleanup keeps the marker for a later safe recovery.
            extra.unlink()
            for path in files:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("owned", encoding="utf-8")
            meta.write_text(
                "fileFormatVersion: 2\nguid: 11111111111111111111111111111111\n"
                "folderAsset: yes\nDefaultImporter:\n  externalObjects: {}\n",
                encoding="utf-8",
            )
            marker.write_text(marker_before, encoding="utf-8")
            with mock.patch.object(
                unitypackage, "_retry_unlink", side_effect=OSError("locked")
            ):
                with self.assertRaises(ValueError):
                    with unitypackage.stage_prefab_inspection_closures(
                        root / "booth", unity, [item], scratch_dir=scratch
                    ):
                        pass
            self.assertTrue(marker.exists())

    def test_success_logs_defer_locked_cleanup_and_preserve_failure_logs(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp) / "unity"
            attempt_id = str(uuid.uuid4())
            attempt = {"attempt_id": attempt_id, "selection_id": str(uuid.uuid4())}
            logs = unity / ".kaihenfactory" / "logs" / attempt_id
            logs.mkdir(parents=True)
            (logs / "unity.log").write_text("done", encoding="utf-8")
            (logs / "launcher.log").write_text("done", encoding="utf-8")

            real_retry = kaihen._remove_file_with_retry

            def fail_launcher(path, attempts=6):
                if Path(path).name == "launcher.log":
                    return False
                return real_retry(path, attempts)

            with mock.patch.object(
                kaihen, "_remove_file_with_retry", side_effect=fail_launcher
            ):
                kaihen.mark_and_cleanup_success_logs(unity, attempt, logs)
            self.assertFalse((logs / "unity.log").exists())
            self.assertTrue((logs / "launcher.log").is_file())
            self.assertTrue((logs / kaihen.SUCCESS_LOG_MARKER).is_file())

            other_id = str(uuid.uuid4())
            failure_logs = unity / ".kaihenfactory" / "logs" / other_id
            failure_logs.mkdir(parents=True)
            (failure_logs / "unity.log").write_text("failed", encoding="utf-8")
            (failure_logs / "launcher.log").write_text("failed", encoding="utf-8")
            kaihen.cleanup_marked_success_logs(unity)
            self.assertFalse(logs.exists())
            self.assertTrue((failure_logs / "unity.log").is_file())
            self.assertTrue((failure_logs / "launcher.log").is_file())

            # Unknown files in a marked success directory are preserved.
            unknown_id = str(uuid.uuid4())
            unknown_logs = unity / ".kaihenfactory" / "logs" / unknown_id
            unknown_logs.mkdir(parents=True)
            (unknown_logs / "unity.log").write_text("done", encoding="utf-8")
            (unknown_logs / "launcher.log").write_text("done", encoding="utf-8")
            (unknown_logs / "notes.txt").write_text("user", encoding="utf-8")
            kaihen.save(
                unknown_logs / kaihen.SUCCESS_LOG_MARKER,
                {"schema_version": 1, "attempt_id": unknown_id},
            )
            kaihen.cleanup_marked_success_logs(unity)
            self.assertFalse((unknown_logs / "unity.log").exists())
            self.assertFalse((unknown_logs / "launcher.log").exists())
            self.assertTrue((unknown_logs / "notes.txt").is_file())


if __name__ == "__main__":
    unittest.main()
