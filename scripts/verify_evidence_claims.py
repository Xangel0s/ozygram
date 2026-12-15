#!/usr/bin/env python3
"""Gates public evidence claims against committed artifacts and banned unverified patterns."""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REQUIRED_ARTIFACTS = [
    "docs/EVIDENCE.md",
    "scripts/evidence_baseline.json",
    "scripts/evidence_after.json",
    "scripts/evidence_memory_quality.json",
    "scripts/evidence_vector_cache.json",
]
CANONICAL_DOCS = {
    "docs/ARCHITECTURE.md",
    "docs/MCP_TOOLS.md",
    "docs/OPERATIONS.md",
    "docs/EVIDENCE.md",
}
CURATED_DOCS = [
    "README.md",
    "AGENTS.md",
    "CHANGELOG.md",
    "docs/ARCHITECTURE.md",
    "docs/MCP_TOOLS.md",
    "docs/OPERATIONS.md",
    "docs/EVIDENCE.md",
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
        for pattern, label in BANNED_PATTERNS:
            if re.search(pattern, text, flags=re.IGNORECASE):
                errors.append(f"{rel}: banned pattern ({label}): {pattern}")

    # Keep docs/ to the minimal canonical set; old marketing/history/roadmaps should not return.
    docs_dir = ROOT / "docs"
    if docs_dir.exists():
        present = {
            f"docs/{p.name}"
            for p in docs_dir.glob("*.md")
        }
        for rel in sorted(present - CANONICAL_DOCS):
            errors.append(f"unexpected documentation file in docs/: {rel}")
        for rel in sorted(CANONICAL_DOCS - present):
            errors.append(f"missing canonical documentation file: {rel}")

    evidence = ROOT / "docs/EVIDENCE.md"
    if evidence.exists():
        text = evidence.read_text(encoding="utf-8")
        for artifact in REQUIRED_ARTIFACTS[1:]:
            name = Path(artifact).name
            if name not in text and artifact not in text:
                errors.append(f"docs/EVIDENCE.md must reference {artifact}")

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
