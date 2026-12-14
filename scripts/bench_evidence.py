#!/usr/bin/env python3
"""Reproducible token/latency evidence harness for Ozygram.

Uses a real BPE tokenizer (tiktoken) rather than chars/4 estimates.
It spawns ozymem-server on a deterministic fixture project, exercises the
canonical MCP tools, and records fixed context cost, response tokens,
latency percentiles, CPU time and I/O deltas into a JSON report.

Usage:
    python scripts/bench_evidence.py --label baseline --out scripts/evidence_baseline.json
    python scripts/bench_evidence.py --label after --out scripts/evidence_after.json
    python scripts/bench_evidence.py --compare scripts/evidence_baseline.json scripts/evidence_after.json
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

try:
    import tiktoken
except ImportError as exc:  # pragma: no cover
    raise SystemExit("tiktoken is required: pip install tiktoken") from exc

try:
    import psutil
except ImportError:  # pragma: no cover
    psutil = None


ROOT = Path(__file__).resolve().parents[1]
ENCODINGS = ("cl100k_base", "o200k_base")
_ENC_CACHE: dict[str, Any] = {}


def token_count(text: str, encoding: str) -> int:
    enc = _ENC_CACHE.setdefault(encoding, tiktoken.get_encoding(encoding))
    return len(enc.encode(text, disallowed_special=()))


def iter_tool_text(result: dict[str, Any]) -> str:
    content = result.get("content") or []
    if isinstance(content, list):
        return "\n".join(
            block.get("text", "")
            for block in content
            if isinstance(block, dict) and isinstance(block.get("text"), str)
        )
    return json.dumps(result, ensure_ascii=False, separators=(",", ":"))


class Harness:
    def __init__(self, server_bin: Path, fixture: Path) -> None:
        self.fixture = fixture
        env = os.environ.copy()
        env["OZYGRAM_PROJECT_ROOT"] = str(fixture)
        env["OZYMEM_DISABLE_WATCHER"] = "1"
        env["OZYMEM_TOOL_TIMEOUT_SECS"] = "30"
        env["OZYMEM_DISABLE_AUTO_DOWNLOAD"] = "1"
        self.proc = subprocess.Popen(
            [str(server_bin)],
            cwd=str(fixture),
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )
        self.next_id = 1
        self.ps = psutil.Process(self.proc.pid) if psutil else None

    def request(self, method: str, params: dict[str, Any] | None = None) -> tuple[dict[str, Any], float, dict[str, Any]]:
        req_id = self.next_id
        self.next_id += 1
        payload = {"jsonrpc": "2.0", "id": req_id, "method": method}
        if params is not None:
            payload["params"] = params
        assert self.proc.stdin and self.proc.stdout
        cpu0 = self.ps.cpu_times() if self.ps else None
        io0 = self.ps.io_counters() if self.ps else None
        t0 = time.perf_counter()
        self.proc.stdin.write(json.dumps(payload, ensure_ascii=False) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        elapsed_ms = (time.perf_counter() - t0) * 1000.0
        cpu1 = self.ps.cpu_times() if self.ps else None
        io1 = self.ps.io_counters() if self.ps else None
        if not line:
            raise RuntimeError(f"server closed stdout while waiting for id={req_id} ({method})")
        response = json.loads(line)
        while response.get("id") != req_id:
            line = self.proc.stdout.readline()
            if not line:
                raise RuntimeError(f"no response for id={req_id}")
            response = json.loads(line)
        resources: dict[str, Any] = {"latency_ms": elapsed_ms}
        if cpu0 and cpu1:
            resources["cpu_ms"] = ((cpu1.user - cpu0.user) + (cpu1.system - cpu0.system)) * 1000.0
        if io0 and io1:
            resources["io_read_bytes"] = max(0, io1.read_bytes - io0.read_bytes)
            resources["io_write_bytes"] = max(0, io1.write_bytes - io0.write_bytes)
        return response, elapsed_ms, resources

    def call(self, name: str, arguments: dict[str, Any]) -> tuple[dict[str, Any], float, dict[str, Any]]:
        return self.request("tools/call", {"name": name, "arguments": arguments})

    def close(self) -> None:
        if self.proc.stdin:
            try:
                self.proc.stdin.close()
            except Exception:
                pass
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait(timeout=5)


def create_fixture(base: Path) -> Path:
    fixture = base / "fixture_project"
    (fixture / "src" / "modules").mkdir(parents=True)
    (fixture / "src" / "app.ts").write_text(
        "export interface Payment {\n"
        "  id: string;\n"
        "  amount: number;\n"
        "  retryCount: number;\n"
        "}\n\n"
        "export function handleSave(id: string) {\n"
        "  return id.trim().toLowerCase();\n"
        "}\n\n"
        "export function retryPayment(payment: Payment, timeoutMs: number) {\n"
        "  if (payment.retryCount >= 3) return null;\n"
        "  return { ...payment, retryCount: payment.retryCount + 1, timeoutMs };\n"
        "}\n",
        encoding="utf-8",
    )
    (fixture / "src" / "modules" / "billing.py").write_text(
        "class PaymentRetryPolicy:\n"
        "    def should_retry(self, attempts: int, timeout: bool) -> bool:\n"
        "        return attempts < 3 and not timeout\n\n"
        "def calculate_invoice_total(items, tax_rate=0.21):\n"
        "    subtotal = sum(item['amount'] for item in items)\n"
        "    return round(subtotal * (1 + tax_rate), 2)\n",
        encoding="utf-8",
    )
    large_lines = []
    for i in range(1, 360):
        large_lines.append(f"export function generatedHandler{i}(value: string) {{ return value + '-{i}'; }}")
    (fixture / "src" / "large.ts").write_text("\n".join(large_lines) + "\n", encoding="utf-8")
    (fixture / "README.md").write_text("# Fixture project for Ozygram evidence harness\n", encoding="utf-8")
    return fixture


def init_project(h: Harness, fixture: Path) -> dict[str, Any]:
    uri = "file:///" + str(fixture).replace("\\", "/")
    resp, _, _ = h.request(
        "initialize",
        {"protocolVersion": "2024-11-05", "capabilities": {}, "workspaceFolders": [{"uri": uri, "name": "fixture"}]},
    )
    return resp


def summarize_samples(samples: list[dict[str, Any]]) -> dict[str, Any]:
    lat = sorted(float(s["latency_ms"]) for s in samples)
    cpu = [float(s.get("cpu_ms", 0.0)) for s in samples]
    io_r = [float(s.get("io_read_bytes", 0.0)) for s in samples]
    io_w = [float(s.get("io_write_bytes", 0.0)) for s in samples]
    n = len(lat)
    p50 = lat[max(0, min(n - 1, int(round((n - 1) * 0.50))))]
    p95 = lat[max(0, min(n - 1, int(round((n - 1) * 0.95))))]
    return {
        "samples": n,
        "latency_p50_ms": round(p50, 3),
        "latency_p95_ms": round(p95, 3),
        "latency_mean_ms": round(statistics.mean(lat), 3) if lat else 0.0,
        "cpu_mean_ms": round(statistics.mean(cpu), 3) if cpu else 0.0,
        "io_read_mean_bytes": round(statistics.mean(io_r), 1) if io_r else 0.0,
        "io_write_mean_bytes": round(statistics.mean(io_w), 1) if io_w else 0.0,
    }


def measure_operation(
    h: Harness,
    name: str,
    tool: str,
    arguments: dict[str, Any],
    iterations: int = 5,
    unique_suffix: bool = True,
) -> dict[str, Any]:
    samples: list[dict[str, Any]] = []
    last_resp: dict[str, Any] = {}
    for i in range(iterations):
        args = dict(arguments)
        if unique_suffix and isinstance(args.get("query"), str):
            args["query"] = f"{args['query']} run{i}"
        resp, _, res = h.call(tool, args)
        samples.append(res)
        last_resp = resp
    result = last_resp.get("result", {})
    text = iter_tool_text(result) if isinstance(result, dict) else ""
    full_json = json.dumps(last_resp, ensure_ascii=False, separators=(",", ":"))
    return {
        "tool": tool,
        "arguments": arguments,
        "iterations": iterations,
        "is_error": bool(last_resp.get("error") or (isinstance(result, dict) and result.get("isError"))),
        "response_text_tokens": {enc: token_count(text, enc) for enc in ENCODINGS},
        "response_json_tokens": {enc: token_count(full_json, enc) for enc in ENCODINGS},
        "response_chars": len(text),
        "timing": summarize_samples(samples),
    }


def run_measurement(server_bin: Path, label: str) -> dict[str, Any]:
    tmp_root = Path(tempfile.mkdtemp(prefix="ozygram_evidence_"))
    fixture = create_fixture(tmp_root)
    h = Harness(server_bin, fixture)
    try:
        init_resp = init_project(h, fixture)
        if "error" in init_resp:
            raise RuntimeError(f"initialize failed: {init_resp}")

        # Fixed schema cost.
        tools_resp, tools_latency, tools_res = h.request("tools/list", {})
        tools_result = tools_resp.get("result", {})
        canonical_json = json.dumps(tools_result, ensure_ascii=False, separators=(",", ":"))
        tools = tools_result.get("tools", [])
        per_tool = []
        for tool in tools:
            blob = json.dumps(tool, ensure_ascii=False, separators=(",", ":"))
            per_tool.append(
                {
                    "name": tool.get("name"),
                    "schema_chars": len(blob),
                    "schema_tokens": {enc: token_count(blob, enc) for enc in ENCODINGS},
                }
            )

        # Seed memory observations outside the timed section so search is non-trivial.
        topics = [
            "payment retry timeout policy",
            "invoice tax rounding convention",
            "frontend save button validation",
            "auth session expiry bugfix",
            "module billing architecture decision",
            "gotcha sqlite wal windows lock",
            "refactor blast radius workflow",
            "ast contract extraction pattern",
        ]
        for i in range(48):
            h.call(
                "ozy_memory",
                {
                    "action": "save",
                    "kind": "learning",
                    "title": f"Seed memory {i}",
                    "content": f"Observation {i}: {topics[i % len(topics)]} detail token{i}",
                    "topic_key": f"seed-topic-{i}",
                },
            )

        operations: dict[str, Any] = {}
        operations["explore_contracts"] = measure_operation(
            h, "explore_contracts", "ozy_explore", {"action": "contracts", "file_path": "src/app.ts"}
        )
        operations["explore_search"] = measure_operation(
            h, "explore_search", "ozy_explore", {"action": "search", "query": "handleSave payment"}, unique_suffix=False, iterations=4
        )
        operations["explore_impact"] = measure_operation(
            h, "explore_impact", "ozy_explore", {"action": "impact", "file_path": "src/app.ts", "depth": 2}, iterations=3
        )
        operations["explore_view_large"] = measure_operation(
            h, "explore_view_large", "ozy_explore", {"action": "view", "file_path": "src/large.ts", "start_line": 1, "end_line": 120}
        )
        operations["memory_search"] = measure_operation(
            h, "memory_search", "ozy_memory", {"action": "search", "query": "payment retry timeout", "limit": 8}, unique_suffix=False, iterations=5
        )
        operations["memory_similar"] = measure_operation(
            h, "memory_similar", "ozy_memory", {"action": "similar", "query": "payment retry timeout policy", "limit": 5}, unique_suffix=False, iterations=3
        )
        operations["memory_save"] = measure_operation(
            h, "memory_save", "ozy_memory", {"action": "save", "title": "Bench marker", "content": "Bench marker observation 1", "topic_key": "bench-marker"}, unique_suffix=False, iterations=4
        )
        operations["doctor_syntax"] = measure_operation(
            h, "doctor_syntax", "ozy_doctor", {"action": "syntax", "file_path": "src/app.ts"}
        )
        operations["plan_simple"] = measure_operation(
            h, "plan_simple", "ozy_plan", {"goal": "inspect payment retry flow in src/app.ts"}, iterations=2
        )

        # Duplicate call detection evidence.
        dup_args = {"action": "summary"}
        first_resp, first_lat, first_res = h.call("ozy_explore", dup_args)
        second_resp, second_lat, second_res = h.call("ozy_explore", dup_args)
        second_text = iter_tool_text(second_resp.get("result", {})) if isinstance(second_resp.get("result"), dict) else ""
        duplicate = {
            "first_latency_ms": round(first_lat, 3),
            "second_latency_ms": round(second_lat, 3),
            "second_flagged": "[ALERT: DUPLICATE_QUERY_DETECTED]" in second_text,
            "second_tokens": {enc: token_count(second_text, enc) for enc in ENCODINGS},
        }

        h.close()
        h = None

        telemetry_path = fixture / ".ozymem" / "telemetry.db"
        telemetry = {"exists": telemetry_path.exists()}
        if telemetry_path.exists():
            import sqlite3

            conn = sqlite3.connect(str(telemetry_path))
            try:
                telemetry["calls"] = conn.execute("SELECT COUNT(*) FROM mcp_telemetry_log").fetchone()[0]
                telemetry["schema_snapshots"] = conn.execute("SELECT COUNT(*) FROM mcp_schema_snapshot").fetchone()[0]
                telemetry["db_bytes"] = telemetry_path.stat().st_size
            finally:
                conn.close()

        agents_path = ROOT / "AGENTS.md"
        agents_text = agents_path.read_text(encoding="utf-8", errors="replace") if agents_path.exists() else ""
        schema_result_json = json.dumps(tools_result, ensure_ascii=False, separators=(",", ":"))

        report = {
            "label": label,
            "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "server_bin": str(server_bin),
            "tokenizer": {
                "library": "tiktoken",
                "encodings": list(ENCODINGS),
                "method": "BPE encode of serialized payload/text; no chars/4 estimates",
            },
            "fixed_context": {
                "agents_md": {
                    "path": "AGENTS.md",
                    "bytes": agents_path.stat().st_size if agents_path.exists() else 0,
                    "tokens": {enc: token_count(agents_text, enc) for enc in ENCODINGS},
                },
                "tools_list": {
                    "tool_count": len(tools),
                    "payload_chars": len(canonical_json),
                    "tokens": {enc: token_count(schema_result_json, enc) for enc in ENCODINGS},
                    "latency_ms": round(tools_latency, 3),
                    "per_tool": per_tool,
                },
                "combined_fixed_tokens": {
                    enc: token_count(agents_text, enc) + token_count(schema_result_json, enc) for enc in ENCODINGS
                },
            },
            "operations": operations,
            "duplicate_detection": duplicate,
            "telemetry": telemetry,
        }
        return report
    finally:
        if h is not None:
            try:
                h.close()
            except Exception:
                pass
        try:
            shutil.rmtree(tmp_root)
        except Exception:
            pass


def compare_reports(before_path: Path, after_path: Path) -> None:
    before = json.loads(before_path.read_text(encoding="utf-8"))
    after = json.loads(after_path.read_text(encoding="utf-8"))
    enc = "cl100k_base"
    print("# Ozygram Evidence Report (AHORA vs DESPUES)")
    print()
    print(f"- ANTES: `{before_path.as_posix()}` ({before.get('timestamp_utc')})")
    print(f"- DESPUES: `{after_path.as_posix()}` ({after.get('timestamp_utc')})")
    print(f"- Tokenizer: tiktoken `{enc}` (BPE real)")
    print()
    print("| Metrica | Ahora | Despues | Delta | Metodo |")
    print("| :--- | ---: | ---: | ---: | :--- |")

    def row(name: str, a: Any, b: Any, method: str, pct: bool = True) -> None:
        try:
            av, bv = float(a), float(b)
            if pct and av != 0:
                delta = f"{(bv - av) / av * 100.0:+.1f}%"
            else:
                delta = f"{bv - av:+.2f}"
        except Exception:
            delta = "n/a"
        print(f"| {name} | {a} | {b} | {delta} | {method} |")

    ba = before["fixed_context"]["agents_md"]["tokens"][enc]
    bb = after["fixed_context"]["agents_md"]["tokens"][enc]
    row("Tokens fijos AGENTS.md", ba, bb, "tiktoken encode(AGENTS.md)")

    ta = before["fixed_context"]["tools_list"]["tokens"][enc]
    tb = after["fixed_context"]["tools_list"]["tokens"][enc]
    row("Tokens fijos tools/list (6 tools)", ta, tb, "tiktoken encode(JSON result)")

    ca = before["fixed_context"]["combined_fixed_tokens"][enc]
    cb = after["fixed_context"]["combined_fixed_tokens"][enc]
    row("Coste fijo combinado por turno", ca, cb, "AGENTS + tools/list")

    for op in sorted(set(before["operations"]) | set(after["operations"])):
        if op not in before["operations"] or op not in after["operations"]:
            continue
        oa = before["operations"][op]
        ob = after["operations"][op]
        row(
            f"{op}: tokens salida",
            oa["response_text_tokens"][enc],
            ob["response_text_tokens"][enc],
            f"tiktoken encode(text), {oa['iterations']} runs",
        )
        row(
            f"{op}: latencia p50 ms",
            oa["timing"]["latency_p50_ms"],
            ob["timing"]["latency_p50_ms"],
            f"JSON-RPC perf_counter, {oa['iterations']} runs",
            pct=False,
        )
        row(
            f"{op}: latencia p95 ms",
            oa["timing"]["latency_p95_ms"],
            ob["timing"]["latency_p95_ms"],
            f"JSON-RPC perf_counter, {oa['iterations']} runs",
            pct=False,
        )

    print()
    print("## Notas de metodologia")
    print("- Las cifras se miden sobre un proyecto fixture determinista y un binario `target/debug/ozymem-server`.")
    print("- Los tokens usan el tokenizer BPE real de tiktoken, no estimaciones `chars/4`.")
    print("- La seccion de memoria y la de telemetria miden comportamiento de esta corrida; no se extrapola a otros repositorios.")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--label", default="baseline")
    parser.add_argument("--out", default="")
    parser.add_argument("--server", default=str(ROOT / "target" / "debug" / "ozymem-server.exe"))
    parser.add_argument("--compare", nargs=2, metavar=("BEFORE", "AFTER"))
    args = parser.parse_args()

    if args.compare:
        compare_reports(Path(args.compare[0]), Path(args.compare[1]))
        return 0

    server_bin = Path(args.server)
    if not server_bin.exists():
        print(f"Server binary not found: {server_bin}", file=sys.stderr)
        return 1
    report = run_measurement(server_bin, args.label)
    out = Path(args.out) if args.out else ROOT / "scripts" / f"evidence_{args.label}.json"
    out.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Wrote {out}")
    print(json.dumps(report["fixed_context"], indent=2)[:1200])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
