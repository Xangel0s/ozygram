# Changelog

All notable changes to Ozygram are documented in this file. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/); versions use semantic versioning.

## [0.3.3] - 2026-12-14

### Fixed
- Release workflow now builds the standalone `ozy-brain` binary with `pip install --no-deps -e python/ozy-brain` plus explicit `pyinstaller`/`hatchling`, fails if the binary is missing, and publishes `ozy-brain` assets for every platform.
- Updated GitHub Actions runtimes (`checkout@v5`, `setup-python@v6`, `upload-artifact@v7`, `download-artifact@v8`, `action-gh-release@v3`) to avoid deprecated Node.js 20 runtimes.

### Changed
- Workspace version `0.3.3` supersedes initial `v0.3.2` (which lacked `ozy-brain` release assets).

## [0.3.2] - 2026-12-14

### Added
- Evidence scripts and regression gates under `scripts/` (`bench_evidence.py`, `test_token_budget.py`, `verify_evidence_claims.py`) plus `bench/agent_e2e/run_bench.py` live-run harness.
- Hybrid associative retrieval: FTS5 BM25 for observations/lessons, safe FTS query construction, 2-hop graph activation, confidence/recency/usage scoring, supersession and contradiction penalties, provenance tags, and adaptive `max_tokens` output budget.
- Schema v6 migration with `.bak` snapshot, bidirectional Markdown sync by canonical id and content hash, conflict detection, delete tombstones, JSONL outbox bridge for optional adapters, Python bridge consumer, and `ozy_memory(action="sync_all")`.
- Typed `contradicts` edge with ranking penalty and alert tag.
- Quantized in-memory lesson-vector cache with exact f32 rescoring and trigger-backed invalidation.
- CI hardening: timeouts, concurrency cancellation, watcher-disabled test runs, evidence gate, and full workspace test execution.

### Fixed
- `full_scan` mutex deadlock before the 100-file batch checkpoint.
- Stale SDD/plan tests and environment-sensitive formatter test race.

### Changed
- Compact canonical six-tool schema fast path and cached telemetry duplicate detection/schema setup (see `docs/EVIDENCE.md`).
- Python brain package version `0.2.6`.

## [0.3.1] - 2026-11-21

### Added
- Antigravity 2.0 multi-agent workflow support, RAM petgraph synchronization, TOCTOU prevention, and lossless filesystem watcher updates.

### Fixed
- Concurrency and graph synchronization issues in the code graph backend.

## [0.3.0] - 2026-11-19

### Added
- Native spec-driven development integration: capability maps, living specs, and in-RAM boundary auditing.

## Earlier releases

Older release notes are available in Git history and the GitHub releases page: https://github.com/Xangel0s/ozygram/releases
