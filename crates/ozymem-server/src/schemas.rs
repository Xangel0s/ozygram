use ozymem_core::mcp_common;
use serde_json::{json, Value};
use crate::tools::mark_legacy_tools_deprecated;
use crate::state::ok_response;

/// Compact canonical workflow schema (6 meta-tools) served by default.
/// Kept as a dedicated fast path so legacy tool definitions are not constructed
/// or serialized on every `tools/list` request.
fn canonical_tool_definitions() -> Vec<mcp_common::ToolDefinition> {
    vec![
        mcp_common::ToolDefinition {
            name: "ozy_refactor".into(),
            description: "Simulate (RAM, default) or apply an AST patch with blast radius and contract checks.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file_path": { "type": "string" },
                    "target_code": { "type": "string" },
                    "replacement": { "type": "string" },
                    "target_symbol": { "type": "string" },
                    "candidate_code": { "type": "string" },
                    "action": { "type": "string", "enum": ["simulate", "apply"], "default": "simulate" },
                    "max_hops": { "type": "integer", "default": 2 }
                },
                "required": ["file_path"]
            }),
        },
        mcp_common::ToolDefinition {
            name: "ozy_explore".into(),
            description: "AST contracts, symbols, indexed literal search and dependency impact. Use route for fuzzy intent; file_path scopes search.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file_path": { "type": "string" },
                    "project_path": { "type": "string" },
                    "action": { "type": "string", "enum": ["contracts", "view", "impact", "symbol", "tree", "summary", "search", "route", "capability_map", "spec"], "default": "contracts" },
                    "symbol_name": { "type": "string" },
                    "query": { "type": "string" },
                    "initiative": { "type": "string" },
                    "module": { "type": "string" },
                    "objective": { "type": "string" },
                    "start_line": { "type": "integer" },
                    "end_line": { "type": "integer" },
                    "max_matches": { "type": "integer", "default": 30 },
                    "depth": { "type": "integer", "default": 2 }
                }
            }),
        },
        mcp_common::ToolDefinition {
            name: "ozy_plan".into(),
            description: "Topological plan, key contracts and blast radius for multi-module work. max_tokens is enforced on output.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "goal": { "type": "string" },
                    "file_path": { "type": "string" },
                    "project": { "type": "string" },
                    "max_tokens": { "type": "integer", "default": 4000 },
                    "multi_agent": { "type": "boolean", "default": false },
                    "critique_role": { "type": "string", "enum": ["architect", "security_critic", "code_reviewer", "test_engineer"] }
                },
                "required": ["goal"],
                "additionalProperties": false
            }),
        },
        mcp_common::ToolDefinition {
            name: "ozy_memory".into(),
            description: "Git-first memory: search (hybrid FTS/vector/graph), save, sync and export.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["search", "save", "file", "symbol", "recent", "similar", "get", "timeline", "sync_markdown", "sync_all", "export_git_notes", "import_git_notes"], "default": "search" },
                    "commit_ref": { "type": "string" },
                    "note_ref": { "type": "string" },
                    "kind": { "type": "string", "enum": ["lesson", "decision", "convention", "gotcha", "module_rule", "architecture", "bugfix", "pattern", "config", "discovery", "learning", "session_summary"] },
                    "session_id": { "type": "string" },
                    "project": { "type": "string" },
                    "directory": { "type": "string" },
                    "scope": { "type": "string", "enum": ["project", "personal"], "default": "project" },
                    "topic_key": { "type": "string" },
                    "title": { "type": "string" },
                    "id": { "type": "integer" },
                    "query": { "type": "string" },
                    "file_path": { "type": "string" },
                    "symbol_name": { "type": "string" },
                    "context": { "type": "string" },
                    "content": { "type": "string" },
                    "before": { "type": "integer", "default": 5 },
                    "after": { "type": "integer", "default": 5 },
                    "limit": { "type": "integer", "default": 10 },
                    "max_tokens": { "type": "integer", "default": 1200 },
                    "min_score": { "type": "number", "default": 0.5 },
                    "adapters": { "type": "array", "items": { "type": "string" } }
                },
                "additionalProperties": false
            }),
        },
        mcp_common::ToolDefinition {
            name: "ozy_doctor".into(),
            description: "Diagnostics: status, syntax, code, migrations, templates, excel_data, scaffold_lab.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["status", "audit_migrations", "code", "templates", "excel_data", "scaffold_lab", "syntax"], "default": "status" },
                    "format": { "type": "string", "enum": ["text", "json"], "default": "text" },
                    "path": { "type": "string" },
                    "file_path": { "type": "string" },
                    "migrations_path": { "type": "string" },
                    "scope": { "type": "string" },
                    "source_module": { "type": "string" },
                    "target_module": { "type": "string" },
                    "module_code": { "type": "string" },
                    "module_title": { "type": "string" },
                    "dry_run": { "type": "boolean", "default": false },
                    "force": { "type": "boolean", "default": false },
                    "auto_fix": { "type": "boolean", "default": false },
                    "min_duplicate_lines": { "type": "integer", "default": 6 },
                    "max_findings": { "type": "integer", "default": 20 },
                    "max_rows": { "type": "integer", "default": 10 },
                    "max_text_len": { "type": "integer", "default": 50 }
                },
                "additionalProperties": false
            }),
        },
        mcp_common::ToolDefinition {
            name: "ozy_read_blob".into(),
            description: "Read bounded paginated slices from compacted outputs in .ozymem/blobs/ (never re-compacted).".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "blob_id": { "type": "string", "description": "Blob hash or ozymem://blob/<hash>." },
                    "uri": { "type": "string", "description": "Alias for blob_id." },
                    "offset": { "type": "integer", "default": 0 },
                    "limit": { "type": "integer", "default": 200 },
                    "start_line": { "type": "integer", "description": "1-based start line alias for offset." },
                    "end_line": { "type": "integer", "description": "1-based inclusive end line." },
                    "max_chars": { "type": "integer", "default": 12000 }
                },
                "additionalProperties": false
            }),
        },
    ]
}

pub fn handle_tools_list(
    id: Value,
    request: &mcp_common::JsonRpcRequest,
) -> anyhow::Result<Option<mcp_common::JsonRpcResponse>> {
            // Fast path: default canonical mode must not build or serialize the legacy schema catalog.
            let env_flag = |name: &str| {
                std::env::var(name)
                    .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
                    .unwrap_or(false)
            };
            let show_legacy = env_flag("OZYMEM_SHOW_LEGACY_TOOLS");
            let expose_all = env_flag("OZYMEM_EXPOSE_ALL_TOOLS")
                || request
                    .params
                    .as_ref()
                    .and_then(|p| p.get("all"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            let minimal_mode = std::env::var("OZY_MINIMAL_MCP")
                .or_else(|_| std::env::var("OZYMEM_MINIMAL_TOOLS"))
                .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
                .unwrap_or(false);
            if !show_legacy && !expose_all && !minimal_mode {
                let visible = canonical_tool_definitions();
                let total = visible.len();
                let result_value = serde_json::to_value(mcp_common::ToolListResult {
                    tools: visible,
                    next_cursor: None,
                })?;
                let schema_chars = serde_json::to_string(&result_value)
                    .map(|s| s.len())
                    .unwrap_or(0);
                crate::telemetry::record_schema_snapshot(None, "canonical", total, schema_chars);
                return Ok(Some(ok_response(id, result_value)));
            }
            let tools = vec![
                mcp_common::ToolDefinition {
                    name: "ozy_refactor",
                    description: "[META-TOOL: ATOMIC REFACTOR] Single-turn refactor with blast radius + AST contracts + Copy-On-Write simulation. action='simulate' (default, RAM only) | action='apply' (writes verified patch). Replaces ozy_simulate, ozy_apply, ozy_patch and native edit_file for multi-file changes.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Target file path." },
                            "target_code": { "type": "string", "description": "Exact code block to replace." },
                            "replacement": { "type": "string", "description": "New code block." },
                            "target_symbol": { "type": "string", "description": "Symbol name to replace." },
                            "candidate_code": { "type": "string", "description": "Full replacement body for target_symbol." },
                            "action": { "type": "string", "enum": ["simulate", "apply"], "default": "simulate", "description": "simulate = RAM only; apply = write verified patch." },
                            "max_hops": { "type": "integer", "default": 2, "description": "Blast radius depth." }
                        },
                        "required": ["file_path"]
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_explore",
                    description: "[META-TOOL: EXPLORE] AST contracts, multi-hop impact & indexed search for large files or cross-module queries. Actions: 'impact', 'contracts', 'view', 'search', 'symbol', 'tree', 'summary'.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string" },
                            "project_path": { "type": "string" },
                            "action": { "type": "string", "enum": ["contracts", "view", "impact", "symbol", "tree", "summary", "search", "route", "capability_map", "spec"], "default": "contracts" },
                            "symbol_name": { "type": "string" },
                            "query": { "type": "string", "description": "Search text or goal." },
                            "initiative": { "type": "string" },
                            "module": { "type": "string" },
                            "objective": { "type": "string" },
                            "start_line": { "type": "integer" },
                            "end_line": { "type": "integer" },
                            "max_matches": { "type": "integer", "default": 30 },
                            "depth": { "type": "integer", "default": 2 }
                        }
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_simulate",
                    description: "[WORKFLOW STEP 2: RAM SIMULATION] 100% volatile RAM Copy-On-Write AST patch simulation. Checks syntax, arity, and caller invariants without touching disk.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Relative path to target file." },
                            "target_code": { "type": "string", "description": "Original code block to substitute." },
                            "replacement": { "type": "string", "description": "New code block." },
                            "target_symbol": { "type": "string", "description": "Optional symbol name." },
                            "candidate_code": { "type": "string", "description": "Optional candidate symbol body." }
                        },
                        "required": ["file_path"]
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_apply",
                    description: "[WORKFLOW STEP 3: APPLY VERIFIED PATCH] Writes verified AST patch to disk after passing in-RAM simulation.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Relative path to target file." },
                            "target_code": { "type": "string", "description": "Original code block to substitute." },
                            "replacement": { "type": "string", "description": "New code block to write to disk." }
                        },
                        "required": ["file_path", "target_code", "replacement"]
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_patch",
                    description: "[MANDATORY CODE MODIFICATION TOOL - ALWAYS SIMULATE BEFORE EDITING] Replaces edit_file and python update scripts. ALWAYS run action='simulate' BEFORE modifying any file on disk to verify caller signatures, arity parity, and prevent breaking changes via volatile RAM Copy-on-Write sandbox (< 400ms). Only after receiving APPROVED status, run action='apply' for fuzzy AST block patching with auto-indentation and Tree-Sitter syntax verification. Replaces ozy_ast_patch, ozy_simulate_patch, and ozy_replace_symbol.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["apply", "simulate", "replace_symbol"],
                                "default": "apply",
                                "description": "Acción a ejecutar:
- 'apply': aplica parche de bloque con tolerancia de espacios y auto-alineación Tree-Sitter (req: file_path, target_code, replacement)
- 'simulate': simula parche en RAM volátil verificando aridad e invariantes (req: file_path, patch)
- 'replace_symbol': reemplaza una función o clase por nombre (req: file_path, symbol_name, new_code)"
                            },
                            "file_path": { "type": "string", "description": "Ruta relativa del archivo a modificar" },
                            "target_code": { "type": "string", "description": "Bloque de código original a sustituir (soporta coincidencia exacta y fuzzy whitespace)" },
                            "replacement": { "type": "string", "description": "Nuevo bloque de código con auto-alineación sintáctica" },
                            "symbol_name": { "type": "string", "description": "Nombre del símbolo AST (para action='replace_symbol')" },
                            "new_code": { "type": "string", "description": "Alias de replacement para action='replace_symbol'" },
                            "patch": { "type": "string", "description": "Diff o parche unificado para action='simulate'" },
                            "dry_run": { "type": "boolean", "default": false, "description": "Si es true, genera diff sin modificar el archivo en disco" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_plan",
                    description: "[META-TOOL: PLAN] Use for multi-module plans, new modules, or unfamiliar repos. Skip for simple single-file fixes. Returns topological edit sequence, key contracts and blast radius.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "goal": { "type": "string", "description": "Engineering goal or refactor objective." },
                            "file_path": { "type": "string", "description": "Optional seed file." },
                            "project": { "type": "string", "description": "Active project." },
                            "max_tokens": { "type": "integer", "default": 4000 },
                            "multi_agent": { "type": "boolean", "default": false },
                            "critique_role": {
                                "type": "string",
                                "enum": ["architect", "security_critic", "code_reviewer", "test_engineer"],
                                "description": "Optional specialist critique role."
                            }
                        },
                        "required": ["goal"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_context",
                    description: "[MANDATORY STEP 2: AST CONTRACTS & SYMBOLS EXTRACTOR] [MANDATORY PRIMARY CODE EXPLORATION & SEARCH TOOL] REPLACES raw read_file, grep, and terminal findstr/Get-ChildItem. Retrieves AST contracts, function signatures, dependency cones, Gotcha prevention alerts, and Ozydream offline insights in < 1ms without token bloat. Actions: 'task' (intelligent multi-token search finding files and symbols in 1 step), 'file' (extracts AST skeleton with lod='contracts'), 'project' (architecture topology and offline dream insights). Replaces context_for_task, file_context, graph_summary, list_files, recent_lessons.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["task", "file", "project", "summary", "files", "recent"],
                                "default": "task",
                                "description": "Acción a ejecutar. Parámetros requeridos según acción:\n- 'task': query (req), [max_tokens, limit]\n- 'file': file_path (req), [lod='macro'|'contracts'|'full']\n- 'project': [project_name]\n- 'summary': visión general del grafo\n- 'files': [limit]\n- 'recent': [limit]"
                            },
                            "query": { "type": "string", "description": "Task/search query for action=task" },
                            "file_path": { "type": "string", "description": "File path for action=file" },
                            "project_name": { "type": "string", "description": "Registered project name for action=project" },
                            "max_tokens": { "type": "integer", "default": 4000 },
                            "verbose": { "type": "boolean", "default": false, "description": "Include engram cache, speculative prefetch, graph topology and cascade pipeline blocks." },
                            "lod": { "type": "string", "enum": ["macro", "contracts", "full"], "default": "contracts", "description": "Level of Detail: macro (LOD 0, high-level summary/neighbors), contracts (LOD 1, AST skeleton with types and signatures), full (LOD 2, complete source code)" },
                            "limit": { "type": "integer", "default": 20 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_memory",
                    description: "[META-TOOL: MEMORY] Git-first team memory: search, save and sync gotchas, decisions and conventions. Actions: 'search', 'save', 'file', 'symbol', 'recent', 'similar', 'sync_markdown', 'export_git_notes', 'import_git_notes'.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["search", "save", "file", "symbol", "recent", "similar", "get", "timeline", "sync_markdown", "sync_all", "export_git_notes", "import_git_notes"],
                                "default": "search",
                                "description": "Memory action."
                            },
                            "commit_ref": { "type": "string", "description": "Git ref (default HEAD)." },
                            "note_ref": { "type": "string", "description": "Git notes ref." },
                            "kind": { "type": "string", "enum": ["lesson", "decision", "convention", "gotcha", "module_rule", "architecture", "bugfix", "pattern", "config", "discovery", "learning", "session_summary"] },
                            "session_id": { "type": "string" },
                            "project": { "type": "string" },
                            "directory": { "type": "string" },
                            "scope": { "type": "string", "enum": ["project", "personal"], "default": "project" },
                            "topic_key": { "type": "string" },
                            "title": { "type": "string" },
                            "id": { "type": "integer" },
                            "query": { "type": "string" },
                            "file_path": { "type": "string" },
                            "symbol_name": { "type": "string" },
                            "context": { "type": "string" },
                            "content": { "type": "string" },
                            "before": { "type": "integer", "default": 5 },
                            "after": { "type": "integer", "default": 5 },
                            "limit": { "type": "integer", "default": 10 },
                            "min_score": { "type": "number", "default": 0.5 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_graph",
                    description: "[MANDATORY STEP 1: ARCHITECTURE DISCOVERY & BLAST RADIUS ENGINE] Unified architecture graph tool: summary, neighbors, incoming (reverse dependencies), impact, paths, impact_mermaid (dependency impact diagram in Mermaid), architecture report, endpoint_dependents (cross-language FastAPI to Next.js), and table_lineage (SQL DDL and ORM model lineage).",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["summary", "neighbors", "incoming", "impact", "path", "architecture_report", "memory_neighborhood", "render_mermaid", "mermaid", "impact_mermaid", "endpoint_dependents", "api_routes", "table_lineage"],
                                "default": "summary",
                                "description": "Acción a ejecutar. Parámetros requeridos según acción:\n- 'summary': resumen general de la arquitectura\n- 'incoming': file_path (req) -> dependencias inversas (quién importa este archivo)\n- 'impact' / 'impact_mermaid': file_path (req), [max_hops=1..2]\n- 'neighbors': file_path (req)\n- 'endpoint_dependents': endpoint (req, ej. '/api/sig/sctr')\n- 'table_lineage': table (req, ej. 'control_probetas')\n- 'path': from (req), to (req)"
                            },
                            "file_path": { "type": "string" },
                            "endpoint": { "type": "string", "description": "API route path (e.g. /api/sig/sctr) or backend file to query cross-language frontend dependents" },
                            "table": { "type": "string", "description": "Database table name (e.g. control_probetas) for DDL lineage analysis" },
                            "module": { "type": "string" },
                            "entity_type": { "type": "string", "enum": ["file", "memory", "symbol", "trajectory_node", "endpoint", "database_table"], "default": "file" },
                            "entity_id": { "type": "string" },
                            "from": { "type": "string" },
                            "to": { "type": "string" },
                            "depth": { "type": "integer", "default": 2 },
                            "max_depth": { "type": "integer", "default": 2 },
                            "max_hops": { "type": "integer", "default": 2, "description": "Max dependency hops for impact_mermaid diagram (1 or 2 recommended)" },
                            "format": { "type": "string", "enum": ["text", "json"], "default": "text" },
                            "max_paths": { "type": "integer", "default": 1 },
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_code_doctor",
                    description: "[CONSOLIDATED: Prefer ozy_doctor(action='code')] Preview-safe code doctor: duplicates, redundancy, architecture smells, best-practice feedback, dependency risks, and refactor suggestions.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "mode": { "type": "string", "enum": ["preview"], "default": "preview" },
                            "scope": { "type": "string", "description": "Optional file or directory scope" },
                            "min_duplicate_lines": { "type": "integer", "default": 6 },
                            "max_findings": { "type": "integer", "default": 20 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_doctor",
                    description: "[META-TOOL: DIAGNOSTICS] action='excel_data' inspects .xlsx/.xls sheets, headers, anomalies and drawing anchors (never write openpyxl scripts). action='templates' lints OpenXML namespaces. action='syntax' runs sub-5ms Tree-Sitter checks. action='audit_migrations' lints SQL idempotency. action='code' finds duplicates. action='scaffold_lab' clones lab modules. action='status' reports DB health.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["status", "audit_migrations", "code", "templates", "excel_data", "scaffold_lab", "syntax"],
                                "default": "status",
                                "description": "Diagnostic action to run."
                            },
                            "format": { "type": "string", "enum": ["text", "json"], "default": "text" },
                            "path": { "type": "string", "description": "File, directory or .xlsx target." },
                            "file_path": { "type": "string", "description": "Alias of path." },
                            "migrations_path": { "type": "string", "description": "Directory of .sql files." },
                            "scope": { "type": "string" },
                            "source_module": { "type": "string" },
                            "target_module": { "type": "string" },
                            "module_code": { "type": "string" },
                            "module_title": { "type": "string" },
                            "dry_run": { "type": "boolean", "default": false },
                            "force": { "type": "boolean", "default": false },
                            "auto_fix": { "type": "boolean", "default": false, "description": "Repair OpenXML namespaces." },
                            "min_duplicate_lines": { "type": "integer", "default": 6 },
                            "max_findings": { "type": "integer", "default": 20 },
                            "max_rows": { "type": "integer", "default": 10 },
                            "max_text_len": { "type": "integer", "default": 50 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_dream",
                    description: "[OFFLINE NEURO-COGNITIVE DREAM INSIGHTS & GOOGLE DREAM-RSI] Inspects consolidated background dream cycles and runs counterfactual MCTS replay sweeps (Google Dream-RSI in Rust at $0 compute cost). Actions: 'insights' (read latest dream insights and calibrated exploration policy), 'status' (check idle watcher and dream cycle state), 'run' (trigger one-shot offline dream consolidation immediately), 'replay_sweep' (run counterfactual replay simulation across past 24h trajectories to discover optimal exploration policies).",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["insights", "status", "run", "replay_sweep", "simulate_replay"],
                                "default": "insights",
                                "description": "Acción a ejecutar: 'insights' (leer reporte de sueño más reciente), 'status' (ver estado del watcher de inactividad de 30min), 'run' (ejecutar ciclo de sueño y consolidación en segundo plano ahora), 'replay_sweep' (ejecutar simulación de replay contrafáctico de políticas MCTS sin coste LLM)"
                            },
                            "project_path": { "type": "string", "description": "Ruta opcional del proyecto" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_skills",
                    description: "Official skills.sh integration: sync/list/search/apply imported skill metadata as internal best-practice context; never executes external skill content.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "enum": ["sync", "list", "search", "apply"], "default": "list" },
                            "query": { "type": "string" },
                            "category": { "type": "string" },
                            "limit": { "type": "integer", "default": 20 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_brain",
                    description: "Hybrid Ozy brain: Rust-curated project context plus Python reasoning for plans, reflection, deep recall, risk review, action simulation with blast radius, memory ranking, and mental models. Advisory only; it does not modify files or execute commands.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["plan", "reflect", "recall_deep", "summarize_project", "detect_patterns", "suggest_next_steps", "analyze_failure", "compress_session", "rank_memories", "build_mental_model", "risk_review", "deep_semantic_search", "audit_changes_with_critic", "get_repository_hotspots", "consolidate_memory", "sync_outbox", "simulate_action", "critique_hypothesis", "repair_drift", "tri_hybrid_status"],
                                "default": "plan",
                                "description": "Acción a ejecutar. Parámetros requeridos según acción:\n- 'plan': goal (req)\n- 'recall_deep' / 'deep_semantic_search': query (req)\n- 'simulate_action' / 'audit_changes_with_critic': file_path (req), proposed_action (req)\n- 'analyze_failure': failures (req)\n- 'consolidate_memory' / 'sync_outbox': sincronización offline"
                            },
                            "goal": { "type": "string", "description": "Objetivo específico de la tarea (obligatorio para 'plan' y 'reflect')" },
                            "query": { "type": "string", "description": "Consulta de búsqueda o alternativa a goal" },
                            "project": { "type": "string" },
                            "file_path": { "type": "string", "description": "Target file for blast radius and impact simulation" },
                            "trajectory_id": { "type": "string", "description": "Exploration trajectory ID for tree context and resume recommendation" },
                            "proposed_action": { "type": "string", "description": "Proposed action or code diff to simulate" },
                            "parent_node_id": { "type": "string", "description": "Current parent node ID in exploration tree" },
                            "max_tokens": { "type": "integer", "default": 4000 },
                            "limit": { "type": "integer", "default": 20 },
                            "failures": { "type": "array", "items": { "type": "string" } },
                            "changes": { "type": "array", "items": { "type": "string" } }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_exploration",
                    description: "Dream-RSI & Monte Carlo Tree Search (MCTS) exploration tree: track trajectories, record steps/nodes with 32KB truncation guard, backpropagate rewards, and retrieve hierarchical decision trees.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "enum": ["start", "step", "record_step", "record_batch", "finish", "complete", "get_tree", "diagnose", "list", "delete", "resume", "rollback"], "default": "step", "description": "Acción del árbol de exploración: 'start' (iniciar trayectoria con goal), 'step' (registrar paso/observación), 'finish' (completar trayectoria), 'get_tree', 'diagnose', 'rollback'" },
                            "trajectory_id": { "type": "string", "description": "ID of the exploration trajectory" },
                            "node_id": { "type": "string", "description": "Node ID to rollback (for 'rollback')" },
                            "to_parent": { "type": "boolean", "description": "Whether to rollback to parent node snapshot (for 'rollback')" },
                            "parent_id": { "type": "string", "description": "Optional parent node ID for tree branching (auto-parents to last active leaf if omitted)" },
                            "goal": { "type": "string", "description": "Objetivo de la tarea (alias para task_description en action='start')" },
                            "task_description": { "type": "string", "description": "Goal or bug to solve (for 'start')" },
                            "project_path": { "type": "string", "description": "Optional project path" },
                            "policy_version": { "type": "string", "description": "Version of the active exploration policy (e.g. 'v1.0.0')" },
                            "action_type": { "type": "string", "description": "Action taken ('tool_call', 'edit_code', 'ast_query', 'run_test', etc.)" },
                            "action_payload": { "type": "string", "description": "Payload/arguments of the action (JSON or text)" },
                            "observation": { "type": "string", "description": "Resulting observation or tool output (truncated to 32KB)" },
                            "rollback_snapshot": { "type": "string", "description": "JSON snapshot of files before modification for safe backtracking/rollback" },
                            "steps": {
                                "type": "array",
                                "description": "Array of steps for batch recording (for 'record_batch')",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "action_type": { "type": "string" },
                                        "action_payload": { "type": "string" },
                                        "observation": { "type": "string" },
                                        "parent_id": { "type": "string" },
                                        "cost_tokens": { "type": "integer" },
                                        "latency_ms": { "type": "integer" },
                                        "reward_score": { "type": "number" },
                                        "is_solution": { "type": "boolean" },
                                        "is_pruned": { "type": "boolean" },
                                        "rollback_snapshot": { "type": "string" }
                                    },
                                    "required": ["action_type"]
                                }
                            },
                            "cost_tokens": { "type": "integer", "description": "Tokens consumed in this step" },
                            "latency_ms": { "type": "integer", "description": "Execution latency in ms" },
                            "reward_score": { "type": "number", "description": "Reward score [-1.0, 1.0] or custom scale" },
                            "is_solution": { "type": "boolean", "description": "Whether this step reached the desired solution" },
                            "is_pruned": { "type": "boolean", "description": "Whether this branch should be pruned" },
                            "status": { "type": "string", "enum": ["completed", "failed", "abandoned"], "description": "Final status (for 'complete')" },
                            "lod": { "type": "string", "enum": ["macro", "contracts", "full"], "default": "contracts", "description": "Level of detail for tree retrieval: macro (LOD 0, actions and scores only), contracts (LOD 1, truncated observations, no snapshots), full (LOD 2, full observations and snapshots)" },
                            "limit": { "type": "integer", "default": 20 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "deep_semantic_search",
                    description: "Hybrid semantic search combining SQLite FTS5 (BM25) with ChromaDB dense vectors via Reciprocal Rank Fusion (RRF) and Neural Re-ranking.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "The natural language query or architectural concept to search for" },
                            "limit": { "type": "integer", "default": 5, "description": "Maximum number of high-confidence results to return" },
                            "project": { "type": "string", "description": "Optional project scope" }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozymem_map_api_routes",
                    description: "Extracts HTTP API endpoints, methods, parameters, and DTOs across the project (FastAPI, Express, Axum).",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Optional specific file to extract routes from" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "detect_code_drift",
                    description: "Audits code changes or diff against stored architecture rules and conventions, alerting if new code violates saved patterns.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "changed_files": { "type": "array", "items": { "type": "string" } },
                            "diff_content": { "type": "string" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "rank_memories",
                    description: "Evaluates memory staleness and confidence scores, ranking active memories and identifying stale or deprecated ones.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "min_confidence": { "type": "number", "default": 0.5 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "export_knowledge_bundle",
                    description: "Exports project knowledge, lessons, conventions, and mapped API routes to a portable, verifiable .ozymem bundle file.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "output_path": { "type": "string", "description": "Destination file path (.ozymem)" },
                            "project_name": { "type": "string", "description": "Optional project identifier name" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "import_knowledge_bundle",
                    description: "Imports knowledge from a .ozymem bundle into the current project, with deduplication and checksum verification.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Source .ozymem bundle path" },
                            "merge": { "type": "boolean", "default": true, "description": "Merge into existing memories or overwrite" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "cross_repo_query",
                    description: "Performs cross-repository memory and lesson searches across all registered projects or a linked subset.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "Search query across repositories" },
                            "project_names": { "type": "array", "items": { "type": "string" }, "description": "Optional list of project names to scope" },
                            "limit": { "type": "integer", "default": 20 }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "link_projects",
                    description: "Links two projects in the registry to represent dependency or API consumer/provider relations.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "source": { "type": "string", "description": "Source project name or path" },
                            "target": { "type": "string", "description": "Target project name or path" },
                            "relation": { "type": "string", "default": "depends_on", "description": "Relation type (e.g. depends_on, api_consumer, shared_lib)" }
                        },
                        "required": ["source", "target"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozymem_python_typecheck",
                    description: "Optional semantic type checker and contract auditor for Python codebases using Pyrefly or AST compiler.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Optional specific Python file path to check" },
                            "strict": { "type": "boolean", "default": false, "description": "Enforce strict typing checks" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_project",
                    description: "Unified project/package tool: registered projects, package inspection, scripts, refresh index, stale projects, and ignore rules.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "enum": ["list", "memories", "delete", "stale", "refresh", "create_ignore", "dependencies", "verify_dependencies"], "default": "list" },
                            "project_name": { "type": "string" },
                            "project_path": { "type": "string" },
                            "query": { "type": "string" },
                            "patterns": { "type": "array", "items": { "type": "string" } },
                            "force": { "type": "boolean", "default": false },
                            "days": { "type": "integer", "default": 90 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "search",
                    description: "Búsqueda unificada híbrida de Ozygram (Texto literal estilo grep + Símbolos AST + Lecciones + Contratos Excel/HTTP)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "Término o consulta de búsqueda" },
                            "scope": { "type": "string", "description": "Ámbito: 'code', 'lessons', 'contracts', 'all'", "default": "all" },
                            "mode": { "type": "string", "description": "Modo: 'text', 'semantic', 'hybrid'", "default": "hybrid" },
                            "limit": { "type": "integer", "description": "Límite de resultados", "default": 20 }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "context",
                    description: "Contexto unificado de archivo/símbolo (funciones, grafo de dependencias, lecciones y git)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "impact",
                    description: "Análisis de impacto transitivo y dependientes directos de un archivo",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo" },
                            "depth": { "type": "integer", "description": "Profundidad máxima", "default": 3 }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "memory",
                    description: "Registrar o consultar memorias arquitectónicas (lesson, decision, convention, gotcha, module_rule)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "description": "'record' o 'search'" },
                            "kind": { "type": "string", "description": "Tipo: 'lesson', 'decision', 'convention', 'gotcha', 'module_rule'" },
                            "file_path": { "type": "string", "description": "Ruta del archivo" },
                            "solution": { "type": "string", "description": "Contenido/solución de la memoria" },
                            "error_context": { "type": "string", "description": "Contexto de la lección o decisión" }
                        },
                        "required": ["action"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "analyze_impact",
                    description: "Analyze transitive impact of changing a file (BFS with severity: [BREAKING]/[WARN]/[INFO] — shows affected functions per file with line ranges, reasons, and suggestions)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" },
                            "depth": { "type": "integer", "description": "Max traversal depth", "default": 3 }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "file_context",
                    description: "Indexed file context (language + functions + graph neighbors + lessons + last git commit)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "graph_summary",
                    description: "Project summary with file/function/lesson counts",
                    input_schema: json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozymem_get_schema",
                    description: "Obtener esquema general de archivos e idiomas del proyecto actual.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozymem_find_symbol",
                    description: "Buscar la ubicación de un símbolo/función específico por nombre dentro del proyecto.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "symbol_name": { "type": "string", "description": "Nombre del símbolo o función a buscar" }
                        },
                        "required": ["symbol_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozymem_hybrid_search",
                    description: "Perform hybrid search combining vector embeddings on code snippets and rels.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "The search query to match semantically" },
                            "limit": { "type": "integer", "description": "Maximum number of results to return" }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "record_lesson",
                    description: "Record a lesson for a file",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" },
                            "symbol_name": { "type": "string", "description": "Function/class name (optional)" },
                            "error_context": { "type": "string", "description": "Error description" },
                            "solution": { "type": "string", "description": "Fix description" }
                        },
                        "required": ["file_path", "error_context", "solution"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "search_lessons",
                    description: "FTS5 search across all memory entries",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "FTS5 search query" },
                            "kind": { "type": "string", "description": "Filter by kind", "enum": ["lesson", "decision", "convention", "gotcha", "module_rule"] },
                            "limit": { "type": "integer", "description": "Max results", "default": 10 }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "get_file_lessons",
                    description: "Get all memory entries for a file",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "get_symbol_lessons",
                    description: "Get entries for a file + symbol",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" },
                            "symbol_name": { "type": "string", "description": "Function/class name" }
                        },
                        "required": ["file_path", "symbol_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "recent_lessons",
                    description: "Most recent memory entries",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "kind": { "type": "string", "description": "Filter by kind", "enum": ["lesson", "decision", "convention", "gotcha", "module_rule"] },
                            "limit": { "type": "integer", "description": "Max results", "default": 10 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "similar_lessons",
                    description: "Semantic similarity search across lessons",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "Free-text description of the situation" },
                            "kind": { "type": "string", "description": "Filter by kind (optional)", "enum": ["lesson", "decision", "convention", "gotcha", "module_rule"] },
                            "limit": { "type": "integer", "description": "Max results", "default": 10, "minimum": 1, "maximum": 50 },
                            "min_score": { "type": "number", "description": "Minimum similarity score (0.0-1.0)", "default": 0.5 }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "graph_neighbors",
                    description: "Dependency neighbors (incoming + outgoing)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "record_decision",
                    description: "Record a decision for a file/module",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" },
                            "symbol_name": { "type": "string", "description": "Function/class name (optional)" },
                            "context": { "type": "string", "description": "Why this decision was made" },
                            "decision": { "type": "string", "description": "What was decided" }
                        },
                        "required": ["file_path", "context", "decision"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "record_convention",
                    description: "Record a code convention",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" },
                            "symbol_name": { "type": "string", "description": "Function/class name (optional)" },
                            "context": { "type": "string", "description": "What it's about" },
                            "convention": { "type": "string", "description": "Convention description" }
                        },
                        "required": ["file_path", "context", "convention"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "record_gotcha",
                    description: "Record a gotcha/pitfall",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path" },
                            "symbol_name": { "type": "string", "description": "Function/class name (optional)" },
                            "context": { "type": "string", "description": "What was surprising" },
                            "gotcha": { "type": "string", "description": "Gotcha description" }
                        },
                        "required": ["file_path", "context", "gotcha"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "record_module_rule",
                    description: "Record a module-level rule",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File or directory path" },
                            "context": { "type": "string", "description": "Why this rule exists" },
                            "rule": { "type": "string", "description": "Rule description" }
                        },
                        "required": ["file_path", "context", "rule"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "git_recent_changes",
                    description: "Recent git commits with file list",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "limit": { "type": "integer", "description": "Number of commits", "default": 10, "minimum": 1, "maximum": 100 },
                            "project_path": { "type": "string", "description": "Git repo root (auto-discovered)" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "git_diff_summary",
                    description: "Git diff stats between two refs",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "from": { "type": "string", "description": "Base ref (commit, branch, HEAD~N)" },
                            "to": { "type": "string", "description": "Target ref (defaults to HEAD)" },
                            "project_path": { "type": "string", "description": "Git repo root (auto-discovered)" }
                        },
                        "required": ["from"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "git_diff_file",
                    description: "Unified diff of a file between refs",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "from": { "type": "string", "description": "Base ref (commit, branch, HEAD~N)" },
                            "to": { "type": "string", "description": "Target ref (defaults to HEAD)" },
                            "file_path": { "type": "string", "description": "File path to diff" },
                            "project_path": { "type": "string", "description": "Git repo root (auto-discovered)" }
                        },
                        "required": ["from", "file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "git_blame_line",
                    description: "Git blame for a file or line range",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "File path to blame" },
                            "start_line": { "type": "integer", "description": "First line (1-indexed, default: 1)" },
                            "end_line": { "type": "integer", "description": "Last line (default: start_line)" },
                            "project_path": { "type": "string", "description": "Git repo root (auto-discovered)" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "recent_changes_with_impact",
                    description: "Recent commits with transitive impact analysis",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "limit": { "type": "integer", "description": "Number of commits", "default": 5, "minimum": 1, "maximum": 20 },
                            "depth": { "type": "integer", "description": "Impact depth", "default": 1, "minimum": 1, "maximum": 5 },
                            "project_path": { "type": "string", "description": "Git repo root" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "refresh_project_index",
                    description: "Force full re-scan of the project",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_path": { "type": "string", "description": "Different project root to switch and scan" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "context_for_task",
                    description: "Bundled context: lessons + files + neighbors + impact",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "Free-text task description" },
                            "max_tokens": { "type": "integer", "description": "Token budget", "default": 4000, "minimum": 500, "maximum": 32000 }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "list_projects",
                    description: "List registered projects",
                    input_schema: json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "get_project_memories",
                    description: "Get memory entries for a specific project",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_name": { "type": "string", "description": "Registered project name" },
                            "query": { "type": "string", "description": "FTS5 search query (optional)" },
                            "kind": { "type": "string", "description": "Filter by kind", "enum": ["lesson", "decision", "convention", "gotcha", "module_rule"] },
                            "limit": { "type": "integer", "description": "Max results", "default": 20 }
                        },
                        "required": ["project_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "delete_project",
                    description: "Delete project (keeps lessons, requires force=true)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_name": { "type": "string", "description": "Registered project name" },
                            "force": { "type": "boolean", "description": "Preview (false) or execute (true)", "default": false }
                        },
                        "required": ["project_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "suggest_stale_projects",
                    description: "Suggest stale/dormant projects for cleanup",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "days": { "type": "integer", "description": "Min days since last activity", "default": 90 }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "list_files",
                    description: "List all indexed file paths in the project",
                    input_schema: json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "create_ozymignore",
                    description: "Create or update .ozymignore with ignore patterns and re-scan",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "patterns": { "type": "array", "items": { "type": "string" }, "description": "Ignore patterns to add (e.g. coverage/, *.log)" },
                            "project_path": { "type": "string", "description": "Project root (optional, defaults to active)" }
                        },
                        "required": ["patterns"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "create_project",
                    description: "Create a new project directory with package manager init and optional dependency install",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "name": { "type": "string", "description": "Project name (directory name)" },
                            "path": { "type": "string", "description": "Parent directory (defaults to current dir)" },
                            "type": { "type": "string", "description": "Project type", "enum": ["node", "rust"], "default": "node" },
                            "packages": { "type": "array", "items": { "type": "string" }, "description": "Packages to install on init" }
                        },
                        "required": ["name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "add_package",
                    description: "Install npm/pnpm packages in a registered project",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_name": { "type": "string", "description": "Registered project name" },
                            "packages": { "type": "array", "items": { "type": "string" }, "description": "Packages to install" },
                            "dev": { "type": "boolean", "description": "Install as dev dependency", "default": false }
                        },
                        "required": ["project_name", "packages"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "remove_package",
                    description: "Uninstall npm/pnpm packages from a registered project",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_name": { "type": "string", "description": "Registered project name" },
                            "packages": { "type": "array", "items": { "type": "string" }, "description": "Packages to remove" }
                        },
                        "required": ["project_name", "packages"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "get_dependencies",
                    description: "Read package.json dependencies without opening the file",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_name": { "type": "string", "description": "Registered project name" }
                        },
                        "required": ["project_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "run_script",
                    description: "Run a script from package.json in a registered project",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_name": { "type": "string", "description": "Registered project name" },
                            "script": { "type": "string", "description": "Script name from package.json" },
                            "args": { "type": "array", "items": { "type": "string" }, "description": "Extra args for the script" }
                        },
                        "required": ["project_name", "script"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "analyze_package",
                    description: "Read a package's metadata from node_modules (no index overhead)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_name": { "type": "string", "description": "Registered project name" },
                            "package_name": { "type": "string", "description": "Package name to inspect" }
                        },
                        "required": ["project_name", "package_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "verify_dependencies",
                    description: "Scan source imports against package.json for missing/unused deps",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_name": { "type": "string", "description": "Registered project name" }
                        },
                        "required": ["project_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "find_symbol",
                    description: "Find symbol definitions (functions, classes) indexed by tree-sitter — no grep noise",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "symbol_name": { "type": "string", "description": "Symbol name to search for (supports LIKE patterns: % for wildcard)" },
                            "kind": { "type": "string", "description": "Filter by symbol kind", "enum": ["Function", "Class"] },
                            "max_results": { "type": "integer", "description": "Max results", "default": 20, "minimum": 1, "maximum": 100 }
                        },
                        "required": ["symbol_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "learn_from_changes",
                    description: "Auto-generate lessons from git diff (tree-sitter detects new/removed/modified functions, embeddings auto-computed, includes graph impact analysis)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "message": { "type": "string", "description": "Context about the change (used as error_context for generated entries)" },
                            "from": { "type": "string", "description": "Base git ref", "default": "HEAD~1" },
                            "to": { "type": "string", "description": "Target git ref", "default": "HEAD" },
                            "project_path": { "type": "string", "description": "Git repo root (auto-discovered from active project if omitted)" },
                            "preview": { "type": "boolean", "description": "Preview only — no entries recorded", "default": false },
                            "max_impact": { "type": "integer", "description": "Max dependents to show per file in impact section", "default": 5 }
                        },
                        "required": ["message"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "install_git_hook",
                    description: "Installs the automated post-commit knowledge capture hook into .git/hooks/post-commit",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "project_path": { "type": "string", "description": "Git repository root (defaults to active project path)" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "graph_path",
                    description: "Find dependency paths between two files using petgraph (shortest connection in the project graph)",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "from": { "type": "string", "description": "Start file path" },
                            "to": { "type": "string", "description": "End file path" },
                            "max_paths": { "type": "integer", "description": "Max paths to return", "default": 1, "minimum": 1, "maximum": 10 },
                            "max_hops": { "type": "integer", "description": "Max intermediate hops", "default": 10, "minimum": 1, "maximum": 50 }
                        },
                        "required": ["from", "to"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "smart_search",
                    description: "Unified search across symbols (tree-sitter), lessons (FTS5), and embeddings (semantic) — best match across all indexes",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "Search query (used for symbol LIKE, FTS5 text, and embedding similarity)" },
                            "max_results": { "type": "integer", "description": "Max results", "default": 10, "minimum": 1, "maximum": 30 },
                            "min_score": { "type": "number", "description": "Minimum similarity score (0-1)", "default": 0.3 }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_lookup_engram",
                    description: "Busca contratos deterministas, firmas de funciones e invariantes AST en tiempo O(1) y zero-copy usando DeepSeek Engram",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "symbol_path": { "type": "string", "description": "Ruta o nombre del símbolo (ej: 'src/auth.rs::verify' o 'open_db')" }
                        },
                        "required": ["symbol_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "lookup_engram",
                    description: "Busca contratos deterministas y firmas AST exactas en tiempo O(1) con DeepSeek Engram",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "symbol_path": { "type": "string", "description": "Ruta o nombre del símbolo (ej: 'src/auth.rs::verify' o 'open_db')" }
                        },
                        "required": ["symbol_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_verify_diff",
                    description: "Ejecuta una validación ligera en sandbox (cargo check / py_compile / tsc) con auto-corrección guiada por ozy-brain ante errores de compilación o tipos",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo a verificar o sobre el que se aplica el diff" },
                            "proposed_code": { "type": "string", "description": "Fragmento o contenido propuesto opcional a validar" },
                            "project_path": { "type": "string", "description": "Ruta raíz del proyecto opcional" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "verify_diff",
                    description: "Ejecuta validación sandbox ultrarrápida (cargo check / py_compile) y auto-diagnóstico",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo a verificar" },
                            "proposed_code": { "type": "string", "description": "Fragmento o contenido propuesto opcional a validar" },
                            "project_path": { "type": "string", "description": "Ruta raíz del proyecto opcional" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_export_memory_notes",
                    description: "[CONSOLIDATED: Prefer ozy_memory(action='export_git_notes')] Exporta y consolida el estado de memoria actual (lecciones, contratos y reglas procedimentales) en una Git Note vinculada al commit actual",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "commit_ref": { "type": "string", "description": "SHA del commit o ref (default: HEAD)" },
                            "note_ref": { "type": "string", "description": "Ref de la nota Git (default: refs/notes/ozymem)" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_import_memory_notes",
                    description: "[CONSOLIDATED: Prefer ozy_memory(action='import_git_notes')] Importa y fusiona conocimiento, contratos Engram y reglas desde refs/notes/ozymem del commit especificado",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "commit_ref": { "type": "string", "description": "SHA del commit o ref a importar (default: HEAD)" },
                            "note_ref": { "type": "string", "description": "Ref de la nota Git (default: refs/notes/ozymem)" }
                        },
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_get_symbol",
                    description: "Extracción quirúrgica de un símbolo (función, método, clase, componente React, hook, interface) por AST, devolviendo únicamente su código fuente exacto y metadatos sin abrir el archivo completo.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo (relativa o absoluta)" },
                            "symbol_name": { "type": "string", "description": "Nombre exacto del símbolo o función a extraer" }
                        },
                        "required": ["file_path", "symbol_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_file_tree",
                    description: "Devuelve el árbol jerárquico esquelético de miembros AST (si es un archivo) o el árbol de archivos y subdirectorios con tamaños (si es una carpeta), ahorrando hasta 95% de tokens sin invocar comandos de terminal.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo o carpeta a inspeccionar" },
                            "depth": { "type": "integer", "default": 2, "description": "Profundidad máxima de dependencias o subdirectorios" },
                            "format": { "type": "string", "enum": ["text", "json"], "default": "text", "description": "Formato de salida" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_parse",
                    description: "Inspecciona el AST completo de un archivo en crudo (definiciones, líneas, imports y exports) de manera nativa sin ejecutar comandos en terminal.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo a analizar" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_replace_symbol",
                    description: "[DEPRECATED: Prefer ozy_ast_patch] Edición de símbolo por AST. Redirige internamente a ozy_ast_patch con auto-alineación e inspección sintáctica Tree-Sitter.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo a modificar" },
                            "symbol_name": { "type": "string", "description": "Nombre del símbolo a reemplazar" },
                            "new_code": { "type": "string", "description": "Nuevo código fuente para el símbolo" },
                            "dry_run": { "type": "boolean", "default": false, "description": "Si es true, solo genera el diff preview sin modificar el archivo" }
                        },
                        "required": ["file_path", "symbol_name", "new_code"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_diagnostics_quick",
                    description: "Validación sintáctica ultra-rápida (< 5 ms) en memoria con Tree-Sitter para Python, TypeScript, TSX, JavaScript, Rust y Go. Detecta errores sintácticos y tokens inválidos directamente en un archivo o sobre código en memoria antes de escribir en disco.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo (usada para leer de disco o inferir el lenguaje)" },
                            "source_code": { "type": "string", "description": "Opcional: código fuente en memoria para validar previo a guardar en disco" },
                            "language": { "type": "string", "enum": ["python", "typescript", "tsx", "javascript", "rust", "go"], "description": "Opcional: lenguaje explícito si difiere de la extensión" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_search_literal",
                    description: "[SECONDARY UTILITY: EXACT LITERAL STRING VALIDATOR] Búsqueda literal o regex ultrarrápida (< 15 ms) en Rust con Token Budgeting, normalización nativa de rutas Windows y filtrado automático de ruido. Evita saturar el contexto del agente.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "Texto exacto o patrón regex a buscar" },
                            "path_prefix": { "type": "string", "description": "Subcarpeta o archivo para acotar la búsqueda" },
                            "file_path": { "type": "string", "description": "Ruta específica de archivo a acotar (alias de path_prefix)" },
                            "path": { "type": "string", "description": "Ruta de archivo o carpeta (alias de path_prefix)" },
                            "is_regex": { "type": "boolean", "default": false, "description": "Si es true, interpreta query como expresión regular" },
                            "case_sensitive": { "type": "boolean", "default": false, "description": "Distinguir mayúsculas y minúsculas" },
                            "token_budget": { "type": "integer", "default": 800, "description": "Límite máximo estimado de tokens a devolver en los snippets" },
                            "max_matches": { "type": "integer", "default": 25, "description": "Número máximo de coincidencias" },
                            "context_lines": { "type": "integer", "default": 0, "description": "Líneas de contexto antes y después del match" }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_read_blob",
                    description: "Read paginated text slices from large outputs stored in .ozymem/blobs/<short_hash>.txt. Allows lossless pagination through oversized MCP results without blowing context windows.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "blob_id": {
                                "type": "string",
                                "description": "Blob hash, ozymem://blob/<hash> URI, or .txt filename."
                            },
                            "offset": {
                                "type": "integer",
                                "default": 0,
                                "description": "Line offset."
                            },
                            "limit": {
                                "type": "integer",
                                "default": 200,
                                "description": "Max lines."
                            }
                        },
                        "required": ["blob_id"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_ast_patch",
                    description: "[RECOMMENDED] Reemplazo estructural AST quirúrgico a prueba de whitespace e indentación. Auto-alinea la sangría del código inyectado según el contexto circundante del archivo y valida la sintaxis con Tree-Sitter antes de escribir.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo a modificar" },
                            "symbol_name": { "type": "string", "description": "Nombre o sub-propiedad del símbolo a reemplazar (ej. 'cotizacion.cell' o 'prefill')" },
                            "new_code": { "type": "string", "description": "Nuevo código fuente para el símbolo (se auto-alineará a la indentación del archivo)" },
                            "dry_run": { "type": "boolean", "default": false, "description": "Si es true, solo genera el diff preview sin modificar el archivo" }
                        },
                        "required": ["file_path", "symbol_name", "new_code"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_find_references",
                    description: "Localiza todas las referencias, definiciones, importaciones y llamadas de un símbolo en el workspace con límites de token y clasificación de uso.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "symbol_name": { "type": "string", "description": "Nombre exacto del símbolo a buscar (función, clase, constante o tipo)" },
                            "file_path": { "type": "string", "description": "Ruta opcional del archivo donde se define el símbolo para precisión de definición" },
                            "max_references": { "type": "integer", "default": 50, "description": "Cantidad máxima de referencias a devolver" },
                            "token_budget": { "type": "integer", "default": 1000, "description": "Presupuesto máximo de tokens en snippets devueltos" }
                        },
                        "required": ["symbol_name"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_view_skeleton",
                    description: "Genera una vista esqueleto podada por AST de un archivo fuente. Preserva imports, exports, interfaces, tipos, enums y firmas de funciones/métodos con docstrings, pero omite los cuerpos de las funciones ahorrando del 75% al 90% de tokens de contexto.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "file_path": { "type": "string", "description": "Ruta del archivo a inspeccionar en modo esqueleto" }
                        },
                        "required": ["file_path"],
                        "additionalProperties": false
                    }),
                },
                mcp_common::ToolDefinition {
                    name: "ozy_simulate_patch",
                    description: "Simulador de parche fantasma (Ghost Patch) en memoria RAM con Copy-on-Write (CoW), límite duro de 100ms y cero I/O a disco. Evalúa cambios especulativos en la firma de una función y audita en tiempo real si rompe la aridad o tipos de los callers dependientes en todo el workspace.",
                    input_schema: json!({
                        "type": "object",
                        "properties": {
                            "target_symbol": { "type": "string", "description": "Nombre del símbolo o función existente a simular (ej. 'calcular_ley_vida' o 'calculate_discount')" },
                            "candidate_code": { "type": "string", "description": "Código candidato completo de la nueva función a evaluar en RAM" },
                            "format": { "type": "string", "enum": ["text", "json"], "default": "text", "description": "Formato del reporte resultante ('text' con badges Zero-Emoji o 'json' estructurado)" }
                        },
                        "required": ["target_symbol", "candidate_code"],
                        "additionalProperties": false
                    }),
                },
            ];
            // Pagination support for tools/list
            let page_size = 100;
            let params_cursor = request
                .params
                .as_ref()
                .and_then(|p| p.get("cursor"))
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let minimal_mode = std::env::var("OZY_MINIMAL_MCP")
                .or_else(|_| std::env::var("OZYMEM_MINIMAL_TOOLS"))
                .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
                .unwrap_or(false);
            let show_legacy = std::env::var("OZYMEM_SHOW_LEGACY_TOOLS")
                .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
                .unwrap_or(false);
            let expose_all_env = std::env::var("OZYMEM_EXPOSE_ALL_TOOLS")
                .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
                .unwrap_or(false);
            let show_all_param = request
                .params
                .as_ref()
                .and_then(|p| p.get("all"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let expose_all = expose_all_env || show_all_param;
            const CANONICAL_WORKFLOW_TOOLS: &[&str] = &[
                "ozy_explore",
                "ozy_refactor",
                "ozy_plan",
                "ozy_doctor",
                "ozy_memory",
                "ozy_read_blob",
            ];
            let (visible_tools, mode): (Vec<_>, &str) = if show_legacy {
                (tools, "legacy")
            } else if expose_all {
                (
                    tools
                        .into_iter()
                        .filter(|tool| tool.name.starts_with("ozy_"))
                        .collect(),
                    "all_ozy",
                )
            } else if minimal_mode {
                (
                    tools
                        .into_iter()
                        .filter(|tool| {
                            matches!(
                                tool.name,
                                "ozy_refactor" | "ozy_explore" | "ozy_memory" | "ozy_read_blob"
                            )
                        })
                        .collect(),
                    "minimal",
                )
            } else {
                // Default: canonical workflow suite (6 meta-tools, consolidated).
                (
                    tools
                        .into_iter()
                        .filter(|tool| CANONICAL_WORKFLOW_TOOLS.contains(&tool.name))
                        .collect(),
                    "canonical",
                )
            };
            let total = visible_tools.len();
            let tools_slice: Vec<_> = visible_tools
                .into_iter()
                .skip(params_cursor * page_size)
                .take(page_size)
                .collect();
            let has_more = params_cursor * page_size + page_size < total;
            let mut result_value = serde_json::to_value(mcp_common::ToolListResult {
                tools: tools_slice,
                next_cursor: if has_more {
                    Some((params_cursor + 1).to_string())
                } else {
                    None
                },
            })?;
            mark_legacy_tools_deprecated(&mut result_value);

            // Fixed per-turn schema cost measurement (Pareto pillar 2).
            let schema_chars = serde_json::to_string(&result_value)
                .map(|s| s.len())
                .unwrap_or(0);
            crate::telemetry::record_schema_snapshot(None, mode, total, schema_chars);

            Ok(Some(ok_response(id, result_value)))
}

#[cfg(test)]
mod schema_budget_tests {
    use super::*;

    fn canonical_tools() -> Vec<Value> {
        std::env::set_var("OZYMEM_DISABLE_TELEMETRY", "1");
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "tools/list".to_string(),
            params: None,
        };
        let response = handle_tools_list(json!(1), &request).unwrap().unwrap();
        response
            .result
            .as_ref()
            .unwrap()["tools"]
            .as_array()
            .unwrap()
            .clone()
    }

    #[test]
    fn canonical_schema_stays_within_fixed_token_budget() {
        let tools = canonical_tools();
        assert_eq!(tools.len(), 6);
        let mut total = 0usize;
        for tool in &tools {
            let len = serde_json::to_string(tool).unwrap().len();
            total += len;
            eprintln!(
                "SCHEMA {} = {} chars (~{} tok)",
                tool["name"].as_str().unwrap_or("?"),
                len,
                len / 4
            );
        }
        eprintln!("SCHEMA TOTAL = {total} chars (~{} tok)", total / 4);
        assert!(
            total < 6_500,
            "canonical schema too large: {total} chars (~{} tokens)",
            total / 4
        );
    }
}
