from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

from verify_candidate_evidence import verify  # noqa: E402


class CandidateEvidenceTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.candidate = {
            "schema": "kaihenfactory-candidate/v1",
            "candidate_id": "12345-1",
            "commit_sha": "a" * 40,
            "workflow_run_id": "12345",
            "artifact_sha256": {"KaihenFactory-Setup.exe": "b" * 64},
        }
        self.evidence = {
            "schema": "kaihenfactory-candidate-evidence/v1",
            **{key: self.candidate[key] for key in (
                "candidate_id", "commit_sha", "workflow_run_id", "artifact_sha256"
            )},
            "checks": {
                "rust_test": "passed",
                "rust_build": "passed",
                "python_tests": "passed",
                "gui_local": "passed",
                "gui_external": "passed",
            },
        }
        self.evidence["artifact_sha256"] = dict(self.candidate["artifact_sha256"])

    def write_inputs(self):
        candidate_path = self.root / "candidate.json"
        evidence_path = self.root / "evidence.json"
        candidate_path.write_text(json.dumps(self.candidate), encoding="utf-8")
        evidence_path.write_text(json.dumps(self.evidence), encoding="utf-8")
        return candidate_path, evidence_path

    def test_matching_passed_evidence_is_accepted(self):
        verify(*self.write_inputs())

    def test_failed_required_check_is_rejected(self):
        self.evidence["checks"]["gui_external"] = "failed"
        with self.assertRaisesRegex(ValueError, "did not pass.*gui_external"):
            verify(*self.write_inputs())

    def test_missing_required_check_is_rejected(self):
        del self.evidence["checks"]["rust_test"]
        with self.assertRaisesRegex(ValueError, "checks are missing.*rust_test"):
            verify(*self.write_inputs())

    def test_unrun_required_check_is_rejected(self):
        self.evidence["checks"]["gui_external"] = "not_run"
        with self.assertRaisesRegex(ValueError, "did not pass.*gui_external"):
            verify(*self.write_inputs())

    def test_different_candidate_build_is_rejected(self):
        self.evidence["artifact_sha256"]["KaihenFactory-Setup.exe"] = "c" * 64
        with self.assertRaisesRegex(ValueError, "artifact_sha256 does not match"):
            verify(*self.write_inputs())

    def test_selected_workflow_run_must_match_manifest(self):
        with self.assertRaisesRegex(ValueError, "selected artifact run"):
            verify(*self.write_inputs(), expected_run_id="99999")


if __name__ == "__main__":
    unittest.main()
