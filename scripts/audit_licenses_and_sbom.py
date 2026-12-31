"""Audit Rust and external companion licenses, enforce forbidden-license gates,
and deterministically generate THIRD_PARTY_LICENSES.txt, sbom.spdx.json, and licenses-report.json.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path

TARGET_PLATFORM = "x86_64-pc-windows-msvc"

ALLOWED_LICENSES = frozenset({
    "0BSD",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "CDLA-Permissive-2.0",
    "ISC",
    "MIT",
    "OFL-1.1",
    "Ubuntu-font-1.0",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "Zlib",
    "blessing",
})

ALLOWED_WITH_EXCEPTIONS = frozenset({
    ("Apache-2.0", "LLVM-exception"),
})

FORBIDDEN_LICENSE_RE = re.compile(
    r"(?:^|[-.])(?:AGPL|GPL|LGPL|SSPL|EUPL|MPL|EPL|CDDL|CPL)(?:$|[-.])",
    re.IGNORECASE,
)

# External companion tools integrated at runtime (not compiled into kaihenfactory.exe).
EXTERNAL_COMPANION_COMPONENTS = (
    {
        "name": "vrc-get",
        "version": "1.9.2",
        "license": "MIT",
        "repository": "https://github.com/vrc-get/vrc-get",
        "relationship": "external-companion",
        "distribution": "Installed separately by user or Winget (anatawa12.vrc-get); not bundled inside kaihenfactory.exe",
        "purl": "pkg:github/vrc-get/vrc-get@1.9.2",
    },
)

LICENSE_FILE_PATTERNS = (
    "LICENSE*",
    "LICENCE*",
    "COPYING*",
    "NOTICE*",
    "COPYRIGHT*",
    "fonts/*.txt",
)


@dataclass(frozen=True)
class EvalResult:
    allowed: bool
    elected: tuple[str, ...]
    rejected: tuple[str, ...]


class SpdxParseError(ValueError):
    pass

def _windows_creation_flags():
    return subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0



def _tokenize_spdx(expr: str) -> list[str]:
    normalized = re.sub(r"\s*/\s*", " OR ", expr.strip())
    tokens: list[str] = []
    i = 0
    while i < len(normalized):
        ch = normalized[i]
        if ch.isspace():
            i += 1
            continue
        if ch in ("(", ")"):
            tokens.append(ch)
            i += 1
            continue
        j = i
        while j < len(normalized) and not normalized[j].isspace() and normalized[j] not in ("(", ")"):
            j += 1
        tokens.append(normalized[i:j])
        i = j
    return tokens


class _SpdxParser:
    def __init__(self, tokens: list[str]) -> None:
        self.tokens = tokens
        self.pos = 0

    def peek(self) -> str | None:
        return self.tokens[self.pos] if self.pos < len(self.tokens) else None

    def consume(self) -> str:
        tok = self.tokens[self.pos]
        self.pos += 1
        return tok

    def parse(self) -> EvalResult:
        if not self.tokens:
            raise SpdxParseError("empty license expression")
        res = self.parse_or()
        if self.pos != len(self.tokens):
            raise SpdxParseError(f"unexpected trailing token: {self.tokens[self.pos]!r}")
        return res

    def parse_or(self) -> EvalResult:
        branches = [self.parse_and()]
        while self.peek() == "OR":
            self.consume()
            branches.append(self.parse_and())
        if len(branches) == 1:
            return branches[0]
        passing = [b for b in branches if b.allowed]
        if passing:
            # Prefer the first passing permissive branch deterministically.
            chosen = passing[0]
            bypassed = tuple(r for b in branches if not b.allowed for r in b.rejected)
            return EvalResult(allowed=True, elected=chosen.elected, rejected=bypassed)
        return EvalResult(
            allowed=False,
            elected=(),
            rejected=tuple(r for b in branches for r in b.rejected),
        )

    def parse_and(self) -> EvalResult:
        parts = [self.parse_atom()]
        while self.peek() == "AND":
            self.consume()
            parts.append(self.parse_atom())
        if len(parts) == 1:
            return parts[0]
        if all(p.allowed for p in parts):
            elected = tuple(dict.fromkeys(e for p in parts for e in p.elected))
            bypassed = tuple(dict.fromkeys(r for p in parts for r in p.rejected))
            return EvalResult(allowed=True, elected=elected, rejected=bypassed)
        rejected = tuple(dict.fromkeys(r for p in parts if not p.allowed for r in p.rejected))
        return EvalResult(allowed=False, elected=(), rejected=rejected)

    def parse_atom(self) -> EvalResult:
        tok = self.peek()
        if tok is None:
            raise SpdxParseError("unexpected end of license expression")
        if tok == "(":
            self.consume()
            inner = self.parse_or()
            if self.peek() != ")":
                raise SpdxParseError("missing closing ')' in license expression")
            self.consume()
            return inner
        if tok in ("AND", "OR", "WITH", ")"):
            raise SpdxParseError(f"unexpected operator {tok!r} in license expression")
        lic_id = self.consume()
        if self.peek() == "WITH":
            self.consume()
            exc = self.peek()
            if exc is None or exc in ("(", ")", "AND", "OR", "WITH"):
                raise SpdxParseError("expected exception identifier after WITH")
            self.consume()
            if (lic_id, exc) in ALLOWED_WITH_EXCEPTIONS:
                return EvalResult(allowed=True, elected=(f"{lic_id} WITH {exc}",), rejected=())
            return EvalResult(allowed=False, elected=(), rejected=(f"{lic_id} WITH {exc}",))
        if lic_id in ALLOWED_LICENSES:
            return EvalResult(allowed=True, elected=(lic_id,), rejected=())
        return EvalResult(allowed=False, elected=(), rejected=(lic_id,))


def evaluate_license_expression(expr: str | None) -> EvalResult:
    if not expr or not expr.strip():
        return EvalResult(allowed=False, elected=(), rejected=("NONE",))
    try:
        tokens = _tokenize_spdx(expr)
        return _SpdxParser(tokens).parse()
    except SpdxParseError as exc:
        return EvalResult(allowed=False, elected=(), rejected=(f"INVALID:{exc}",))


def is_forbidden_token(token: str) -> bool:
    return bool(FORBIDDEN_LICENSE_RE.search(token)) or token in ("NONE", "UNKNOWN") or token.startswith("INVALID:")


def parse_cargo_lock_checksums(cargo_lock_path: Path) -> dict[tuple[str, str], str]:
    """Read SHA-256 checksums for registry crates from Cargo.lock."""
    if not cargo_lock_path.is_file():
        return {}
    checksums: dict[tuple[str, str], str] = {}
    current: dict[str, str] = {}
    for raw_line in cargo_lock_path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if line == "[[package]]":
            if "name" in current and "version" in current and "checksum" in current:
                checksums[(current["name"], current["version"])] = current["checksum"]
            current = {}
            continue
        m = re.match(r'^([a-z_]+)\s*=\s*"([^"]*)"$', line)
        if m:
            current[m.group(1)] = m.group(2)
    if "name" in current and "version" in current and "checksum" in current:
        checksums[(current["name"], current["version"])] = current["checksum"]
    return checksums


def load_cargo_metadata(repo_root: Path, metadata_json: Path | None = None) -> dict:
    if metadata_json is not None:
        return json.loads(metadata_json.read_text(encoding="utf-8"))
    out = subprocess.check_output(
        [
            "cargo",
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--filter-platform",
            TARGET_PLATFORM,
        ],
        cwd=repo_root,
        text=True,
        encoding="utf-8",
        creationflags=_windows_creation_flags(),
    )
    return json.loads(out)


def _deterministic_timestamp(repo_root: Path) -> str:
    env_epoch = os.environ.get("SOURCE_DATE_EPOCH")
    if env_epoch and env_epoch.isdigit():
        return datetime.fromtimestamp(int(env_epoch), tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    try:
        ts = subprocess.check_output(
            ["git", "log", "-1", "--format=%ct"],
            cwd=repo_root,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            creationflags=_windows_creation_flags(),
        ).strip()
        if ts.isdigit():
            return datetime.fromtimestamp(int(ts), tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    except (subprocess.SubprocessError, OSError):
        pass
    return "2026-01-01T00:00:00Z"


def _collect_license_texts(manifest_path: str | None) -> list[tuple[str, str]]:
    if not manifest_path:
        return []
    pkg_dir = Path(manifest_path).parent
    if not pkg_dir.is_dir():
        return []
    found: dict[str, Path] = {}
    for pattern in LICENSE_FILE_PATTERNS:
        for candidate in sorted(pkg_dir.glob(pattern)):
            if candidate.is_file():
                rel = candidate.relative_to(pkg_dir).as_posix()
                found.setdefault(rel, candidate)
    texts: list[tuple[str, str]] = []
    for rel in sorted(found):
        try:
            content = found[rel].read_text(encoding="utf-8", errors="replace").strip()
        except OSError:
            continue
        if content:
            texts.append((rel, content))
    return texts


def _spdx_safe_id(value: str) -> str:
    return re.sub(r"[^A-Za-z0-9.-]", "-", value)


def audit_and_build(
    repo_root: Path,
    *,
    metadata_json: Path | None = None,
    cargo_lock_path: Path | None = None,
    collect_texts: bool = True,
) -> tuple[dict, str, dict]:
    metadata = load_cargo_metadata(repo_root, metadata_json)
    lock_path = cargo_lock_path or (repo_root / "Cargo.lock")
    lock_checksums = parse_cargo_lock_checksums(lock_path)
    lock_sha256 = (
        hashlib.sha256(lock_path.read_bytes()).hexdigest()
        if lock_path.is_file()
        else "0" * 64
    )

    resolve_root = (metadata.get("resolve") or {}).get("root")
    packages = metadata.get("packages") or []

    root_pkg = None
    third_party_pkgs = []
    for pkg in packages:
        if resolve_root and pkg.get("id") == resolve_root:
            root_pkg = pkg
        elif not resolve_root and pkg.get("name") == "kaihenfactory" and pkg.get("source") is None:
            root_pkg = pkg
        else:
            third_party_pkgs.append(pkg)

    if root_pkg is None:
        raise RuntimeError("Root package 'kaihenfactory' not found in cargo metadata")

    third_party_pkgs.sort(key=lambda p: (p["name"].lower(), p["version"]))

    audited_crates = []
    violations = []
    license_counts: dict[str, int] = {}

    for pkg in third_party_pkgs:
        name = pkg["name"]
        version = pkg["version"]
        raw_license = pkg.get("license")
        license_file = pkg.get("license_file")
        eval_res = evaluate_license_expression(raw_license)
        if not eval_res.allowed:
            violations.append({
                "name": name,
                "version": version,
                "license": raw_license or "NONE",
                "rejected": list(eval_res.rejected),
                "forbidden_copyleft": any(is_forbidden_token(t) for t in eval_res.rejected),
            })
        lic_key = raw_license or "NONE"
        license_counts[lic_key] = license_counts.get(lic_key, 0) + 1
        checksum = lock_checksums.get((name, version))
        texts = _collect_license_texts(pkg.get("manifest_path")) if collect_texts else []
        audited_crates.append({
            "name": name,
            "version": version,
            "license": raw_license,
            "license_file": license_file,
            "allowed": eval_res.allowed,
            "elected_licenses": list(eval_res.elected),
            "bypassed_alternatives": list(eval_res.rejected),
            "repository": pkg.get("repository") or pkg.get("homepage") or "",
            "checksum_sha256": checksum,
            "purl": f"pkg:cargo/{name}@{version}",
            "license_texts": [{"file": rel, "text": txt} for rel, txt in texts],
        })

    external_records = []
    for ext in sorted(EXTERNAL_COMPANION_COMPONENTS, key=lambda c: (c["name"].lower(), c["version"])):
        eval_res = evaluate_license_expression(ext["license"])
        if not eval_res.allowed:
            violations.append({
                "name": ext["name"],
                "version": ext["version"],
                "license": ext["license"],
                "rejected": list(eval_res.rejected),
                "forbidden_copyleft": any(is_forbidden_token(t) for t in eval_res.rejected),
            })
        external_records.append({
            **ext,
            "allowed": eval_res.allowed,
            "elected_licenses": list(eval_res.elected),
        })

    report = {
        "schema_version": 1,
        "target_platform": TARGET_PLATFORM,
        "root_package": {
            "name": root_pkg["name"],
            "version": root_pkg["version"],
            "license": root_pkg.get("license") or "PENDING_OWNER_DECISION",
            "license_present_in_repo": (repo_root / "LICENSE").is_file(),
        },
        "ok": len(violations) == 0,
        "total_crates": len(audited_crates),
        "total_external_components": len(external_records),
        "violation_count": len(violations),
        "violations": violations,
        "license_summary": dict(sorted(license_counts.items())),
        "crates": [
            {k: v for k, v in c.items() if k != "license_texts"}
            for c in audited_crates
        ],
        "external_components": external_records,
    }

    # Build THIRD_PARTY_LICENSES.txt deterministically.
    lines: list[str] = [
        "================================================================================",
        f"KaihenFactory {root_pkg['version']} - Third-Party Software Licenses and Notices",
        "================================================================================",
        "",
        f"Target Platform: {TARGET_PLATFORM}",
        f"Total Rust Crates (Direct & Transitive): {len(audited_crates)}",
        f"External Companion Tools: {len(external_records)}",
        "Policy Gate: Permissive licenses only (GPL / AGPL / unverified licenses rejected).",
        "",
        "--------------------------------------------------------------------------------",
        "1. External Companion Tools (Installed Separately; Not Bundled in Binary)",
        "--------------------------------------------------------------------------------",
        "",
    ]
    for ext in external_records:
        lines.extend([
            f"* {ext['name']} {ext['version']}",
            f"  License: {ext['license']}",
            f"  Repository: {ext['repository']}",
            f"  Relationship: {ext['distribution']}",
            "",
        ])

    lines.extend([
        "--------------------------------------------------------------------------------",
        "2. License Summary (Rust Direct & Transitive Crates)",
        "--------------------------------------------------------------------------------",
        "",
    ])
    for lic_expr, count in sorted(license_counts.items()):
        lines.append(f"  {lic_expr}: {count}")
    lines.extend([
        "",
        "--------------------------------------------------------------------------------",
        "3. Rust Crate Notices and License Texts",
        "--------------------------------------------------------------------------------",
        "",
    ])
    for crate in audited_crates:
        lines.append(f"### {crate['name']} {crate['version']}")
        lines.append(f"SPDX License: {crate['license'] or 'NONE'}")
        if crate["elected_licenses"]:
            lines.append(f"Elected Permissive License(s): {', '.join(crate['elected_licenses'])}")
        if crate["repository"]:
            lines.append(f"Repository: {crate['repository']}")
        if crate["checksum_sha256"]:
            lines.append(f"Cargo.lock SHA-256: {crate['checksum_sha256']}")
        if crate["license_texts"]:
            for item in crate["license_texts"]:
                lines.append(f"--- {item['file']} ---")
                lines.append(item["text"])
        else:
            lines.append(
                f"Notice: Licensed under {crate['license']}; full text available in upstream repository."
            )
        lines.append("")

    notices_text = "\n".join(lines).rstrip() + "\n"

    # Build SPDX 2.3 JSON deterministically.
    root_spdx_id = f"SPDXRef-Package-{_spdx_safe_id(root_pkg['name'])}-{_spdx_safe_id(root_pkg['version'])}"
    root_license_spdx = root_pkg.get("license") or "NOASSERTION"
    spdx_packages: list[dict] = [
        {
            "SPDXID": root_spdx_id,
            "name": root_pkg["name"],
            "versionInfo": root_pkg["version"],
            "downloadLocation": "https://github.com/KAFKA2306/KaihenFactory",
            "filesAnalyzed": False,
            "licenseConcluded": root_license_spdx,
            "licenseDeclared": root_license_spdx,
            "copyrightText": "NOASSERTION",
        }
    ]
    spdx_relationships: list[dict] = [
        {
            "spdxElementId": "SPDXRef-DOCUMENT",
            "relationshipType": "DESCRIBES",
            "relatedSpdxElement": root_spdx_id,
        }
    ]

    for crate in audited_crates:
        pkg_id = f"SPDXRef-Package-cargo-{_spdx_safe_id(crate['name'])}-{_spdx_safe_id(crate['version'])}"
        spdx_lic = re.sub(r"\s*/\s*", " OR ", crate["license"]) if crate["license"] else "NOASSERTION"
        entry: dict = {
            "SPDXID": pkg_id,
            "name": crate["name"],
            "versionInfo": crate["version"],
            "downloadLocation": f"https://crates.io/api/v1/crates/{crate['name']}/{crate['version']}/download",
            "filesAnalyzed": False,
            "licenseConcluded": spdx_lic,
            "licenseDeclared": spdx_lic,
            "copyrightText": "NOASSERTION",
            "externalRefs": [
                {
                    "referenceCategory": "PACKAGE-MANAGER",
                    "referenceType": "purl",
                    "referenceLocator": crate["purl"],
                }
            ],
        }
        if crate["checksum_sha256"]:
            entry["checksums"] = [
                {"algorithm": "SHA256", "checksumValue": crate["checksum_sha256"]}
            ]
        spdx_packages.append(entry)
        spdx_relationships.append({
            "spdxElementId": root_spdx_id,
            "relationshipType": "DEPENDS_ON",
            "relatedSpdxElement": pkg_id,
        })

    for ext in external_records:
        ext_id = f"SPDXRef-Package-ext-{_spdx_safe_id(ext['name'])}-{_spdx_safe_id(ext['version'])}"
        spdx_packages.append({
            "SPDXID": ext_id,
            "name": ext["name"],
            "versionInfo": ext["version"],
            "downloadLocation": ext["repository"],
            "filesAnalyzed": False,
            "licenseConcluded": ext["license"],
            "licenseDeclared": ext["license"],
            "copyrightText": "NOASSERTION",
            "comment": ext["distribution"],
            "externalRefs": [
                {
                    "referenceCategory": "PACKAGE-MANAGER",
                    "referenceType": "purl",
                    "referenceLocator": ext["purl"],
                }
            ],
        })
        spdx_relationships.append({
            "spdxElementId": ext_id,
            "relationshipType": "RUNTIME_DEPENDENCY_OF",
            "relatedSpdxElement": root_spdx_id,
        })

    sbom = {
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": f"KaihenFactory-{root_pkg['version']}",
        "documentNamespace": (
            f"https://github.com/KAFKA2306/KaihenFactory/spdx/"
            f"{root_pkg['version']}-{lock_sha256[:16]}"
        ),
        "creationInfo": {
            "created": _deterministic_timestamp(repo_root),
            "creators": ["Tool: kaihenfactory-audit-licenses-and-sbom-1.0"],
            "licenseListVersion": "3.25",
        },
        "packages": spdx_packages,
        "relationships": spdx_relationships,
    }
    return report, notices_text, sbom


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--metadata-json", type=Path, default=None)
    parser.add_argument("--no-license-texts", action="store_true")
    args = parser.parse_args()

    repo_root = args.repo_root.resolve()
    out_dir = args.out_dir.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    report, notices_text, sbom = audit_and_build(
        repo_root,
        metadata_json=args.metadata_json,
        collect_texts=not args.no_license_texts,
    )

    (out_dir / "licenses-report.json").write_text(
        json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    (out_dir / "THIRD_PARTY_LICENSES.txt").write_text(notices_text, encoding="utf-8")
    (out_dir / "sbom.spdx.json").write_text(
        json.dumps(sbom, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )

    print(
        f"Audited {report['total_crates']} Rust crates and "
        f"{report['total_external_components']} external components; "
        f"violations={report['violation_count']}"
    )
    if not report["ok"]:
        for v in report["violations"]:
            print(
                f"LICENSE VIOLATION: {v['name']} {v['version']} ({v['license']}) -> rejected={v['rejected']}",
            )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
