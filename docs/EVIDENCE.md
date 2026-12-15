# Evidence and Verification

This document records only measurements that are reproducible from committed scripts and scope limits. It is not a marketing or benchmark report; do not use these numbers outside the stated fixture/scope.

## Method

- Token measurements use the real `tiktoken` BPE tokenizer (`cl100k_base`/`o200k_base`), not `chars/4` estimates.
- Fixed-context and tool-call measurements use `scripts/bench_evidence.py` against a deterministic temporary fixture project and a locally built `ozymem-server` binary.
- Memory retrieval and vector-cache measurements use deterministic synthetic fixtures with known ground truth.
- Environment: local debug build on Windows; sample sizes are small (typically 2-5 runs per operation), so micro-latency values are noisy. No live external LLM agent trajectory benchmark is committed in this repository.

## Reproduce

```powershell
cargo build -p ozymem-server --bin ozymem-server
python scripts/bench_evidence.py --label baseline --out scripts/evidence_baseline.json
python scripts/bench_evidence.py --label after --out scripts/evidence_after.json
python scripts/bench_evidence.py --compare scripts/evidence_baseline.json scripts/evidence_after.json

python scripts/test_token_budget.py
cargo run -p ozymem-core --example memory_quality_bench -- --out scripts/evidence_memory_quality.json
cargo run -p ozymem-core --example vector_cache_bench -- --out scripts/evidence_vector_cache.json
python scripts/verify_evidence_claims.py
```

Artifacts referenced by the evidence gate:

- `scripts/evidence_baseline.json`
- `scripts/evidence_after.json`
- `scripts/evidence_memory_quality.json`
- `scripts/evidence_vector_cache.json`

`bench/agent_e2e/run_bench.py` is an optional live-run harness for external agent commands (`OZY_E2E_AGENT_CMD`); synthetic dry-run result files are not committed as evidence.

## Fixed context cost

Measured by `scripts/bench_evidence.py` (`cl100k_base`):

| Metric | Baseline | After cleanup | Delta | Method |
| :--- | ---: | ---: | ---: | :--- |
| `AGENTS.md` tokens | 8,488 | 855 | -89.9% | `tiktoken.encode(AGENTS.md)` |
| Canonical `tools/list` tokens (6 tools) | 1,352 | 943 | -30.3% | `tiktoken.encode(JSON result)` |
| Combined fixed cost per turn | 9,840 | 1,798 | -81.7% | AGENTS + tools/list |

`scripts/test_token_budget.py` enforces upper bounds for `AGENTS.md` and the canonical six-tool schema in CI.

## Memory retrieval quality

Source: `scripts/evidence_memory_quality.json` (15 memory nodes, 5 typed edges, 5 queries, binary relevance, k=5). Baseline is full-query LIKE match sorted by id descending; hybrid retrieval uses FTS5 BM25 + 2-hop graph activation + confidence/recency + supersession penalty.

| Metric | Linear baseline | Hybrid associative | Delta |
| :--- | ---: | ---: | ---: |
| Recall@5 | 0.600 | 1.000 | +66.7% |
| MRR | 1.000 | 1.000 | 0.0% |
| NDCG@5 | 0.691 | 1.000 | +44.8% |

This is a deterministic regression fixture, not a production benchmark.

## Vector cache

Source: `scripts/evidence_vector_cache.json` from `crates/ozymem-core/examples/vector_cache_bench.rs` (10,000 synthetic 384-dimensional vectors, debug build, one fixture process):

| Metric | Measured value |
| :--- | ---: |
| Legacy SQLite fetch + full Rust scan | 958.224 ms |
| Quantized cache build (one-time) | 366.203 ms |
| Cached search warm median | 252.944 ms |
| Cached search warm p95 | 267.359 ms |
| Recall@10 vs exact scan | 1.000 |

The cache uses int8 symmetric quantization for candidate generation and exact f32 rescoring of top candidates. It is a flat cache, not an ANN index; larger corpora would require a dedicated ANN backend.

## Tool-call output and latency

`scripts/evidence_comparison.md` contains the generated comparison of token output and latency for the fixture operations. Token output reductions are stable; micro-latency results vary between runs and include both improvements and regressions. Treat them as directional fixture observations only.

## Evidence gate

`scripts/verify_evidence_claims.py` verifies that required evidence artifacts exist, scans canonical documentation for banned unverified claim patterns, checks that `docs/EVIDENCE.md` references the committed artifacts, and validates the vector-cache recall gate. It is run in CI.
