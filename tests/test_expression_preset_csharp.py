"""Compile and run the pure C# expression-preset helper (Item 212).

Unity Editor cannot run in CI, so this compiles `KaihenExpressionPreset.cs`
with the local .NET SDK and verifies fail-closed preset planning, display-name
resolution, curve conversion rules, face close-up framing, and 4-angle Visual QA
path isolation. Batch.cs integration points are also asserted from source.
"""
from __future__ import annotations

import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HELPER = ROOT / "unity" / "Editor" / "KaihenExpressionPreset.cs"
BATCH = ROOT / "unity" / "Editor" / "Batch.cs"

PROGRAM = r"""
using System;
using System.Collections.Generic;
using System.Linq;
using KaihenFactory;

public static class Program {
    static void Check(bool condition, string message) {
        if (!condition) throw new Exception(message);
    }

    static ExpressionBinding Shape(string path, string name, float value) {
        return new ExpressionBinding {
            kind = "blendshape", path = path, name = name, value = value, enabled = true,
        };
    }

    static ExpressionBinding Toggle(string path, bool enabled) {
        return new ExpressionBinding {
            kind = "toggle", path = path, name = "", value = 0f, enabled = enabled,
        };
    }

    static ExpressionAvailability Inventory() {
        var availability = new ExpressionAvailability();
        availability.AddBlendShape("Body", "Fcl_ALL_Joy");
        availability.AddBlendShape("Face", "Fcl_ALL_Sorrow");
        availability.AddObject("Face/Joy");
        availability.AddObject("Face/Wink");
        return availability;
    }

    static ExpressionPresetCandidate Candidate(string id, string name, params ExpressionBinding[] bindings) {
        return new ExpressionPresetCandidate {
            id = id,
            display_name = name,
            bindings = new List<ExpressionBinding>(bindings),
        };
    }

    public static int Main() {
        // Display-name resolution mirrors Face Emo 1.7.0 ModeNameProvider.
        Check(KaihenExpressionPreset.ResolveDisplayName("Smile", "Clip", false, false) == "Smile",
            "non-default mode must use DisplayName");
        Check(KaihenExpressionPreset.ResolveDisplayName("Smile", "Clip", true, false) == "Smile",
            "non-default mode must not use animation name");
        Check(KaihenExpressionPreset.ResolveDisplayName("Smile", "ClipName", true, true) == "ClipName",
            "default-face mode with animation-name display must use clip name");
        Check(KaihenExpressionPreset.ResolveDisplayName("Smile", " ", true, true) == "Smile",
            "empty clip name falls back to DisplayName");
        var scrubbed = KaihenExpressionPreset.SanitizeDisplayName("Smile 11111111-1111-4111-8111-111111111111");
        Check(scrubbed == "Smile （ID省略）", "UUID scrub mismatch: " + scrubbed);

        // Curve conversion accepts only BlendShape last key and toggle first key.
        ExpressionBinding binding;
        string error;
        Check(KaihenExpressionPreset.TryCreateBindingFromCurve(
            "SkinnedMeshRenderer", "blendShape.Fcl_ALL_Joy", "Body", 2, 0f, 75f, out binding, out error),
            "valid BlendShape curve rejected: " + error);
        Check(binding.kind == "blendshape" && binding.path == "Body" &&
              binding.name == "Fcl_ALL_Joy" && Math.Abs(binding.value - 75f) < 0.001f,
            "BlendShape binding mismatch");
        Check(KaihenExpressionPreset.TryCreateBindingFromCurve(
            "UnityEngine.SkinnedMeshRenderer", "blendShape.Fcl_ALL_Joy", "Body", 1, 0f, 100f, out binding, out error),
            "UnityEngine-prefixed SkinnedMeshRenderer rejected: " + error);
        Check(KaihenExpressionPreset.TryCreateBindingFromCurve(
            "GameObject", "m_IsActive", "Face/Joy", 2, 1f, 0f, out binding, out error),
            "valid toggle curve rejected: " + error);
        Check(binding.kind == "toggle" && binding.path == "Face/Joy" && binding.enabled,
            "toggle binding must use first key");
        Check(KaihenExpressionPreset.TryCreateBindingFromCurve(
            "GameObject", "m_IsActive", "Face/Joy", 2, 0f, 1f, out binding, out error) && !binding.enabled,
            "toggle first key 0 must disable");
        Check(!KaihenExpressionPreset.TryCreateBindingFromCurve(
            "SkinnedMeshRenderer", "blendShape.Fcl_ALL_Joy", "Body", 2, 0f, 120f, out binding, out error) &&
            error.Contains("0〜100"), "out-of-range BlendShape must fail closed");
        Check(!KaihenExpressionPreset.TryCreateBindingFromCurve(
            "SkinnedMeshRenderer", "blendShape.Fcl_ALL_Joy", "Body", 0, 0f, 10f, out binding, out error),
            "zero-key curve must fail closed");
        Check(!KaihenExpressionPreset.TryCreateBindingFromCurve(
            "SkinnedMeshRenderer", "blendShape.Fcl_ALL_Joy", "../Body", 2, 0f, 10f, out binding, out error),
            "unsafe path must fail closed");
        Check(!KaihenExpressionPreset.TryCreateBindingFromCurve(
            "SkinnedMeshRenderer", "m_Enabled", "Body", 2, 0f, 1f, out binding, out error) &&
            error.Contains("未対応"), "unsupported property must fail closed");
        Check(!KaihenExpressionPreset.TryCreateBindingFromCurve(
            "Transform", "m_IsActive", "Face/Joy", 2, 1f, 1f, out binding, out error),
            "unsupported curve type must fail closed");

        // BuildPlan: real safely switchable presets only, skipped reasons recorded.
        var candidates = new List<ExpressionPresetCandidate> {
            Candidate("mode_smile", "Smile", Shape("Body", "Fcl_ALL_Joy", 80f), Toggle("Face/Joy", true)),
            Candidate("mode_missing", "MissingShape", Shape("Body", "Fcl_NotThere", 50f)),
            Candidate("mode_bad_value", "BadValue", Shape("Body", "Fcl_ALL_Joy", 150f)),
            Candidate("mode_bad_kind", "BadKind", new ExpressionBinding { kind = "material_color", path = "Body", name = "_Color" }),
            Candidate("mode_neutral", "Neutral") ,
            Candidate("mode_error", "SourceError", Shape("Body", "Fcl_ALL_Joy", 30f)),
            Candidate("mode_smile2", "Smile", Shape("Body", "Fcl_ALL_Joy", 10f)),
            Candidate("mode_cry", "Cry", Shape("Face", "Fcl_ALL_Sorrow", 65f)),
            Candidate("mode_wink", "Wink", Toggle("Face/Wink", true)),
            Candidate("mode_extra", "Extra", Shape("Body", "Fcl_ALL_Joy", 5f)),
            Candidate("mode_extra2", "Extra2", Shape("Body", "Fcl_ALL_Joy", 6f)),
        };
        candidates[4].change_default_face = true;
        candidates[5].source_error = "アニメーション参照切れ";
        var plan = KaihenExpressionPreset.BuildPlan(candidates, Inventory());
        Check(plan.status == "planned", "plan should be planned");
        Check(plan.presets.Count == 4, "plan must cap at 4 presets, got " + plan.presets.Count);
        Check(string.Join(",", plan.presets.Select(p => p.display_name).ToArray()) == "Smile,Cry,Wink,Extra",
            "planned preset order/names mismatch: " + string.Join(",", plan.presets.Select(p => p.display_name).ToArray()));
        Check(plan.presets.All(p => p.bindings.Count > 0), "every planned preset must have bindings");
        Check(plan.skipped_reasons.Any(r => r.Contains("MissingShape") && r.Contains("BlendShapeが見つかりません") && r.Contains("Fcl_NotThere")),
            "missing BlendShape skip reason not recorded");
        Check(plan.skipped_reasons.Any(r => r.Contains("BadValue") && r.Contains("0〜100")),
            "invalid BlendShape value skip reason not recorded");
        Check(plan.skipped_reasons.Any(r => r.Contains("BadKind") && r.Contains("未対応")),
            "unsupported binding skip reason not recorded");
        Check(plan.skipped_reasons.Any(r => r.Contains("既定顔モード") && r.Contains("Neutral")),
            "default face mode without bindings skip reason not recorded");
        Check(plan.skipped_reasons.Any(r => r.Contains("SourceError") && r.Contains("アニメーション参照切れ")),
            "source error skip reason not recorded");
        Check(plan.skipped_reasons.Any(r => r.Contains("同名") && r.Contains("Smile")),
            "duplicate name skip reason not recorded");
        Check(plan.skipped_reasons.Any(r => r.Contains("Extra2") && r.Contains("最大4件")),
            "max-preset skip reason not recorded");

        // Merge duplicate keys within one preset (last value wins) without dropping other keys.
        var merged = KaihenExpressionPreset.BuildPlan(new[] {
            Candidate("mode_dup", "Dup",
                Shape("Body", "Fcl_ALL_Joy", 10f),
                Shape("Body", "Fcl_ALL_Joy", 90f),
                Toggle("Face/Joy", true)),
        }, Inventory());
        Check(merged.presets.Count == 1 && merged.presets[0].bindings.Count == 2,
            "duplicate binding keys must merge");
        Check(Math.Abs(merged.presets[0].bindings.First(b => b.name == "Fcl_ALL_Joy").value - 90f) < 0.001f,
            "merged binding must use the last value");

        var emptyPlan = KaihenExpressionPreset.BuildPlan(Array.Empty<ExpressionPresetCandidate>(), Inventory());
        Check(emptyPlan.status == "unavailable" && !string.IsNullOrWhiteSpace(emptyPlan.reason),
            "empty candidates must be unavailable with a reason");
        var allSkipped = KaihenExpressionPreset.BuildPlan(new[] {
            Candidate("mode_missing", "MissingShape", Shape("Body", "Fcl_NotThere", 50f)),
        }, Inventory());
        Check(allSkipped.status == "unavailable" && allSkipped.presets.Count == 0 &&
              allSkipped.reason.Contains("BlendShapeが見つかりません"),
            "all-skipped plan must be unavailable with skip reason");
        Check(KaihenExpressionPreset.Unavailable("Face Emoが初期化されていません").status == "unavailable",
            "Explicit unavailable status mismatch");

        // Face close-up composition is deterministic and frames the head region.
        FaceCloseUpView view;
        Check(KaihenExpressionPreset.TryComputeFaceCloseUp(
            -0.4f, 0f, -0.3f, 0.4f, 1.6f, 0.3f, 0f, 1.42f, 0f,
            out view, out error), "valid face close-up rejected: " + error);
        Check(view != null && view.fov_degrees == 30f && view.camera_distance > 0.1f,
            "face close-up view invalid");
        Check(Math.Abs(view.center_x) < 0.001f && Math.Abs(view.center_z) < 0.001f &&
              view.center_y > 1.42f && view.center_y < 1.6f,
            "face close-up center must focus head region");
        Check(view.size_x > 0f && view.size_y > 0f && view.size_z > 0f &&
              view.view_dir_z > 0.9f && view.view_dir_y >= 0f,
            "face close-up framing values invalid");
        Check(float.IsFinite(view.camera_distance) && float.IsFinite(view.center_y),
            "face close-up values must be finite");
        FaceCloseUpView repeated;
        Check(KaihenExpressionPreset.TryComputeFaceCloseUp(
            -0.4f, 0f, -0.3f, 0.4f, 1.6f, 0.3f, 0f, 1.42f, 0f,
            out repeated, out error) &&
            repeated.center_x == view.center_x && repeated.center_y == view.center_y &&
            repeated.center_z == view.center_z && repeated.camera_distance == view.camera_distance &&
            repeated.fov_degrees == view.fov_degrees && repeated.view_dir_x == view.view_dir_x &&
            repeated.view_dir_y == view.view_dir_y && repeated.view_dir_z == view.view_dir_z,
            "face close-up composition must be deterministic");
        float nearPlaneOffset = view.camera_distance - view.size_z * 0.5f;
        Check(nearPlaneOffset > 0f, "camera must sit in front of the face box");
        Check(!KaihenExpressionPreset.TryComputeFaceCloseUp(
            -0.4f, 0f, -0.3f, 0.4f, 1.6f, 0.3f, 0f, 5f, 0f, out view, out error) &&
            !string.IsNullOrWhiteSpace(error), "head outside avatar bounds must fail closed");
        Check(!KaihenExpressionPreset.TryComputeFaceCloseUp(
            0f, 0f, 0f, 0f, 1.6f, 0.3f, 0f, 1.42f, 0f, out view, out error),
            "zero-width bounds must fail closed");
        Check(!KaihenExpressionPreset.TryComputeFaceCloseUp(
            float.NaN, 0f, -0.3f, 0.4f, 1.6f, 0.3f, 0f, 1.42f, 0f, out view, out error),
            "non-finite bounds must fail closed");
        Check(!KaihenExpressionPreset.TryComputeFaceCloseUp(
            -0.4f, 0f, -0.3f, 0.4f, 1.6f, 0.3f, 0f, 1.42f, 0f, out view, out error,
            fovDegrees: 0f), "invalid FOV must fail closed");
        Check(!KaihenExpressionPreset.TryComputeFaceCloseUp(
            -0.4f, 0f, -0.3f, 0.4f, 1.6f, 0.3f, 0f, 1.42f, 0f, out view, out error,
            distanceScale: 0f), "invalid distance scale must fail closed");

        // 4-angle Visual QA isolation: face/expression paths never enter the 4-angle set.
        const string Sid = "11111111-2222-4333-8444-555555555555";
        Check(KaihenExpressionPreset.FacePreviewRelativePath(Sid) == ".kaihenfactory/previews/" + Sid + "/face.png",
            "face preview path mismatch");
        Check(KaihenExpressionPreset.ExpressionPreviewRelativePath(Sid, 2) == ".kaihenfactory/previews/" + Sid + "/expression_2.png",
            "expression preview path mismatch");
        var fourAngles = new[] {
            ".kaihenfactory/previews/" + Sid + "/front.png",
            ".kaihenfactory/previews/" + Sid + "/diagonal.png",
            ".kaihenfactory/previews/" + Sid + "/back.png",
            ".kaihenfactory/previews/" + Sid + "/feet.png",
        };
        foreach (var p in fourAngles) {
            Check(KaihenExpressionPreset.IsFourAnglePreviewPath(Sid, p), "4-angle path not recognized: " + p);
            Check(!KaihenExpressionPreset.IsExpressionPreviewPath(Sid, p), "4-angle path must not be expression: " + p);
        }
        var facePath = KaihenExpressionPreset.FacePreviewRelativePath(Sid);
        var expressionPath = KaihenExpressionPreset.ExpressionPreviewRelativePath(Sid, 1);
        Check(KaihenExpressionPreset.IsExpressionPreviewPath(Sid, facePath), "face path must be expression preview");
        Check(KaihenExpressionPreset.IsExpressionPreviewPath(Sid, expressionPath), "expression path must be expression preview");
        Check(!KaihenExpressionPreset.IsFourAnglePreviewPath(Sid, facePath), "face path must not be 4-angle");
        Check(!KaihenExpressionPreset.IsFourAnglePreviewPath(Sid, expressionPath), "expression path must not be 4-angle");
        Check(!KaihenExpressionPreset.IsExpressionPreviewPath("22222222-2222-4333-8444-555555555555", expressionPath),
            "expression path must belong to selection id");
        Check(!KaihenExpressionPreset.IsExpressionPreviewPath(Sid, ".kaihenfactory/previews/" + Sid + "/../face.png"),
            "traversal path must be rejected");
        var combined = new List<string> { fourAngles[0], facePath, fourAngles[1], expressionPath, fourAngles[0], fourAngles[2], fourAngles[3] };
        var selected = KaihenExpressionPreset.SelectFourAnglePathsForQa(Sid, combined);
        Check(selected.SequenceEqual(fourAngles), "SelectFourAnglePathsForQa must keep only four unique angles");
        Check(KaihenExpressionPreset.SelectFourAnglePathsForQa(Sid, new[] { facePath, expressionPath }).Length == 0,
            "face/expression-only list must yield no 4-angle paths");

        Console.WriteLine("KAIHEN_EXPRESSION_PRESET_OK");
        return 0;
    }
}
"""


class ExpressionPresetCSharpTests(unittest.TestCase):
    def test_pure_csharp_expression_preset_helper(self):
        dotnet = shutil.which("dotnet")
        if not dotnet:
            self.skipTest("dotnet SDK not available to compile the pure C# expression helper")
        self.assertTrue(HELPER.is_file(), HELPER)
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
            shutil.copy2(HELPER, project_dir / "KaihenExpressionPreset.cs")
            (project_dir / "Program.cs").write_text(textwrap.dedent(PROGRAM), encoding="utf-8")
            (project_dir / "ExpressionPresetTests.csproj").write_text(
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
                f"C# expression helper test failed\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}",
            )
            self.assertIn("KAIHEN_EXPRESSION_PRESET_OK", result.stdout)

    def test_item300_faceemo_branch_animations_become_expression_preset_candidates(self):
        batch = BATCH.read_text(encoding="utf-8")
        has_fn = batch[batch.index("static bool HasFaceEmoBranchAnimation("):]
        has_fn = has_fn[:has_fn.index("static void AddFaceEmoBranchExpressionCandidates(")]
        for field in ("BaseAnimation", "LeftHandAnimation", "RightHandAnimation", "BothHandsAnimation"):
            self.assertIn(field, has_fn)
        add_fn = batch[batch.index("static void AddFaceEmoBranchExpressionCandidates("):]
        add_fn = add_fn[:add_fn.index("static List<ExpressionPresetCandidate> BuildFaceEmoExpressionCandidates(")]
        self.assertIn('id = modeId + "_branch_" + (branchIndex + 1),', add_fn)
        self.assertIn("change_default_face = false,", add_fn)
        self.assertIn('new[] { "Base", "Left", "Right", "Both" }', add_fn)
        self.assertIn("display = modeDisplay + \" \" + (branchIndex + 1);", add_fn)
        self.assertIn("ResolveFaceEmoExpressionClip", add_fn)
        self.assertIn("TryExtractFaceEmoClipBindings", add_fn)
        build_fn = batch[batch.index("static List<ExpressionPresetCandidate> BuildFaceEmoExpressionCandidates("):]
        build_fn = build_fn[:build_fn.index("static bool TryResolveExpressionTarget(")]
        self.assertIn("var hasBranchAnimationRefs = !mode.ChangeDefaultFace && mode.Branches != null &&", build_fn)
        self.assertIn("HasFaceEmoBranchAnimation(b)", build_fn)
        branch_call = build_fn.index("AddFaceEmoBranchExpressionCandidates(modeId, branchModeDisplay, mode, candidates);")
        branch_continue = build_fn.index("continue;", branch_call)
        mode_fallback = build_fn.index("var clip = mode.Animation != null")
        self.assertLess(branch_call, branch_continue)
        self.assertLess(branch_continue, mode_fallback)

    def test_batch_integration_keeps_expression_capture_out_of_4_angle_qa_and_output_assets(self):
        batch = BATCH.read_text(encoding="utf-8")
        helper_source = HELPER.read_text(encoding="utf-8")
        self.assertNotIn("using UnityEngine", helper_source)
        self.assertNotIn("using UnityEditor", helper_source)

        self.assertIn("var expressionCapture = RenderExpressionPreviews(saved, faceEmoSetup, job.selection_id, projectRoot);", batch)
        call_index = batch.index("RenderExpressionPreviews(saved, faceEmoSetup, job.selection_id, projectRoot)")
        qa_index = batch.index("EvaluateVisualQuality(", call_index)
        qa_call = batch[qa_index:qa_index + 420]
        self.assertIn("previewStatus, previewPaths", qa_call)
        self.assertNotIn("expressionCapture", qa_call)
        self.assertIn("KaihenExpressionPreset.SelectFourAnglePathsForQa(job.selection_id, previewPaths)", batch)
        self.assertIn("warnings.Add(\"表情プレビュー: \" + expressionCapture.reason);", batch)
        self.assertIn("face_preview_path = expressionCapture.face_preview_path ?? \"\"", batch)
        self.assertIn("expression_status = expressionCapture.status ?? \"unavailable\"", batch)
        self.assertIn("expression_reason = expressionCapture.reason ?? \"\"", batch)
        self.assertIn("expression_skipped_reasons = expressionCapture.skipped_reasons ?? Array.Empty<string>()", batch)
        self.assertIn("expression_presets = expressionCapture.presets ?? Array.Empty<ExpressionPresetResult>()", batch)

        expr_fn = batch[batch.index("static ExpressionPreviewCapture RenderExpressionPreviews("):]
        expr_fn = expr_fn[:expr_fn.index("static void RestoreExpressionOriginalsSafe(")]
        # Same framing/lighting contract as RenderUtilitySnapshot.
        self.assertIn("util = new PreviewRenderUtility();", expr_fn)
        self.assertIn("util.cameraFieldOfView = 30f;", expr_fn)
        self.assertIn("util.camera.backgroundColor = new Color(0.937f, 0.925f, 0.894f, 1f);", expr_fn)
        self.assertIn("util.lights[0].intensity = 1.15f;", expr_fn)
        self.assertIn("util.lights[0].transform.rotation = Quaternion.Euler(35f, 145f, 0f);", expr_fn)
        self.assertIn("util.lights[1].intensity = 0.55f;", expr_fn)
        self.assertIn("util.lights[1].transform.rotation = Quaternion.Euler(340f, 35f, 0f);", expr_fn)
        # Temporary clone + restore; never writes saved Prefab / CAU / history.
        self.assertIn("clone = util.InstantiatePrefabInScene(savedPrefab);", expr_fn)
        self.assertIn("KaihenExpressionPreset.TryComputeFaceCloseUp(", expr_fn)
        self.assertIn("binding.smr.SetBlendShapeWeight(binding.shapeIndex, binding.value);", expr_fn)
        self.assertIn("binding.toggleObject.SetActive(binding.enabled);", expr_fn)
        self.assertIn("RestoreExpressionOriginalsSafe(originalShapes, originalToggles);", expr_fn)
        self.assertIn("UnityEngine.Object.DestroyImmediate(clone);", expr_fn)
        self.assertIn("util.Cleanup();", expr_fn)
        self.assertIn("SetBlendShapeWeight(item.index, 0f)", expr_fn)
        self.assertIn("item.go.SetActive(item.active)", expr_fn)
        self.assertNotIn("PrefabUtility.SaveAsPrefabAsset", expr_fn)
        self.assertNotIn("AssetDatabase.SaveAssets", expr_fn)
        self.assertNotIn("EditorUtility.SetDirty", expr_fn)
        self.assertNotIn("File.WriteAllText", expr_fn)
        self.assertIn("ヘッドレス環境（GPU無効）のため表情プレビュー画像を生成しませんでした", expr_fn)
        self.assertIn("顔ボーン（Head）が見つからないため表情プレビューを生成できません", expr_fn)
        self.assertIn("Face Emoが初期化されていないため表情プリセットを取得できません", expr_fn)
        self.assertIn("TryCaptureExpressionCloneRender", expr_fn)
        self.assertIn("DeletePreviewFileQuietly(abs);", expr_fn)
        self.assertIn("DeletePreviewFileQuietly(faceAbs);", expr_fn)
        self.assertIn("KaihenExpressionPreset.BuildPlan(candidates, BuildExpressionAvailability(savedPrefab))", expr_fn)
        self.assertIn("KaihenExpressionPreset.FacePreviewRelativePath(selectionId)", expr_fn)
        self.assertIn("KaihenExpressionPreset.ExpressionPreviewRelativePath(selectionId, index)", expr_fn)

        # 4-angle renderer remains the only source of preview_paths.
        multi_fn = batch[batch.index("static void RenderMultiAnglePreviews("):]
        multi_fn = multi_fn[:multi_fn.index("static void CollectFaceEmoModes(")]
        for angle in ("front.png", "diagonal.png", "back.png", "feet.png"):
            self.assertIn(angle, multi_fn)
        self.assertNotIn("face.png", multi_fn)
        self.assertNotIn("expression_", multi_fn)
        self.assertIn("relPaths = rendered.ToArray();", multi_fn)

    def test_faceemo_editor_components_stripped_after_expression_previews(self):
        batch = BATCH.read_text(encoding="utf-8")
        self.assertIn("static int StripFaceEmoEditorComponents(GameObject root, List<string> warnings)", batch)
        strip_fn = batch[batch.index("static int StripFaceEmoEditorComponents("):]
        strip_fn = strip_fn[:strip_fn.index("static Type FindTypeInLoadedAssemblies(")]
        for comp in ("FaceEmoLauncherComponent", "MenuRepositoryComponent", "RestorationCheckpoint"):
            self.assertIn(f"root.GetComponentsInChildren<{comp}>(true)", strip_fn)
        self.assertIn("UnityEngine.Object.DestroyImmediate(c);", strip_fn)
        self.assertIn("FaceEmo editor component removal incomplete:", strip_fn)
        self.assertNotIn("FaceEmoPrefab", strip_fn[:strip_fn.index("warnings.Add")])

        render_idx = batch.index("var expressionCapture = RenderExpressionPreviews(saved, faceEmoSetup, job.selection_id, projectRoot);")
        precheck_idx = batch.index("var precheck = KaihenFaceEmoPrecheck.Check(", render_idx)
        strip_call_idx = batch.index("if (StripFaceEmoEditorComponents(instance, warnings) > 0)", precheck_idx)
        resave_idx = batch.index("saved = PrefabUtility.SaveAsPrefabAsset(instance, output, out bool stripSaveSuccess);", strip_call_idx)
        self.assertLess(render_idx, precheck_idx)
        self.assertLess(precheck_idx, strip_call_idx)
        self.assertLess(strip_call_idx, resave_idx)


if __name__ == "__main__":
    unittest.main()
