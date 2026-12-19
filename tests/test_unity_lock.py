import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SRC_PKG = ROOT / "src" / "kaihenfactory"
if str(SRC_PKG) not in sys.path:
    sys.path.insert(0, str(SRC_PKG))

import unity_lock  # noqa: E402
import unitypackage  # noqa: E402


class UnityLockDetectionTests(unittest.TestCase):
    def _unity(self, tmp):
        unity = Path(tmp) / "unity"
        (unity / "Temp").mkdir(parents=True)
        return unity

    def test_no_lock_without_unity_process_is_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = self._unity(tmp)
            probe = (lambda _u: "not_running") if os.name == "nt" else None
            self.assertEqual(
                unity_lock.reconcile_unity_project_state(unity, process_probe=probe),
                "closed",
            )

    def test_command_line_matching_requires_exact_project_boundary(self):
        targets = [unity_lock._normalize_project_path(r"C:\ws\KaihenFactory\default")]
        self.assertTrue(unity_lock._command_line_targets_project(
            r'"C:\Unity\2022.3.22f1\Editor\Unity.exe" -projectPath "C:\ws\KaihenFactory\default" -batchmode',
            targets,
        ))
        self.assertTrue(unity_lock._command_line_targets_project(
            "Unity.exe -projectPath=C:/WS/KaihenFactory/Default",
            targets,
        ))
        self.assertFalse(unity_lock._command_line_targets_project(
            r'"C:\Unity\Editor\Unity.exe" -projectPath "C:\ws\KaihenFactory\default2"',
            targets,
        ))
        self.assertFalse(unity_lock._command_line_targets_project(
            r'"C:\Unity\Editor\Unity.exe" -projectPath "C:\ws\default"',
            targets,
        ))

    @unittest.skipUnless(os.name == "nt", "Windows process inspection")
    def test_windows_process_state_parses_matching_command_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = self._unity(tmp)
            tasklist = (0, '"Unity.exe","4321","Console","1","250,000 K"\n')
            command_line = f'"C:\\Unity\\Editor\\Unity.exe" -projectPath "{unity}" -batchmode'
            ps = (0, json.dumps({"ProcessId": 4321, "CommandLine": command_line}))
            with mock.patch.object(unity_lock, "_run_hidden", side_effect=[tasklist, ps]):
                self.assertEqual(unity_lock._windows_unity_process_state(unity), "running")

            other_ps = (
                0,
                json.dumps({
                    "ProcessId": 4321,
                    "CommandLine": r'"C:\Unity\Editor\Unity.exe" -projectPath "C:\ws\other"',
                }),
            )
            with mock.patch.object(unity_lock, "_run_hidden", side_effect=[tasklist, other_ps]):
                self.assertEqual(unity_lock._windows_unity_process_state(unity), "not_running")

            null_ps = (0, json.dumps([{"ProcessId": 1, "CommandLine": None}]))
            with mock.patch.object(unity_lock, "_run_hidden", side_effect=[tasklist, null_ps]):
                self.assertEqual(unity_lock._windows_unity_process_state(unity), "unknown")

            failed = (1, "")
            with mock.patch.object(unity_lock, "_run_hidden", return_value=failed):
                self.assertEqual(unity_lock._windows_unity_process_state(unity), "unknown")

    @unittest.skipUnless(os.name == "nt", "Windows lockfile handle probe")
    def test_stale_lock_only_is_removed_when_no_process_and_unheld(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = self._unity(tmp)
            lock = unity / "Temp/UnityLockfile"
            lock.write_bytes(b"")
            buf = io.StringIO()
            with redirect_stdout(buf):
                state = unity_lock.reconcile_unity_project_state(
                    unity, process_probe=lambda _u: "not_running"
                )
            self.assertEqual(state, "stale_removed")
            self.assertFalse(lock.exists())
            self.assertIn("Temp/UnityLockfile", buf.getvalue())

            lock.write_bytes(b"")
            with (
                mock.patch.object(
                    unity_lock, "_windows_unity_process_state", return_value="not_running"
                ),
                redirect_stdout(io.StringIO()),
            ):
                self.assertFalse(unity_lock.unity_project_is_open(unity))
            self.assertFalse(lock.exists())

    @unittest.skipUnless(os.name == "nt", "Windows process inspection")
    def test_running_or_unknown_process_preserves_lockfile(self):
        for state in ("running", "unknown"):
            with self.subTest(state=state), tempfile.TemporaryDirectory() as tmp:
                unity = self._unity(tmp)
                lock = unity / "Temp/UnityLockfile"
                lock.write_bytes(b"")
                result = unity_lock.reconcile_unity_project_state(
                    unity, process_probe=lambda _u, value=state: value
                )
                self.assertEqual(result, "open")
                self.assertTrue(lock.exists())

    @unittest.skipUnless(os.name == "nt", "Windows process inspection")
    def test_no_lock_with_running_or_unknown_process_is_open(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = self._unity(tmp)
            for state in ("running", "unknown"):
                with self.subTest(state=state):
                    result = unity_lock.reconcile_unity_project_state(
                        unity, process_probe=lambda _u, value=state: value
                    )
                    self.assertEqual(result, "open")

    def test_held_lockfile_is_preserved_even_without_process(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = self._unity(tmp)
            lock = unity / "Temp/UnityLockfile"
            lock.write_bytes(b"")
            with lock.open("r+b") as held:
                probe = (lambda _u: "not_running") if os.name == "nt" else None
                result = unity_lock.reconcile_unity_project_state(
                    unity, process_probe=probe
                )
                self.assertEqual(result, "open")
                self.assertTrue(lock.exists(), "a held lockfile must never be deleted")
                self.assertIsNotNone(held)

    @unittest.skipUnless(os.name == "nt", "Windows lockfile handle probe")
    def test_unitypackage_guard_rejects_held_lock_and_allows_stale_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = self._unity(root)
            data = unity / "Library/KaihenFactory"
            booth.mkdir()
            data.mkdir(parents=True)
            lock = unity / "Temp/UnityLockfile"
            lock.write_bytes(b"")
            selection = [("missing.unitypackage", "a" * 32, "0" * 64)]
            with lock.open("r+b"):
                with self.assertRaises(unitypackage.ImportDependencyError) as ctx:
                    unitypackage.import_prefabs(booth, unity, data, selection)
                self.assertEqual(ctx.exception.error_code, "unity_editor_open")
                self.assertTrue(lock.exists())
            with (
                mock.patch.object(
                    unity_lock, "_windows_unity_process_state", return_value="not_running"
                ),
                redirect_stdout(io.StringIO()),
            ):
                try:
                    unitypackage.import_prefabs(booth, unity, data, selection)
                except unitypackage.ImportDependencyError as exc:
                    self.assertNotEqual(exc.error_code, "unity_editor_open")
                except (OSError, ValueError):
                    pass
            self.assertFalse(lock.exists())


if __name__ == "__main__":
    unittest.main()
