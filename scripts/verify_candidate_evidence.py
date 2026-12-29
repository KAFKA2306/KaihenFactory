"""Fail-closed gate for publishing a build with Rust and GUI evidence."""
from __future__ import annotations

import argparse
import json
import re
from pathlib import Path

REQUIRED_CHECKS = ("rust_test", "rust_build", "python_tests", "gui_local", "gui_external")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
COMMIT_RE = re.compile(r"^[0-9a-f]{40}$")


def _load(path: Path) -> dict:
    value = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(value, dict):
        raise ValueError(f"{path}: expected a JSON object")
    return value


def verify(candidate_path: Path, evidence_path: Path, *, expected_run_id: str | None = None) -> None:
    candidate = _load(candidate_path)
    evidence = _load(evidence_path)
    if candidate.get("schema") != "kaihenfactory-candidate/v1":
        raise ValueError("unsupported or missing candidate manifest schema")
    if evidence.get("schema") != "kaihenfactory-candidate-evidence/v1":
        raise ValueError("unsupported or missing evidence schema")

    identity = ("candidate_id", "commit_sha", "workflow_run_id", "artifact_sha256")
    for key in identity:
        if candidate.get(key) != evidence.get(key):
            raise ValueError(f"evidence {key} does not match candidate manifest")
    if expected_run_id is not None and candidate.get("workflow_run_id") != expected_run_id:
        raise ValueError("candidate workflow_run_id does not match selected artifact run")
    if not isinstance(candidate.get("candidate_id"), str) or not candidate["candidate_id"].strip():
        raise ValueError("candidate_id is required")
    if not isinstance(candidate.get("commit_sha"), str) or not COMMIT_RE.fullmatch(candidate["commit_sha"]):
        raise ValueError("candidate commit_sha must be a full 40-character SHA")
    hashes = candidate.get("artifact_sha256")
    if not isinstance(hashes, dict) or not hashes:
        raise ValueError("candidate artifact_sha256 must be a non-empty object")
    for name, digest in hashes.items():
        if not isinstance(name, str) or not name or not isinstance(digest, str) or not SHA256_RE.fullmatch(digest):
            raise ValueError(f"invalid SHA-256 for candidate artifact {name!r}")

    checks = evidence.get("checks")
    if not isinstance(checks, dict):
        raise ValueError("evidence checks must be an object")
    missing = [name for name in REQUIRED_CHECKS if name not in checks]
    if missing:
        raise ValueError("required checks are missing: " + ", ".join(missing))
    failed = [name for name in REQUIRED_CHECKS if checks[name] != "passed"]
    if failed:
        raise ValueError("required checks did not pass: " + ", ".join(failed))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path, help="candidate-manifest.json")
    parser.add_argument("evidence", type=Path, help="candidate-evidence.json")
    parser.add_argument("--expected-run-id", help="require the manifest to come from this verify run")
    args = parser.parse_args()
    try:
        verify(args.candidate, args.evidence, expected_run_id=args.expected_run_id)
    except (OSError, json.JSONDecodeError, ValueError) as exc:
        parser.exit(1, f"candidate gate: FAIL: {exc}\n")
    print("candidate gate: PASS (all required evidence matches this build)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
