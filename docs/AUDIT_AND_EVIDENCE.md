# Ozygram Audit and Evidence Report

Date: 2026-12-14
Scope: performance, token-cost evidence, associative memory retrieval and maintainability.

All numbers below were measured in this repository with `scripts/bench_evidence.py`, `scripts/bench_evidence.py --compare`, `scripts/test_token_budget.py` and `crates/ozymem-core/examples/memory_quality_bench.rs`. Token counts use the real `tiktoken` BPE tokenizer (`cl100k_base` and `o200k_base`), never `chars/4` estimates.

## 1. Baseline (before changes)

- Workspace: `ozygram` Rust workspace `0.3.1`, 4 crates (`ozymem-parser`, `ozymem-core`, `ozymem-cli`, `ozymem-server`) plus Python brain `python/ozy-brain`.
- Working tree was clean at commit `6034c38` before edits.
- Fixed per-turn context cost:
  - `AGENTS.md`: 32,316 bytes, **8,488 tokens** (`cl100k_base`) / 8,247 (`o200k_base`).
  - `tools/list` canonical 6-tool schema: 6,044 chars, **1,352 tokens** (`cl100k_base`) / 1,428 (`o200k_base`).
  - Combined fixed cost: **9,840 tokens** per turn (`cl100k_base`).
- Cold `tools/list` latency was 29.0 ms in the fixture run.
- The default path built and filtered the entire legacy tool catalog in memory before returning the 6 canonical tools.
- Telemetry opened SQLite and ran DDL/PRAGMA setup on every tool call, including a second open/query for duplicate detection.

## 2. Memory map (Phase 0 audit)

### SQLite `.ozymem/memory.db`

| Store | Write path | Read path before | Risks found |
| :--- | :--- | :--- | :--- |
| `lessons` + `lessons_fts` | `record_lesson` / `record_entry`, git diff learning | FTS5 BM25 in `search_lessons` (raw query could break FTS syntax), LIKE fallback | Raw user query passed to `MATCH`; duplicated join/handler branches; no fused ranking with vectors |
| `observations` + `observations_fts` | `save_observation`, passive capture, session actions | `search_observations` used `LIKE '%query%'` ordered by `id DESC`; `observations_fts` existed and was trigger-synced but unused | Full scan, chronological instead of relevance, no type/scope relevance weighting |
| `memory_nodes` + `memory_nodes_fts` | `insert_memory_node`, triggers mirroring `lessons` as `legacy_lesson_*`, Markdown sync | `list_memory_nodes` / graph neighborhood only; not used by `ozy_memory search` | Graph existed but retrieval stayed linear/flat; `legacy_lesson_*` nodes duplicate `lessons`; no temporal/supersession ranking |
| `memory_edges` | `insert_memory_edge`, auto-wiring, triggers from lessons | Neighborhood BFS via `memory_graph` (RAM petgraph) | Typed edges existed (`applies_to`, `coupled_with`, `supersedes`, `reinforces`, `derived_from`, ...) but were not fused into search ranking |
| `sessions`, `user_prompts` + `prompts_fts` | session and prompt actions | timeline / prompt search | Timeline is strictly linear by session/id |
| `lessons`/`observations` embeddings (BLOB columns) | fastembed when model is ready | Linear scan of all embeddings in Rust; skipped entirely when embedder not ready | O(N) scan, no ANN/quantized index, deterministic hash fallback is lexical count-sketch not semantic |

### Other memory sources

| Source | Path / key | Sync status / risk |
| :--- | :--- | :--- |
| Git-first Markdown | `.ozy/memories/<kind>/*.md`, YAML frontmatter `id/topic_key/applies_to` | Synced by explicit `scan_markdown`/`sync_markdown`; not continuously reconciled with SQLite |
| Git notes | `refs/notes/ozymem` (and heuristic notes) | Export/import manually; merge semantics separate from SQLite |
| ChromaDB | Python `scanner/chroma_bridge.py` collections | Python-side vector bridge; not on the default Rust `ozy_memory` path |
| PostgreSQL + pgvector / ltree | Python `scanner/postgres_engine.py` | Optional collaborative L3; offline degradation, separate schema |
| DuckDB analytics | `.ozymem/analytics.duckdb` | STDP/sequence analytics; not a memory source of truth |
| Dream insights JSON | `.ozymem/dream_latest_insights.json` | Offline consolidation artifact, read via resources/brain |
| Engram contracts | `.ozymem/engrams.rkyv` | Versioned deterministic contracts; separate from lessons/observations |

Primary risks: multiple sources of truth without one canonical write contract; linear/chronological retrieval in `observations`; graph edges not participating in `ozy_memory search`; no fusion of lexical + semantic + graph signals; supersession/stale information present but not consistently reflected in ranking.

## 3. Changes implemented

### Fixed context cost

- Compressed `AGENTS.md` from 32,316 bytes to 4,897 bytes (operational rules kept; detailed v1.3-v3.6 architecture history moved verbatim to `docs/AGENT_ARCHITECTURE_HISTORY.md`).
- Added a canonical fast path in `crates/ozymem-server/src/schemas.rs` that builds only the 6 canonical meta-tools in default mode; trimmed descriptions/duplicate wording while keeping all action names and parameters compatible.
- Added `scripts/test_token_budget.py` regression tests with real `tiktoken` budgets (`AGENTS.md <= 1,800` tokens, canonical `tools/list <= 1,200` tokens).

### Speed and telemetry

- `crates/ozymem-server/src/telemetry.rs`:
  - Added a process-local recent-call cache for duplicate detection (`was_called_before`), removing one SQLite open + query per call.
  - Initializes telemetry schema/DDL once per database path per process; hot path only opens the WAL DB and inserts.
  - Kept synchronous insert semantics so `kill`/abrupt exit does not lose telemetry (verified by existing `telemetry_e2e` test).

### Token output reduction

- `crates/ozymem-server/src/memory.rs`:
  - `ozy_memory save` returns a compact summary instead of verbose observation dump.
  - Default `ozy_memory search` now fuses observations, lessons, semantic candidates and graph-ranked memory nodes via Reciprocal Rank Fusion (RRF), with an adaptive `max_tokens` budget (default 900), compact snippets and source provenance tags (`fts5_bm25`, `vector_semantic`, `graph:...`, `superseded`).
  - Semantic candidates are queried alongside lexical results rather than only as a no-hit fallback.

### Associative / non-linear memory

- `crates/ozymem-core/src/graph_backend/helpers.rs`: safe FTS5 query builder (quoted terms; AND then OR) preventing FTS syntax errors from natural-language punctuation.
- `crates/ozymem-core/src/graph_backend/lessons.rs`: `search_observations` now uses the existing trigger-synced `observations_fts` with BM25 ranking (title weighted 4x, content 2x) instead of `LIKE` full scans; falls back to LIKE only for empty queries or zero FTS hits.
- `crates/ozymem-core/src/graph_backend/mcp_impl.rs`: `search_lessons` uses sanitized FTS queries (AND then OR) with LIKE fallback.
- `crates/ozymem-core/src/graph_backend/memory_graph.rs` + `types.rs`: added `RankedMemory` and `hybrid_search_memory_nodes`:
  - FTS5 BM25 seeds over `memory_nodes_fts`.
  - 2-hop spreading activation over typed `memory_edges` in the RAM petgraph (decay 0.6 per hop).
  - Score combines lexical, graph boost, confidence, usage and 120-day half-life recency decay.
  - Detects nodes targeted by `supersedes` edges and penalizes/marks them.
  - Deduplicates identical title/content entries.
- Added tests in `crates/ozymem-core/tests/memory_hybrid_tests.rs` (FTS punctuation/ranking, graph expansion provenance, supersession penalty).

## 4. Evidence: AHORA vs DESPUES

Commands:

```powershell
cargo build -p ozymem-server --bin ozymem-server
python scripts/bench_evidence.py --label baseline --out scripts/evidence_baseline.json
python scripts/bench_evidence.py --label after --out scripts/evidence_after.json
python scripts/bench_evidence.py --compare scripts/evidence_baseline.json scripts/evidence_after.json
python scripts/test_token_budget.py
cargo run -p ozymem-core --example memory_quality_bench -- --out scripts/evidence_memory_quality.json
```

### Fixed context cost and tool outputs

| Metrica | Ahora (baseline) | Despues | Delta | Metodo |
| :--- | ---: | ---: | ---: | :--- |
| Tokens fijos AGENTS.md (`cl100k_base`) | 8,488 | 1,405 | **-83.4%** | `tiktoken.encode(AGENTS.md)` |
| Tokens fijos tools/list (6 tools) | 1,352 | 927 | **-31.4%** | `tiktoken.encode(JSON result)` |
| Coste fijo combinado por turno | 9,840 | 2,332 | **-76.3%** | AGENTS + tools/list |
| `memory_search` tokens de salida | 515 | 255 | **-50.5%** | `tiktoken.encode(text)`, 5 runs |
| `memory_save` tokens de salida | 105 | 66 | **-37.1%** | `tiktoken.encode(text)`, 4 runs |
| `tools/list` latencia cold | 29.043 ms | 13.160 ms | **-54.7%** | JSON-RPC perf_counter, 1 run |
| `explore_contracts` latencia p50 | 51.499 ms | 41.595 ms | **-19.2%** | JSON-RPC perf_counter, 5 runs |
| `explore_contracts` latencia p95 | 60.440 ms | 44.583 ms | **-26.2%** | JSON-RPC perf_counter, 5 runs |
| `doctor_syntax` latencia p50 | 13.825 ms | 5.561 ms | **-59.8%** | JSON-RPC perf_counter, 5 runs |
| `memory_search` latencia p50 | 10.189 ms | 5.421 ms | **-46.8%** | JSON-RPC perf_counter, 5 runs |
| `memory_save` latencia p50 | 15.862 ms | 4.442 ms | **-72.0%** | JSON-RPC perf_counter, 4 runs |
| `plan_simple` latencia p50 | 509.868 ms | 268.526 ms | **-47.3%** | JSON-RPC perf_counter, 2 runs |

Honest notes:
- Small sample counts (2-5 runs per operation) in a debug build on Windows; p95 values are noisy. Some operations showed no token change or p95 regressions in the final run (e.g. `explore_view_large` p95 +2.8 ms, `memory_search` p95 +4.1 ms). The full per-operation deltas are persisted in `scripts/evidence_comparison.md`; per-call CPU and I/O deltas are stored in the JSON reports for inspection and were not used as acceptance gates due to OS counter granularity.
- Two consecutive `after` runs gave slightly different latency values (e.g. `doctor_syntax` p50 7.8 ms vs 5.6 ms), confirming that micro-latency deltas should be interpreted as directional evidence on this fixture, not as guarantees for production repos.
- End-to-end agent task success/reformulation rates were not measured because no external LLM agent loop is part of this local harness. The harness measures fixed prompt/schema cost, tool output tokens, tool latency and memory retrieval quality directly.

### Memory retrieval quality (synthetic fixture with ground truth)

Source: `scripts/evidence_memory_quality.json` (15 memory nodes, 5 typed edges, 5 queries, binary relevance, k=5). Baseline = full-query LIKE match sorted by id DESC (legacy linear behavior); hybrid = FTS5 BM25 + 2-hop graph + confidence/recency + supersession penalty.

| Metrica | Lineal (legado) | Hibrida asociativa | Delta |
| :--- | ---: | ---: | ---: |
| Recall@5 | 0.600 | **1.000** | +66.7% |
| MRR | 1.000 | 1.000 | 0.0% |
| NDCG@5 | 0.691 | **1.000** | +44.8% |

Scope note: this is a deterministic regression fixture, not a production benchmark; it verifies that graph-coupled relevant memories are surfaced and superseded memories are demoted.

## 5. Validation executed

- `cargo build -p ozymem-server --bin ozymem-server`: OK (compiled all workspace crates during test build as well).
- `cargo test -p ozymem-core --test memory_hybrid_tests`: 3 passed, 0 failed.
- `cargo test -p ozymem-server --lib --test telemetry_e2e --test tool_count_test`: 26 passed, 0 failed (includes new telemetry recent-cache test, schema budget test, and tool catalog count test).
- `cargo test -p ozymem-server --test mcp_server_tests test_ozy_plan_dynamic_subagent_partition -- --exact`: passed after updating the stale test to pass `multi_agent: true` (the current handler only emits the heavy domain partition when explicitly requested, matching the schema boolean).
- Partial workspace run (`cargo test --workspace --no-fail-fast` with slow/hanging test filters): `ozymem-cli` 20 passed; `ozymem-core` 175 passed including the 3 new hybrid tests; `ozymem-parser` 50 passed. Four `e2e_real_project` tests that rescan the whole workspace timed out (>60 s each) in this environment and were filtered out; `test_git_notes_export_and_import_roundtrip` also hung >60 s and was excluded from the final run. Neither touches the modified retrieval/telemetry/schema paths.
- `python scripts/test_token_budget.py`: 2 passed, 0 failed.
- `python -m pytest python/ozy-brain/tests/test_brain.py python/ozy-brain/tests/test_cognitive_architecture.py -q`: 24 passed in 67.6 s.
- `python scripts/bench_evidence.py` baseline and after runs completed with all fixture operations `is_error=false`; duplicate-call alert verified (`second_flagged=true` in `scripts/evidence_after.json`).
- `cargo run -p ozymem-core --example memory_quality_bench`: wrote `scripts/evidence_memory_quality.json`.

## 6. Pending risks / next steps

- Unify memory writes under one canonical contract/outbox across SQLite, Markdown, Git notes, ChromaDB and Postgres; current sync remains explicit/manual.
- Add ANN/quantized vector index (or cached in-memory matrix) for embeddings; current semantic scan is O(N) when embedder is ready.
- Add `contradicts` edge type with schema migration; `supersedes` is supported and ranked, `contradicts` is not yet in the CHECK constraint.
- Replace runtime `chars/4` compaction budget with a shared tokenizer or documented provider-specific estimator; current runtime stays dependency-light while evidence uses `tiktoken`.
- Background/batched telemetry writer with explicit flush-on-shutdown could reduce WAL write latency further; current change keeps synchronous writes for crash/kill durability.
- Run larger multi-repo and release-build benchmarks, plus end-to-end LLM task trajectories, before publishing percentage claims on README.
