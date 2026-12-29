import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import audit_licenses_and_sbom as audit  # noqa: E402
import build_release_package as packager  # noqa: E402


class LicenseAuditAndSbomTests(unittest.TestCase):
    def test_spdx_evaluator_accepts_permissive_and_rejects_copyleft(self):
        self.assertTrue(audit.evaluate_license_expression("MIT").allowed)
        self.assertTrue(audit.evaluate_license_expression("MIT/Apache-2.0").allowed)
        self.assertTrue(
            audit.evaluate_license_expression("(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0").allowed
        )
        self.assertTrue(
            audit.evaluate_license_expression("Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT").allowed
        )
        or_with_lgpl = audit.evaluate_license_expression("MIT OR Apache-2.0 OR LGPL-2.1-or-later")
        self.assertTrue(or_with_lgpl.allowed)
        self.assertIn("MIT", or_with_lgpl.elected)

        for bad in (
            "GPL-3.0-only",
            "GPL-2.0-or-later",
            "AGPL-3.0-only",
            "LGPL-2.1-only",
            "(MIT OR Apache-2.0) AND GPL-3.0-only",
            "NONE",
            "",
            None,
            "Proprietary-Unknown",
        ):
            with self.subTest(expr=bad):
                res = audit.evaluate_license_expression(bad)
                self.assertFalse(res.allowed, f"Expected failure for {bad!r}")

    def test_synthetic_forbidden_dependency_fails_audit_cli(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            meta = {
                "packages": [
                    {
                        "id": "kaihenfactory 0.1.0 (path+file:///repo)",
                        "name": "kaihenfactory",
                        "version": "0.1.0",
                        "source": None,
                        "license": None,
                        "manifest_path": str(ROOT / "Cargo.toml"),
                    },
                    {
                        "id": "bad-gpl-crate 1.0.0 (registry+https://github.com/rust-lang/crates.io-index)",
                        "name": "bad-gpl-crate",
                        "version": "1.0.0",
                        "source": "registry+https://github.com/rust-lang/crates.io-index",
                        "license": "GPL-3.0-only",
                        "manifest_path": str(tmp_path / "Cargo.toml"),
                    },
                ],
                "resolve": {"root": "kaihenfactory 0.1.0 (path+file:///repo)"},
            }
            meta_file = tmp_path / "meta.json"
            meta_file.write_text(json.dumps(meta), encoding="utf-8")
            out_dir = tmp_path / "out"
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPTS / "audit_licenses_and_sbom.py"),
                    "--repo-root",
                    str(ROOT),
                    "--metadata-json",
                    str(meta_file),
                    "--out-dir",
                    str(out_dir),
                    "--no-license-texts",
                ],
                capture_output=True,
                text=True,
                encoding="utf-8",
            )
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("bad-gpl-crate", proc.stdout)
            report = json.loads((out_dir / "licenses-report.json").read_text(encoding="utf-8"))
            self.assertFalse(report["ok"])
            self.assertEqual(report["violation_count"], 1)
            self.assertTrue(report["violations"][0]["forbidden_copyleft"])

    def test_live_cargo_metadata_audit_and_deterministic_sbom(self):
        report1, notices1, sbom1 = audit.audit_and_build(ROOT, collect_texts=False)
        report2, notices2, sbom2 = audit.audit_and_build(ROOT, collect_texts=False)

        self.assertTrue(report1["ok"], report1["violations"])
        self.assertEqual(report1["violation_count"], 0)
        self.assertGreater(report1["total_crates"], 200)
        crate_names = {c["name"] for c in report1["crates"]}
        self.assertIn("duckdb", crate_names)
        self.assertIn("eframe", crate_names)
        ext_names = {(e["name"], e["version"], e["license"]) for e in report1["external_components"]}
        self.assertIn(("vrc-get", "1.9.2", "MIT"), ext_names)

        self.assertEqual(notices1, notices2)
        self.assertEqual(sbom1, sbom2)
        self.assertEqual(sbom1["spdxVersion"], "SPDX-2.3")
        self.assertEqual(sbom1["dataLicense"], "CC0-1.0")
        self.assertIn("vrc-get", notices1)
        self.assertTrue(
            any(
                r["relationshipType"] == "RUNTIME_DEPENDENCY_OF"
                and "ext-vrc-get" in r["spdxElementId"]
                for r in sbom1["relationships"]
            )
        )


class ReleasePackagerAndWorkflowTests(unittest.TestCase):
    def test_build_release_package_with_and_without_license(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            fake_repo = tmp_path / "repo"
            fake_repo.mkdir()
            shutil.copy2(ROOT / "Cargo.toml", fake_repo / "Cargo.toml")
            shutil.copy2(ROOT / "Cargo.lock", fake_repo / "Cargo.lock")
            meta_file = tmp_path / "meta.json"
            meta_file.write_text(
                json.dumps({
                    "packages": [
                        {
                            "id": "kaihenfactory 0.1.0 (path+file:///repo)",
                            "name": "kaihenfactory",
                            "version": "0.1.0",
                            "source": None,
                            "license": None,
                            "manifest_path": str(fake_repo / "Cargo.toml"),
                        },
                        {
                            "id": "serde 1.0.0 (registry+https://github.com/rust-lang/crates.io-index)",
                            "name": "serde",
                            "version": "1.0.0",
                            "source": "registry+https://github.com/rust-lang/crates.io-index",
                            "license": "MIT OR Apache-2.0",
                            "manifest_path": str(tmp_path / "serde" / "Cargo.toml"),
                        },
                    ],
                    "resolve": {"root": "kaihenfactory 0.1.0 (path+file:///repo)"},
                }),
                encoding="utf-8",
            )
            fake_exe = tmp_path / "kaihenfactory.exe"
            fake_exe.write_bytes(b"MZ-synthetic-exe")

            out_no_lic = tmp_path / "out_no_lic"
            summary = packager.build_release(
                fake_repo,
                exe_path=fake_exe,
                out_dir=out_no_lic,
                skip_installer=True,
                metadata_json=meta_file,
            )
            self.assertFalse(summary["license_included"])
            self.assertFalse(summary["eula_included"])
            self.assertFalse(summary["readme_ja_included"])
            self.assertTrue(Path(summary["portable_zip"]).is_file())
            sums = (out_no_lic / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines()
            for line in sums:
                digest, fname = line.split("  ", 1)
                self.assertEqual(
                    hashlib.sha256((out_no_lic / fname).read_bytes()).hexdigest(),
                    digest,
                )

            # Simulate proprietary BOOTH distribution with installer/EULA-ja.txt and README-ja.txt (without root LICENSE)
            (fake_repo / "installer").mkdir()
            shutil.copy2(ROOT / "installer" / "EULA-ja.txt", fake_repo / "installer" / "EULA-ja.txt")
            shutil.copy2(ROOT / "installer" / "README-ja.txt", fake_repo / "installer" / "README-ja.txt")
            out_with_eula = tmp_path / "out_with_eula"
            summary_eula = packager.build_release(
                fake_repo,
                exe_path=fake_exe,
                out_dir=out_with_eula,
                skip_installer=True,
                metadata_json=meta_file,
            )
            self.assertFalse(summary_eula["license_included"])
            self.assertTrue(summary_eula["eula_included"])
            self.assertTrue(summary_eula["readme_ja_included"])
            inv_eula = json.loads((out_with_eula / "release-inventory.json").read_text(encoding="utf-8"))
            self.assertIn("EULA-ja.txt", inv_eula)
            self.assertIn("README-ja.txt", inv_eula)
            self.assertIn("THIRD_PARTY_LICENSES.txt", inv_eula)
            self.assertNotIn("LICENSE", inv_eula)

            # Now simulate owner adding LICENSE
            (fake_repo / "LICENSE").write_text("MIT License\n", encoding="utf-8")
            out_with_lic = tmp_path / "out_with_lic"
            summary_lic = packager.build_release(
                fake_repo,
                exe_path=fake_exe,
                out_dir=out_with_lic,
                skip_installer=True,
                metadata_json=meta_file,
            )
            self.assertTrue(summary_lic["license_included"])
            inv = json.loads((out_with_lic / "release-inventory.json").read_text(encoding="utf-8"))
            self.assertIn("LICENSE", inv)

    def test_nsis_installer_preserves_non_destructive_contract(self):
        nsi = (ROOT / "installer" / "KaihenFactory.nsi").read_text(encoding="utf-8")
        eula = (ROOT / "installer" / "EULA-ja.txt").read_text(encoding="utf-8")
        readme_ja = (ROOT / "installer" / "README-ja.txt").read_text(encoding="utf-8")
        self.assertIn("BOOTH", eula)
        self.assertIn("要確定", eula)
        self.assertIn("KaihenFactoryData", eula)
        self.assertIn("コマンド入力", readme_ja)
        for dev_cmd in ("mise ", "cargo ", "uv run", "git clone", "powershell"):
            self.assertNotIn(dev_cmd, readme_ja.casefold())
        self.assertFalse((ROOT / "LICENSE").exists(), "Do not add root LICENSE in repo")
        self.assertIn("RequestExecutionLevel user", nsi)
        self.assertIn("Unicode True", nsi)
        self.assertIn(r'InstallDir "$LOCALAPPDATA\Programs\KaihenFactory"', nsi)
        self.assertIn('!insertmacro MUI_LANGUAGE "Japanese"', nsi)
        self.assertIn('!insertmacro MUI_LANGUAGE "English"', nsi)
        self.assertIn('EULA-ja.txt', nsi)
        self.assertIn('README-ja.txt', nsi)
        self.assertIn(r'HKCU "${UNINSTALL_REG_KEY}"', nsi)
        self.assertIn('RMDir "$INSTDIR"', nsi)
        self.assertNotIn("RMDir /r", nsi)
        uninstall_lines = [
            line.strip()
            for line in nsi.split('Section "Uninstall"', 1)[1].splitlines()
            if line.strip() and not line.strip().startswith(";")
        ]
        uninstall_code = "\n".join(uninstall_lines)
        self.assertNotIn("config.json", uninstall_code)
        self.assertNotIn("KaihenFactoryData", uninstall_code)

    def test_single_github_workflow_covers_release_gates(self):
        workflows = list((ROOT / ".github" / "workflows").glob("*.y*ml"))
        self.assertEqual(len(workflows), 2, f"Expected verify and evidence-gated publish workflows, found: {workflows}")
        wf_text = (ROOT / ".github" / "workflows" / "verify.yml").read_text(encoding="utf-8")
        for expected in (
            "pytest",
            "compile_dbt.py",
            "cargo test --locked",
            "cargo build --locked --release",
            "build_release_package.py",
            "SHA256SUMS.txt",
            "actions/attest-build-provenance",
            "actions/upload-artifact",
        ):
            self.assertIn(expected, wf_text)
        publish_text = (ROOT / ".github" / "workflows" / "publish-candidate.yml").read_text(encoding="utf-8")
        self.assertIn("workflow_dispatch", publish_text)
        self.assertIn("verify_candidate_evidence.py", publish_text)
        self.assertIn("candidate-manifest.json", publish_text)
        self.assertNotIn("release edit", publish_text)
