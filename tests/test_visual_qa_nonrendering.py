"""Regression tests for Item 232 Visual QA non-rendering material handling.

The shipped C# classifier (`unity/Editor/KaihenVisualQa.cs`) is pure C# with
no UnityEngine dependency, so these tests compile it with `dotnet` and run
the same verdicts that `Batch.EvaluateVisualQuality` consumes. Unity batchmode
execution is not available in CI, so the integration contract with Batch.cs
is also asserted from source.
"""
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "unity" / "Editor" / "KaihenVisualQa.cs"
BATCH = ROOT / "unity" / "Editor" / "Batch.cs"

PROGRAM_CS = """using System;
using System.Globalization;
using KaihenFactory;

public static class Program {
    public static int Main(string[] args) {
        Console.OutputEncoding = System.Text.Encoding.UTF8;
        var inv = CultureInfo.InvariantCulture;
        if (args.Length >= 4 && args[0] == "scale") {
            var zero = KaihenVisualQa.IsEffectivelyZeroScale(
                float.Parse(args[1], inv), float.Parse(args[2], inv), float.Parse(args[3], inv));
            Console.WriteLine(zero ? "zero" : "rendering");
            return 0;
        }
        if (args.Length >= 10 && args[0] == "dist") {
            var dist = KaihenVisualQa.ComputePreviewCameraDistance(
                float.Parse(args[1], inv), float.Parse(args[2], inv), float.Parse(args[3], inv),
                float.Parse(args[4], inv), float.Parse(args[5], inv), float.Parse(args[6], inv),
                float.Parse(args[7], inv), float.Parse(args[8], inv), float.Parse(args[9], inv));
            Console.WriteLine(dist.ToString("R", inv));
            return 0;
        }
        if (args.Length >= 2 && args[0] == "package_hint") {
            Console.WriteLine(KaihenVisualQa.PackageHintFromAssetPath(args[1]));
            return 0;
        }
        if (args.Length >= 7 && args[0] == "format") {
            var detail = new KaihenVisualQa.MaterialIssueDetail {
                RendererPath = args[1],
                MaterialNames = new[] { args[2] },
                ShaderNames = new[] { args[3] },
                MaterialAssetPaths = new[] { args[4] },
                PackageHint = args[5],
            };
            Console.WriteLine(KaihenVisualQa.FormatMaterialIssueMessage(
                new[] { detail }, int.Parse(args[6], inv), 0f));
            return 0;
        }
        if (args.Length >= 2 && args[0] == "magenta") {
            Console.WriteLine(KaihenVisualQa.FormatMaterialIssueMessage(
                Array.Empty<KaihenVisualQa.MaterialIssueDetail>(), 0, float.Parse(args[1], inv)));
            return 0;
        }
        if (args.Length < 6) return 2;
        var verdict = KaihenVisualQa.ClassifyMaterialIssue(
            activeAndEnabled: args[0] == "1",
            renderableMeshRenderer: args[1] == "1",
            particleLikeRenderer: args[2] == "1",
            zeroScale: args[3] == "1",
            hasNullMaterialSlot: args[4] == "1",
            hasInvalidShader: args[5] == "1");
        Console.WriteLine(verdict.ToString());
        return 0;
    }
}
"""


def build_harness(workdir: Path) -> Path:
    dotnet = shutil.which("dotnet")
    if not dotnet:
        raise unittest.SkipTest("dotnet SDK is required to compile KaihenVisualQa.cs")
    workdir.mkdir(parents=True, exist_ok=True)
    version = subprocess.run(
        [dotnet, "--version"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60
    )
    if version.returncode != 0:
        raise AssertionError("dotnet --version failed: " + version.stderr)
    major = int(version.stdout.strip().split(".")[0])
    tfm = f"net{major}.0"
    (workdir / "harness.csproj").write_text(
        f"""<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>{tfm}</TargetFramework>
    <ImplicitUsings>disable</ImplicitUsings>
    <Nullable>disable</Nullable>
    <LangVersion>9.0</LangVersion>
    <AssemblyName>harness</AssemblyName>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="{SOURCE.as_posix()}" Link="KaihenVisualQa.cs" />
  </ItemGroup>
</Project>
""",
        encoding="utf-8",
    )
    (workdir / "Program.cs").write_text(PROGRAM_CS, encoding="utf-8")
    build = subprocess.run(
        [dotnet, "build", str(workdir / "harness.csproj"), "-c", "Release", "--nologo", "-v:q"],
        cwd=workdir,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=240,
    )
    if build.returncode != 0:
        raise AssertionError("C# harness build failed:\n" + build.stdout + "\n" + build.stderr)
    matches = sorted((workdir / "bin").rglob("harness.exe"))
    if not matches:
        raise AssertionError("harness.exe not produced")
    return matches[0]


class VisualQaNonRenderingMaterialTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.work = Path(cls._tmp.name)
        cls.harness = build_harness(cls.work / "harness")

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def classify(self, *, active=True, mesh=True, particle=False, zero=False, null_slot=True, invalid_shader=False):
        args = [
            "1" if active else "0",
            "1" if mesh else "0",
            "1" if particle else "0",
            "1" if zero else "0",
            "1" if null_slot else "0",
            "1" if invalid_shader else "0",
        ]
        proc = subprocess.run(
            [str(self.harness), *args],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=60,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        return proc.stdout.strip()

    def is_zero_scale(self, x: float, y: float, z: float) -> bool:
        proc = subprocess.run(
            [str(self.harness), "scale", str(x), str(y), str(z)],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=60,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        return proc.stdout.strip() == "zero"

    def test_zero_scale_mesh_renderer_with_null_material_is_ignored(self):
        # rurune Advanced/AvatarHight: active MeshRenderer, localScale (0,0,0),
        # builtin quad mesh, m_Materials [null].
        self.assertTrue(self.is_zero_scale(0.0, 0.0, 0.0))
        self.assertEqual(
            self.classify(mesh=True, zero=True, null_slot=True),
            "IgnoredNonRendering",
        )

    def test_zero_scale_mesh_renderer_with_error_shader_is_ignored(self):
        self.assertEqual(
            self.classify(mesh=True, zero=True, null_slot=False, invalid_shader=True),
            "IgnoredNonRendering",
        )

    def test_rendered_mesh_renderer_with_missing_material_stays_critical(self):
        self.assertEqual(
            self.classify(mesh=True, zero=False, null_slot=True),
            "Critical",
        )

    def test_rendered_mesh_renderer_with_error_shader_stays_critical(self):
        self.assertEqual(
            self.classify(mesh=True, zero=False, null_slot=False, invalid_shader=True),
            "Critical",
        )

    def test_active_particle_renderer_with_null_material_is_ignored(self):
        # rurune Advanced/butterfly/world/target_constraint/kabecollision:
        # active ParticleSystemRenderer, non-zero scale, null material only.
        self.assertFalse(self.is_zero_scale(50.11, -50.11, 50.11))
        self.assertEqual(
            self.classify(mesh=False, particle=True, zero=False, null_slot=True),
            "IgnoredNonRendering",
        )

    def test_active_particle_renderer_with_error_shader_is_critical(self):
        self.assertEqual(
            self.classify(mesh=False, particle=True, zero=False, null_slot=False, invalid_shader=True),
            "Critical",
        )

    def test_zero_scale_particle_renderer_with_error_shader_is_ignored(self):
        self.assertEqual(
            self.classify(mesh=False, particle=True, zero=True, null_slot=False, invalid_shader=True),
            "IgnoredNonRendering",
        )

    def test_inactive_renderers_are_not_flagged(self):
        # The four inactive rurune ParticleSystemRenderers have null materials.
        self.assertEqual(
            self.classify(active=False, mesh=False, particle=True, zero=False, null_slot=True),
            "Ok",
        )
        self.assertEqual(
            self.classify(active=False, mesh=True, zero=False, null_slot=True),
            "Ok",
        )
        self.assertEqual(
            self.classify(active=False, mesh=True, zero=False, null_slot=False, invalid_shader=True),
            "Ok",
        )

    def test_valid_materials_remain_ok(self):
        self.assertEqual(
            self.classify(mesh=True, zero=False, null_slot=False, invalid_shader=False),
            "Ok",
        )
        self.assertEqual(
            self.classify(mesh=False, particle=True, zero=False, null_slot=False, invalid_shader=False),
            "Ok",
        )

    def test_scale_classification_keeps_real_meshes_renderable(self):
        self.assertTrue(self.is_zero_scale(0.0, 1.0, 1.0))
        self.assertTrue(self.is_zero_scale(1.0, 0.0, 1.0))
        self.assertTrue(self.is_zero_scale(1.0, 1.0, 0.0))
        self.assertTrue(self.is_zero_scale(0.000001, 1.0, 1.0))
        self.assertFalse(self.is_zero_scale(0.01, 0.01, 0.01))
        self.assertFalse(self.is_zero_scale(1.0, -50.11, 1.0))
        self.assertFalse(self.is_zero_scale(50.11, -50.11, 50.11))

    def run_harness(self, *args: str) -> str:
        proc = subprocess.run(
            [str(self.harness), *args],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=60,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        return proc.stdout.strip()

    def test_material_issue_message_includes_renderer_material_shader_and_package_clues(self):
        message = self.run_harness(
            "format",
            "Body/Outfit_Dress",
            "Dress_Material",
            "liltoon",
            "Assets/PackageA/Materials/Dress.mat",
            "Assets/PackageA",
            "1",
        )
        self.assertIn("レンダラー「Body/Outfit_Dress」", message)
        self.assertIn("マテリアル「Dress_Material」", message)
        self.assertIn("シェーダー「liltoon」", message)
        self.assertIn("参照元「Assets/PackageA/Materials/Dress.mat」", message)
        self.assertIn("パッケージ候補「Assets/PackageA」", message)
        self.assertIn("マテリアル設定と同梱パッケージを確認", message)
        self.assertEqual(self.run_harness("package_hint", "Assets/PackageA/Materials/Dress.mat"), "Assets/PackageA")
        self.assertEqual(self.run_harness("package_hint", "Packages/com.vrchat.base/Materials/X.mat"), "Packages/com.vrchat.base")

    def test_magenta_only_message_uses_japanese_magenta_wording(self):
        message = self.run_harness("magenta", "0.015")
        self.assertIn("マゼンタ色の異常", message)
        self.assertIn("マテリアル設定と同梱パッケージを確認", message)


class VisualQaIntegrationContractTests(unittest.TestCase):
    def test_batch_uses_non_rendering_classifier_without_downgrading_real_errors(self):
        batch = BATCH.read_text(encoding="utf-8")
        self.assertIn("KaihenVisualQa.ClassifyMaterialIssue(", batch)
        self.assertIn("KaihenVisualQa.IsEffectivelyZeroScale(scale.x, scale.y, scale.z)", batch)
        self.assertIn("var scale = r.transform.lossyScale;", batch)
        self.assertIn("r is ParticleSystemRenderer || r is TrailRenderer || r is LineRenderer", batch)
        self.assertIn("if (verdict == KaihenVisualQa.MaterialIssueVerdict.Critical) {", batch)
        self.assertIn("} else if (verdict == KaihenVisualQa.MaterialIssueVerdict.IgnoredNonRendering) {", batch)
        self.assertIn("AddCheck(\"non_rendering_material_ignored\", \"info\",", batch)
        self.assertIn("AddCheck(\"error_shader_or_missing_material\", \"critical\",", batch)
        self.assertNotIn("ignoredNonRenderingMaterials.Count > 0) {\n                AddCheck(\"non_rendering_material_ignored\", \"warning\"", batch)

    def test_batch_scans_particle_renderers_while_keeping_mesh_only_helpers(self):
        batch = BATCH.read_text(encoding="utf-8")
        loop = batch[batch.index("foreach (var r in instance.GetComponentsInChildren<Renderer>(true)) {"):]
        loop = loop[:loop.index("var anim = instance.GetComponent<Animator>();")]
        self.assertIn("if (r == null || !r.gameObject.activeInHierarchy || !r.enabled) continue;", loop)
        self.assertIn("if (IsHelperRenderer(r)) continue;", loop)
        self.assertIn("errorShaders.Add(rel);", loop)
        self.assertIn("ignoredNonRenderingMaterials.Add(rel);", loop)

    def test_batch_collects_renderer_material_shader_and_package_clues_for_visual_qa(self):
        batch = BATCH.read_text(encoding="utf-8")
        self.assertIn("var materialIssueDetails = new List<KaihenVisualQa.MaterialIssueDetail>();", batch)
        self.assertIn("RendererPath = rel,", batch)
        self.assertIn("MaterialNames = materialNames.ToArray(),", batch)
        self.assertIn("ShaderNames = shaderNames.ToArray(),", batch)
        self.assertIn("MaterialAssetPaths = materialAssetPaths.ToArray(),", batch)
        self.assertIn("PackageHint = string.Join(\" / \", packageHints.Distinct().ToArray()),", batch)
        self.assertIn("var hint = KaihenVisualQa.PackageHintFromAssetPath(matPath);", batch)
        self.assertIn("var hint = KaihenVisualQa.PackageHintFromAssetPath(rel);", batch)
        self.assertIn("materialNames.Add(string.IsNullOrWhiteSpace(m.name) ? \"名称未設定\" : m.name);", batch)
        self.assertIn("shaderNames.Add(m.shader == null ? \"シェーダーなし\" : (m.shader.name ?? \"シェーダーなし\"));", batch)
        self.assertIn("var materialSummary = KaihenVisualQa.FormatMaterialIssueMessage(", batch)
        self.assertIn("AddCheck(\"error_shader_or_missing_material\", \"critical\",", batch)
        self.assertIn("materialSummary,", batch)

    def test_visual_qa_classifier_has_no_unity_dependency(self):
        source = SOURCE.read_text(encoding="utf-8")
        self.assertNotIn("using UnityEngine", source)
        self.assertNotIn("using UnityEditor", source)

    def test_batch_uses_3d_preview_camera_distance_and_skips_zero_scale_bounds(self):
        batch = BATCH.read_text(encoding="utf-8")
        self.assertIn("KaihenVisualQa.ComputePreviewCameraDistance(", batch)
        self.assertIn("aspect: 1.0f", batch)
        self.assertIn("if (qaMetrics.has_data && (qaMetrics.min_foreground_ratio < 0.06f || qaMetrics.max_border_clip_ratio > 0.03f))", batch)
        bounds_fn = batch[batch.index("static bool ComputeVisibleAvatarBounds("):]
        bounds_fn = bounds_fn[:bounds_fn.index("static RenderPixelMetrics AnalyzeRenderTexture(")]
        self.assertIn("KaihenVisualQa.IsEffectivelyZeroScale(scale.x, scale.y, scale.z)", bounds_fn)


class PreviewFramingDistanceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.work = Path(cls._tmp.name)
        cls.harness = build_harness(cls.work / "harness")

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def compute_dist(self, extents, view_dir, fov=30.0, aspect=1.0, scale=1.10):
        args = [
            "dist",
            *(str(v) for v in extents),
            *(str(v) for v in view_dir),
            str(fov),
            str(aspect),
            str(scale),
        ]
        proc = subprocess.run(
            [str(self.harness), *args],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=30,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        return float(proc.stdout.strip())

    def test_front_and_diagonal_views_keep_near_face_inside_frustum(self):
        import math

        extents = (0.50, 0.80, 0.40)
        fov = 30.0
        tan_half = math.tan(math.radians(fov * 0.5))
        for view_dir in [(0.0, 0.06, 1.0), (0.55, 0.12, 0.85), (0.0, 0.08, -1.0)]:
            vlen = math.sqrt(sum(c * c for c in view_dir))
            v = tuple(c / vlen for c in view_dir)
            dist = self.compute_dist(extents, view_dir, fov=fov, aspect=1.0, scale=1.10)
            half_d = sum(abs(v[i]) * extents[i] for i in range(3))
            near_dist = dist - half_d
            self.assertGreater(near_dist * tan_half, extents[1])


if __name__ == "__main__":
    unittest.main()
