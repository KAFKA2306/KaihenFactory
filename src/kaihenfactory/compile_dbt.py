"""Deterministic dbt SQL compiler for Rust embedded DuckDB execution."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DBT_DIR = ROOT / "dbt"
OUTPUT_PATH = DBT_DIR / "compiled" / "pipeline.json"

DATA_ROOT_SENTINEL = "__KAIHEN_DATA_ROOT_SENTINEL__"
DATA_ROOT_PLACEHOLDER = "__KAIHEN_DATA_ROOT__"
VRCATALOGUE_ROOT_PLACEHOLDER = "__KAIHEN_VRCATALOGUE_ROOT__"


def dbt_source_files(dbt_dir: Path = DBT_DIR) -> list[Path]:
    files: list[Path] = []
    for name in ("dbt_project.yml", "profiles.yml"):
        p = dbt_dir / name
        if p.is_file():
            files.append(p)
    for sub in ("macros", "models"):
        d = dbt_dir / sub
        if d.is_dir():
            files.extend(
                sorted(p for p in d.rglob("*") if p.is_file() and p.suffix in (".sql", ".yml", ".yaml"))
            )
    return files


def compute_dbt_source_sha256(dbt_dir: Path = DBT_DIR) -> str:
    h = hashlib.sha256()
    for p in dbt_source_files(dbt_dir):
        rel = p.relative_to(dbt_dir).as_posix()
        data = p.read_bytes().replace(b"\r\n", b"\n")
        h.update(rel.encode("utf-8"))
        h.update(b"\0")
        h.update(hashlib.sha256(data).hexdigest().encode("ascii"))
        h.update(b"\n")
    return h.hexdigest()


def _topo_sort_materialized(manifest: dict) -> list[str]:
    nodes = {
        uid: node
        for uid, node in (manifest.get("nodes") or {}).items()
        if (node.get("config") or {}).get("materialized") in ("table", "view")
    }
    deps = {
        uid: [d for d in ((node.get("depends_on") or {}).get("nodes") or []) if d in nodes]
        for uid, node in nodes.items()
    }
    order: list[str] = []
    remaining = set(nodes)
    while remaining:
        ready = sorted(uid for uid in remaining if all(d in order for d in deps[uid]))
        if not ready:
            raise RuntimeError(f"Cycle detected in dbt DAG: {sorted(remaining)}")
        order.extend(ready)
        remaining -= set(ready)
    return order


def compile_pipeline(dbt_dir: Path = DBT_DIR, output_path: Path = OUTPUT_PATH) -> dict:
    from dbt.adapters.factory import reset_adapters
    from dbt.cli.main import dbtRunner

    combos = [("0", "0"), ("0", "1"), ("1", "0"), ("1", "1")]
    compiled_by_name: dict[str, dict[str, str]] = {}
    meta_by_name: dict[str, dict] = {}
    ordered_names: list[str] | None = None

    saved_env = {
        k: os.environ.get(k)
        for k in (
            "KAIHEN_DATA_ROOT",
            "KAIHEN_VRCATALOGUE_ROOT",
            "KAIHEN_VRCATALOGUE_READY",
            "KAIHEN_COMPATIBILITY_READY",
            "DBT_TARGET_PATH",
            "DBT_LOG_PATH",
            "DBT_SEND_ANONYMOUS_USAGE_STATS",
            "DBT_USE_COLORS",
        )
    }

    try:
        for vr, cr in combos:
            tmp = Path(tempfile.mkdtemp(prefix="kaihen_dbt_compile_"))
            try:
                data_root = tmp / DATA_ROOT_SENTINEL
                data_root.mkdir(parents=True, exist_ok=True)
                target_dir = tmp / "target"
                log_dir = tmp / "logs"
                os.environ["KAIHEN_DATA_ROOT"] = data_root.as_posix()
                os.environ["KAIHEN_VRCATALOGUE_ROOT"] = VRCATALOGUE_ROOT_PLACEHOLDER
                os.environ["KAIHEN_VRCATALOGUE_READY"] = vr
                os.environ["KAIHEN_COMPATIBILITY_READY"] = cr
                os.environ["DBT_TARGET_PATH"] = str(target_dir)
                os.environ["DBT_LOG_PATH"] = str(log_dir)
                os.environ["DBT_SEND_ANONYMOUS_USAGE_STATS"] = "false"
                os.environ["DBT_USE_COLORS"] = "false"

                res = dbtRunner().invoke(
                    [
                        "compile",
                        "--project-dir",
                        str(dbt_dir),
                        "--profiles-dir",
                        str(dbt_dir),
                        "--no-send-anonymous-usage-stats",
                    ],
                )
                reset_adapters()
                if not res.success:
                    raise RuntimeError(f"dbt compile failed for ({vr},{cr}): {res.exception}")

                manifest = json.loads((target_dir / "manifest.json").read_text(encoding="utf-8"))
                order = _topo_sort_materialized(manifest)
                names = [manifest["nodes"][uid]["name"] for uid in order]
                if ordered_names is None:
                    ordered_names = names
                elif ordered_names != names:
                    raise RuntimeError("dbt DAG order changed across env_var combinations")

                for uid in order:
                    node = manifest["nodes"][uid]
                    name = node["name"]
                    sql_path = target_dir / "compiled" / "kaihenfactory" / node["original_file_path"]
                    sql = sql_path.read_text(encoding="utf-8").replace("\r\n", "\n")
                    sql = sql.replace(data_root.as_posix(), DATA_ROOT_PLACEHOLDER)
                    sql = sql.replace('"kaihen"."main".', '"main".')
                    compiled_by_name.setdefault(name, {})[f"{vr}{cr}"] = sql.strip()
                    if name not in meta_by_name:
                        mat_deps = [
                            manifest["nodes"][d]["name"]
                            for d in ((node.get("depends_on") or {}).get("nodes") or [])
                            if (manifest["nodes"].get(d, {}).get("config") or {}).get("materialized")
                            in ("table", "view")
                        ]
                        meta_by_name[name] = {
                            "materialized": node["config"]["materialized"],
                            "depends_on": mat_deps,
                        }
            finally:
                shutil.rmtree(tmp, ignore_errors=True)
    finally:
        for k, v in saved_env.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v

    assert ordered_names is not None
    models_out = []
    for name in ordered_names:
        variants = compiled_by_name[name]
        v00, v01, v10, v11 = variants["00"], variants["01"], variants["10"], variants["11"]
        if v00 == v01 == v10 == v11:
            compact = {"*": v00}
        elif v00 == v01 and v10 == v11:
            compact = {"v0": v00, "v1": v10}
        elif v00 == v10 and v01 == v11:
            compact = {"c0": v00, "c1": v01}
        else:
            compact = {"00": v00, "01": v01, "10": v10, "11": v11}
        models_out.append(
            {
                "name": name,
                "materialized": meta_by_name[name]["materialized"],
                "depends_on": meta_by_name[name]["depends_on"],
                "variants": compact,
            }
        )

    payload = {
        "schema_version": 1,
        "dbt_source_sha256": compute_dbt_source_sha256(dbt_dir),
        "data_root_placeholder": DATA_ROOT_PLACEHOLDER,
        "vrcatalogue_root_placeholder": VRCATALOGUE_ROOT_PLACEHOLDER,
        "models": models_out,
    }
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    return payload


if __name__ == "__main__":
    result = compile_pipeline()
    print(
        f"Compiled {len(result['models'])} models to {OUTPUT_PATH} "
        f"(dbt_source_sha256={result['dbt_source_sha256'][:12]})"
    )
