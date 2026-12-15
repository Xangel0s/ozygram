# Ozygram Repository - Agent Guide

## Repository Map
- `crates/ozymem-parser/`: Tree-Sitter parsing, AST symbols, contracts, patching helpers.
- `crates/ozymem-core/`: SQLite WAL graph/memory backend, indexing, sync, embeddings cache, Git/worktree helpers.
- `crates/ozymem-server/`: MCP stdio server, canonical tools, formatting, telemetry, diagnostics.
- `crates/ozymem-cli/`: `ozymem` / `ozygram` CLI, installer/init flows, doctor, stats, query, hooks, release support.
- `python/ozy-brain/`: optional Python reasoning worker, scanner, and outbox/bridge utilities.
- `scripts/`: verification and utility scripts.

## Ozygram First Workflow
When Ozygram MCP tools are available, prefer them over blind file dumping:
1. Explore with `ozy_explore` (`contracts`, `view`, `symbol`, `search`, `tree`, `impact`).
2. Plan multi-module work with `ozy_plan(goal="...")`.
3. Simulate edits with `ozy_refactor(action="simulate", ...)` before `action="apply"`.
4. Search/save persistent knowledge with `ozy_memory`.
5. Validate with `ozy_doctor` (`syntax`, `status`, `code`, `audit_migrations`).

Canonical tools exposed by default: `ozy_explore`, `ozy_refactor`, `ozy_plan`, `ozy_doctor`, `ozy_memory`, `ozy_read_blob`. Legacy aliases remain dispatchable for compatibility but are hidden from the default schema.

## Working Rules
- Inspect before editing: `git status --short --branch`, `git log -5 --oneline --decorate`, then relevant source, docs, workflows, and tests.
- Do not chain partial reads of the same large file ("chunk sliding"); locate the symbol or block first and read the needed range.
- Prefer `rg -F` or literal search over fragile regexes. Do not run recursive PowerShell searches (`Get-ChildItem -Recurse`, `Select-String`, `findstr`, `dir /s`).
- Do not write ad-hoc Python scripts to bulk-rewrite source/docs or inspect Excel/XML. Use editing tools and native Ozygram diagnostics.
- Keep changes non-destructive. Never delete `.ozymem/`, `.ozy/`, or unrelated user files.
- Zero-Emoji standard: docs, logs, tags, commits, and MCP output use textual badges such as `[STATUS: OK]` and `[ALERT: ...]`.
- Conventional commits: `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `perf:`, `ci:`, `chore:`.
- Add tests for behavior changes and keep existing contracts/MCP compatibility intact.

## Documentation Rules
- Documentation must stay minimal and factual. Canonical docs are `README.md`, `AGENTS.md`, `CHANGELOG.md`, and `docs/{ARCHITECTURE,MCP_TOOLS,OPERATIONS}.md`.
- Do not add historical architecture dumps, roadmaps, marketing pages, duplicate changelogs, synthetic benchmark artifacts, or committed benchmark reports.
- Do not add performance or status claims without reproducible code/tests and an explicit scope; keep docs actionable rather than promotional.
- When code, CLI flags, tool schemas, or workflows change, update the matching canonical doc and any affected links in the same change.
- Keep `AGENTS.md` compact (the token-budget test enforces its size).

## Local Data and Validation
- Workspace state lives in `.ozymem/`: `memory.db`, `telemetry.db`, `blobs/`, `sync/`. Team Markdown memories live in `.ozy/memories/`.
- Python worker: `python/ozy-brain/` (optional; see `docs/OPERATIONS.md`).
- Run relevant tests and the repository validation commands from `docs/OPERATIONS.md` before finishing. Do not publish new benchmark numbers from local runs unless the measured artifact and scope are intentionally committed and documented.
