# Operations

This guide covers installation, CLI usage, configuration, local data, builds, CI, and recovery.

## Install and update

Release installers place binaries under `~/.ozymem/bin` and attempt to download the latest GitHub release assets, falling back to `cargo build --release`:

- Windows: `powershell -ExecutionPolicy Bypass -File .\install.ps1` (force source build with `-FromSource`)
- Linux/macOS: `chmod +x ./install.sh && ./install.sh` (force source build with `--from-source`)

Installed binaries:

- `ozymem` - CLI for workspace setup, diagnostics, scan/query, hooks, and operations
- `ozygram` - unified CLI/MCP entrypoint (`ozygram serve` runs the MCP server)
- `ozymem-server` - standalone MCP server binary
- `ozy-brain` - optional standalone Python worker binary produced by the release workflow

From a source checkout:

```bash
cargo build --release
```

Binaries are written under `target/release/`. The release workflow publishes platform archives and standalone `ozy-brain` assets tagged from `v*` tags.

On Windows, a running MCP client or server can lock `ozymem-server.exe` while it is in use; stop the client/server (or use the installed copy under `~/.ozymem/bin`) before replacing the binary, then reload the client or start a new chat so cached tool schemas and instructions refresh. Remove hard-coded `OZYGRAM_PROJECT_ROOT` env values from global client configs when using multiple workspaces; `initialize` logs `[ALERT: WORKSPACE_ENV_CONFLICT]` and prefers the requested workspace folder.

## Initial workspace setup

```bash
ozymem init --auto          # configure MCP clients for the workspace
ozymem init --dry-run       # preview changes without writing
ozymem init --rollback      # restore client configs from .ozybak backups
ozymem mcp config          # print manual stdio MCP JSON snippet
ozymem serve                # run the stdio MCP server
```

`ozymem setup` and `ozymem init` also exist in the CLI; use `--help` on any command for the full option list.

## CLI quick reference

| Command | Purpose |
| :--- | :--- |
| `ozymem init` / `ozymem setup` | Initialize workspace/client configuration and deploy local entrypoints. |
| `ozymem doctor [--json] [--tri-hybrid]` | Check environment, database connectivity, and optional tri-hybrid status. |
| `ozymem status [--json]` | Show project/watcher status. |
| `ozymem scan <path> [--reset] [--force]` | Scan and index a directory into the code graph. |
| `ozymem query <input...> [--json] [--limit N] [--tokens N]` | Compact query translator (`grep`, `find`, `ctx`, `trace`, `tree`, `arch`, `doctor`, `code`, `skills`). |
| `ozymem tree <file> [--depth N]` / `ozymem trace <file> [--depth N]` | Inspect outgoing dependencies or reverse impact. |
| `ozymem symbol <file> <symbol>` | Extract a symbol definition and source by AST. |
| `ozymem lessons [--limit N] [--file PATH]` | Inspect recorded lessons. |
| `ozymem stats [--json]` | Read local MCP telemetry: calls, tokens, schema cost, repetition. |
| `ozymem config [list|get|set|init]` | Inspect/edit `.ozy/config.toml`; presets: `laptop`, `power`, `ci`, `default`. |
| `ozymem register/list/deregister/export/import/link` | Manage registered projects, portable `.ozymem` bundles, and cross-project links. |
| `ozymem hook install|uninstall|status|run` | Manage Git post-commit/pre-commit automation hooks. |
| `ozymem vector ...` / `ozymem dream ...` | Optional vector utilities and offline Dream-RSI trajectory/policy commands. |
| `ozymem update/watch/verify/clean/ignore` | Update indexing, watch for changes, verify graph integrity, clean files, or configure ignore patterns. |

Run `ozymem <command> --help` for exact arguments available in the installed version.

## Configuration and environment flags

Workspace settings can be inspected or set with `ozymem config` (stored in `.ozy/config.toml`). Resolution also honors environment variables.

Common flags used by the Rust server/core:

- `OZYGRAM_PROJECT_ROOT` - fallback workspace root only when `initialize` omits `workspaceFolders`/`rootUri`/`rootPath`; if it conflicts with a requested workspace the server logs `[ALERT: WORKSPACE_ENV_CONFLICT]` and uses the requested workspace.
- `OZY_MINIMAL_MCP=1` / `OZYMEM_MINIMAL_TOOLS=1` - reduced canonical tool subset.
- `OZYMEM_SHOW_LEGACY_TOOLS=1` / `OZYMEM_EXPOSE_ALL_TOOLS=1` - expose legacy or all `ozy_*` schemas.
- `OZYMEM_DISABLE_TELEMETRY=1` - disable local telemetry writes.
- `OZYGRAM_DISABLE_DUPLICATE_ALERTS=1` - disable automatic `DUPLICATE_QUERY_DETECTED` prefixes while keeping telemetry.
- `OZYMEM_COMPACT_THRESHOLD_CHARS` - output compaction threshold (default 4000 characters).
- `OZYMEM_TOOL_TIMEOUT_SECS` - tool timeout in seconds (default 15).
- `OZYMEM_DISABLE_WATCHER=1` - disable live filesystem watcher.
- `OZYMEM_DISABLE_AUTO_DOWNLOAD=1` - prevent background embedding model download.
- `OZYMEM_NEURAL_RERANKER` - control optional neural reranker behavior.
- `OZY_BRAIN_BIN` / `OZY_BRAIN_PYTHON` / `OZY_BRAIN_PORT` / `OZY_BRAIN_MODE` - optional Python brain locator/server settings.
- `OZY_PG_DSN` (or `DATABASE_URL` / `POSTGRES_URL` in optional Python/doctor flows) - Postgres connection for optional features.

## Local data and backups

Workspace data:

- `.ozymem/memory.db` (+ WAL/SHM files): graph, lessons, observations, memory nodes/edges, sync state, schema migrations.
- `.ozymem/telemetry.db`: local tool telemetry used by `ozymem stats`.
- `.ozymem/blobs/`: SHA-256-addressed text previews for compacted outputs.
- `.ozymem/sync/`: append-only JSONL outbox bridge files for optional adapters.
- `.ozymem/engrams.rkyv`, optional `analytics.duckdb` and model caches depending on features used.
- `.ozy/memories/`: version-friendly Markdown gotchas/conventions/decisions with YAML frontmatter.

Back up `.ozymem/` and `.ozy/memories/` before upgrades or schema changes. Schema upgrades create a local `.ozymem/memory.db.bak` snapshot before migrating older databases. `.ozymem/` should remain untracked; `.ozy/memories/` can be committed for team knowledge.

## Build, test, and CI

Local checks matching CI:

```bash
cargo check --workspace --all-targets
cargo test --workspace --tests

# Python tests (optional dependency setup required)
PYTHONPATH=python/ozy-brain python -m unittest discover -s python/ozy-brain/tests -v

python scripts/verify_docs.py
python scripts/test_token_budget.py
```

On Windows PowerShell set `$env:PYTHONPATH="python/ozy-brain"` before Python test commands. Python tests expect optional packages listed in `python/ozy-brain/pyproject.toml` as needed; the GitHub Python job installs `duckdb`, `polars`, `pydantic`, and `pytest`.

GitHub workflows:

- `.github/workflows/ci.yml` - Python tests/evaluation/evidence gate plus Rust check/test matrix on Ubuntu, Windows, and macOS.
- `.github/workflows/release.yml` - triggered by `v*` tags (or manual dispatch): builds Rust release binaries and standalone `ozy-brain`, packages platform archives, then publishes a GitHub release using notes extracted from `CHANGELOG.md` for the tag version.

## Recovery

- Run `ozymem doctor` (or MCP `ozy_doctor(action="status")`) to inspect environment/database health.
- If a client configuration is wrong, run `ozymem init --rollback` and re-run `ozymem init --auto --dry-run` before applying.
- For stale or corrupt local indexes, keep a backup of `.ozymem/` and rescan the workspace (`ozymem scan . --reset` or delete the project `.ozymem/` directory only after backup).
- For offline/air-gapped machines set `OZYMEM_DISABLE_AUTO_DOWNLOAD=1`; core lexical/graph features continue working.
- If background watcher or model work interferes with a test/integration environment, set `OZYMEM_DISABLE_WATCHER=1` and/or `OZYMEM_DISABLE_AUTO_DOWNLOAD=1`.
- If a tool output is compacted, use `ozy_read_blob` with the returned `ozymem://blob/<hash>` URI or inspect `.ozymem/blobs/`.
