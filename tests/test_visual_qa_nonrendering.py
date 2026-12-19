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
        var inv = CultureInfo.InvariantCulture;
        if (args.Length >= 4 && args[0] == "scale") {
            var zero = KaihenVisualQa.IsEffectivelyZeroScale(
                float.Parse(args[1], inv), float.Parse(args[2], inv), float.Parse(args[3], inv));
            Console.WriteLine(zero ? "zero" : "rendering");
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

    def test_visual_qa_classifier_has_no_unity_dependency(self):
        source = SOURCE.read_text(encoding="utf-8")
        self.assertNotIn("using UnityEngine", source)
        self.assertNotIn("using UnityEditor", source)


if __name__ == "__main__":
    unittest.main()
