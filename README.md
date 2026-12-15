# Ozygram

Local-first persistent memory, AST code graph, and MCP toolbox for AI coding agents.

[![Version](https://img.shields.io/badge/Version-0.3.3-blueviolet?style=flat-square)](https://github.com/Xangel0s/ozygram/releases)
[![Rust](https://img.shields.io/badge/Engine-Rust-orange?style=flat-square&logo=rust)](crates/ozymem-core)
[![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey?style=flat-square)]()
[![License](https://img.shields.io/badge/License-MIT-green?style=flat-square)](LICENSE)

Ozygram runs as a stdio MCP server and stores project memory and code-graph state locally. It exposes a small canonical toolset so coding agents can inspect contracts, plan changes, simulate patches in RAM, search persistent memory, and run diagnostics without dumping whole files into context.

## What it provides

- **Canonical MCP workflow**: 6 fundamental canonical tools by default: `ozy_explore`, `ozy_refactor`, `ozy_plan`, `ozy_memory`, `ozy_doctor`, `ozy_read_blob`.
- **AST code exploration**: Tree-Sitter parsing, syntax validation, symbol extraction, dependency paths, reverse impact analysis, and graph indexing across supported languages (Rust, Python, JavaScript/TypeScript/TSX, Go, SQL and related frontend/backend files).
- **Safe refactoring**: `ozy_refactor` simulates patches in copy-on-write RAM by default and applies only when explicitly requested with `action="apply"`.
- **Persistent memory**: SQLite WAL storage with FTS5 + optional embeddings + typed graph edges (`supersedes`, `contradicts`, `applies_to`, ...), bidirectional Markdown sync under `.ozy/memories`, and an offline JSONL outbox bridge for optional ChromaDB/Postgres/Git-notes integrations.
- **Diagnostics and operations**: syntax checks, SQL migration linting, OpenXML template repair, Excel inspection, duplicate scanning, lab scaffolds, telemetry, and blob pagination for large tool outputs.
- **Local-first design**: core state and telemetry stay in `.ozymem/` and `.ozy/`; optional integrations and LLM-backed Python features are configured by the user.

## Requirements

- Prebuilt binaries: use the installers for Windows, Linux, or macOS.
- From source: Rust stable toolchain. Python 3.10+ is optional and only needed for `python/ozy-brain` features.

## Install

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

Linux and macOS:

```bash
chmod +x ./install.sh && ./install.sh
```

Both installers download the latest release assets by default and fall back to `cargo build --release`. To force a local source build, pass `-FromSource` (PowerShell) or `--from-source` (Bash).

After installation, initialize the current workspace and configure supported MCP clients:

```bash
ozymem init --auto
```

Useful variants:

```bash
ozymem init --dry-run     # preview client configuration changes
ozymem init --rollback    # restore .ozybak backups
ozymem mcp config         # print the JSON snippet for manual client setup
```

## Quickstart

```bash
ozymem init --auto
ozymem doctor
ozymem serve
```

`ozymem serve` (or `ozygram serve`) runs the MCP stdio server. Most clients only need the generated configuration from `ozymem init --auto` or `ozymem mcp config`.

Minimal manual MCP configuration:

```json
{
  "mcpServers": {
    "ozygram": {
      "command": "ozygram",
      "args": ["serve"]
    }
  }
}
```

## Canonical 6 Tools

| Tool | Purpose | Main actions |
| :--- | :--- | :--- |
| `ozy_explore` | AST contracts, symbols, search, tree, and impact analysis | `contracts`, `view`, `impact`, `symbol`, `tree`, `summary`, `search`, `route`, `capability_map`, `spec` |
| `ozy_refactor` | Simulate or apply an AST patch with contract/blast-radius checks | `simulate` (default), `apply` |
| `ozy_plan` | Topological plan, key contracts, and blast radius for a goal | goal planning; optional `multi_agent`, `critique_role` |
| `ozy_memory` | Persistent project/team memory and synchronization | `search`, `save`, `file`, `symbol`, `recent`, `similar`, `get`, `timeline`, `sync_markdown`, `sync_all`, `export_git_notes`, `import_git_notes` |
| `ozy_doctor` | Syntax, migration, OpenXML/Excel, duplicate, and environment diagnostics | `status`, `syntax`, `code`, `audit_migrations`, `templates`, `excel_data`, `scaffold_lab` |
| `ozy_read_blob` | Paginated reading of compacted large tool outputs | `blob_id`, `offset`, `limit` |

Legacy tool names remain dispatchable for compatibility but are hidden from the default schema. They can be exposed with `tools/list` `all: true` or the legacy-tool flags documented in [Operations](docs/OPERATIONS.md).

## Local data

Inside a workspace Ozygram uses:

- `.ozymem/memory.db` - index, lessons, observations, memory graph, sync state (SQLite WAL)
- `.ozymem/telemetry.db` - local per-call telemetry
- `.ozymem/blobs/` - compacted large outputs
- `.ozymem/sync/` - JSONL outbox bridge files for optional adapters
- `.ozy/memories/` - Git-friendly Markdown memories and gotchas

No repository contents are uploaded by the Rust core. Do not commit `.ozymem/`; `.ozy/memories/` is intended for versioned team knowledge.

## Documentation

- [Architecture](docs/ARCHITECTURE.md) - crates, storage, memory model, and limits
- [MCP Tools](docs/MCP_TOOLS.md) - client setup, canonical tool reference, and troubleshooting
- [Operations](docs/OPERATIONS.md) - CLI, configuration, data paths, builds, CI, and recovery
- [Evidence](docs/EVIDENCE.md) - reproducible measurement artifacts and scope notes
- [Agent Guide](AGENTS.md) - concise repository workflow rules for coding agents
- [Changelog](CHANGELOG.md) - recent releases

## License

MIT. See [LICENSE](LICENSE).
