import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "docs"
UX = DOCS / "ux"


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def markdown_section(text: str, heading_prefix: str) -> str:
    start = text.index(heading_prefix)
    rest = text[start:]
    next_heading = rest.find("\n## ", 1)
    return rest if next_heading < 0 else rest[:next_heading]


class UxDocsRegressionTests(unittest.TestCase):
    def test_feature_guarantee_is_canonical_and_conservative(self):
        text = read("docs/feature-guarantee.md")
        guaranteed = markdown_section(
            text, "## 1. 保証する（確実にできる: 実機検証＋回帰テスト＋CI あり）"
        )
        experimental = markdown_section(text, "## 2. 実験的（できたことがある）")
        unsupported = markdown_section(text, "## 3. 非対応・未完成（できてない）")

        for required in (
            "Face Emo 自動初期設定",
            "通常適用",
            "MochiFitter 変換",
            "4 アングル試着",
            "比較スタジオ",
            "表情プリセット撮影",
            "URL ダウンロード予約",
        ):
            self.assertIn(required, experimental, f"experimental row missing: {required}")
        self.assertNotIn("| Face Emo 自動初期設定", guaranteed)
        self.assertNotIn("比較スタジオ", guaranteed)
        self.assertNotIn("表情プリセット撮影", guaranteed)
        self.assertNotIn("MochiFitter 変換・混在コーデ", guaranteed)

        for required in (
            "旧 3 ペイン",
            "予約だけ保存",
            "保存済みを実行",
            "状態テキストをコピー",
            "自動ダウンロード",
            "外部 AI API",
        ):
            self.assertIn(required, unsupported)

        # Honest scope and human gate must remain explicit in the canonical table.
        self.assertIn("隔離した合成 fixture", text)
        self.assertIn("AI 代理", text)
        self.assertIn("初見の人間", text)
        self.assertIn("未実施", text)
        self.assertIn("docs/ux/screenshots/", text)

    def test_buyer_docs_align_to_canonical_table_and_as_built_ui(self):
        docs = {
            "README.md": read("README.md"),
            "docs/booth-listing.md": read("docs/booth-listing.md"),
            "docs/release-readiness.md": read("docs/release-readiness.md"),
            "SUPPORT.md": read("SUPPORT.md"),
        }
        stale = (
            "環境・詳細",
            "予約だけ保存",
            "保存済みを実行",
            "状態テキストをコピー",
            "FaceEmo の常時セットアップ",
            "FaceEmo を常時初期設定",
            "FaceEmo の常時導入",
            "FaceEmo常時初期設定",
            "Face Emo の常時",
        )
        for path, text in docs.items():
            self.assertIn("feature-guarantee.md", text, f"{path} must link the canonical table")
            self.assertIn("詳細・実験", text, f"{path} must describe the as-built detailed tab")
            for forbidden in stale:
                self.assertNotIn(forbidden, text, f"{path} still contains stale text: {forbidden}")

        for path in ("README.md", "docs/booth-listing.md"):
            text = docs[path]
            self.assertIn("Step 1", text)
            self.assertIn("Step 2", text)
            self.assertIn("Step 3", text)
            self.assertIn("素体", text)
            self.assertIn("4 区分", text)
            self.assertIn("詳細・実験", text)
            self.assertIn("Face Emo 自動設定は実験的・任意", text)

        for path in ("README.md", "docs/release-readiness.md"):
            text = docs[path]
            self.assertIn("docs/ux/ux-blueprint.md", text)
            self.assertIn("再診断して修復", text)

        self.assertIn("ux/screenshots/first-run.png", docs["docs/booth-listing.md"])
        self.assertIn("ux/screenshots/step-3-review.png", docs["docs/booth-listing.md"])
        self.assertNotIn("screenshots/01-initial-setup.webp", docs["docs/booth-listing.md"])

        support = docs["SUPPORT.md"]
        for required in (
            "再診断して修復",
            "再同期",
            "前回のエラーログ",
            "詳細・実験でログを見る",
            "Face Emo 自動設定は実験的・任意",
            "既存の Face Emo 設定済み資産",
        ):
            self.assertIn(required, support)
        for path in ("docs/booth-listing.md", "SUPPORT.md"):
            self.assertIn("[要確定", docs[path])

    def test_ux_manifest_and_blueprint_evidence_are_complete(self):
        manifest = json.loads((UX / "ux-journey-kaihenfactory.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["schema"], "kafstyler-ux-journey/v3")
        self.assertEqual(len(manifest["user_stories"]), 7)
        self.assertEqual(len(manifest["journey_stages"]), 14)
        self.assertEqual(len(manifest["features"]), 45)
        self.assertEqual(len(manifest["validation_checks"]), 5)

        for stage in manifest["journey_stages"]:
            proof = stage.get("proof_ref")
            self.assertIsNotNone(proof, stage["id"])
            self.assertEqual(proof["kind"], "command_test", stage["id"])
            self.assertTrue(proof["proven"], stage["id"])
            self.assertTrue(proof["ref"].strip(), stage["id"])
            self.assertIn("Limitation:", proof["ref"], stage["id"])

            sla = stage.get("feedback_sla")
            self.assertIsNotNone(sla, stage["id"])
            self.assertIn(sla.get("wait_scope"), ("ui_ack", "job_elapsed"), stage["id"])
            self.assertIsInstance(sla.get("measured_wait_sec"), (int, float), stage["id"])
            self.assertIsInstance(sla.get("max_wait_sec"), (int, float), stage["id"])
            self.assertGreater(sla["max_wait_sec"], 0, stage["id"])
            evidence = sla.get("source_evidence", {})
            evidence_path = ROOT / evidence.get("file", "")
            self.assertTrue(evidence_path.is_file(), f"{stage['id']}: missing {evidence_path}")
            self.assertIn(
                evidence.get("contains", ""),
                evidence_path.read_text(encoding="utf-8"),
                f"{stage['id']}: source_evidence marker not found",
            )
            if sla["wait_scope"] == "ui_ack":
                self.assertLessEqual(sla["measured_wait_sec"], sla["max_wait_sec"], stage["id"])
            else:
                self.assertTrue(sla.get("progress_visible"), stage["id"])
                self.assertTrue(sla.get("progress_signal", "").strip(), stage["id"])

        choose = next(s for s in manifest["journey_stages"] if s["id"] == "st_choose")
        selection_feel = choose.get("selection_feel", {})
        self.assertTrue(selection_feel.get("inline_help_present"))
        self.assertTrue(selection_feel.get("primary_emphasis"))
        self.assertTrue(selection_feel.get("default_path_ready"))
        help_evidence = selection_feel.get("source_evidence", {})
        self.assertIn(help_evidence.get("file"), ("src/main.rs",))
        self.assertIn(
            help_evidence.get("contains", ""),
            read(help_evidence["file"]),
        )

        measurements = read("docs/ux/ux-feel-measurements.md")
        self.assertIn("ux_ack_ms stage=st_choose", measurements)
        self.assertIn("ux_job_elapsed stage=st_recovery measured_wait_sec=8.49", measurements)
        self.assertIn("KAIHEN_PROGRESS: (1/5)", measurements)

        checks = {c["id"]: c for c in manifest["validation_checks"]}
        for check in checks.values():
            self.assertEqual(check["status"], "verified", check["id"])
            self.assertGreater(len(check["evidence"].strip()), 40, check["id"])
        first_timer = checks["first_timer_clarity"]["evidence"]
        self.assertIn("AI", first_timer)
        self.assertIn("人間", first_timer)
        self.assertIn("未実施", first_timer)
        self.assertIn("合成", checks["happy_path"]["evidence"])
        self.assertIn("実", checks["failure_recovery"]["evidence"])

        blueprint = read("docs/ux/ux-blueprint.md")
        for measurement in ("5.88", "41.32", "5.93", "90.87", "9.21", "5.53", "8.49"):
            self.assertIn(measurement, blueprint)
        for required in ("約 5 点", "AI 代理", "人間", "未実施", "隔離", "合成 fixture"):
            self.assertIn(required, blueprint)
        for item304_id in (
            "P0-1",
            "P0-2",
            "P1-1",
            "P1-2",
            "P1-3",
            "P1-4",
            "P2-1",
            "P2-2",
            "P2-3",
            "P2-4",
        ):
            self.assertIn(f"| {item304_id} |", blueprint)

        screenshot_dir = UX / "screenshots"
        actual = {p.name for p in screenshot_dir.glob("*.png")}
        self.assertEqual(len(actual), 17)
        referenced = set()
        for text in (blueprint, read("docs/feature-guarantee.md")):
            referenced.update(re.findall(r"screenshots/([a-zA-Z0-9-]+\.png)", text))
        self.assertEqual(referenced, actual)
        for name in actual:
            self.assertGreater((screenshot_dir / name).stat().st_size, 10_000, name)

    def test_four_tiers_screenshot_is_current_stepd_evidence(self):
        blueprint = read("docs/ux/ux-blueprint.md")
        guarantee = read("docs/feature-guarantee.md")
        manifest = json.loads((UX / "ux-journey-kaihenfactory.json").read_text(encoding="utf-8"))

        self.assertIn("screenshots/step-2-four-tiers.png", blueprint)
        self.assertIn("step-2-four-tiers.png", guarantee)
        self.assertNotIn("4 区分一覧（Step C 撮影）", blueprint)
        self.assertIn("Step D 修正後ビルドで再撮影", blueprint)

        checks = {c["id"]: c for c in manifest["validation_checks"]}
        self.assertIn("step-2-four-tiers.png", checks["cost_and_tier_clarity"]["evidence"])

        png = (UX / "screenshots" / "step-2-four-tiers.png").read_bytes()
        self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
        width = int.from_bytes(png[16:20], "big")
        height = int.from_bytes(png[20:24], "big")
        self.assertGreaterEqual(width, 1600)
        self.assertGreaterEqual(height, 900)

    def test_new_evidence_has_no_private_local_paths(self):
        for rel in (
            "docs/feature-guarantee.md",
            "docs/ux/ux-blueprint.md",
            "docs/ux/ux-feel-measurements.md",
            "docs/ux/ux-journey-kaihenfactory.json",
            "README.md",
            "docs/booth-listing.md",
            "docs/release-readiness.md",
            "SUPPORT.md",
        ):
            text = read(rel)
            self.assertNotIn("C:\\Users\\100ca", text, rel)
            self.assertNotIn("AppData\\Local\\Temp\\opencode", text, rel)


if __name__ == "__main__":
    unittest.main()
