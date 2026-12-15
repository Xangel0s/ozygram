#!/usr/bin/env python3
"""Documentation consistency gate: canonical docs, version alignment, banned claims, relative links."""
from __future__ import annotations

import re
import sys
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[1]
CANONICAL_DOCS = {
    "docs/ARCHITECTURE.md",
    "docs/MCP_TOOLS.md",
    "docs/OPERATIONS.md",
}
CURATED_DOCS = [
    "README.md",
    "AGENTS.md",
    "CHANGELOG.md",
    "docs/ARCHITECTURE.md",
    "docs/MCP_TOOLS.md",
    "docs/OPERATIONS.md",
]
BANNED_PATTERNS = [
    (r">\s*85%", "unverified reduction claim"),
    (r"(?<![\d,])0 tokens\b", "unverified zero-token claim"),
    (r"\b23\s*(minutes|min|m)\b", "unverified velocity claim"),
    (r"\b4\s*(minutes|min)\b", "unverified velocity claim"),
    (r"6,?568", "unverified latency multiplier claim"),
    (r"479\.8x", "unverified latency multiplier claim"),
    (r"439_Passing", "stale hardcoded test count badge"),
]
LINK_RE = re.compile(r"\]\(([^)]+)\)")


def main() -> int:
    errors: list[str] = []

    for rel in CURATED_DOCS:
        path = ROOT / rel
        if not path.exists():
            errors.append(f"missing curated doc: {rel}")
            continue
        text = path.read_text(encoding="utf-8")
        for pattern, label in BANNED_PATTERNS:
            if re.search(pattern, text, flags=re.IGNORECASE):
                errors.append(f"{rel}: banned pattern ({label}): {pattern}")
        for target in LINK_RE.findall(text):
            target = target.strip()
            if not target or target.startswith(("http://", "https://", "#", "mailto:")):
                continue
            relative = unquote(target.split("#", 1)[0])
            if not relative:
                continue
            if not (path.parent / relative).exists():
                errors.append(f"{rel}: broken relative link: {target}")

    docs_dir = ROOT / "docs"
    if docs_dir.exists():
        present = {f"docs/{p.name}" for p in docs_dir.glob("*.md")}
        for rel in sorted(present - CANONICAL_DOCS):
            errors.append(f"unexpected documentation file in docs/: {rel}")
        for rel in sorted(CANONICAL_DOCS - present):
            errors.append(f"missing canonical documentation file: {rel}")

    cargo = ROOT / "Cargo.toml"
    readme = ROOT / "README.md"
    if cargo.exists() and readme.exists():
        match = re.search(r'^version\s*=\s*"([^"]+)"', cargo.read_text(encoding="utf-8"), re.M)
        if match:
            expected = f"Version-{match.group(1)}"
            if expected not in readme.read_text(encoding="utf-8"):
                errors.append(f"README.md badge does not match Cargo.toml {expected}")

    if errors:
        for err in errors:
            print(f"[ALERT: DOCS_GATE] {err}", file=sys.stderr)
        return 1
    print("[STATUS: DOCS_GATE_OK] canonical docs present, versions aligned, links valid, no banned claims")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
