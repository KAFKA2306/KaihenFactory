import io
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest
import uuid
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SRC_PKG = ROOT / "src" / "kaihenfactory"
if str(SRC_PKG) not in sys.path:
    sys.path.insert(0, str(SRC_PKG))

import kaihen  # noqa: E402


def _exe_path() -> Path:
    release = ROOT / "target" / "release" / "kaihenfactory.exe"
    if release.is_file():
        return release
    debug = ROOT / "target" / "debug" / "kaihenfactory.exe"
    if debug.is_file():
        return debug
    raise unittest.SkipTest("kaihenfactory.exe has not been built yet")


def _write_unitypackage(path: Path, entries: list[tuple[str, str, bytes, bytes]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(path, "w:gz") as tf:
        for guid, pathname, asset_bytes, meta_bytes in entries:
            d = tarfile.TarInfo(guid)
            d.type = tarfile.DIRTYPE
            d.mode = 0o755
            tf.addfile(d)
            for leaf, data in (
                ("pathname", pathname.encode("utf-8")),
                ("asset", asset_bytes),
                ("asset.meta", meta_bytes),
            ):
                ti = tarfile.TarInfo(f"{guid}/{leaf}")
                ti.size = len(data)
                ti.mode = 0o644
                tf.addfile(ti, io.BytesIO(data))


def _seed_vcc_workspace(ws: Path) -> tuple[Path, Path, Path, Path, Path]:
    app_root = ws / "app"
    booth = ws / "booth"
    unity_parent = ws / "work"
    unity = unity_parent / "KaihenFactory" / "default"
    data = unity / "Library" / "KaihenFactory"
    vault = unity_parent / "KaihenFactory" / "default-vault"
    app_root.mkdir(parents=True, exist_ok=True)
    booth.mkdir(parents=True, exist_ok=True)
    (unity / "Assets").mkdir(parents=True, exist_ok=True)
    (unity / "Packages").mkdir(parents=True, exist_ok=True)
    (unity / "ProjectSettings").mkdir(parents=True, exist_ok=True)
    (unity / "Temp").mkdir(parents=True, exist_ok=True)
    data.mkdir(parents=True, exist_ok=True)
    (unity / "ProjectSettings" / "ProjectVersion.txt").write_text(
        "m_EditorVersion: 2022.3.22f1\n", encoding="utf-8"
    )
    (unity / "ProjectSettings" / "EditorSettings.asset").write_text(
        "%YAML 1.1\n--- !u!159 &1\nEditorSettings:\n  m_EnterPlayModeOptionsEnabled: 0\n  m_EnterPlayModeOptions: 3\n",
        encoding="utf-8",
    )
    (unity / "Packages" / "vpm-manifest.json").write_text(
        json.dumps({"locked": {}}), encoding="utf-8"
    )
    (unity / "Packages" / "manifest.json").write_text(
        json.dumps({"dependencies": {}}), encoding="utf-8"
    )
    (unity / "Packages" / "packages-lock.json").write_text(
        json.dumps({"dependencies": {}}), encoding="utf-8"
    )
    (app_root / "config.json").write_text(
        json.dumps(
            {
                "workspace": "KaihenFactory/default",
                "paths": {
                    "BOOTH_ROOT": str(booth),
                    "UNITY_PROJECT_ROOT": str(unity_parent),
                },
            }
        ),
        encoding="utf-8",
    )
    return app_root, booth, unity, data, vault


class RustEquivalenceTests(unittest.TestCase):
    def test_clean_path_standalone_exe_runs_without_python_uv_mise_git(self) -> None:
        exe = _exe_path()
        tmp_dir = Path(tempfile.mkdtemp())
        try:
            standalone = tmp_dir / "standalone"
            standalone.mkdir()
            copied_exe = standalone / "kaihenfactory.exe"
            shutil.copy2(exe, copied_exe)

            clean_env = {
                "SYSTEMROOT": os.environ.get("SYSTEMROOT", r"C:\Windows"),
                "WINDIR": os.environ.get("WINDIR", r"C:\Windows"),
                "TEMP": str(tmp_dir),
                "TMP": str(tmp_dir),
                "PATH": r"C:\Windows\System32;C:\Windows",
            }
            for key in ("USERPROFILE", "HOMEDRIVE", "HOMEPATH", "LOCALAPPDATA", "APPDATA"):
                if key in os.environ:
                    clean_env[key] = os.environ[key]

            help_proc = subprocess.run(
                [str(copied_exe), "--task", "--help"],
                cwd=standalone,
                env=clean_env,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            self.assertEqual(help_proc.returncode, 0, help_proc.stderr)
            self.assertIn("refresh-catalog", help_proc.stdout)

            diag_proc = subprocess.run(
                [str(copied_exe), "--task", "check-setup"],
                cwd=standalone,
                env=clean_env,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            self.assertIn(diag_proc.returncode, (0, 2), diag_proc.stderr)
            status = json.loads(diag_proc.stdout)
            self.assertFalse(status["workspace_initialized"])
            self.assertFalse(status["booth_root_configured"])
        finally:
            for _ in range(10):
                try:
                    shutil.rmtree(tmp_dir)
                    break
                except PermissionError:
                    time.sleep(0.5)
            else:
                shutil.rmtree(tmp_dir, ignore_errors=True)
            self.assertFalse(status["vpm_ok"])
            self.assertIn("com.vrchat.avatars", {
                p for p in kaihen.vpm_package_specs()[0]
            })
            self.assertEqual(
                status["vpm_repositories"], list(kaihen.CORE_VPM_REPOSITORIES)
            )
            self.assertEqual(
                status["vpm_excluded_dev"], list(kaihen.EXCLUDED_DEV_VPM_PACKAGES)
            )

    def test_portable_exe_deploys_every_editor_script(self) -> None:
        exe = _exe_path()
        repo_editor = ROOT / "unity" / "Editor"
        expected = {
            "Editor/" + p.relative_to(repo_editor).as_posix(): p.read_bytes()
            for p in repo_editor.rglob("*")
            if p.is_file() and p.suffix in {".cs", ".asmdef"}
        }
        self.assertIn("Editor/KaihenBlendshape.cs", expected)

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            portable = tmp_path / "portable"
            portable.mkdir()
            copied_exe = portable / "kaihenfactory.exe"
            shutil.copy2(exe, copied_exe)
            booth = tmp_path / "booth"
            booth.mkdir()
            unity_parent = tmp_path / "work"
            unity = unity_parent / "KaihenFactory" / "default"
            (unity / "Assets").mkdir(parents=True)
            (unity / "ProjectSettings").mkdir(parents=True)
            (unity / "Packages").mkdir(parents=True)
            (unity / "ProjectSettings" / "ProjectVersion.txt").write_text(
                "m_EditorVersion: 2022.3.22f1\n", encoding="utf-8"
            )
            locked = {}
            for name, version in kaihen.vpm_package_specs()[0].items():
                locked[name] = {"version": version}
                pkg_dir = unity / "Packages" / name
                pkg_dir.mkdir(parents=True, exist_ok=True)
                (pkg_dir / "package.json").write_text("{}", encoding="utf-8")
            (unity / "Packages" / "vpm-manifest.json").write_text(
                json.dumps({"locked": locked}), encoding="utf-8"
            )
            (portable / "config.json").write_text(
                json.dumps(
                    {
                        "paths": {
                            "BOOTH_ROOT": str(booth),
                            "UNITY_PROJECT_ROOT": str(unity_parent),
                        },
                        "workspace": "KaihenFactory/default",
                    }
                ),
                encoding="utf-8",
            )
            self.assertFalse((portable / "unity").exists())

            proc = subprocess.run(
                [str(copied_exe), "--task", "unity-init"],
                cwd=portable,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=60,
            )
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            dest = unity / "Packages" / "com.kaihenfactory.avatar"
            for rel, content in expected.items():
                self.assertEqual(
                    (dest / rel).read_bytes(), content,
                    f"portable exe missing or mismatched {rel}",
                )
                self.assertTrue((dest / f"{rel}.meta").is_file(), f"missing {rel}.meta")
            self.assertEqual(
                (dest / "Editor" / "KaihenBlendshape.cs").read_bytes(),
                (repo_editor / "KaihenBlendshape.cs").read_bytes(),
            )

    def test_check_setup_equivalence_preinit_and_initialized(self) -> None:
        exe = _exe_path()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "BOOTH"
            booth.mkdir()
            (root / "config.json").write_text(
                json.dumps({"paths": {"BOOTH_ROOT": str(booth)}}), encoding="utf-8"
            )

            buf = io.StringIO()
            with mock.patch.object(kaihen, "ROOT", root), redirect_stdout(buf):
                py_ok = kaihen.run_check_setup_preinit()
            py_pre = json.loads(buf.getvalue())

            rs_proc = subprocess.run(
                [str(exe), "--task", "check-setup"],
                cwd=root,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            self.assertEqual(rs_proc.returncode, 0 if py_ok else 2, rs_proc.stderr)
            self.assertNotIn("KAIHEN_PROGRESS:", rs_proc.stdout)
            self.assertIn("KAIHEN_PROGRESS: (1/2)", rs_proc.stderr)
            self.assertIn("KAIHEN_PROGRESS: (2/2)", rs_proc.stderr)
            rs_pre = json.loads(rs_proc.stdout)
            for key in (
                "unity_project",
                "platform_support",
                "vpm_repositories",
                "vpm_missing",
                "vpm_ok",
                "vpm_conditional",
                "vpm_excluded_dev",
                "booth_root_configured",
                "workspace_initialized",
                "mochifitter_core_installed",
                "warnings",
            ):
                self.assertEqual(rs_pre[key], py_pre[key], f"Mismatch on {key}")

            # Initialized workspace comparison
            ws = root / "ws"
            app_root, _, unity, data, _ = _seed_vcc_workspace(ws)
            buf2 = io.StringIO()
            with mock.patch.object(kaihen, "ROOT", app_root), redirect_stdout(buf2):
                py_init_ok = kaihen.run_check_setup(unity, data, fix=False)
            py_init = json.loads(buf2.getvalue())

            rs_init_proc = subprocess.run(
                [str(exe), "--task", "check-setup"],
                cwd=app_root,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            self.assertEqual(
                rs_init_proc.returncode, 0 if py_init_ok else 2, rs_init_proc.stderr
            )
            self.assertNotIn("KAIHEN_PROGRESS:", rs_init_proc.stdout)
            for step in range(1, 6):
                self.assertIn(f"KAIHEN_PROGRESS: ({step}/5)", rs_init_proc.stderr)
            rs_init = json.loads(rs_init_proc.stdout)
            for key in (
                "platform_support",
                "vpm_repositories",
                "vpm_ok",
                "vpm_conditional",
                "vpm_excluded_dev",
                "booth_root_configured",
                "workspace_initialized",
                "mochifitter_core_installed",
                "cau_playmode_settings",
                "warnings",
                "ok",
            ):
                self.assertEqual(rs_init[key], py_init[key], f"Mismatch on init {key}")
            self.assertEqual(
                set(rs_init["vpm_missing"]),
                set(py_init["vpm_missing"]),
                "Mismatch on init vpm_missing set",
            )

    def test_writer_lock_cross_runtime_mutual_exclusion(self) -> None:
        exe = _exe_path()
        with tempfile.TemporaryDirectory() as tmp:
            ws = Path(tmp)
            app_root, _, _, data, _ = _seed_vcc_workspace(ws)
            lock_path = data / "writer.lock"
            ready_file = ws / "ready.txt"
            release_file = ws / "release.txt"
            holder_code = (
                "import os, sys, time\n"
                "from pathlib import Path\n"
                f"sys.path.insert(0, {str(SRC_PKG)!r})\n"
                "import kaihen\n"
                f"lock_path = Path({str(lock_path)!r})\n"
                f"ready = Path({str(ready_file)!r})\n"
                f"release = Path({str(release_file)!r})\n"
                "with kaihen.writer_lock(lock_path, command='py-holder'):\n"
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
                self.assertTrue(ready_file.exists())
                holder_pid = ready_file.read_text(encoding="utf-8").strip()

                blocked = subprocess.run(
                    [str(exe), "--task", "check-setup"],
                    cwd=app_root,
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                    timeout=20,
                )
                self.assertEqual(blocked.returncode, 75, blocked.stderr)
                self.assertIn("blocked:", blocked.stderr)
                self.assertIn("別の処理が実行中", blocked.stderr)
                self.assertNotIn("pid=", blocked.stderr)
                self.assertNotIn("command=", blocked.stderr)
                self.assertNotIn("py-holder", blocked.stderr)
                self.assertNotIn(holder_pid, blocked.stderr)
            finally:
                release_file.write_text("go", encoding="utf-8")
                holder.wait(timeout=10)
            self.assertEqual(holder.returncode, 0)

            after = subprocess.run(
                [str(exe), "--task", "check-setup"],
                cwd=app_root,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=20,
            )
            self.assertIn(after.returncode, (0, 2), after.stderr)

    def test_selection_actions_and_combination_rule_equivalence(self) -> None:
        exe = _exe_path()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            py_ws = root / "py_ws"
            rs_ws = root / "rs_ws"
            sel_approve = str(uuid.uuid4())
            sel_cancel = str(uuid.uuid4())
            av_guid = "11111111111111111111111111111111"
            it_guid = "22222222222222222222222222222222"
            out_guid = "33333333333333333333333333333333"

            ws_paths = {}
            for name, ws in (("py", py_ws), ("rs", rs_ws)):
                app_root, _, unity, data, vault = _seed_vcc_workspace(ws)
                ws_paths[name] = (app_root, unity, data, vault)
                req_dir = unity / ".kaihenfactory" / "requests"
                res_dir = unity / ".kaihenfactory" / "results"
                ev_dir = unity / ".kaihenfactory" / "events"
                req_dir.mkdir(parents=True, exist_ok=True)
                res_dir.mkdir(parents=True, exist_ok=True)
                ev_dir.mkdir(parents=True, exist_ok=True)

                req_approve = {
                    "selection_id": sel_approve,
                    "origin": "manual",
                    "decision": "accepted",
                    "avatar_product_key": "local:b1",
                    "avatar_prefab_guid": av_guid,
                    "items": [
                        {
                            "product_key": "local:b2",
                            "prefab_guid": it_guid,
                            "remove_objects": ["Strap"],
                        }
                    ],
                    "avatar_name": "Milltina + Coat",
                    "platforms": ["windows"],
                    "upload_mode": "new",
                    "visibility": "private",
                    "strip_base_clothing": True,
                    "mod_base_remove_objects": ["Dress"],
                    "mod_base_keep_objects": ["Body"],
                    "remove_objects": [],
                    "overrides": [
                        {
                            "kind": "blendshape",
                            "target_path": "",
                            "name": "Breast",
                            "value": 25.0,
                        }
                    ],
                    "floor_adjust_offset": 0.015,
                    "compatibility_confirmed": True,
                    "compatibility_source": "manual",
                }
                req_cancel = {
                    "selection_id": sel_cancel,
                    "origin": "manual",
                    "decision": "accepted",
                    "avatar_product_key": "local:b1",
                    "avatar_prefab_guid": av_guid,
                    "items": [{"product_key": "local:b3", "prefab_guid": "44444444444444444444444444444444"}],
                    "avatar_name": "Milltina + CancelItem",
                    "platforms": ["windows"],
                    "upload_mode": "new",
                    "visibility": "private",
                    "compatibility_confirmed": True,
                    "compatibility_source": "manual",
                }
                (req_dir / f"{sel_approve}.json").write_text(
                    json.dumps(req_approve), encoding="utf-8"
                )
                (req_dir / f"{sel_cancel}.json").write_text(
                    json.dumps(req_cancel), encoding="utf-8"
                )

                out_prefab, cau_setting = kaihen.output_paths(sel_approve)
                for rel, body in (
                    (out_prefab, "%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: Out\n"),
                    (out_prefab + ".meta", f"fileFormatVersion: 2\nguid: {out_guid}\n"),
                    (cau_setting, "%YAML 1.1\n--- !u!114 &1\nMonoBehaviour:\n  m_Name: CAU\n"),
                    (cau_setting + ".meta", "fileFormatVersion: 2\nguid: 55555555555555555555555555555555\n"),
                ):
                    p = unity / rel
                    p.parent.mkdir(parents=True, exist_ok=True)
                    p.write_text(body, encoding="utf-8")

                preview_paths = []
                for angle in ("front", "diagonal", "back", "feet"):
                    rel_prev = f".kaihenfactory/previews/{sel_approve}/{angle}.png"
                    pp = unity / rel_prev
                    pp.parent.mkdir(parents=True, exist_ok=True)
                    pp.write_bytes(b"\x89PNG\r\n\x1a\n" + angle.encode("ascii"))
                    preview_paths.append(rel_prev)

                (res_dir / f"{sel_approve}.json").write_text(
                    json.dumps(
                        {
                            "selection_id": sel_approve,
                            "attempt_id": str(uuid.uuid4()),
                            "request_hash": kaihen.request_hash(req_approve),
                            "state": "cau_registered",
                            "output_prefab_path": out_prefab,
                            "output_prefab_guid": out_guid,
                            "upload_setting_id": cau_setting,
                            "visual_qa_status": "passed",
                            "preview_status": "rendered",
                            "preview_paths": preview_paths,
                        }
                    ),
                    encoding="utf-8",
                )

            # Run Python actions on py_ws
            _, py_u, py_d, _ = ws_paths["py"]
            py_rules = kaihen.save_combination_rule(py_u, py_d, sel_approve)
            py_app = kaihen.approve_visual_review(py_u, py_d, sel_approve)
            py_can = kaihen.cancel_pending(py_u, py_d, sel_cancel)
            py_dis = kaihen.dismiss_generated(py_u, py_d, sel_approve)

            # Run Rust actions on rs_ws while simulating an active Editor lock so the CLI's
            # post-action catalog refresh defers Unity deployment as it did before.
            rs_app_root, rs_u, rs_d, rs_vault = ws_paths["rs"]
            selection_lock = rs_u / "Temp/UnityLockfile"
            selection_lock.write_bytes(b"")
            with selection_lock.open("r+b"):
                for cmd in (
                    ["save-combination-rule", sel_approve],
                    ["approve-avatar-visual", sel_approve],
                    ["cancel-avatar-request", sel_cancel],
                    ["dismiss-avatar-upload", sel_approve],
                ):
                    proc = subprocess.run(
                        [str(exe), "--task", *cmd],
                        cwd=rs_app_root,
                        capture_output=True,
                        text=True,
                        encoding="utf-8",
                        errors="replace",
                        timeout=30,
                    )
                    self.assertEqual(proc.returncode, 0, f"{cmd} failed: {proc.stderr}\n{proc.stdout}")

            # 1. Compare combination rules byte/semantics
            py_cr = json.loads((py_u / ".kaihenfactory" / "combination_rules.json").read_text(encoding="utf-8"))
            rs_cr = json.loads((rs_u / ".kaihenfactory" / "combination_rules.json").read_text(encoding="utf-8"))
            self.assertEqual(list(py_cr.keys()), py_rules)
            self.assertEqual(list(rs_cr.keys()), list(py_cr.keys()))
            for k in py_cr:
                py_entry = {kk: vv for kk, vv in py_cr[k].items() if kk != "updated_at"}
                rs_entry = {kk: vv for kk, vv in rs_cr[k].items() if kk != "updated_at"}
                self.assertEqual(rs_entry, py_entry)

            # 2. Compare visual review approval event payload
            rs_evs = [
                json.loads(p.read_text(encoding="utf-8"))
                for p in (rs_u / ".kaihenfactory" / "events").glob("*.json")
            ]
            app_evs = [e for e in rs_evs if e.get("event_type") == "visual_review_approved"]
            self.assertEqual(len(app_evs), 1)
            self.assertEqual(app_evs[0]["selection_id"], py_app[0])
            self.assertEqual(app_evs[0]["output_prefab_guid"], py_app[1])
            self.assertEqual(app_evs[0]["request_hash"], kaihen.request_hash(
                json.loads((py_u / ".kaihenfactory" / "requests" / f"{sel_approve}.json").read_text(encoding="utf-8"))
            ))

            # 3. Compare cancelled and dismissed request records
            rs_reqs = [
                json.loads(p.read_text(encoding="utf-8"))
                for p in (rs_u / ".kaihenfactory" / "requests").glob("*.json")
            ]
            cancelled = [r for r in rs_reqs if r.get("decision") == "cancelled"]
            dismissed = [r for r in rs_reqs if r.get("decision") == "dismissed"]
            self.assertEqual(len(cancelled), 1)
            self.assertEqual(cancelled[0]["supersedes_selection_id"], py_can[0])
            self.assertEqual(len(dismissed), 1)
            self.assertEqual(dismissed[0]["supersedes_selection_id"], py_dis[0])

            # 4. Compare catalog & Vault generated by Rust refresh vs Python
            rs_cat = json.loads((rs_d / "catalog.json").read_text(encoding="utf-8"))
            self.assertEqual(len(rs_cat["requests"]), 4)
            decisions = sorted(r["decision"] for r in rs_cat["requests"])
            self.assertEqual(decisions, ["accepted", "accepted", "cancelled", "dismissed"])
            self.assertTrue((rs_vault / "index.md").is_file())

    def test_unitypackage_scan_and_catalog_equivalence(self) -> None:
        exe = _exe_path()
        import unitypackage as py_up

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ws = root / "ws"
            app_root, booth, unity, data, vault_dir = _seed_vcc_workspace(ws)
            av_guid = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            mat_guid = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
            item_guid = "cccccccccccccccccccccccccccccccc"
            av_pkg = booth / "b101" / "Avatar.unitypackage"
            item_pkg = booth / "b202" / "Shirt.unitypackage"

            _write_unitypackage(
                av_pkg,
                [
                    (
                        mat_guid,
                        "Assets/TestAv/Mat.mat",
                        b"%YAML 1.1\n--- !u!21 &1\nMaterial:\n  m_Name: Skin\n",
                        b"fileFormatVersion: 2\nguid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\nNativeFormatImporter:\n",
                    ),
                    (
                        av_guid,
                        "Assets/TestAv/TestAv.prefab",
                        (
                            f"%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: TestAv\n"
                            f"--- !u!137 &2\nSkinnedMeshRenderer:\n  m_Materials: [{{guid: {mat_guid}}}]\n"
                        ).encode("utf-8"),
                        b"fileFormatVersion: 2\nguid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nPrefabImporter:\n",
                    ),
                ],
            )
            _write_unitypackage(
                item_pkg,
                [
                    (
                        item_guid,
                        "Assets/TestItem/Shirt.prefab",
                        b"%YAML 1.1\n--- !u!1 &1\nGameObject:\n  m_Name: Shirt\n--- !u!137 &2\nSkinnedMeshRenderer:\n  m_Name: ShirtBody\n",
                        b"fileFormatVersion: 2\nguid: cccccccccccccccccccccccccccccccc\nPrefabImporter:\n",
                    ),
                ],
            )

            # Compare list_prefabs output Python vs Rust-populated catalog.
            py_pfs = py_up.list_prefabs(av_pkg)
            # Hold the lockfile open to simulate an active Unity Editor during refresh so
            # Unity deployment/prefab inspection stays deferred without invoking a real editor.
            lock_path = unity / "Temp" / "UnityLockfile"
            lock_path.write_bytes(b"")
            with lock_path.open("r+b"):
                proc = subprocess.run(
                    [str(exe), "--task", "refresh-catalog"],
                    cwd=app_root,
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                    timeout=120,
                )
            self.assertIn(proc.returncode, (0, 2), proc.stderr)
            self.assertIn("KAIHEN_SYNC_COMPLETE", proc.stdout)

            cat = json.loads((data / "catalog.json").read_text(encoding="utf-8"))
            by_pk = {p["product_key"]: p for p in cat["products"]}
            self.assertIn("local:b101", by_pk)
            self.assertIn("local:b202", by_pk)
            rs_pfs = by_pk["local:b101"]["packages"][0]["prefabs"]
            self.assertEqual([pf["guid"] for pf in rs_pfs], [pf["guid"] for pf in py_pfs])
            self.assertEqual([pf["path"] for pf in rs_pfs], [pf["path"] for pf in py_pfs])
            self.assertTrue((vault_dir / "index.md").is_file())
