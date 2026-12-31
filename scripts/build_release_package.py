"""Single-entry release packaging pipeline for KaihenFactory:
1. Audits licenses & generates THIRD_PARTY_LICENSES.txt, sbom.spdx.json, licenses-report.json
2. Stages portable payload & builds deterministic portable ZIP
3. Verifies portable ZIP against SHA-256 inventory via verify_release_zip.py
4. Builds per-user NSIS installer KaihenFactory-Setup.exe
5. Emits SHA256SUMS.txt covering all release deliverables
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

SCRIPTS_DIR = Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

from audit_licenses_and_sbom import audit_and_build  # noqa: E402
from verify_release_zip import verify as verify_release_zip  # noqa: E402

FIXED_ZIP_TIME = (2026, 1, 1, 0, 0, 0)

def _windows_creation_flags():
    return subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0



def read_cargo_version(cargo_toml: Path) -> str:
    data = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
    version = data.get("package", {}).get("version")
    if not isinstance(version, str) or not version.strip():
        raise ValueError(f"Missing package.version in {cargo_toml}")
    return version.strip()


def to_vi_product_version(version: str) -> str:
    m = re.match(r"^(\d+)\.(\d+)\.(\d+)", version)
    if not m:
        return "0.1.0.0"
    return f"{m.group(1)}.{m.group(2)}.{m.group(3)}.0"


def sha256_file(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def find_makensis(explicit: Path | None = None) -> Path | None:
    if explicit is not None:
        return explicit if explicit.is_file() else None
    found = shutil.which("makensis")
    if found:
        return Path(found)
    candidates = [
        Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "NSIS" / "makensis.exe",
        Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / "NSIS" / "makensis.exe",
        Path(os.environ.get("ProgramFiles", r"C:\Program Files")) / "NSIS" / "makensis.exe",
    ]
    for cand in candidates:
        if cand.is_file():
            return cand
    return None


def build_deterministic_zip(stage_dir: Path, zip_path: Path) -> dict[str, str]:
    inventory: dict[str, str] = {}
    files = sorted(
        (p for p in stage_dir.rglob("*") if p.is_file()),
        key=lambda p: p.relative_to(stage_dir).as_posix(),
    )
    zip_path.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(zip_path, "w", compression=ZIP_DEFLATED, compresslevel=6) as zf:
        for file_path in files:
            rel = file_path.relative_to(stage_dir).as_posix()
            data = file_path.read_bytes()
            inventory[rel] = hashlib.sha256(data).hexdigest()
            info = ZipInfo(filename=rel, date_time=FIXED_ZIP_TIME)
            info.compress_type = ZIP_DEFLATED
            info.create_system = 0
            info.external_attr = 0o100644 << 16
            zf.writestr(info, data)
    return inventory


def write_sha256sums(out_dir: Path, artifact_names: list[str]) -> Path:
    lines = []
    for name in sorted(dict.fromkeys(artifact_names)):
        target = out_dir / name
        if not target.is_file():
            raise FileNotFoundError(f"Expected artifact missing for SHA256SUMS.txt: {target}")
        lines.append(f"{sha256_file(target)}  {name}")
    sums_path = out_dir / "SHA256SUMS.txt"
    sums_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return sums_path


def build_release(
    repo_root: Path,
    *,
    exe_path: Path,
    out_dir: Path,
    makensis_path: Path | None = None,
    skip_installer: bool = False,
    metadata_json: Path | None = None,
) -> dict:
    if not exe_path.is_file():
        raise FileNotFoundError(f"Release executable not found: {exe_path}")

    version = read_cargo_version(repo_root / "Cargo.toml")
    out_dir.mkdir(parents=True, exist_ok=True)
    stage_dir = out_dir / "stage"
    if stage_dir.exists():
        shutil.rmtree(stage_dir)
    stage_dir.mkdir(parents=True)

    report, notices_text, sbom = audit_and_build(
        repo_root,
        metadata_json=metadata_json,
        collect_texts=True,
    )
    if not report["ok"]:
        raise RuntimeError(
            f"Forbidden or unverified dependency licenses detected: {report['violations']}"
        )

    notices_path = out_dir / "THIRD_PARTY_LICENSES.txt"
    sbom_path = out_dir / "sbom.spdx.json"
    report_path = out_dir / "licenses-report.json"
    notices_path.write_text(notices_text, encoding="utf-8")
    sbom_path.write_text(json.dumps(sbom, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    report_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    # Stage portable payload
    shutil.copy2(exe_path, stage_dir / "kaihenfactory.exe")
    shutil.copy2(notices_path, stage_dir / "THIRD_PARTY_LICENSES.txt")
    shutil.copy2(sbom_path, stage_dir / "sbom.spdx.json")

    root_license = repo_root / "LICENSE"
    has_license = root_license.is_file()
    if has_license:
        shutil.copy2(root_license, stage_dir / "LICENSE")

    eula_path = repo_root / "installer" / "EULA-ja.txt"
    has_eula = eula_path.is_file()
    if has_eula:
        shutil.copy2(eula_path, stage_dir / "EULA-ja.txt")

    readme_ja_path = repo_root / "installer" / "README-ja.txt"
    has_readme_ja = readme_ja_path.is_file()
    if has_readme_ja:
        shutil.copy2(readme_ja_path, stage_dir / "README-ja.txt")

    zip_name = f"KaihenFactory-{version}-windows-x64-portable.zip"
    zip_path = out_dir / zip_name
    inventory = build_deterministic_zip(stage_dir, zip_path)
    inventory_path = out_dir / "release-inventory.json"
    inventory_path.write_text(
        json.dumps(inventory, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    verify_release_zip(zip_path, inventory, require_license=has_license)

    checksum_targets = [
        zip_name,
        "THIRD_PARTY_LICENSES.txt",
        "sbom.spdx.json",
        "licenses-report.json",
        "release-inventory.json",
    ]

    installer_name = "KaihenFactory-Setup.exe"
    installer_path = out_dir / installer_name
    if not skip_installer:
        makensis = find_makensis(makensis_path)
        if makensis is None:
            raise FileNotFoundError(
                "makensis.exe not found. Install NSIS (NSIS.NSIS) or pass --makensis."
            )
        nsi_path = repo_root / "installer" / "KaihenFactory.nsi"
        if not nsi_path.is_file():
            raise FileNotFoundError(f"NSIS script not found: {nsi_path}")
        cmd = [
            str(makensis),
            "/INPUTCHARSET",
            "UTF8",
            "/V3",
            f"/DAPP_VERSION={version}",
            f"/DAPP_VI_VERSION={to_vi_product_version(version)}",
            f"/DSTAGE_DIR={stage_dir}",
            f"/DOUT_EXE={installer_path}",
        ]
        if has_license:
            cmd.append("/DHAVE_LICENSE")
        if has_eula:
            cmd.append("/DHAVE_EULA")
        if has_readme_ja:
            cmd.append("/DHAVE_README_JA")
        cmd.append(str(nsi_path))
        proc = subprocess.run(cmd, cwd=repo_root, capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=_windows_creation_flags())
        if proc.returncode != 0 or not installer_path.is_file():
            raise RuntimeError(f"makensis failed ({proc.returncode}):\n{proc.stdout}\n{proc.stderr}")
        checksum_targets.append(installer_name)

    sums_path = write_sha256sums(out_dir, checksum_targets)
    return {
        "version": version,
        "license_included": has_license,
        "eula_included": has_eula,
        "readme_ja_included": has_readme_ja,
        "portable_zip": str(zip_path),
        "portable_zip_sha256": sha256_file(zip_path),
        "installer_exe": str(installer_path) if not skip_installer else None,
        "installer_exe_sha256": sha256_file(installer_path) if not skip_installer else None,
        "sbom": str(sbom_path),
        "third_party_licenses": str(notices_path),
        "licenses_report": str(report_path),
        "inventory": str(inventory_path),
        "sha256sums": str(sums_path),
        "total_crates": report["total_crates"],
        "total_external_components": report["total_external_components"],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--exe", type=Path, default=None)
    parser.add_argument("--out-dir", type=Path, default=None)
    parser.add_argument("--makensis", type=Path, default=None)
    parser.add_argument("--skip-installer", action="store_true")
    parser.add_argument("--metadata-json", type=Path, default=None)
    parser.add_argument(
        "--refresh-sha256sums",
        type=Path,
        default=None,
        help="Recompute SHA256SUMS.txt for existing artifacts in the given directory (e.g. after Authenticode signing)",
    )
    args = parser.parse_args()

    if args.refresh_sha256sums is not None:
        target_dir = args.refresh_sha256sums.resolve()
        existing = [
            p.name
            for p in sorted(target_dir.iterdir())
            if p.is_file() and p.name != "SHA256SUMS.txt"
        ]
        sums = write_sha256sums(target_dir, existing)
        print(f"Refreshed {sums} ({len(existing)} files)")
        return 0

    repo_root = args.repo_root.resolve()
    exe_path = (args.exe or (repo_root / "target" / "release" / "kaihenfactory.exe")).resolve()
    out_dir = (args.out_dir or (repo_root / "dist")).resolve()

    summary = build_release(
        repo_root,
        exe_path=exe_path,
        out_dir=out_dir,
        makensis_path=args.makensis,
        skip_installer=args.skip_installer,
        metadata_json=args.metadata_json,
    )
    print(json.dumps(summary, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
