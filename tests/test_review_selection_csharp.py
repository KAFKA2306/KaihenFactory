"""Compile and run the pure C# review-selection boundary against mock rows.

The Unity Editor cannot run in CI, so this test compiles the dependency-free
KaihenReviewSelection.cs helper with the local .NET SDK and verifies the exact
fail-closed handoff rules used by Batch.SelectPendingUploads before CAU starts.
"""
from __future__ import annotations

import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


PROGRAM = r"""
using System;
using System.Collections.Generic;
using System.Linq;
using KaihenFactory;

public static class Program {
    const string Sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const string NewId = "11111111-1111-4111-8111-111111111111";
    const string Old1 = "22222222-2222-4222-8222-222222222222";
    const string Old2 = "33333333-3333-4333-8333-333333333333";
    const string GuidNew = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const string GuidOld1 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const string GuidOld2 = "cccccccccccccccccccccccccccccccc";

    static void ExpectThrow(Action action, string label) {
        try {
            action();
        } catch (InvalidOperationException) {
            return;
        }
        throw new Exception("expected fail-closed rejection: " + label);
    }

    static ReviewCatalogRow Row(string id, string state, string guid, string platform = "windows") {
        return new ReviewCatalogRow {
            selection_id = id,
            state = state,
            platform = platform,
            avatar_name = "Avatar " + id,
            visibility = "private",
            upload_setting_id = "Assets/Uploader/KaihenFactory/" + id + ".asset",
            output_prefab_guid = guid,
        };
    }

    static ReviewSelectionTarget Target(string id, string guid) {
        return new ReviewSelectionTarget {
            selection_id = id,
            upload_setting_id = "Assets/Uploader/KaihenFactory/" + id + ".asset",
            output_prefab_guid = guid,
            avatar_name = "Avatar " + id,
            visibility = "private",
            platforms = new[] { "windows" },
        };
    }

    static ReviewSelectionManifest Manifest(string sha, ReviewSelectionTarget[] targets) {
        return new ReviewSelectionManifest {
            schema_version = KaihenReviewSelection.SchemaVersion,
            catalog_sha256 = sha,
            selection_ids = targets.Select(t => t.selection_id).ToArray(),
            targets = targets,
        };
    }

    public static int Main() {
        var rows = new List<ReviewCatalogRow> {
            Row(NewId, "cau_registered", GuidNew),
            Row(Old1, "cau_registered", GuidOld1),
            Row(Old2, "cau_registered", GuidOld2),
        };
        var snapshot = rows.Select(r => r.selection_id + "|" + r.state + "|" + r.output_prefab_guid).ToArray();

        // 3 pending: single explicit selection -> only the chosen 1 is passed to CAU.
        var single = KaihenReviewSelection.Validate(
            Manifest(Sha, new[] { Target(NewId, GuidNew) }), rows, Sha);
        if (!single.SequenceEqual(new[] { NewId })) throw new Exception("single selection leaked another row");

        // Explicit two selection -> exactly those two.
        var two = KaihenReviewSelection.Validate(
            Manifest(Sha, new[] { Target(Old1, GuidOld1), Target(NewId, GuidNew) }), rows, Sha);
        if (!two.SequenceEqual(new[] { Old1, NewId })) throw new Exception("explicit two selection mismatch");

        // Empty selection fails closed.
        ExpectThrow(() => KaihenReviewSelection.Validate(Manifest(Sha, new ReviewSelectionTarget[0]), rows, Sha), "empty selection");

        // Catalog changed after the manifest was built (stale selection).
        ExpectThrow(() => KaihenReviewSelection.Validate(Manifest("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff", new[] { Target(NewId, GuidNew) }), rows, Sha), "stale catalog hash");

        // Invalid, duplicate, missing, or non-ready IDs fail closed.
        ExpectThrow(() => KaihenReviewSelection.Validate(
            Manifest(Sha, new[] { new ReviewSelectionTarget { selection_id = "not-a-uuid", upload_setting_id = "Assets/Uploader/KaihenFactory/not-a-uuid.asset", output_prefab_guid = GuidNew } }), rows, Sha), "invalid id");
        ExpectThrow(() => KaihenReviewSelection.Validate(
            new ReviewSelectionManifest { schema_version = 1, catalog_sha256 = Sha, selection_ids = new[] { NewId, NewId }, targets = new[] { Target(NewId, GuidNew), Target(NewId, GuidNew) } }, rows, Sha), "duplicate id");
        ExpectThrow(() => KaihenReviewSelection.Validate(
            Manifest(Sha, new[] { Target("44444444-4444-4444-8444-444444444444", GuidNew) }), rows, Sha), "missing id");

        var dismissed = new List<ReviewCatalogRow> { Row(NewId, "dismissed", GuidNew), rows[1], rows[2] };
        ExpectThrow(() => KaihenReviewSelection.Validate(
            Manifest(Sha, new[] { Target(NewId, GuidNew) }), dismissed, Sha), "dismissed id");

        // Output prefab changed under the same selection ID (overwritten target).
        var overwritten = new List<ReviewCatalogRow> { Row(NewId, "cau_registered", GuidNew), Row(Old1, "cau_registered", GuidOld1), rows[2] };
        ExpectThrow(() => KaihenReviewSelection.Validate(
            Manifest(Sha, new[] { Target(Old1, "dddddddddddddddddddddddddddddddd") }), overwritten, Sha), "overwritten output");

        // Partially uploaded multi-platform setting is not auto-selected.
        var partial = new List<ReviewCatalogRow> {
            Row(NewId, "cau_registered", GuidNew, "windows"),
            Row(NewId, "upload_confirmed_cau", GuidNew, "quest"),
        };
        ExpectThrow(() => KaihenReviewSelection.Validate(
            Manifest(Sha, new[] { Target(NewId, GuidNew) }), partial, Sha), "partial multi-platform");

        // Manifest/target mismatch (setting path or missing target) fails closed.
        var wrongSetting = Target(NewId, GuidNew);
        wrongSetting.upload_setting_id = "Assets/Other/" + NewId + ".asset";
        ExpectThrow(() => KaihenReviewSelection.Validate(Manifest(Sha, new[] { wrongSetting }), rows, Sha), "target setting mismatch");
        ExpectThrow(() => KaihenReviewSelection.Validate(
            new ReviewSelectionManifest { schema_version = 1, catalog_sha256 = Sha, selection_ids = new[] { NewId }, targets = new ReviewSelectionTarget[0] }, rows, Sha), "missing target metadata");

        // Validation is pure and leaves existing pending rows / saved outputs unchanged.
        var after = rows.Select(r => r.selection_id + "|" + r.state + "|" + r.output_prefab_guid).ToArray();
        if (!snapshot.SequenceEqual(after)) throw new Exception("validation mutated source rows");

        Console.WriteLine("KAIHEN_REVIEW_SELECTION_OK");
        return 0;
    }
}
"""


class ReviewSelectionCSharpTests(unittest.TestCase):
    def test_pure_csharp_selection_boundary_fail_closed(self):
        dotnet = shutil.which("dotnet")
        if not dotnet:
            self.skipTest("dotnet SDK not available to compile the pure C# selection helper")
        helper = ROOT / "unity" / "Editor" / "KaihenReviewSelection.cs"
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
            shutil.copy2(helper, project_dir / "KaihenReviewSelection.cs")
            (project_dir / "Program.cs").write_text(textwrap.dedent(PROGRAM), encoding="utf-8")
            (project_dir / "ReviewSelectionTests.csproj").write_text(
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
                timeout=180,
            )
            self.assertEqual(
                result.returncode,
                0,
                f"C# selection helper test failed\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}",
            )
            self.assertIn("KAIHEN_REVIEW_SELECTION_OK", result.stdout)


if __name__ == "__main__":
    unittest.main()
