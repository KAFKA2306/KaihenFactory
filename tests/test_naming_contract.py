"""Item 203 naming contract regression tests.

Covers deterministic user-facing names in Python (and the same vectors in the
pure C# helper when a .NET SDK is available), collision suffixes, Unicode and
Windows sanitization, length limits, UUID non-exposure, and backward-compatible
loading of legacy UUID-based request/result paths.
"""
from __future__ import annotations

import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
import uuid
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SRC_PKG = ROOT / "src" / "kaihenfactory"
if str(SRC_PKG) not in sys.path:
    sys.path.insert(0, str(SRC_PKG))

import kaihen  # noqa: E402

UUID_A = "11111111-1111-4111-8111-111111111111"
UUID_B = "22222222-2222-4222-8222-222222222222"
LONG_ITEM = "とても長い衣装名" * 30
LONG_COLLISION_BASE = kaihen.naming_systematic_name("アバター", ["長" * 90])


def python_naming_vectors():
    return {
        "order": kaihen.naming_resolve("Aster", ["Dress A", "Ribbon"], []),
        "order_rev": kaihen.naming_resolve("Aster", ["Ribbon", "Dress A"], []),
        "forbidden": kaihen.naming_sanitize_segment('A/B:C*D?E"F<G>H|I\\J', "Avatar"),
        "spaces": kaihen.naming_sanitize_segment("  ", "Avatar"),
        "empty": kaihen.naming_sanitize_segment("", "Outfit"),
        "jp_emoji": kaihen.naming_sanitize_segment("星宮_ドレス🌸", "Avatar"),
        "reserved": kaihen.naming_sanitize_segment("CON", "Avatar"),
        "dots": kaihen.naming_sanitize_segment(".._..", "Avatar"),
        "fallback": kaihen.naming_systematic_name("", ["", "ドレス"]),
        "uuid_only": kaihen.naming_systematic_name(UUID_A, [UUID_B]),
        "uuid_embedded": kaihen.naming_systematic_name(f"Aster {UUID_A}", []),
        "long": kaihen.naming_systematic_name("アバター", [LONG_ITEM]),
        "collision": kaihen.naming_resolve(
            "Aster", ["Dress"], ["Aster_Dress", "Aster_Dress_2"]
        ),
        "collision_ci": kaihen.naming_resolve("Aster", ["Dress"], ["aster_dress"]),
        "collision_long": kaihen.naming_disambiguate(
            LONG_COLLISION_BASE, [LONG_COLLISION_BASE]
        ),
        "prefab": kaihen.prefab_path_for_output_name("Aster_Dress_A"),
        "valid_prefab": "true"
        if kaihen.is_valid_prefab_path("Assets/KaihenFactory/Prefabs/Aster_Dress_A.prefab")
        else "false",
        "invalid_prefab": "true"
        if kaihen.is_valid_prefab_path("Assets/Other/Aster.prefab")
        else "false",
        "invalid_traversal": "true"
        if kaihen.is_valid_prefab_path("Assets/KaihenFactory/Prefabs/../Aster.prefab")
        else "false",
        "sanitize_control": kaihen.naming_sanitize_segment(
            "A\u0001B\u007fC\u00a0D\u3000E", "Avatar"
        ),
        "valid_segment": "true"
        if kaihen.naming_is_valid_display_segment("星宮_ドレス")
        else "false",
        "invalid_segment_empty": "true"
        if kaihen.naming_is_valid_display_segment("   ")
        else "false",
        "invalid_segment_uuid": "true"
        if kaihen.naming_is_valid_display_segment(UUID_A)
        else "false",
        "invalid_segment_punct": "true"
        if kaihen.naming_is_valid_display_segment("___")
        else "false",
    }


class NamingContractTests(unittest.TestCase):
    def test_deterministic_order_and_collision_rules(self):
        self.assertEqual(
            kaihen.naming_resolve("Aster", ["Dress A", "Ribbon"], []),
            "Aster_Dress_A_Ribbon",
        )
        self.assertEqual(
            kaihen.naming_resolve("Aster", ["Dress A", "Ribbon"], []),
            kaihen.naming_resolve("Aster", ["Dress A", "Ribbon"], []),
        )
        self.assertNotEqual(
            kaihen.naming_resolve("Aster", ["Dress A", "Ribbon"], []),
            kaihen.naming_resolve("Aster", ["Ribbon", "Dress A"], []),
        )
        self.assertEqual(
            kaihen.naming_resolve("Aster", ["Dress"], ["Aster_Dress", "Aster_Dress_2"]),
            "Aster_Dress_3",
        )
        # Windows/Unity are case-insensitive for asset paths.
        self.assertEqual(
            kaihen.naming_resolve("Aster", ["Dress"], ["aster_dress"]),
            "Aster_Dress_2",
        )
        # Regenerating with the same set of existing names is deterministic.
        existing = ["Aster_Dress", "Aster_Dress_2"]
        self.assertEqual(
            kaihen.naming_resolve("Aster", ["Dress"], existing),
            kaihen.naming_resolve("Aster", ["Dress"], existing),
        )

    def test_sanitization_unicode_emoji_and_windows_rules(self):
        self.assertEqual(
            kaihen.naming_sanitize_segment('A/B:C*D?E"F<G>H|I\\J', "Avatar"),
            "A_B_C_D_E_F_G_H_I_J",
        )
        self.assertEqual(kaihen.naming_sanitize_segment("  ", "Avatar"), "Avatar")
        self.assertEqual(kaihen.naming_sanitize_segment("", "Outfit"), "Outfit")
        self.assertEqual(
            kaihen.naming_sanitize_segment("星宮_ドレス🌸", "Avatar"),
            "星宮_ドレス🌸",
        )
        for reserved in ("CON", "prn", "NUL", "COM1", "lpt9"):
            self.assertEqual(
                kaihen.naming_sanitize_segment(reserved, "Avatar"),
                reserved + "_",
            )
        self.assertEqual(kaihen.naming_sanitize_segment(".._..", "Avatar"), "Avatar")
        self.assertEqual(
            kaihen.naming_sanitize_segment("A\u0001B\u007fC\u00a0D\u3000E", "Avatar"),
            "A_B_C_D_E",
        )
        self.assertEqual(
            kaihen.naming_systematic_name("", ["", "ドレス"]),
            "Avatar_Outfit_ドレス",
        )

    def test_length_limit_is_code_point_based_and_deterministic(self):
        name = kaihen.naming_systematic_name("アバター", [LONG_ITEM])
        self.assertEqual(len(name), kaihen.NAMING_MAX_CHARS)
        self.assertTrue(name.startswith("アバター_とても長い衣装名"))
        self.assertTrue(name.endswith("_" + kaihen.naming_short_hash(
            f"アバター_{'とても長い衣装名' * 30}"
        )))
        self.assertEqual(
            name, kaihen.naming_systematic_name("アバター", [LONG_ITEM])
        )
        changed = kaihen.naming_systematic_name("アバター", ["別の長い衣装名"])
        self.assertNotEqual(name, changed)
        self.assertLessEqual(len(changed), kaihen.NAMING_MAX_CHARS)
        # Emoji count as one code point (not two UTF-16 code units).
        emoji = kaihen.naming_systematic_name("🌸" * 50, ["🎀" * 50])
        self.assertEqual(len(emoji), kaihen.NAMING_MAX_CHARS)
        self.assertNotIn("\ufffd", emoji)
        resolved = kaihen.naming_disambiguate(LONG_COLLISION_BASE, [LONG_COLLISION_BASE])
        self.assertEqual(len(resolved), kaihen.NAMING_MAX_CHARS)
        self.assertTrue(resolved.endswith("_2"))

    def test_uuid_never_appears_in_user_facing_names(self):
        self.assertTrue(kaihen.naming_is_uuid_like(UUID_A))
        self.assertFalse(kaihen.naming_is_uuid_like("Aster_Dress_A"))
        for name in (
            kaihen.naming_systematic_name(UUID_A, [UUID_B]),
            kaihen.naming_systematic_name(f"Aster {UUID_A}", [f"Dress {UUID_B}"]),
            kaihen.request_display_name({
                "avatar_name": UUID_A,
                "items": [{"display_name": UUID_B}],
            }),
        ):
            self.assertNotIn(UUID_A, name)
            self.assertNotIn(UUID_B, name)
            self.assertFalse(kaihen.naming_is_uuid_like(name))
        self.assertEqual(kaihen.naming_systematic_name(UUID_A, [UUID_B]), "Avatar_Outfit")
        self.assertEqual(
            kaihen.request_display_name({
                "avatar_name": f"Aster {UUID_A}",
                "items": [{"display_name": f"Dress {UUID_B}"}],
            }),
            "Aster_Dress",
        )

    def test_prefab_path_validation_and_existing_name_scan(self):
        path = kaihen.prefab_path_for_output_name("Aster_Dress_A")
        self.assertEqual(path, "Assets/KaihenFactory/Prefabs/Aster_Dress_A.prefab")
        self.assertTrue(kaihen.is_valid_prefab_path(path))
        # Legacy UUID prefab paths remain valid for backward-compatible reads.
        self.assertTrue(
            kaihen.is_valid_prefab_path(f"Assets/KaihenFactory/Prefabs/{UUID_A}.prefab")
        )
        self.assertFalse(kaihen.is_valid_prefab_path("Assets/Other/Aster.prefab"))
        self.assertFalse(
            kaihen.is_valid_prefab_path("Assets/KaihenFactory/Prefabs/../Aster.prefab")
        )
        self.assertFalse(
            kaihen.is_valid_prefab_path("Assets/KaihenFactory/Prefabs/Aster.prefab\\")
        )
        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp)
            prefab_dir = unity / "Assets/KaihenFactory/Prefabs"
            prefab_dir.mkdir(parents=True)
            (prefab_dir / "Aster_Dress_A.prefab").write_text("p", encoding="utf-8")
            (prefab_dir / "Aster_Dress_A.prefab.meta").write_text("m", encoding="utf-8")
            (prefab_dir / "notes.txt").write_text("x", encoding="utf-8")
            self.assertEqual(kaihen.existing_prefab_names(unity), ["Aster_Dress_A"])

    def test_job_for_adds_systematic_display_fields_and_legacy_fallbacks(self):
        sid = str(uuid.uuid4())
        attempt = {"attempt_id": str(uuid.uuid4()), "selection_id": sid, "request_hash": "e" * 64}
        base = {
            "selection_id": sid,
            "decision": "accepted",
            "avatar_product_key": "local:b1",
            "avatar_prefab_guid": "a" * 32,
            "items": [{"product_key": "local:b2", "prefab_guid": "b" * 32}],
            "avatar_name": "Aster + Dress A",
            "platforms": ["windows"],
            "upload_mode": "new",
            "visibility": "private",
            "compatibility_confirmed": True,
            "compatibility_source": "manual",
        }
        explicit = {
            **base,
            "avatar_display_name": "Aster",
            "items": [{**base["items"][0], "display_name": "Dress A"}],
        }
        job = kaihen.job_for(explicit, attempt)
        self.assertEqual(job["output_name"], "Aster_Dress_A")
        self.assertEqual(job["display_name"], "Aster_Dress_A")
        self.assertEqual(job["avatar_display_name"], "Aster")
        self.assertEqual(job["item_display_names"], ["Dress A"])

        combo = {"avatar_meta": {"name": "Aster"}, "items_meta": [{"name": "Dress A"}]}
        legacy_job = kaihen.job_for(base, attempt, combination_context=combo)
        self.assertEqual(legacy_job["output_name"], "Aster_Dress_A")

        fallback_job = kaihen.job_for(base, attempt)
        self.assertEqual(fallback_job["output_name"], "Aster_Outfit")

        avatar_only = {
            **base,
            "items": [],
            "avatar_name": "Aster",
            "compatibility_confirmed": False,
            "compatibility_source": "avatar_only",
        }
        self.assertEqual(kaihen.job_for(avatar_only, attempt)["output_name"], "Aster")

    def test_job_for_schema2_requires_explicit_display_names_and_visibility(self):
        sid = str(uuid.uuid4())
        attempt = {"attempt_id": str(uuid.uuid4()), "selection_id": sid, "request_hash": "e" * 64}
        base = {
            "selection_id": sid,
            "decision": "accepted",
            "avatar_product_key": "local:b1",
            "avatar_prefab_guid": "a" * 32,
            "avatar_name": "Aster + Dress A",
            "avatar_display_name": "Aster",
            "items": [{
                "product_key": "local:b2",
                "prefab_guid": "b" * 32,
                "display_name": "Dress A",
            }],
            "display_name_schema": 2,
            "platforms": ["windows"],
            "upload_mode": "new",
            "visibility": "private",
            "compatibility_confirmed": True,
            "compatibility_source": "manual",
        }
        job = kaihen.job_for(base, attempt)
        self.assertEqual(job["display_name_schema"], 2)
        self.assertEqual(job["output_name"], "Aster_Dress_A")

        def rejected(row, needle):
            with self.assertRaises(ValueError) as ctx:
                kaihen.job_for(row, attempt)
            message = str(ctx.exception)
            self.assertIn(needle, message)
            self.assertRegex(message, r"[\u3040-\u30ff\u4e00-\u9fff]")
            self.assertNotIn("Invalid request fields", message)
            return message

        rejected({**base, "avatar_display_name": ""}, "表示名")
        rejected({**base, "avatar_display_name": "   "}, "表示名")
        rejected({**base, "avatar_display_name": UUID_A}, "表示名")
        rejected({**base, "avatar_display_name": "___"}, "表示名")
        rejected(
            {**base, "items": [{**base["items"][0], "display_name": ""}]},
            "表示名",
        )
        rejected(
            {**base, "items": [{**base["items"][0], "display_name": "___"}]},
            "表示名",
        )
        rejected({**base, "display_name_schema": 3}, "表示名スキーマ")
        rejected({**base, "display_name_schema": "2"}, "表示名スキーマ")
        missing_visibility = {
            key: value for key, value in base.items() if key != "visibility"
        }
        rejected(missing_visibility, "公開範囲")

    def test_completed_batch_reads_new_prefab_path_and_legacy_fallback(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp) / "unity"
            sid = str(uuid.uuid4())
            aid = str(uuid.uuid4())
            req_hash = "e" * 64
            prefab_guid = "c" * 32
            legacy_prefab, cau = kaihen.output_paths(sid)
            new_prefab = kaihen.prefab_path_for_output_name("Aster_Dress_A")
            for rel in (new_prefab, legacy_prefab, cau):
                p = unity / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_bytes(b"asset")
            for rel, guid in (
                (new_prefab + ".meta", prefab_guid),
                (legacy_prefab + ".meta", prefab_guid),
                (cau + ".meta", "d" * 32),
            ):
                (unity / rel).write_text(f"fileFormatVersion: 2\nguid: {guid}\n", encoding="utf-8")

            def response(output):
                def sha(rel):
                    return hashlib.sha256((unity / rel).read_bytes()).hexdigest()

                return {
                    "attempt_id": aid,
                    "selection_id": sid,
                    "request_hash": req_hash,
                    "state": "cau_registered",
                    "output_prefab_path": output,
                    "output_prefab_guid": prefab_guid,
                    "upload_setting_id": cau,
                    "output_sha256": sha(output),
                    "output_meta_sha256": sha(output + ".meta"),
                    "setting_sha256": sha(cau),
                    "setting_meta_sha256": sha(cau + ".meta"),
                }

            new_resp = Path(tmp) / "new.json"
            new_resp.write_text(json.dumps(response(new_prefab)), encoding="utf-8")
            attempt = {
                "attempt_id": aid,
                "selection_id": sid,
                "request_hash": req_hash,
                "output_prefab_path": new_prefab,
            }
            result = kaihen.completed_batch(unity, new_resp, attempt)
            self.assertEqual(result["output_prefab_path"], new_prefab)

            mismatch = {**attempt, "output_prefab_path": legacy_prefab}
            with self.assertRaises(ValueError):
                kaihen.completed_batch(unity, new_resp, mismatch)

            legacy_resp = Path(tmp) / "legacy.json"
            legacy_resp.write_text(json.dumps(response(legacy_prefab)), encoding="utf-8")
            legacy_attempt = {
                "attempt_id": aid,
                "selection_id": sid,
                "request_hash": req_hash,
            }
            self.assertEqual(
                kaihen.completed_batch(unity, legacy_resp, legacy_attempt)[
                    "output_prefab_path"
                ],
                legacy_prefab,
            )

    def test_result_and_selection_display_name_legacy_compatibility(self):
        with tempfile.TemporaryDirectory() as tmp:
            unity = Path(tmp)
            sid = str(uuid.uuid4())
            self.assertEqual(
                kaihen.result_prefab_path(unity, sid),
                kaihen.output_paths(sid)[0],
            )
            request = {
                "selection_id": sid,
                "avatar_name": "Aster + Dress A",
                "items": [{"product_key": "local:b2"}],
            }
            req_dir = unity / ".kaihenfactory/requests"
            req_dir.mkdir(parents=True)
            (req_dir / f"{sid}.json").write_text(json.dumps(request), encoding="utf-8")
            self.assertEqual(kaihen.selection_display_name(unity, sid), "Aster_Outfit")
            new_path = kaihen.prefab_path_for_output_name("Aster_Dress_A")
            res_dir = unity / ".kaihenfactory/results"
            res_dir.mkdir(parents=True)
            (res_dir / f"{sid}.json").write_text(
                json.dumps({"output_prefab_path": new_path}), encoding="utf-8"
            )
            self.assertEqual(kaihen.result_prefab_path(unity, sid), new_path)
            # Legacy UUID result paths still load and are never renamed.
            legacy = kaihen.output_paths(sid)[0]
            (res_dir / f"{sid}.json").write_text(
                json.dumps({"output_prefab_path": legacy}), encoding="utf-8"
            )
            self.assertEqual(kaihen.result_prefab_path(unity, sid), legacy)

    def test_unity_only_run_generates_systematic_name_with_collision(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            booth = root / "booth"
            unity = root / "unity"
            data = unity / "Library/KaihenFactory"
            reqs = unity / ".kaihenfactory/requests"
            results = unity / ".kaihenfactory/results"
            prefabs = unity / "Assets/KaihenFactory/Prefabs"
            for directory in (
                booth,
                data,
                reqs,
                results,
                prefabs,
                unity / ".kaihenfactory/events",
                unity / "Assets/Avatar",
            ):
                directory.mkdir(parents=True, exist_ok=True)
            (unity / "Assets/Avatar/Avatar.prefab").write_text("prefab", encoding="utf-8")
            (prefabs / "Aster_Dress_A.prefab").write_text("existing", encoding="utf-8")
            sid = str(uuid.uuid4())
            req = {
                "selection_id": sid,
                "decision": "accepted",
                "avatar_product_key": "local:b1",
                "avatar_prefab_guid": "a" * 32,
                "avatar_package": None,
                "items": [{
                    "product_key": "local:b2",
                    "prefab_guid": "b" * 32,
                    "package": None,
                    "display_name": "Dress A",
                }],
                "avatar_name": "Aster + Dress A",
                "avatar_display_name": "Aster",
                "platforms": ["windows"],
                "upload_mode": "new",
                "visibility": "private",
                "public_confirmed": False,
                "fit_mode": "native",
                "compatibility_confirmed": True,
                "compatibility_source": "manual",
            }
            (reqs / f"{sid}.json").write_text(json.dumps(req), encoding="utf-8")
            kaihen.save_unity_resume_receipt(
                data,
                {"attempt_id": str(uuid.uuid4()), "selection_id": sid,
                 "request_hash": kaihen.request_hash(req)},
                ["Assets/Avatar/Avatar.prefab"],
            )
            expected_prefab = kaihen.prefab_path_for_output_name("Aster_Dress_A_2")
            _legacy_prefab, out_cau = kaihen.output_paths(sid)
            output_guid = "c" * 32

            def fake_subprocess_run(cmd, **kwargs):
                active = json.loads((data / "active-attempt.json").read_text(encoding="utf-8"))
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
                    lambda _s, _h: [
                        ("issue-1", "evt-1", "Unity Batchmode", "unity_batchmode_failed",
                         (), None, "hash", "再開")
                    ],
                    lambda _r: None,
                    db_dir=root / "db",
                    selection_ids=[sid],
                    unity_only=True,
                    mutated_out=mutated,
                )
            self.assertTrue(ok)
            self.assertTrue(mutated["mutated"])
            self.assertTrue((unity / expected_prefab).is_file())
            self.assertTrue((unity / expected_prefab.replace(".prefab", ".prefab.meta")).is_file())
            result = json.loads((results / f"{sid}.json").read_text(encoding="utf-8"))
            self.assertEqual(result["output_prefab_path"], expected_prefab)
            self.assertEqual(result["output_name"], "Aster_Dress_A_2")
            self.assertTrue((prefabs / "Aster_Dress_A.prefab").is_file())
            self.assertFalse((prefabs / f"{sid}.prefab").exists())
            mock_import.assert_not_called()

    def test_batch_csharp_uses_systematic_output_and_faceemo_folder_contract(self):
        batch = (ROOT / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        for expected in (
            "public int display_name_schema;",
            "if (job.display_name_schema < 0 || job.display_name_schema > 2)",
            "if (!KaihenNaming.IsValidDisplaySegment(job.avatar_display_name))",
            "if (job.item_guids == null || strictItems.Length != job.item_guids.Length)",
            'throw new InvalidOperationException("新方式の予約には出力名が必要です。再同期して選び直してください。");',
            "var outputName = OutputName(job);",
            "var output = KaihenNaming.PrefabPathForOutputName(outputName);",
            "instance.name = outputName;",
            "output_name = outputName,",
            "setting.avatarName = outputName;",
            "if (!KaihenNaming.IsValidResolvedName(candidate, baseName))",
            "KaihenNaming.IsValidPrefabPath(result.output_prefab_path)",
            "result.output_prefab_path != path",
            'var matFolder = MaterialDirectory + "/" + OutputName(job);',
            'var folderName = sourceItems.Length == 1 ? OutputName(job) : OutputName(job) + "_" + idx;',
            'var faceEmoFolderName = string.IsNullOrWhiteSpace(root.name) ? selectionId : root.name;',
            'launcher.AV3Setting.TargetAvatarPath = "/" + root.name;',
            'faceEmoSetup.Setting.TargetAvatarPath = "/" + savedRootName;',
            "EnsureFaceEmoSetup(instance, job.selection_id, createdAssets);",
        ):
            self.assertIn(expected, batch)
        self.assertNotIn("instance.name = job.selection_id", batch)
        self.assertNotIn('PrefabDirectory + "/" + job.selection_id + ".prefab"', batch)
        self.assertNotIn("名称未設定アバター", batch)
        self.assertNotIn('string.IsNullOrEmpty(r.platform) ? "windows" : r.platform.ToUpperInvariant()', batch)


CSHARP_PROGRAM = r"""
using System;
using System.Linq;
using System.Text;
using KaihenFactory;

public static class Program {
    public static int Main() {
        Console.OutputEncoding = new UTF8Encoding(false);
        var no = new string[0];
        void Add(string key, string value) => Console.WriteLine(key + "\t" + value);
        Add("order", KaihenNaming.Resolve("Aster", new[] { "Dress A", "Ribbon" }, no));
        Add("order_rev", KaihenNaming.Resolve("Aster", new[] { "Ribbon", "Dress A" }, no));
        Add("forbidden", KaihenNaming.SanitizeSegment("A/B:C*D?E\"F<G>H|I\\J", "Avatar"));
        Add("spaces", KaihenNaming.SanitizeSegment("  ", "Avatar"));
        Add("empty", KaihenNaming.SanitizeSegment("", "Outfit"));
        Add("jp_emoji", KaihenNaming.SanitizeSegment("星宮_ドレス🌸", "Avatar"));
        Add("reserved", KaihenNaming.SanitizeSegment("CON", "Avatar"));
        Add("dots", KaihenNaming.SanitizeSegment(".._..", "Avatar"));
        Add("fallback", KaihenNaming.SystematicName("", new[] { "", "ドレス" }));
        Add("uuid_only", KaihenNaming.SystematicName(
            "11111111-1111-4111-8111-111111111111",
            new[] { "22222222-2222-4222-8222-222222222222" }));
        Add("uuid_embedded", KaihenNaming.SystematicName(
            "Aster 11111111-1111-4111-8111-111111111111", no));
        Add("long", KaihenNaming.SystematicName(
            "アバター", new[] { string.Concat(Enumerable.Repeat("とても長い衣装名", 30)) }));
        Add("collision", KaihenNaming.Resolve(
            "Aster", new[] { "Dress" }, new[] { "Aster_Dress", "Aster_Dress_2" }));
        Add("collision_ci", KaihenNaming.Resolve(
            "Aster", new[] { "Dress" }, new[] { "aster_dress" }));
        var longBase = KaihenNaming.SystematicName("アバター", new[] { new string('長', 90) });
        Add("collision_long", KaihenNaming.Disambiguate(longBase, new[] { longBase }));
        Add("prefab", KaihenNaming.PrefabPathForOutputName("Aster_Dress_A"));
        Add("valid_prefab", KaihenNaming.IsValidPrefabPath(
            "Assets/KaihenFactory/Prefabs/Aster_Dress_A.prefab") ? "true" : "false");
        Add("invalid_prefab", KaihenNaming.IsValidPrefabPath(
            "Assets/Other/Aster.prefab") ? "true" : "false");
        Add("invalid_traversal", KaihenNaming.IsValidPrefabPath(
            "Assets/KaihenFactory/Prefabs/../Aster.prefab") ? "true" : "false");
        Add("sanitize_control", KaihenNaming.SanitizeSegment(
            "A\u0001B\u007fC\u00a0D\u3000E", "Avatar"));
        Add("valid_segment", KaihenNaming.IsValidDisplaySegment("星宮_ドレス") ? "true" : "false");
        Add("invalid_segment_empty", KaihenNaming.IsValidDisplaySegment("   ") ? "true" : "false");
        Add("invalid_segment_uuid", KaihenNaming.IsValidDisplaySegment(
            "11111111-1111-4111-8111-111111111111") ? "true" : "false");
        Add("invalid_segment_punct", KaihenNaming.IsValidDisplaySegment("___") ? "true" : "false");
        return 0;
    }
}
"""


class NamingCSharpTests(unittest.TestCase):
    def test_csharp_naming_matches_python_vectors(self):
        dotnet = shutil.which("dotnet")
        if not dotnet:
            self.skipTest("dotnet SDK not available to compile KaihenNaming.cs")
        helper = ROOT / "unity" / "Editor" / "KaihenNaming.cs"
        self.assertTrue(helper.is_file())
        try:
            version = subprocess.run(
                [dotnet, "--version"],
                check=True,
                capture_output=True,
                text=True,
                timeout=60,
            ).stdout.strip()
        except (OSError, subprocess.SubprocessError) as exc:
            self.skipTest(f"dotnet SDK unavailable: {exc}")
        major = version.split(".", 1)[0]
        framework = f"net{major}.0" if major.isdigit() else "net6.0"
        with tempfile.TemporaryDirectory() as tmp:
            project_dir = Path(tmp)
            shutil.copy2(helper, project_dir / "KaihenNaming.cs")
            (project_dir / "Program.cs").write_text(
                textwrap.dedent(CSHARP_PROGRAM), encoding="utf-8"
            )
            (project_dir / "NamingTests.csproj").write_text(
                textwrap.dedent(
                    f"""\
                    <Project Sdk="Microsoft.NET.Sdk">
                      <PropertyGroup>
                        <OutputType>Exe</OutputType>
                        <TargetFramework>{framework}</TargetFramework>
                        <ImplicitUsings>disable</ImplicitUsings>
                        <Nullable>disable</Nullable>
                        <EnableDefaultCompileItems>true</EnableDefaultCompileItems>
                      </PropertyGroup>
                    </Project>
                    """
                ),
                encoding="utf-8",
            )
            result = subprocess.run(
                [dotnet, "run", "--project", str(project_dir), "-c", "Release", "--nologo"],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=180,
            )
            self.assertEqual(
                result.returncode,
                0,
                f"C# naming helper failed\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}",
            )
            actual = {}
            for line in result.stdout.splitlines():
                if "\t" in line:
                    key, value = line.split("\t", 1)
                    actual[key] = value
            expected = python_naming_vectors()
            self.assertEqual(set(actual), set(expected), result.stdout)
            for key, value in expected.items():
                self.assertEqual(actual[key], value, f"vector {key}")


if __name__ == "__main__":
    unittest.main()
