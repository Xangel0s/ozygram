# Architecture

Ozygram is a local-first Rust workspace with an optional Python worker. The Rust core owns indexing, persistence, patch simulation, and the default MCP server; Python extends it with optional reasoning, scanners, and external-store adapters.

## Crates and components

| Component | Responsibility |
| :--- | :--- |
| `crates/ozymem-parser` | Tree-Sitter parsing, language detection, AST symbols/contracts, dependency hints, SQL DDL/model extraction, frontend endpoint extraction, fuzzy/AST patch helpers. |
| `crates/ozymem-core` | SQLite WAL backend, file/function graph indexing, lessons/observations/memory graph, hybrid retrieval, sync/outbox bridge, Markdown memories, embeddings cache, Git/worktree helpers, Engram store, MCTS/replay utilities. |
| `crates/ozymem-server` | MCP stdio protocol, canonical tool schemas/dispatch, formatting and output compaction, local telemetry, diagnostics, resources/prompts. |
| `crates/ozymem-cli` | `ozymem` and `ozygram` binaries: init/setup, doctor, stats, scan/query, config, hooks, vector/dream commands, dashboard, MCP client config printing. |
| `ozymem-server` binary | Standalone MCP server entrypoint; `ozymem serve` / `ozygram serve` / `ozymem mcp` also start it. |
| `python/ozy-brain` | Optional Python worker for local reasoning/planning, project scanning, outbox consumers, and optional ChromaDB/Postgres integrations. |

The workspace version is defined in `Cargo.toml`; `python/ozy-brain/pyproject.toml` versions the Python package separately.

## Runtime flow

1. `ozymem init` resolves the workspace, optionally injects MCP client config, and records project state.
2. `initialize` opens or creates `.ozymem/memory.db` for the workspace and prepares the SQLite graph backend.
3. Indexing walks non-ignored source files, parses supported languages with Tree-Sitter (falling back to language-aware heuristics where needed), stores files/functions/dependencies/diagnostics, and builds an in-memory dependency graph.
4. MCP tools query the graph, AST parser, and memory stores; large outputs are compacted and can be paged from `.ozymem/blobs/`.
5. `ozy_refactor(action="simulate")` evaluates edits in memory; `action="apply"` writes only after applying the patch result and syntax checks.
6. Optional Git hooks or watcher flows ingest file changes incrementally.

## Code graph and refactoring

- The parser extracts symbols, contracts, imports, dependency hints, API routes, frontend endpoint consumers, SQL table references, and model/table mappings.
- `full_scan` uses `.ozymemignore`/`.gitignore` patterns, skips noise directories and binary files, commits in batches, and purges deleted-file records while preserving long-term memory.
- Impact/reverse-dependency queries traverse the indexed graph; AST contracts and skeleton views summarize files without dumping full bodies.
- Patch simulation uses Tree-Sitter syntax validation plus caller/contract checks. Apply mode performs the same validation path before writing to disk.
- The Engram store persists deterministic symbol-contract data in `.ozymem/engrams.rkyv` using `rkyv` + `memmap2`.

## Memory model

SQLite `.ozymem/memory.db` is the local source of truth. Schema migrations are versioned (current schema version: `6`); upgrading an older database creates a `.bak` snapshot before altering tables.

Key stores:

- `lessons` + `lessons_fts`: recorded errors/solutions/conventions with FTS5 indexing and optional embeddings.
- `observations` + `observations_fts`: session observations and learnings, including topic deduplication and soft delete.
- `memory_nodes` + `memory_nodes_fts`: canonical graph memory nodes with confidence, usage, timestamps, stale flags, optional embeddings.
- `memory_edges`: typed directed relationships between memories/files/symbols/endpoints/tables: `applies_to`, `coupled_with`, `causes_regression`, `supersedes`, `contradicts`, `reinforces`, `derived_from`, `consumes_endpoint`, `touches_table`.
- `memory_meta`: metadata such as the embedding-version counter used for cache invalidation.
- `memory_sync_state`: per-adapter hashes/status for idempotent Markdown and bridge synchronization.
- `sessions`, `user_prompts`, `prompts_fts`, `memory_outbox`: session/timeline data and outbox events.
- `mcp_telemetry_log`, `mcp_schema_snapshot`: local MCP telemetry in `.ozymem/telemetry.db`.

Retrieval combines multiple signals rather than a single linear scan:

- FTS5 BM25 for lessons and observations.
- Optional semantic candidates when a local FastEmbed embedding model is available; if no embedder is ready, semantic search is skipped rather than pretending to be semantic.
- Hybrid `memory_nodes` ranking: FTS5 seeds, 2-hop spreading activation over `memory_edges` with decay, confidence/recency/usage scoring, supersession penalty (`supersedes`), contradiction penalty (`contradicts`), provenance tags, and exact deduplication.
- Reciprocal Rank Fusion across observations, lessons, semantic candidates, and graph nodes when composing `ozy_memory(search)` results, with an adaptive `max_tokens` output budget.

### Vector cache

- Lesson embeddings are cached in a per-backend in-memory index: int8 symmetric quantization for candidate selection plus exact f32 rescoring of top candidates before MMR/reranking.
- Cache entries are invalidated through `memory_meta.embeddings_version`, bumped by database triggers on lesson insert/update/delete.
- The cache is a flat exact/quantized index, not an ANN tree; very large corpora would need an ANN backend behind the same abstraction.

### Canonical sync and projections

- Markdown `.ozy/memories/<kind>/*.md` uses YAML frontmatter (`id`, `kind`, `status`, `topic_key`, `title`, `author`, `date`, `severity`, `applies_to`, `tags`). `sync_all`/`sync_markdown` reconcile Markdown and SQLite lessons by canonical id and content hash, detect conflicts, write atomically, and apply delete tombstones before inbound scans.
- Optional ChromaDB, Postgres, and Git-notes adapters consume append-only JSONL envelope files under `.ozymem/sync/` (`CanonicalMemoryEventV1`, `schema_version: 1`). The Python bridge in `python/ozy-brain/ozy_brain/memory_sync_bridge.py` validates and replays these events through adapter callbacks.
- Git notes export/import remain explicit MCP actions over `refs/notes/ozymem`; the bridge file is available for adapters that consume outbox events asynchronously. There is no background daemon that automatically drains external stores.

## Security, privacy, and limits

- Core indexing and persistence are local; `.ozymem/` and `.ozy/` are workspace-local. Telemetry is stored in local SQLite, not transmitted by the Rust server.
- Optional Python/LLM provider usage depends on the user's environment/configuration; no provider credentials are bundled.
- Shell validation helpers restrict commands to an allowlist and scrub credential-like environment variables before running in an ephemeral Git worktree.
- Data is not encrypted at rest by Ozygram itself; protect workspace storage and Git history according to your environment.
- The Rust product is split across workspace crates and Python components; Python optional dependencies and external stores (ChromaDB/Postgres) are not required for the default Rust MCP workflow.
- Legacy MCP aliases remain callable for compatibility but are hidden from the default `tools/list`. Use canonical tools unless maintaining compatibility.

See [MCP Tools](MCP_TOOLS.md), [Operations](OPERATIONS.md), and [Evidence](EVIDENCE.md) for usage and validation details.
