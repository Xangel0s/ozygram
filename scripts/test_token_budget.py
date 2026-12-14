#!/usr/bin/env python3
"""Regression tests for fixed per-turn context cost using a real BPE tokenizer.

Run:
    python scripts/test_token_budget.py
"""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import tiktoken

ROOT = Path(__file__).resolve().parents[1]
ENCODING = "cl100k_base"
AGENTS_MD_BUDGET_TOKENS = 1800
CANONICAL_TOOLS_BUDGET_TOKENS = 1200


_ENC = None


def count_tokens(text: str) -> int:
    global _ENC
    if _ENC is None:
        _ENC = tiktoken.get_encoding(ENCODING)
    return len(_ENC.encode(text, disallowed_special=()))


def server_binary() -> Path | None:
    if os.environ.get("OZYGRAM_SERVER_BIN"):
        candidate = Path(os.environ["OZYGRAM_SERVER_BIN"])
        return candidate if candidate.exists() else None
    for rel in ("target/debug/ozymem-server.exe", "target/debug/ozymem-server"):
        candidate = ROOT / rel
        if candidate.exists():
            return candidate
    return None


class TokenBudgetRegressionTest(unittest.TestCase):
    def test_agents_md_stays_within_fixed_budget(self) -> None:
        text = (ROOT / "AGENTS.md").read_text(encoding="utf-8")
        tokens = count_tokens(text)
        self.assertLessEqual(
            tokens,
            AGENTS_MD_BUDGET_TOKENS,
            f"AGENTS.md grew to {tokens} tokens ({ENCODING}); budget is {AGENTS_MD_BUDGET_TOKENS}. "
            "Move historical detail to docs/AGENT_ARCHITECTURE_HISTORY.md instead of expanding the guide.",
        )

    def test_canonical_tools_list_stays_within_fixed_budget(self) -> None:
        binary = server_binary()
        if binary is None:
            self.skipTest("ozymem-server binary not built; run cargo build -p ozymem-server first")
        request = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}) + "\n"
        with tempfile.TemporaryDirectory(prefix="ozygram_budget_test_") as tmp:
            env = os.environ.copy()
            env["OZYGRAM_PROJECT_ROOT"] = tmp
            env["OZYMEM_DISABLE_TELEMETRY"] = "1"
            proc = subprocess.run(
                [str(binary)],
                input=request,
                capture_output=True,
                text=True,
                cwd=tmp,
                env=env,
                timeout=30,
            )
        lines = [line for line in proc.stdout.splitlines() if line.strip()]
        self.assertTrue(lines, f"server produced no stdout; stderr={proc.stderr}")
        response = json.loads(lines[-1])
        result = response["result"]
        tools = result["tools"]
        self.assertEqual(len(tools), 6, "canonical mode must expose exactly 6 tools")
        compact = json.dumps(result, ensure_ascii=False, separators=(",", ":"))
        tokens = count_tokens(compact)
        self.assertLessEqual(
            tokens,
            CANONICAL_TOOLS_BUDGET_TOKENS,
            f"canonical tools/list schema grew to {tokens} tokens ({ENCODING}); "
            f"budget is {CANONICAL_TOOLS_BUDGET_TOKENS}.",
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
