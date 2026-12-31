"""Run production-path Rust checks and the candidate evidence CLI; emit JSON timings."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "unit-proof-report.json"
REGISTRY = {
    "catalog_render_6k": ["catalog_render_6k_runs_main_outfit_rows_and_cache"],
    "tryon_state_machine": ["seeded_tryon_state_sequence_uses_real_app_tray_gates", "item210_tryon_tray_batches_three_proposals_and_isolates_failure_with_single_retry", "item423_numeric_id_and_owned_unavailable_and_trial_failure_clear"],
    "stale_result_guard": ["seeded_review_selection_sequences_use_production_resolver", "open_review_selection_is_explicit_fail_closed_and_preserves_existing_files"],
    "inspect_staging_plan": ["list_prefabs_scans_real_unitypackage_tar_fixture", "inspection_clone_omits_library_and_rejects_source_links", "clone_excludes_shared_leftovers_and_removes_only_itself"],
}
ITEM_COUNTS = {"catalog_render_6k": 6058, "tryon_state_machine": 128, "stale_result_guard": 256, "inspect_staging_plan": 3}
MAX_ELAPSED_MS = 180_000
CARGO_PROFILE = ["--release"] if os.environ.get("KAIHEN_VERIFY_RELEASE") == "1" else []
def _windows_creation_flags():
    return subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0



def timed(command: list[str], expected: int = 0) -> dict:
    start = time.perf_counter()
    proc = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=_windows_creation_flags())
    elapsed = (time.perf_counter() - start) * 1000
    if proc.returncode != expected:
        raise RuntimeError(f"exit={proc.returncode}, expected={expected}: {' '.join(command)}\n{proc.stdout}\n{proc.stderr}")
    metrics = re.findall(r"UNIT_METRIC[^\r\n]*", proc.stdout)
    return {"elapsed_ms": elapsed, "exit_code": proc.returncode, **({"production_metric": metrics[-1]} if metrics else {})}

def evidence_gate_cases() -> list[dict]:
    gate = ROOT / "scripts" / "verify_candidate_evidence.py"
    digest = hashlib.sha256(b"fixture artifact").hexdigest()
    candidate = {"schema":"kaihenfactory-candidate/v1", "candidate_id":"unit-proof", "commit_sha":"a"*40, "workflow_run_id":"run-1", "artifact_sha256":{"app.zip":digest}}
    evidence = {"schema":"kaihenfactory-candidate-evidence/v1", "candidate_id":"unit-proof", "commit_sha":"a"*40, "workflow_run_id":"run-1", "artifact_sha256":{"app.zip":digest}, "checks":{k:"passed" for k in ("rust_test","rust_build","python_tests","gui_local","gui_external")}}
    cases = []
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        cp, ep = base/"candidate.json", base/"evidence.json"
        cp.write_text(json.dumps(candidate), encoding="utf-8")
        ep.write_text(json.dumps(evidence), encoding="utf-8")
        cases.append({"case":"valid", **timed([sys.executable, str(gate), str(cp), str(ep)], 0)})
        missing = base/"missing.json"
        cases.append({"case":"missing-evidence", **timed([sys.executable, str(gate), str(cp), str(missing)], 1)})
        mismatch = dict(evidence)
        mismatch["artifact_sha256"] = {"app.zip":"b"*64}
        ep.write_text(json.dumps(mismatch), encoding="utf-8")
        cases.append({"case":"sha-mismatch", **timed([sys.executable, str(gate), str(cp), str(ep)], 1)})
    return cases

def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--with-pytest", action="store_true")
    args = parser.parse_args()
    report = []
    for unit, filters in REGISTRY.items():
        runs = [timed(["cargo", "test", "--locked", *CARGO_PROFILE, "--bin", "kaihenfactory", f, "--", "--nocapture"]) for f in filters]
        elapsed = sum(x["elapsed_ms"] for x in runs)
        report.append({"unit":unit, "checks":runs, "elapsed_ms":elapsed, "max_elapsed_ms":MAX_ELAPSED_MS, "item_count":ITEM_COUNTS[unit], "passed":elapsed <= MAX_ELAPSED_MS})
        if elapsed > MAX_ELAPSED_MS:
            raise RuntimeError(f"{unit} exceeded {MAX_ELAPSED_MS}ms gate")
    cases = evidence_gate_cases()
    elapsed = sum(x["elapsed_ms"] for x in cases)
    report.append({"unit":"candidate_evidence_gate", "cases":cases, "elapsed_ms":elapsed, "max_elapsed_ms":MAX_ELAPSED_MS, "item_count":len(cases), "passed":elapsed <= MAX_ELAPSED_MS})
    if elapsed > MAX_ELAPSED_MS:
        raise RuntimeError("candidate_evidence_gate exceeded timing gate")
    REPORT.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(REPORT.read_text(encoding="utf-8"))
    if args.with_pytest:
        subprocess.run(["uv", "run", "--python", "3.12", "--no-project", "--with", "pytest==9.2.0", "--with", "duckdb==2.0.1", "--with", "semver==3.0.4", "--with", "dbt-core==1.11.17", "--with", "dbt-duckdb==1.11.1", "pytest", "-q"], cwd=ROOT, check=True, creationflags=_windows_creation_flags())
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
