# Ozygram Audit and Evidence Report

Date: 2026-12-14
Scope: performance, token-cost evidence, associative memory retrieval and maintainability.

All numbers below were measured in this repository with `scripts/bench_evidence.py`, `scripts/bench_evidence.py --compare`, `scripts/test_token_budget.py` and `crates/ozymem-core/examples/memory_quality_bench.rs`. Token counts use the real `tiktoken` BPE tokenizer (`cl100k_base` and `o200k_base`), never `chars/4` estimates.

## 1. Baseline (before changes)

- Workspace: `ozygram` Rust workspace `0.3.1` at baseline (bumped to `0.3.2` for the release), 4 crates (`ozymem-parser`, `ozymem-core`, `ozymem-cli`, `ozymem-server`) plus Python brain `python/ozy-brain`.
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
cargo run -p ozymem-core --example vector_cache_bench -- --out scripts/evidence_vector_cache.json
python bench/agent_e2e/run_bench.py --mode dry-run --run-id dryrun_20261214
python scripts/verify_evidence_claims.py
```

### Fixed context cost and tool outputs

| Metrica | Ahora (baseline) | Despues | Delta | Metodo |
| :--- | ---: | ---: | ---: | :--- |
| Tokens fijos AGENTS.md (`cl100k_base`) | 8,488 | 1,405 | **-83.4%** | `tiktoken.encode(AGENTS.md)` |
| Tokens fijos tools/list (6 tools) | 1,352 | 943 | **-30.3%** | `tiktoken.encode(JSON result)` |
| Coste fijo combinado por turno | 9,840 | 2,348 | **-76.1%** | AGENTS + tools/list |
| `memory_search` tokens de salida | 515 | 255 | **-50.5%** | `tiktoken.encode(text)`, 5 runs |
| `memory_save` tokens de salida | 105 | 66 | **-37.1%** | `tiktoken.encode(text)`, 4 runs |
| `tools/list` latencia cold | 29.043 ms | 13.307 ms | **-54.2%** | JSON-RPC perf_counter, 1 run |
| `doctor_syntax` latencia p50 | 13.825 ms | 8.947 ms | **-35.3%** | JSON-RPC perf_counter, 5 runs |
| `memory_search` latencia p50 | 10.189 ms | 8.754 ms | **-14.1%** | JSON-RPC perf_counter, 5 runs |
| `memory_save` latencia p50 | 15.862 ms | 9.724 ms | **-38.7%** | JSON-RPC perf_counter, 4 runs |
| `plan_simple` latencia p50 | 509.868 ms | 479.700 ms | **-5.9%** | JSON-RPC perf_counter, 2 runs |
| `explore_contracts` latencia p50 | 51.499 ms | 56.479 ms | **+9.7% (noise)** | JSON-RPC perf_counter, 5 runs |

Honest notes:
- Small sample counts (2-5 runs per operation) in a debug build on Windows; p95 values are noisy and in the final fixture run some operations regressed (`explore_contracts` p95 +31.2%, `explore_search` p95 +56.6%, `explore_view_large` p95 +40.2%), while fixed-context tokens and output tokens improved deterministically. The full per-operation deltas are persisted in `scripts/evidence_comparison.md`; per-call CPU and I/O deltas are stored in the JSON reports for inspection and were not used as acceptance gates due to OS counter granularity.
- Consecutive `after` runs produced different micro-latencies (e.g. `doctor_syntax` p50 5.6 ms vs 8.9 ms, `plan_simple` p50 268 ms vs 480 ms), confirming that micro-latency deltas should be interpreted as directional evidence on this fixture, not as guarantees for production repos.
- End-to-end agent task success/reformulation rates are still pending live measurement; the committed `bench/agent_e2e` run is a `dry_run` pipeline check with `claims_eligible=false`.

### Memory retrieval quality (synthetic fixture with ground truth)

Source: `scripts/evidence_memory_quality.json` (15 memory nodes, 5 typed edges, 5 queries, binary relevance, k=5). Baseline = full-query LIKE match sorted by id DESC (legacy linear behavior); hybrid = FTS5 BM25 + 2-hop graph + confidence/recency + supersession penalty.

| Metrica | Lineal (legado) | Hibrida asociativa | Delta |
| :--- | ---: | ---: | ---: |
| Recall@5 | 0.600 | **1.000** | +66.7% |
| MRR | 1.000 | 1.000 | 0.0% |
| NDCG@5 | 0.691 | **1.000** | +44.8% |

Scope note: this is a deterministic regression fixture, not a production benchmark; it verifies that graph-coupled relevant memories are surfaced and superseded memories are demoted.

### Additional pending points implemented (2026-12-14)

#### Punto 3: `contradicts` edge + schema v6
- Added `MemoryEdgeType::Contradicts` (`display`/`from_str`/serde) and ranking penalty `0.75` with `contradicted=true` and `sources += "contradicts"`; `ozy_memory search` shows `[ALERT: CONTRADICTED_MEMORY]`.
- Versioned migration v5 -> v6 in `schema.rs`: creates `.ozymem/memory.db.bak` before altering an existing DB, rebuilds `memory_edges` CHECK constraint inside a transaction, creates `memory_meta`, `memory_sync_state`, and embedding-version triggers, and bumps `user_version` to 6. Fresh DBs create v6 directly.
- Tests: `migrates_v5_db_to_v6_with_contradicts_and_backup`, `contradiction_penalizes_both_ranked_memories`.

#### Punto 1: canonical sync and outbox bridge
- New `crates/ozymem-core/src/graph_backend/memory_sync.rs`: `sync_all_memory(adapters)` with `SyncAdapterReport`/`MemorySyncReport`.
- Markdown adapter: bidirectional sync keyed by canonical lesson id (`mem_<id>`) + content hash in `memory_sync_state`, conflict detection (keeps canonical, records status `conflict`), atomic Markdown export, and tombstone deletion before inbound scan to prevent resurrection.
- ChromaDB/Postgres adapters: durable append-only JSONL bridge (`CanonicalMemoryEventV1`) at `.ozymem/sync/{chroma,postgres,git_notes}_outbox.jsonl`, idempotent by per-adapter state hash, offline-safe; `sync_all` MCP action reports processed/created/updated/deleted/skipped/conflicts/failed.
- Python consumer `python/ozy-brain/ozy_brain/memory_sync_bridge.py` validates schema v1 and replays events through idempotent callbacks (`read_bridge_events`, `consume_bridge`, `bridge_metadata`).
- Tests: `sync_all_reconciles_markdown_outbox_and_tombstones`, `python/ozy-brain/tests/test_memory_sync_bridge.py`.

#### Punto 2: quantized vector cache
- New `crates/ozymem-core/src/graph_backend/vector_cache.rs`: `LessonVectorCache` with int8 symmetric quantization and per-vector scale; `similar_lessons` delegates to `search_lessons_by_vector`, which builds/caches the index in memory, invalidates via trigger-backed `memory_meta.embeddings_version`, takes top candidates and re-scores exact f32 cosine before existing MMR/reranker.
- Benchmark source: `scripts/evidence_vector_cache.json` from `crates/ozymem-core/examples/vector_cache_bench.rs` (10,000 synthetic 384d vectors, debug build, one fixture process):

| Metrica (10,000 x 384d, debug) | Valor medido |
| :--- | ---: |
| Legacy SQLite fetch + full Rust scan | 958.224 ms |
| Cache build (one-time) | 366.203 ms |
| Backend cached search warm median | 252.944 ms |
| Backend cached search warm p95 | 267.359 ms |
| Recall@10 vs exact scan | **1.000** |

Scope note: debug build synthetic vectors; this validates correctness/invalidation and approximate speedup (~3.8x warm median); ANN HNSW/`sqlite-vec` remains a benchmark-gated next step for larger N. No semantic fallback is faked when the embedder is unavailable.

#### Punto 4: E2E agent benchmark harness
- Added `bench/agent_e2e/run_bench.py`: 4 frozen tasks (`bugfix_tax_rounding`, `refactor_rename_callers`, `add_email_validation`, `memory_guard_cache`), `native` vs `ozygram` arms, hidden pytest checks, transcript token counting via `tiktoken`, dry-run and live command adapter modes (`OZY_E2E_AGENT_CMD`), per-run JSON + Markdown report.
- Committed dry-run: `bench/results/dryrun_20261214/summary.json` and `report.md` (`evidence_tier=dry_run`, `claims_eligible=false`, all hidden tests passed in both arms). This validates the harness end-to-end only; it is not LLM evidence.
- Added `scripts/verify_evidence_claims.py`: fails if required evidence artifacts are missing, if curated docs (`README.md`, `docs/INDEX.md`, `docs/AUDIT_AND_EVIDENCE.md`) contain banned unverified claims (`>85%`, standalone `0 tokens`, `23 minutes`, `4 minutes`, etc.), if dry-run is marked claims-eligible, or if vector recall@10 < 0.95.
- Live run remains pending provider credentials/agent command; README claims remain explicitly marked pending.

## 5. Validation executed

- `cargo build -p ozymem-server --bin ozymem-server`: OK (compiled all workspace crates during test build as well).
- `cargo test -p ozymem-core --test memory_hybrid_tests`: 3 passed, 0 failed.
- `cargo test -p ozymem-core --test schema_v6_sync_vector_tests` + `--lib` + graph/memory/outbox targets: new 4 tests passed (migration v6, contradiction penalty, vector cache invalidation, sync/tombstones); core lib 53, graph_backend 61, memory_graph 7, topology 4, hybrid 3, outbox 4 passed.
- `cargo test -p ozymem-server --lib --test telemetry_e2e --test tool_count_test`: 26 passed, 0 failed (includes new telemetry recent-cache test, schema budget test, and tool catalog count test).
- `cargo test -p ozymem-server --test mcp_server_tests test_ozy_plan_dynamic_subagent_partition -- --exact`: passed after updating the stale test to pass `multi_agent: true` (the current handler only emits the heavy domain partition when explicitly requested, matching the schema boolean).
- Partial workspace run (`cargo test --workspace --no-fail-fast` with slow/hanging test filters): `ozymem-cli` 20 passed; `ozymem-core` 175 passed including the 3 new hybrid tests; `ozymem-parser` 50 passed. Four `e2e_real_project` tests that rescan the whole workspace timed out (>60 s each) in this environment and were filtered out; `test_git_notes_export_and_import_roundtrip` also hung >60 s and was excluded from the final run. Neither touches the modified retrieval/telemetry/schema paths.
- `python scripts/test_token_budget.py`: 2 passed, 0 failed.
- `python -m pytest python/ozy-brain/tests/test_memory_sync_bridge.py -q`: 1 passed. Previous run of `test_brain.py` + `test_cognitive_architecture.py`: 24 passed in 67.6 s.
- `python scripts/bench_evidence.py` baseline and after runs completed with all fixture operations `is_error=false`; duplicate-call alert verified (`second_flagged=true` in `scripts/evidence_after.json`).
- `cargo run -p ozymem-core --example memory_quality_bench`: wrote `scripts/evidence_memory_quality.json`.
- `cargo run -p ozymem-core --example vector_cache_bench`: wrote `scripts/evidence_vector_cache.json`.
- `python bench/agent_e2e/run_bench.py --mode dry-run --run-id dryrun_20261214`: wrote `bench/results/dryrun_20261214/summary.json` and `report.md` (dry-run only, `claims_eligible=false`).
- `python scripts/verify_evidence_claims.py`: `[STATUS: EVIDENCE_GATE_OK] artifacts present, no banned unverified claims in curated docs`.

## 6. Pending risks / next steps

- Live LLM agent trajectory run for `bench/agent_e2e` requires provider credentials or `OZY_E2E_AGENT_CMD`; dry-run is pipeline-only.
- ANN backend (HNSW/`sqlite-vec`) for very large vector counts; current int8 flat cache is exact-rescored and benchmark-gated.
- Direct Python schedulers consuming `.ozymem/sync/*_outbox.jsonl` (bridge consumer module exists; automatic daemon/trigger integration pending).
- Git notes canonical adapter currently uses existing explicit export/import wrapper plus JSONL bridge, not automatic background git-notes merge.
- Replace runtime `chars/4` compaction budget with a shared tokenizer or documented provider-specific estimator; current runtime stays dependency-light while evidence uses `tiktoken`.
- Background/batched telemetry writer with explicit flush-on-shutdown could reduce WAL write latency further; current change keeps synchronous writes for crash/kill durability.
- Run larger multi-repo and release-build benchmarks before publishing percentage claims on README.
