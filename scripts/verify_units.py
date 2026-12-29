"""Run Rust proofs and emit a deterministic unit measurement report."""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "unit-proof-report.json"

def run(*args: str) -> None:
    subprocess.run(args, cwd=ROOT, check=True)

def main() -> int:
    run("cargo", "test", "--locked", "--bin", "kaihenfactory")
    run("cargo", "run", "--locked", "--bin", "verify_units", "--", str(REPORT))
    rows = json.loads(REPORT.read_text(encoding="utf-8"))
    if not rows or any(not row.get("passed") for row in rows):
        raise SystemExit("unit proof report failed or empty")
    print(json.dumps(rows, ensure_ascii=False, indent=2))
    if "--with-pytest" in sys.argv:
        run("uv", "run", "--python", "3.12", "--no-project", "--with", "pytest==9.2.0", "--with", "duckdb==2.0.1", "--with", "semver==3.0.4", "--with", "dbt-core==1.11.17", "--with", "dbt-duckdb==1.11.1", "pytest", "-q")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
