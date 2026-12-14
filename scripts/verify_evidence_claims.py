#!/usr/bin/env python3
"""Gates public evidence claims against committed artifacts and banned unverified patterns."""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REQUIRED_ARTIFACTS = [
    "docs/AUDIT_AND_EVIDENCE.md",
    "scripts/evidence_baseline.json",
    "scripts/evidence_after.json",
    "scripts/evidence_memory_quality.json",
    "scripts/evidence_vector_cache.json",
    "bench/results/dryrun_20261214/summary.json",
]
CURATED_DOCS = [
    "README.md",
    "docs/INDEX.md",
    "docs/AUDIT_AND_EVIDENCE.md",
]
BANNED_PATTERNS = [
    (r">\s*85%", "unverified >85% reduction claim"),
    (r"(?<![\d,])0 tokens\b", "unverified zero-token claim"),
    (r"\b23\s*(minutes|min|m)\b", "unverified 23-minute velocity claim"),
    (r"\b4\s*(minutes|min)\b", "unverified 4-minute velocity claim"),
    (r"6,?568", "unverified latency multiplier claim"),
    (r"479\.8x", "unverified latency multiplier claim"),
    (r"439_Passing", "stale hardcoded test count badge"),
]


def main() -> int:
    errors: list[str] = []
    for rel in REQUIRED_ARTIFACTS:
        path = ROOT / rel
        if not path.exists():
            errors.append(f"missing required evidence artifact: {rel}")
    for rel in CURATED_DOCS:
        path = ROOT / rel
        if not path.exists():
            errors.append(f"missing curated doc: {rel}")
            continue
        text = path.read_text(encoding="utf-8")
        # Allow documentation lines that explicitly enumerate the banned patterns.
        lines = [line for line in text.splitlines() if "banned unverified claims" not in line]
        searchable = "\n".join(lines)
        for pattern, label in BANNED_PATTERNS:
            if re.search(pattern, searchable, flags=re.IGNORECASE):
                errors.append(f"{rel}: banned pattern ({label}): {pattern}")

    audit = ROOT / "docs/AUDIT_AND_EVIDENCE.md"
    if audit.exists():
        text = audit.read_text(encoding="utf-8")
        for artifact in REQUIRED_ARTIFACTS[1:]:
            name = Path(artifact).name
            if name not in text and artifact not in text:
                errors.append(f"AUDIT_AND_EVIDENCE.md must reference {artifact}")

    dry = ROOT / "bench/results/dryrun_20261214/summary.json"
    if dry.exists():
        data = json.loads(dry.read_text(encoding="utf-8"))
        if data.get("mode") == "dry-run" and data.get("claims_eligible"):
            errors.append("dry-run benchmark must not be marked claims_eligible=true")
        if data.get("evidence_tier") != "dry_run":
            errors.append("dry-run benchmark must have evidence_tier=dry_run")

    vec = ROOT / "scripts/evidence_vector_cache.json"
    if vec.exists():
        data = json.loads(vec.read_text(encoding="utf-8"))
        if data.get("recall_at_10_vs_exact", 0) < 0.95:
            errors.append("vector cache recall@10 below 0.95 gate")

    if errors:
        for err in errors:
            print(f"[ALERT: EVIDENCE_GATE] {err}", file=sys.stderr)
        return 1
    print("[STATUS: EVIDENCE_GATE_OK] artifacts present, no banned unverified claims in curated docs")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
