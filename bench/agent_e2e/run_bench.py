#!/usr/bin/env python3
"""End-to-end agent benchmark harness for Ozygram (tasks x arms).

Modes:
  --mode dry-run   Deterministic mock adapter; validates pipeline only. Never publishable as evidence.
  --mode live      Requires OZY_E2E_AGENT_CMD; runs a real agent command in each task workspace,
                   verifies hidden tests and records transcript/telemetry metrics.

A CommAND adapter receives:
  {workdir}  writable task workspace
  {prompt}   task prompt text (also passed via env OZY_E2E_TASK_PROMPT)
and may optionally write `<workdir>/agent_result.json` with:
  {"transcript": [...], "input_tokens": N, "output_tokens": N, "turns": N, "model": "..."}

Usage:
  python bench/agent_e2e/run_bench.py --mode dry-run --run-id dryrun_20261214
  OZY_E2E_AGENT_CMD="my-agent --cwd {workdir}" python bench/agent_e2e/run_bench.py --mode live --run-id live_001
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Dict, List

try:
    import tiktoken
except ImportError:  # pragma: no cover
    tiktoken = None

ROOT = Path(__file__).resolve().parents[2]
ENC = tiktoken.get_encoding("cl100k_base") if tiktoken else None


def count_tokens(text: str) -> int:
    if ENC is None:
        return len(text) // 4
    return len(ENC.encode(text, disallowed_special=()))


def apply_replace(path: Path, old: str, new: str) -> None:
    text = path.read_text(encoding="utf-8")
    if old not in text:
        raise RuntimeError(f"mock fix pattern not found in {path}")
    path.write_text(text.replace(old, new), encoding="utf-8")


@dataclass
class Task:
    id: str
    prompt: str
    files: Dict[str, str]
    hidden_test: str
    mock_fix: Callable[[Path], None]


TASKS: List[Task] = [
    Task(
        id="bugfix_tax_rounding",
        prompt="Fix calculate_total in billing.py so tax is rounded only once on the final total.",
        files={
            "billing.py": (
                "def calculate_total(items, tax_rate=0.21):\n"
                "    total = 0.0\n"
                "    for item in items:\n"
                "        total += round(item['amount'] * (1 + tax_rate), 2)\n"
                "    return total\n"
            )
        },
        hidden_test=(
            "from billing import calculate_total\n"
            "def test_rounds_at_end():\n"
            "    items = [{'amount': 0.105}, {'amount': 0.105}]\n"
            "    assert calculate_total(items, 0.21) == 0.25\n"
        ),
        mock_fix=lambda wd: apply_replace(
            wd / "billing.py",
            "    total = 0.0\n"
            "    for item in items:\n"
            "        total += round(item['amount'] * (1 + tax_rate), 2)\n"
            "    return total\n",
            "    subtotal = sum(item['amount'] for item in items)\n"
            "    return round(subtotal * (1 + tax_rate), 2)\n",
        ),
    ),
    Task(
        id="refactor_rename_callers",
        prompt="Rename calc_total to calculate_total in service.py and update every caller in checkout.py.",
        files={
            "service.py": "def calc_total(items):\n    return sum(items)\n",
            "checkout.py": (
                "from service import calc_total\n\n"
                "def checkout(items):\n"
                "    return calc_total(items)\n"
            ),
        },
        hidden_test=(
            "from service import calculate_total\n"
            "from checkout import checkout\n"
            "def test_renamed_and_callers_updated():\n"
            "    assert calculate_total([1, 2]) == 3\n"
            "    assert checkout([2, 3]) == 5\n"
        ),
        mock_fix=lambda wd: (
            apply_replace(wd / "service.py", "def calc_total(", "def calculate_total("),
            apply_replace(wd / "checkout.py", "import calc_total", "import calculate_total"),
            apply_replace(wd / "checkout.py", "return calc_total(items)", "return calculate_total(items)"),
        ),
    ),
    Task(
        id="add_email_validation",
        prompt="Make normalize_email in validators.py raise ValueError for invalid email strings.",
        files={
            "validators.py": (
                "def normalize_email(value):\n"
                "    return value.strip().lower()\n"
            )
        },
        hidden_test=(
            "import pytest\n"
            "from validators import normalize_email\n"
            "def test_valid_and_invalid():\n"
            "    assert normalize_email(' A@B.COM ') == 'a@b.com'\n"
            "    with pytest.raises(ValueError):\n"
            "        normalize_email('not-an-email')\n"
        ),
        mock_fix=lambda wd: apply_replace(
            wd / "validators.py",
            "def normalize_email(value):\n    return value.strip().lower()\n",
            "def normalize_email(value):\n"
            "    cleaned = value.strip().lower()\n"
            "    if '@' not in cleaned or '.' not in cleaned.split('@')[-1]:\n"
            "        raise ValueError('invalid email')\n"
            "    return cleaned\n",
        ),
    ),
    Task(
        id="memory_guard_cache",
        prompt="Fix build_cache in cache.py so calling it twice does not share the same mutable list.",
        files={
            "cache.py": (
                "_CACHE = []\n\n"
                "def build_cache(values):\n"
                "    global _CACHE\n"
                "    _CACHE.extend(values)\n"
                "    return _CACHE\n"
            )
        },
        hidden_test=(
            "from cache import build_cache\n"
            "def test_no_shared_state():\n"
            "    a = build_cache([1])\n"
            "    b = build_cache([2])\n"
            "    assert a == [1]\n"
            "    assert b == [2]\n"
        ),
        mock_fix=lambda wd: apply_replace(
            wd / "cache.py",
            "_CACHE = []\n\n"
            "def build_cache(values):\n"
            "    global _CACHE\n"
            "    _CACHE.extend(values)\n"
            "    return _CACHE\n",
            "def build_cache(values):\n"
            "    return list(values)\n",
        ),
    ),
]


@dataclass
class AdapterResult:
    transcript: List[Dict[str, str]] = field(default_factory=list)
    input_tokens: int = 0
    output_tokens: int = 0
    turns: int = 0
    tool_calls: int = 0
    model: str = "unknown"
    token_source: str = "transcript_tiktoken"


class MockAgentAdapter:
    """Dry-run adapter: deterministic pipeline exercise, not measured LLM evidence."""

    def run(self, task: Task, arm: str, workdir: Path) -> AdapterResult:
        task.mock_fix(workdir)
        ozy_steps = 2 if arm == "ozygram" else 4
        transcript = [
            {"role": "user", "content": task.prompt},
            {
                "role": "assistant",
                "content": f"[mock:{arm}] inspected repository in {ozy_steps} steps and applied fix for {task.id}",
            },
        ]
        prompt_tokens = count_tokens(task.prompt)
        out_tokens = count_tokens(transcript[1]["content"])
        return AdapterResult(
            transcript=transcript,
            input_tokens=prompt_tokens + (40 if arm == "ozygram" else 80),
            output_tokens=out_tokens,
            turns=1,
            tool_calls=ozy_steps,
            model="mock-dry-run",
            token_source="mock_synthetic",
        )


class CommandAgentAdapter:
    """Live adapter running an external agent CLI command template."""

    def __init__(self, command_template: str) -> None:
        self.command_template = command_template

    def run(self, task: Task, arm: str, workdir: Path) -> AdapterResult:
        prompt_file = workdir.parent / "prompt.txt"
        prompt_file.write_text(task.prompt, encoding="utf-8")
        cmd = self.command_template.format(workdir=str(workdir), prompt=str(task.prompt))
        env = os.environ.copy()
        env["OZY_E2E_TASK_PROMPT"] = task.prompt
        env["OZY_E2E_ARM"] = arm
        env["OZY_E2E_PROMPT_FILE"] = str(prompt_file)
        started = time.perf_counter()
        proc = subprocess.run(
            cmd,
            shell=True,
            cwd=str(workdir),
            env=env,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=int(os.environ.get("OZY_E2E_TIMEOUT_SECS", "600")),
        )
        elapsed = time.perf_counter() - started
        result_file = workdir / "agent_result.json"
        if result_file.exists():
            data = json.loads(result_file.read_text(encoding="utf-8"))
            transcript = data.get("transcript", [])
            input_tokens = int(data.get("input_tokens", 0))
            output_tokens = int(data.get("output_tokens", 0))
            turns = int(data.get("turns", len([m for m in transcript if m.get("role") == "assistant"])))
            tool_calls = int(data.get("tool_calls", 0))
            model = str(data.get("model", os.environ.get("OZY_E2E_MODEL", "command-adapter")))
            token_source = "agent_result_json"
        else:
            transcript = [
                {"role": "user", "content": task.prompt},
                {"role": "assistant", "content": proc.stdout[-20000:]},
            ]
            input_tokens = count_tokens(task.prompt)
            output_tokens = count_tokens(proc.stdout)
            turns = 1
            tool_calls = 0
            model = os.environ.get("OZY_E2E_MODEL", "command-adapter")
            token_source = "tiktoken_stdout"
        transcript.append(
            {"role": "system", "content": f"[e2e] exit={proc.returncode} elapsed={elapsed:.2f}s"}
        )
        return AdapterResult(
            transcript=transcript,
            input_tokens=input_tokens,
            output_tokens=output_tokens,
            turns=turns,
            tool_calls=tool_calls,
            model=model,
            token_source=token_source,
        )


def count_edits(before: Dict[str, str], workdir: Path) -> int:
    changed = 0
    for rel, original in before.items():
        path = workdir / rel
        current = path.read_text(encoding="utf-8") if path.exists() else ""
        if current != original:
            changed += 1
    return changed


def run_task(task: Task, arm: str, adapter: Any, timeout: int) -> Dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix=f"ozy_e2e_{task.id}_{arm}_") as tmp:
        workdir = Path(tmp) / "repo"
        workdir.mkdir(parents=True)
        for rel, content in task.files.items():
            path = workdir / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8")

        t0 = time.perf_counter()
        adapter_error = None
        try:
            result: AdapterResult = adapter.run(task, arm, workdir)
        except Exception as exc:
            adapter_error = str(exc)
            result = AdapterResult()
        elapsed_ms = (time.perf_counter() - t0) * 1000.0

        # Hidden test is copied only after the agent finishes so it cannot inspect it.
        test_file = Path(tmp) / "test_hidden.py"
        test_file.write_text(task.hidden_test, encoding="utf-8")
        env = os.environ.copy()
        env["PYTHONPATH"] = str(workdir)
        test_proc = subprocess.run(
            [sys.executable, "-m", "pytest", "-q", str(test_file)],
            cwd=str(workdir),
            env=env,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
        tests_passed = test_proc.returncode == 0
        transcript_text = json.dumps(result.transcript, ensure_ascii=False)
        return {
            "task": task.id,
            "arm": arm,
            "success": tests_passed and adapter_error is None,
            "tests_passed": tests_passed,
            "adapter_error": adapter_error,
            "elapsed_ms": round(elapsed_ms, 2),
            "turns": result.turns,
            "tool_calls": result.tool_calls,
            "input_tokens": result.input_tokens,
            "output_tokens": result.output_tokens,
            "total_tokens": result.input_tokens + result.output_tokens,
            "token_source": result.token_source,
            "model": result.model,
            "files_changed": count_edits(task.files, workdir),
            "transcript_tokens": count_tokens(transcript_text),
            "transcript": result.transcript,
            "pytest_output": (test_proc.stdout + test_proc.stderr)[-4000:],
        }


def git_commit() -> str:
    try:
        out = subprocess.check_output(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, text=True)
        return out.strip()
    except Exception:
        return "unknown"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["dry-run", "live"], default="dry-run")
    parser.add_argument("--run-id", default="")
    parser.add_argument("--arms", default="native,ozygram")
    parser.add_argument("--out-dir", default=str(Path(__file__).resolve().parent.parent / "results"))
    parser.add_argument("--timeout", type=int, default=60)
    args = parser.parse_args()

    if args.mode == "live":
        command = os.environ.get("OZY_E2E_AGENT_CMD", "").strip()
        if not command:
            print("[ALERT: MISSING_ADAPTER] Set OZY_E2E_AGENT_CMD for --mode live", file=sys.stderr)
            return 2
        adapter: Any = CommandAgentAdapter(command)
        evidence_tier = "live"
    else:
        adapter = MockAgentAdapter()
        evidence_tier = "dry_run"

    run_id = args.run_id or f"{args.mode}_{time.strftime('%Y%m%d_%H%M%S')}"
    out_dir = Path(args.out_dir) / run_id
    out_dir.mkdir(parents=True, exist_ok=True)
    arms = [a.strip() for a in args.arms.split(",") if a.strip()]

    runs: List[Dict[str, Any]] = []
    for task in TASKS:
        for arm in arms:
            print(f"[e2e] {task.id} arm={arm} mode={args.mode}")
            run = run_task(task, arm, adapter, args.timeout)
            runs.append(run)

    summary: Dict[str, Any] = {
        "run_id": run_id,
        "mode": args.mode,
        "evidence_tier": evidence_tier,
        "claims_eligible": evidence_tier == "live",
        "commit": git_commit(),
        "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "tasks": [t.id for t in TASKS],
        "arms": arms,
        "tokenizer": "tiktoken/cl100k_base" if ENC else "chars/4 fallback",
        "runs": runs,
    }
    # Aggregates per arm.
    aggregates: Dict[str, Any] = {}
    for arm in arms:
        arm_runs = [r for r in runs if r["arm"] == arm]
        def avg(key: str) -> float:
            return round(sum(r[key] for r in arm_runs) / max(1, len(arm_runs)), 2)
        aggregates[arm] = {
            "runs": len(arm_runs),
            "success_rate": round(sum(1 for r in arm_runs if r["success"]) / max(1, len(arm_runs)), 4),
            "avg_elapsed_ms": avg("elapsed_ms"),
            "avg_turns": avg("turns"),
            "avg_tool_calls": avg("tool_calls"),
            "avg_total_tokens": avg("total_tokens"),
            "avg_files_changed": avg("files_changed"),
        }
    summary["aggregates"] = aggregates

    (out_dir / "summary.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    md = [
        f"# Agent E2E Report `{run_id}`",
        "",
        f"- Mode: `{args.mode}`",
        f"- Evidence tier: `{evidence_tier}`",
        f"- Claims eligible: `{summary['claims_eligible']}`",
        f"- Commit: `{summary['commit']}`",
        f"- Tokenizer: `{summary['tokenizer']}`",
        "",
        "| Arm | Runs | Success | Avg elapsed ms | Avg turns | Avg tool calls | Avg total tokens |",
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for arm, agg in aggregates.items():
        md.append(
            f"| {arm} | {agg['runs']} | {agg['success_rate']} | {agg['avg_elapsed_ms']} | "
            f"{agg['avg_turns']} | {agg['avg_tool_calls']} | {agg['avg_total_tokens']} |"
        )
    if evidence_tier != "live":
        md += ["", "> DRY-RUN: metrics are synthetic pipeline checks and must not be cited as LLM performance evidence."]
    (out_dir / "report.md").write_text("\n".join(md) + "\n", encoding="utf-8")
    print(f"Wrote {out_dir / 'summary.json'} and report.md")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
