# MCP Tools and Client Setup

Ozygram exposes an MCP stdio server. The default schema contains six canonical workflow tools; the server works without any optional external services.

## Client configuration

Automatic setup:

```bash
ozymem init --auto
```

`ozymem init` detects supported MCP client locations, writes a `mcpServers` entry, and creates `.ozybak` backup files before modifying existing configurations. Useful options: `--dry-run` (preview only), `--rollback` (restore backups), `--path <path>`, `--client <name>`.

Print a manual configuration snippet:

```bash
ozymem mcp config
```

Minimal manual configuration:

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

`ozymem serve`, `ozygram serve`, and `ozymem mcp` all start the stdio MCP server. Clients that use `ozymem-server` directly can point to that binary without arguments.

Every MCP session starts with `initialize` (workspace folder or root URI) followed by `tools/list` / `tools/call`. If the server reports `Server not initialized`, send `initialize` with the workspace first.

## Canonical tools

### `ozy_explore`

Inspect the code graph and AST contracts.

- Actions: `contracts` (default), `view`, `impact`, `symbol`, `tree`, `summary`, `search`, `route`, `capability_map`, `spec`
- Parameters: `file_path`, `project_path`, `symbol_name`, `query`, `initiative`, `module`, `objective`, `start_line`, `end_line`, `max_matches` (default 30), `depth` (default 2)
- Examples:
  - `{"action":"contracts","file_path":"src/app.py"}`
  - `{"action":"symbol","file_path":"src/app.py","symbol_name":"handler"}`
  - `{"action":"impact","file_path":"src/app.py","depth":2}`
  - `{"action":"search","query":"payment retry"}`

### `ozy_refactor`

Simulate an AST patch in RAM (default) or apply a verified patch.

- Actions: `simulate` (default), `apply`
- Parameters: `file_path` (required), `target_code`, `replacement`, `target_symbol`, `candidate_code`, `max_hops` (default 2)
- Recommended flow:
  1. Call with `action="simulate"` and inspect syntax/contract/blast-radius output.
  2. Re-run the same change with `action="apply"` only when satisfied.
- Example: `{"file_path":"src/app.py","target_code":"return 1","replacement":"return 2","action":"simulate"}`

### `ozy_plan`

Produce a topological plan with contracts and blast radius for multi-module work.

- Parameters: `goal` (required), `file_path`, `project`, `max_tokens` (default 4000), `multi_agent` (default false), `critique_role` (`architect`, `security_critic`, `code_reviewer`, `test_engineer`)
- `multi_agent=true` adds a domain partition JSON block for orchestration.
- Example: `{"goal":"refactor payment retry policy"}`

### `ozy_memory`

Search, save, synchronize, and export persistent project memory.

- Actions: `search` (default), `save`, `file`, `symbol`, `recent`, `similar`, `get`, `timeline`, `sync_markdown`, `sync_all`, `export_git_notes`, `import_git_notes`
- Common parameters: `query`, `action`, `kind` (`lesson`, `decision`, `convention`, `gotcha`, `module_rule`, `architecture`, `bugfix`, `pattern`, `config`, `discovery`, `learning`, `session_summary`), `file_path`, `symbol_name`, `context`, `content`, `title`, `topic_key`, `scope` (`project` default, `personal`), `limit` (default 10), `max_tokens` (default 1200), `min_score` (default 0.5), `adapters`
- Memory kinds and storage details are described in [Architecture](ARCHITECTURE.md).
- Examples:
  - `{"action":"search","query":"payment retry timeout","limit":8}`
  - `{"action":"save","kind":"gotcha","title":"Retry timeout","content":"Retry uses exponential backoff.","topic_key":"billing/retry"}`
  - `{"action":"sync_all","adapters":["markdown","chroma","postgres"]}`
  - `{"action":"export_git_notes","commit_ref":"HEAD"}`

### `ozy_doctor`

Run diagnostics and repository checks.

- Actions: `status` (default), `syntax`, `code`, `audit_migrations`, `templates`, `excel_data`, `scaffold_lab`
- Parameters: `format` (`text` default, `json`), `path`/`file_path`, `scope`, `migrations_path`, `dry_run`, `force`, `auto_fix`, `min_duplicate_lines`, `max_findings`, `max_rows`, `max_text_len`, and scaffold fields `source_module`, `target_module`, `module_code`, `module_title`
- Examples:
  - `{"action":"syntax","file_path":"src/app.py"}`
  - `{"action":"code","scope":"src/","format":"json"}`
  - `{"action":"templates","path":"templates/","auto_fix":true}`
  - `{"action":"excel_data","file_path":"report.xlsx"}`

### `ozy_read_blob`

Read paginated slices from compacted tool outputs saved under `.ozymem/blobs/`.

- Parameters: `blob_id` (required), `offset` (default 0), `limit` (default 200)
- Example: `{"blob_id":"ozymem://blob/abc123def456","offset":0,"limit":200}`

## Schema modes and legacy tools

- Default mode exposes only the six canonical tools.
- `tools/list` with `{"all": true}` exposes the remaining `ozy_*` tools.
- Environment flags affecting schema/visibility include `OZY_MINIMAL_MCP=1`/`OZYMEM_MINIMAL_TOOLS=1`, `OZYMEM_SHOW_LEGACY_TOOLS=1`, and `OZYMEM_EXPOSE_ALL_TOOLS=1`.
- Legacy aliases remain callable for compatibility; prefer the canonical six for new integrations.

## Troubleshooting

- **Server not initialized**: send `initialize` with workspace folder/root URI.
- **Large output compacted**: retrieve the full text with `ozy_read_blob`; tune the character threshold with `OZYMEM_COMPACT_THRESHOLD_CHARS`.
- **No semantic memory results**: embeddings are optional and require the local embedding model; lexical FTS/graph results still work. `OZYMEM_DISABLE_AUTO_DOWNLOAD=1` prevents automatic model download.
- **Client configuration rollback**: `ozymem init --rollback` restores modified client configs from `.ozybak` backups.
- **Telemetry or watcher control**: `OZYMEM_DISABLE_TELEMETRY=1`, `OZYMEM_DISABLE_WATCHER=1`; tool timeout via `OZYMEM_TOOL_TIMEOUT_SECS` (default 15 seconds).
- **Sync adapters**: see `.ozymem/sync/*.jsonl` and `docs/OPERATIONS.md`; external adapters must be provided by the user's environment.

See [Operations](OPERATIONS.md) for CLI, configuration, and recovery details.
