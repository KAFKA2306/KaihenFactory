"""Compile and run the pure C# KaihenAutoUploadGuard tests (Item 390).

Verifies all fail-closed safety guards for the opt-in auto-upload route without
invoking Unity, reading credentials, or performing any real upload.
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
using KaihenFactory;

public static class Program {
    static void ExpectThrow(Action action, string label) {
        try {
            action();
        } catch (InvalidOperationException) {
            return;
        }
        throw new Exception("expected fail-closed rejection: " + label);
    }

    static AutoUploadOptions ValidOptions(bool dryRun = true, string visibility = "") {
        return new AutoUploadOptions {
            opt_in = true,
            owner_confirm_token = KaihenAutoUploadGuard.RequiredConfirmToken,
            visibility = visibility,
            allow_public_override = false,
            dry_run = dryRun,
        };
    }

    public static int Main() {
        // Default OFF: opt-in not set -> rejected.
        ExpectThrow(() => KaihenAutoUploadGuard.Evaluate(
            new AutoUploadOptions { opt_in = false, owner_confirm_token = KaihenAutoUploadGuard.RequiredConfirmToken, dry_run = true },
            true, "usr_owner", "usr_owner", 0, true, false,
            "11111111-1111-4111-8111-111111111111", "windows", "avtr_1", "abc"), "opt_in false");

        // Missing or wrong owner confirm token -> rejected.
        ExpectThrow(() => KaihenAutoUploadGuard.ValidateOptIn(true, ""), "empty confirm token");
        ExpectThrow(() => KaihenAutoUploadGuard.ValidateOptIn(true, "wrong"), "wrong confirm token");

        // Visibility: empty defaults to private; public without override is rejected.
        if (KaihenAutoUploadGuard.EnforceVisibility("") != "private")
            throw new Exception("empty visibility must default to private");
        if (KaihenAutoUploadGuard.EnforceVisibility("private") != "private")
            throw new Exception("private visibility rejected");
        ExpectThrow(() => KaihenAutoUploadGuard.EnforceVisibility("public", false), "public without override");
        if (KaihenAutoUploadGuard.EnforceVisibility("public", true) != "public")
            throw new Exception("public with explicit override should pass");
        ExpectThrow(() => KaihenAutoUploadGuard.EnforceVisibility("friends", false), "invalid visibility");

        // Ownership & login guards.
        ExpectThrow(() => KaihenAutoUploadGuard.ValidateOwnership(false, "", ""), "not logged in");
        ExpectThrow(() => KaihenAutoUploadGuard.ValidateOwnership(true, "   ", ""), "blank user id");
        ExpectThrow(() => KaihenAutoUploadGuard.ValidateOwnership(true, "usr_owner", "usr_other"), "author mismatch");
        KaihenAutoUploadGuard.ValidateOwnership(true, "usr_owner", "usr_owner");
        KaihenAutoUploadGuard.ValidateOwnership(true, "usr_owner", "");

        // FaceEmo editor-only 3 components remaining -> rejected.
        ExpectThrow(() => KaihenAutoUploadGuard.ValidateFaceEmoClean(1), "faceemo component left");
        KaihenAutoUploadGuard.ValidateFaceEmoClean(0);

        // Lock and duplicate-upload prevention.
        ExpectThrow(() => KaihenAutoUploadGuard.ValidateLockAndIdle(false, false), "missing writer lock");
        ExpectThrow(() => KaihenAutoUploadGuard.ValidateLockAndIdle(true, true), "upload already in progress");

        // Dry-run happy path passes all guards and enforces private.
        var res = KaihenAutoUploadGuard.Evaluate(
            ValidOptions(dryRun: true, visibility: ""),
            true, "usr_owner", "usr_owner", 0, true, false,
            "11111111-1111-4111-8111-111111111111", "windows", "avtr_1", "sha256_value");
        if (!res.allowed || !res.dry_run || res.enforced_visibility != "private" || res.reason != "dry_run_passed_all_guards")
            throw new Exception("unexpected dry-run result");

        Console.WriteLine("KAIHEN_AUTO_UPLOAD_GUARD_OK");
        return 0;
    }
}
"""


class AutoUploadGuardCSharpTests(unittest.TestCase):
    def test_interactive_editor_menu_items_and_delay_call(self):
        batch = (ROOT / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        self.assertIn('[MenuItem("Tools/KaihenFactory/Dry-run auto-upload selected")]', batch)
        self.assertIn('[MenuItem("Tools/KaihenFactory/Auto-upload selected (private)")]', batch)
        self.assertIn("EditorUtility.DisplayDialog(", batch)
        self.assertIn("EditorApplication.delayCall += () => AutoUploadSelectedAsync(null);", batch)
        self.assertIn("allow_public_override = false,", batch)
        self.assertIn('visibility = "private",', batch)

    def test_pure_csharp_auto_upload_guard_fail_closed(self):
        dotnet = shutil.which("dotnet")
        if not dotnet:
            self.skipTest("dotnet SDK not available to compile KaihenAutoUploadGuard.cs")
        helper = ROOT / "unity" / "Editor" / "KaihenAutoUploadGuard.cs"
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
            shutil.copy2(helper, project_dir / "KaihenAutoUploadGuard.cs")
            (project_dir / "Program.cs").write_text(textwrap.dedent(PROGRAM), encoding="utf-8")
            (project_dir / "AutoUploadGuardTests.csproj").write_text(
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
                f"C# auto-upload guard test failed\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}",
            )
            self.assertIn("KAIHEN_AUTO_UPLOAD_GUARD_OK", result.stdout)

    def test_batch_auto_upload_static_contracts(self):
        batch = (ROOT / "unity" / "Editor" / "Batch.cs").read_text(encoding="utf-8")
        self.assertIn("static async void AutoUploadSelectedAsync(AutoUploadOptions optionOverrides)", batch)
        start = batch.index("static async void AutoUploadSelectedAsync(AutoUploadOptions optionOverrides)")
        end = batch.index("static void WriteAutoUploadResult(", start)
        section = batch[start:end]
        # 1. No deadlock-prone blocking wait on Unity main thread.
        self.assertNotIn("GetAwaiter().GetResult()", section)
        # 2. No hardcoded empty existingAuthorId bypassing ownership guard.
        self.assertNotIn('existingAuthorId = ""', section)
        self.assertIn("VRCApi.GetAvatar(blueprintId", section)
        # 3. Exact global VRCSdkControlPanel namespace verified against VRCSDK 3.10.5.
        self.assertNotIn("VRC.SDKBase.Editor.Api.VRCSdkControlPanel", section)
        self.assertIn("VRCSdkControlPanel.TryGetBuilder<VRC.SDK3A.Editor.IVRCSdkAvatarBuilderApi>", section)
        # 4. No silent catch { } swallowing result write errors.
        self.assertNotIn("catch { }", section)
        # 5. Result file written after BuildAndUpload completes.
        build_idx = section.index("await builder.BuildAndUpload(")
        write_after_idx = section.index("WriteAutoUploadResult(resultPath, new AutoUploadGuardResult", build_idx)
        self.assertGreater(write_after_idx, build_idx)
        self.assertIn('reason = "upload_succeeded"', section[build_idx:])


if __name__ == "__main__":
    unittest.main()
