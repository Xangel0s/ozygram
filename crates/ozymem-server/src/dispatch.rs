use ozymem_core::graph_backend::{legacy_global_db_path, GraphBackend};
use ozymem_core::mcp_common::{self, ContentBlock, ToolCallResult};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::RwLock;

use crate::brain::handle_ozy_brain;
use crate::doctor::handle_ozy_doctor;
use crate::packages::handle_package_tool;
use crate::projects::handle_project_tool;
use crate::skills::handle_ozy_skills;
use crate::state::{error_response, ok_response, Notifier};
use crate::tools::handle_lookup_engram;
use crate::verifier::handle_verify_diff;
use crate::exploration::handle_exploration;

use crate::git::handle_git_tool;
use crate::graph::handle_graph_tool;
use crate::memory::handle_memory_tool;
use crate::prompts::{handle_completion_complete, handle_prompts_get, handle_prompts_list};
use crate::resources::{
    handle_resource_subscribe, handle_resource_templates, handle_resource_unsubscribe,
    handle_resources_list, handle_resources_read,
};
use crate::schemas::handle_tools_list;
use crate::unified::handle_unified_tool;

pub async fn handle_request(
    backend: &Arc<RwLock<Option<GraphBackend>>>,
    request: mcp_common::JsonRpcRequest,
    notifier: Option<&Notifier>,
    subscribed: Option<&Arc<Mutex<HashSet<String>>>>,
) -> anyhow::Result<Option<mcp_common::JsonRpcResponse>> {
    crate::idle_watcher::touch_activity();

    let log = |level: &str, msg: String| {
        if let Some(n) = notifier {
            n.log(level, msg);
        }
    };

    if request.jsonrpc != "2.0" {
        return Ok(Some(error_response(
            request.id.unwrap_or(Value::Null),
            -32600,
            "Invalid JSON-RPC version",
        )));
    }

    let Some(ref id_ref) = request.id else {
        return Ok(None);
    };
    let id = id_ref.clone();

    let response = match request.method.as_str() {
        "initialize" => {
            let explicit_workspace =
                crate::state::requested_workspace_from_params(request.params.as_ref());
            if let Some(ref requested) = explicit_workspace {
                if let Some(conflict) = crate::state::workspace_env_conflict(
                    requested,
                    std::env::var("OZYGRAM_PROJECT_ROOT").ok().as_deref(),
                ) {
                    eprintln!("[ozymem] {conflict}");
                }
            }
            let project_path = explicit_workspace
                .or_else(|| crate::state::resolve_workspace_from_params(request.params.as_ref()))
                .or_else(|| {
                    if let Ok(cwd) = std::env::current_dir() {
                        if crate::state::is_ide_install_dir(&cwd) {
                            None
                        } else {
                            crate::state::find_project_root_from(&cwd).or(Some(cwd))
                        }
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| PathBuf::from("."));

            // Fast-path: si el backend ya está caliente para este proyecto, responder en < 0.2 ms
            let already_initialized = {
                let guard = backend.read().await;
                if let Some(ref gb) = *guard {
                    if let Some(current_path) = gb.project_path() {
                        let norm_req = project_path.canonicalize().unwrap_or_else(|_| project_path.clone());
                        let norm_curr = PathBuf::from(&current_path).canonicalize().unwrap_or_else(|_| PathBuf::from(&current_path));
                        norm_req == norm_curr
                    } else {
                        false
                    }
                } else {
                    false
                }
            };

            if !already_initialized {
                let mut guard = backend.write().await;
                let is_still_uninit = match *guard {
                    Some(ref gb) => {
                        let curr = gb.project_path().unwrap_or_default();
                        let norm_req = project_path.canonicalize().unwrap_or_else(|_| project_path.clone());
                        let norm_curr = PathBuf::from(&curr).canonicalize().unwrap_or_else(|_| PathBuf::from(&curr));
                        norm_req != norm_curr
                    }
                    None => true,
                };
                if is_still_uninit {
                    let gb = match GraphBackend::open_for_project(&project_path) {
                        Ok(b) => b,
                        Err(e) => {
                            log("error", format!("[ozymem] Failed to open DB at {}: {e}", project_path.display()));
                            return Ok(Some(error_response(
                                id,
                                -32603,
                                &format!("Failed to open DB: {e}"),
                            )));
                        }
                    };
                    *guard = Some(gb);
                }
                drop(guard);
            }

            let legacy_db = legacy_global_db_path();
            if legacy_db.exists() && legacy_db.is_file() {
                let project_db = project_path.join(".ozymem").join("memory.db");
                if project_db.exists() {
                    eprintln!(
                        "[ozymem] Legacy global DB detected at {}. OzyMem now uses per-project DB at {}. Run 'ozymem migrate' to copy lessons, or delete the old file.",
                        legacy_db.display(),
                        project_db.display()
                    );
                }
            }

            let result = mcp_common::InitializeResult {
                protocol_version: "2024-11-05",
                capabilities: mcp_common::ServerCapabilities {
                    tools: mcp_common::ToolsCapability {
                        list_changed: Some(true),
                    },
                    resources: Some(mcp_common::ResourcesCapability {
                        subscribe: Some(true),
                        list_changed: Some(true),
                    }),
                    prompts: Some(mcp_common::PromptsCapability {
                        list_changed: Some(true),
                    }),
                    logging: Some(mcp_common::LoggingCapability {}),
                    sampling: Some(mcp_common::SamplingCapability {}),
                    completions: Some(mcp_common::CompletionsCapability {}),
                },
                server_info: mcp_common::ServerInfo {
                    name: "ozymem-server",
                    version: env!("CARGO_PKG_VERSION"),
                },
                instructions: Some(
                    r#"[protocol]
name = "ozy"
mode = "hybrid_routing"

DECISION TREE (when to use ozygram vs native tools):
1. Unknown target, multi-module impact or "where is X" -> ozy_explore(action="impact"|"contracts"|"search").
2. Any plan, audit, new module or multi-file refactor -> ozy_plan(goal="...").
3. Signature or multi-file change -> ozy_refactor(action="simulate") then action="apply".
4. Excel (.xlsx/.xls), syntax or migrations -> ozy_doctor(action="excel_data"|"templates"|"syntax"|"audit_migrations").
5. Gotchas, decisions, conventions -> ozy_memory(action="search"|"save").
6. Small known single-file edit (<50 lines, no signature change) -> native read_file/edit_file. Never chunk-slide the same file.

[tools]
primary = ["ozy_explore", "ozy_refactor", "ozy_plan", "ozy_doctor", "ozy_memory", "ozy_read_blob"]
paging_threshold = 4000"#.to_string()
                ),
            };

            let init_msg = format!(
                "ozymem-server v{} initialized for project: {}",
                env!("CARGO_PKG_VERSION"),
                project_path.display()
            );
            eprintln!("[ozymem] {init_msg}");
            if let Ok(exe) = std::env::current_exe() {
                eprintln!("[ozymem] binary: {}", exe.display());
            }
            eprintln!("[ozymem] Ready (project DB at {})", project_path.display());

            let gb_warm = backend.clone();
            tokio::spawn(async move {
                let guard = gb_warm.read().await;
                if let Some(ref gb) = *guard {
                    let status = gb.get_embedding_status();
                    if status != ozymem_core::graph_backend::EmbeddingModelStatus::Ready {
                        gb.start_background_embedder_download();
                    }
                }
            });

            let is_empty = if already_initialized {
                false
            } else {
                let guard = backend.read().await;
                guard.as_ref().map(|gb| gb.is_empty()).unwrap_or(true)
            };

            if is_empty {
                let _notifier_clone = notifier.cloned();
                let project_path_scan = project_path.to_string_lossy().to_string();
                let backend_weak = Arc::downgrade(backend);
                tokio::task::spawn_blocking(move || {
                    if let Ok(bg_backend) = GraphBackend::open_for_project(std::path::Path::new(&project_path_scan)) {
                        let progress_cb = Some(Box::new(move |cur: u64, tot: u64| {
                            if cur % 200 == 0 || cur == tot {
                                eprintln!("[ozymem] indexing: {cur}/{tot} files");
                            }
                        }) as Box<dyn Fn(u64, u64) + Send + Sync>);
                        let cb_ref = progress_cb.as_ref().map(|cb| cb.as_ref() as &dyn Fn(u64, u64));
                        if let Err(e) = bg_backend.full_scan(&project_path_scan, cb_ref) {
                            eprintln!("[ozymem] background scan error: {e}");
                        } else {
                            // Synchronize in-memory RAM graph on active server backend
                            if let Some(backend_arc) = backend_weak.upgrade() {
                                let guard = backend_arc.blocking_read();
                                if let Some(ref gb) = *guard {
                                    let _ = gb.rebuild_graph();
                                }
                            }
                        }
                    }
                });
            }

            // Live filesystem watcher: auto-reindex file modifications from external editors/scripts
            if !already_initialized && std::env::var("OZYMEM_DISABLE_WATCHER").is_err() {
                let backend_weak = Arc::downgrade(backend);
                let watcher_root = project_path.clone();
                tokio::task::spawn_blocking(move || {
                    match ozymem_core::LiveWatcher::watch(&watcher_root, Some(std::time::Duration::from_millis(300))) {
                        Ok(watcher) => {
                            eprintln!("[ozymem-watcher] Live filesystem watcher started for {}", watcher_root.display());
                            loop {
                                let Some(backend_arc) = backend_weak.upgrade() else {
                                    // Backend was dropped, exit watcher loop immediately
                                    break;
                                };
                                if let Some(event) = watcher.recv_timeout(std::time::Duration::from_millis(200)) {
                                    match event {
                                        ozymem_core::DeltaFileEvent::Modified(p) => {
                                            if !ozymem_core::graph_backend::helpers::is_noise_path(&p) {
                                                let guard = backend_arc.blocking_read();
                                                if let Some(ref gb) = *guard {
                                                    let _ = gb.index_file_delta(&p, &watcher_root);
                                                }
                                            }
                                        }
                                        ozymem_core::DeltaFileEvent::Removed(p) => {
                                            if !ozymem_core::graph_backend::helpers::is_noise_path(&p) {
                                                let guard = backend_arc.blocking_read();
                                                if let Some(ref gb) = *guard {
                                                    let _ = gb.remove_file_delta(&p, &watcher_root);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("[ozymem-watcher] Info: watcher skipped or unavailable for {}: {e}", watcher_root.display());
                        }
                    }
                });
            }

            Some(ok_response(id, serde_json::to_value(result)?))
        }
        "notifications/initialized" => return Ok(None),
        "tools/list" => return handle_tools_list(id, &request),
        "tools/call" => {
            let params: mcp_common::ToolCallParams = match request.params {
                Some(p) => match serde_json::from_value(p) {
                    Ok(parsed) => parsed,
                    Err(e) => {
                        return Ok(Some(error_response(
                            id,
                            -32602,
                            &format!("Invalid tool call params: {e}"),
                        )));
                    }
                },
                None => {
                    return Ok(Some(error_response(
                        id,
                        -32602,
                        "Missing params for tools/call",
                    )));
                }
            };
            let tool_call = params;
            eprintln!("[ozymem] tool call: {}", tool_call.name);

            // Project lifecycle tools
            if matches!(
                tool_call.name.as_str(),
                "list_projects" | "get_project_memories" | "delete_project" | "suggest_stale_projects"
            ) {
                return handle_project_tool(id, &tool_call, notifier).await.map(Some);
            }

            // Package management tools
            if matches!(
                tool_call.name.as_str(),
                "create_project"
                    | "add_package"
                    | "remove_package"
                    | "get_dependencies"
                    | "run_script"
                    | "analyze_package"
                    | "verify_dependencies"
            ) {
                return handle_package_tool(id, &tool_call, notifier).await.map(Some);
            }

            if tool_call.name == "ozy_skills" {
                let res = handle_ozy_skills(&tool_call).await?;
                return Ok(Some(ok_response(id, serde_json::to_value(res)?)));
            }

            // Adaptive multi-workspace switch: if project_path or an absolute file_path
            // belongs to another valid project root (.git/.ozymem), switch backend cleanly.
            let requested_root: Option<PathBuf> = {
                let explicit = tool_call
                    .arguments
                    .get("project_path")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
                let from_file = tool_call
                    .arguments
                    .get("file_path")
                    .or_else(|| tool_call.arguments.get("path"))
                    .and_then(Value::as_str)
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute() && p.exists());

                explicit
                    .or(from_file)
                    .and_then(|p| crate::state::find_project_root_from(&p))
                    .filter(|root| crate::state::is_project_root(root))
            };

            if let Some(ref target_root) = requested_root {
                let needs_switch = {
                    let guard_r = backend.read().await;
                    match guard_r.as_ref().and_then(|gb| gb.project_path()) {
                        Some(curr) => {
                            let c1 = target_root.canonicalize().unwrap_or_else(|_| target_root.clone());
                            let c2 = PathBuf::from(&curr).canonicalize().unwrap_or_else(|_| PathBuf::from(&curr));
                            c1 != c2
                        }
                        None => true,
                    }
                };
                if needs_switch {
                    if let Ok(new_gb) = GraphBackend::open_for_project(target_root) {
                        let mut guard_w = backend.write().await;
                        *guard_w = Some(new_gb);
                    }
                }
            }

            let guard = backend.read().await;
            let Some(ref backend_guard) = *guard else {
                return Ok(Some(error_response(
                    id,
                    -32000,
                    "Server not initialized: send 'initialize' with workspaceFolders first",
                )));
            };
            let backend = backend_guard;

            let mut result: ToolCallResult = match tool_call.name.as_str() {
                "lookup_engram" | "ozy_lookup_engram" | "ozymem_lookup_engram" => {
                    handle_lookup_engram(backend, &tool_call)?
                }
                "ozy_verify_diff" | "verify_diff" => {
                    handle_verify_diff(backend, &tool_call)?
                }
                "ozy_doctor" => {
                    let action = tool_call
                        .arguments
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("status");
                    if action == "audit_migrations" {
                        let migrations_path = tool_call
                            .arguments
                            .get("migrations_path")
                            .and_then(Value::as_str);
                        let report = crate::sql_linter::handle_audit_migrations(
                            Some(backend),
                            migrations_path,
                        )?;
                        ToolCallResult {
                            content: vec![ContentBlock { kind: "text", text: report }],
                            is_error: None,
                        }
                    } else if action == "code" || action == "code_doctor" || action == "code_health" {
                        backend.reload_if_stale();
                        let min_lines = tool_call
                            .arguments
                            .get("min_duplicate_lines")
                            .and_then(Value::as_u64)
                            .unwrap_or(6) as usize;
                        let max_findings = tool_call
                            .arguments
                            .get("max_findings")
                            .and_then(Value::as_u64)
                            .unwrap_or(20) as usize;
                        let scope = tool_call.arguments.get("scope").and_then(Value::as_str);
                        let report =
                            crate::doctor::build_code_doctor_report(backend, scope, min_lines, max_findings).await?;
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: report,
                            }],
                            is_error: None,
                        }
                    } else if action == "templates" || action == "excel_doctor" || action == "template_linter" || action == "repair_template" || action == "fix_template" {
                        let path_arg = tool_call
                            .arguments
                            .get("path")
                            .or_else(|| tool_call.arguments.get("target_path"))
                            .or_else(|| tool_call.arguments.get("file_path"))
                            .and_then(Value::as_str);
                        let auto_fix = action == "repair_template" || action == "fix_template" || tool_call
                            .arguments
                            .get("auto_fix")
                            .or_else(|| tool_call.arguments.get("fix"))
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let report =
                            crate::doctor::audit_excel_templates(Some(backend), path_arg, auto_fix).await?;
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: report,
                            }],
                            is_error: None,
                        }
                    } else if action == "excel_data" || action == "inspect_excel" || action == "excel_inspect" {
                        let path_arg = tool_call
                            .arguments
                            .get("path")
                            .or_else(|| tool_call.arguments.get("target_path"))
                            .or_else(|| tool_call.arguments.get("file_path"))
                            .and_then(Value::as_str);
                        let max_rows = tool_call
                            .arguments
                            .get("max_rows")
                            .and_then(Value::as_u64)
                            .unwrap_or(10) as usize;
                        let max_text_len = tool_call
                            .arguments
                            .get("max_text_len")
                            .and_then(Value::as_u64)
                            .unwrap_or(50) as usize;
                        let report =
                            crate::doctor::inspect_excel_data(Some(backend), path_arg, max_rows, max_text_len).await?;
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: report,
                            }],
                            is_error: None,
                        }
                    } else if action == "scaffold_lab" || action == "scaffold_module" {
                        let source_module = tool_call
                            .arguments
                            .get("source_module")
                            .and_then(Value::as_str)
                            .unwrap_or("carga_puntual");
                        let target_module = tool_call
                            .arguments
                            .get("target_module")
                            .and_then(Value::as_str)
                            .ok_or_else(|| anyhow::anyhow!("target_module is required for action='scaffold_lab'"))?;
                        let module_code = tool_call
                            .arguments
                            .get("module_code")
                            .and_then(Value::as_str);
                        let module_title = tool_call
                            .arguments
                            .get("module_title")
                            .and_then(Value::as_str);
                        let dry_run = tool_call
                            .arguments
                            .get("dry_run")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let force = tool_call
                            .arguments
                            .get("force")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let report = crate::scaffold::handle_scaffold_lab(
                            Some(backend),
                            source_module,
                            target_module,
                            module_code,
                            module_title,
                            dry_run,
                            force,
                        )?;
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: report,
                            }],
                            is_error: None,
                        }
                    } else if action == "syntax" || action == "syntax_check" {
                        match crate::symbols::handle_diagnostics_quick(backend, &tool_call) {
                            Ok(res) => res,
                            Err(e) => ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("[ALERT: ERROR] {e}"),
                                }],
                                is_error: Some(true),
                            },
                        }
                    } else {
                        handle_ozy_doctor(Some(backend), &tool_call).await?
                    }
                }
                "ozy_dream" | "dream" => {
                    let action = tool_call
                        .arguments
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("insights");
                    let root = backend.project_path().unwrap_or_else(|| ".".to_string());
                    if action == "run" {
                        let payload = serde_json::json!({
                            "project_path": root,
                            "force": true
                        });
                        let _ = crate::brain::call_ozy_brain_worker("dream_offline_cycle", &payload, 180_000);
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: "[STATUS: DREAM_CYCLE_TRIGGERED] Offline consolidation initiated in background. Insights will be consolidated to .ozymem/dream_latest_insights.json".to_string(),
                            }],
                            is_error: None,
                        }
                    } else if action == "status" {
                        let is_running = crate::idle_watcher::DREAM_CYCLE_RUNNING.load(std::sync::atomic::Ordering::Relaxed);
                        let is_completed = crate::idle_watcher::DREAM_COMPLETED_FOR_CURRENT_IDLE.load(std::sync::atomic::Ordering::Relaxed);
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[STATUS: OZY_DREAM_WATCHER]\n- Cycle running: {}\n- Completed for current idle: {}\n- Inactivity threshold: 30 minutes", is_running, is_completed),
                            }],
                            is_error: None,
                        }
                    } else if action == "replay_sweep" || action == "simulate_replay" {
                        match backend.run_offline_counterfactual_dream_sweep(Some(&root)) {
                            Ok(results) => {
                                if results.is_empty() {
                                    ToolCallResult {
                                        content: vec![ContentBlock {
                                            kind: "text",
                                            text: "[OZY_DREAM_RSI: Counterfactual Replay Simulator]\nNo hay trayectorias con al menos 2 nodos registradas en la base de datos para simular. Registra una con ozy_exploration.".to_string(),
                                        }],
                                        is_error: None,
                                    }
                                } else {
                                    let mut table = String::from(
                                        "[OZY_DREAM_RSI: Counterfactual Replay Simulation Results]\n\
                                         Simulaciones MCTS contrafácticas en Rust (Google Dream-RSI sin coste LLM):\n\n\
                                         | Trajectory ID | Candidate Policy | Steps (Base vs Cand) | Tokens (Base vs Cand) | Efficiency Gain | Optimal? | Recommendation |\n\
                                         |---|---|---|---|---|---|---|\n"
                                    );
                                    for r in &results {
                                        table.push_str(&format!(
                                            "| `{}` | `{}` | {} vs {} | {} vs {} | {:+.1}% | {} | {} |\n",
                                            r.trajectory_id,
                                            r.candidate_policy.name,
                                            r.baseline_metrics.steps_to_solution,
                                            r.candidate_metrics.steps_to_solution,
                                            r.baseline_metrics.total_tokens,
                                            r.candidate_metrics.total_tokens,
                                            r.efficiency_gain_pct,
                                            if r.is_optimal { "[YES]" } else { "[NO]" },
                                            r.recommendation
                                        ));
                                    }
                                    ToolCallResult {
                                        content: vec![ContentBlock {
                                            kind: "text",
                                            text: table,
                                        }],
                                        is_error: None,
                                    }
                                }
                            }
                            Err(e) => ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("[ALERT: REPLAY_SIMULATION_ERROR] {e}"),
                                }],
                                is_error: Some(true),
                            },
                        }
                    } else {
                        let path = std::path::Path::new(&root).join(".ozymem").join("dream_latest_insights.json");
                        if path.exists() {
                            let content = std::fs::read_to_string(&path).unwrap_or_else(|_| "{}".to_string());
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("[OZY_DREAM_RSI: Offline Neuro-Cognitive Insights]\n{}", content),
                                }],
                                is_error: None,
                            }
                        } else {
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: "[OZY_DREAM_RSI: Awaiting First Sleep Cycle]\nNo previous dream insights found in .ozymem/dream_latest_insights.json. The cycle triggers automatically after 30 minutes of inactivity or by calling action='run'.".to_string(),
                                }],
                                is_error: None,
                            }
                        }
                    }
                }
                "ozy_brain" => {
                    let has_action = tool_call.arguments.get("action").is_some();
                    let has_goal = tool_call.arguments.get("goal").is_some() || tool_call.arguments.get("query").is_some();
                    if !has_action && !has_goal {
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: "[OZY_BRAIN] Invocación sin parámetros. Especifica una acción y un objetivo.\n\
                                       Acciones disponibles: plan, reflect, risk_review, deep_semantic_search, dream_rsi.\n\
                                       Ejemplo: ozy_brain(action=\"plan\", goal=\"Tu objetivo aquí\")".to_string(),
                            }],
                            is_error: Some(true),
                        }
                    } else {
                        let action = tool_call
                            .arguments
                            .get("action")
                            .and_then(Value::as_str)
                            .unwrap_or("plan");
                        let report = handle_ozy_brain(backend, &tool_call, action).await?;
                        let is_error = if report.starts_with("[ERROR:") { Some(true) } else { None };
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: report,
                            }],
                            is_error,
                        }
                    }
                }
                "deep_semantic_search" | "ozy_deep_search" => {
                    let report = handle_ozy_brain(backend, &tool_call, "deep_semantic_search").await?;
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: report,
                        }],
                        is_error: None,
                    }
                }
                "ozy_exploration" | "exploration" | "record_exploration_step" | "get_exploration_tree" => {
                    match handle_exploration(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: serde_json::to_string_pretty(&json!({
                                    "status": "error",
                                    "error": e.to_string()
                                })).unwrap_or_else(|_| format!("Error: {e}")),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_get_symbol" | "get_symbol" | "ozymem_get_symbol" => {
                    match crate::symbols::handle_get_symbol(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_file_tree" | "file_tree" | "ast_tree" => {
                    match crate::symbols::handle_file_tree(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_parse" | "parse_file" | "ozymem_parse" => {
                    match crate::symbols::handle_parse(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                                "ozy_refactor" | "refactor" => {
                    match crate::refactor::handle_refactor(backend, &tool_call).await {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_explore" | "explore" => {
                    match crate::refactor::handle_explore(backend, &tool_call).await {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_simulate" => {
                    let mut sim_call = tool_call.clone();
                    sim_call.arguments.insert("action".to_string(), Value::String("simulate".to_string()));
                    if sim_call.arguments.contains_key("target_symbol") {
                        match crate::symbols::handle_simulate_patch(backend, &sim_call) {
                            Ok(res) => res,
                            Err(e) => ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("[ALERT: ERROR] {e}"),
                                }],
                                is_error: Some(true),
                            },
                        }
                    } else {
                        sim_call.arguments.insert("dry_run".to_string(), Value::Bool(true));
                        match crate::symbols::handle_ast_patch(backend, &sim_call) {
                            Ok(res) => res,
                            Err(e) => ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("[ALERT: ERROR] {e}"),
                                }],
                                is_error: Some(true),
                            },
                        }
                    }
                }
                "ozy_apply" => {
                    let mut app_call = tool_call.clone();
                    app_call.arguments.insert("action".to_string(), Value::String("apply".to_string()));
                    app_call.arguments.insert("dry_run".to_string(), Value::Bool(false));
                    match crate::symbols::handle_ast_patch(backend, &app_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_patch" | "patch" => {
                    let action = tool_call.arguments.get("action").and_then(Value::as_str).unwrap_or("apply");
                    match action {
                        "simulate" => {
                            if tool_call.arguments.contains_key("target_symbol") {
                                match crate::symbols::handle_simulate_patch(backend, &tool_call) {
                                    Ok(res) => res,
                                    Err(e) => ToolCallResult {
                                        content: vec![ContentBlock {
                                            kind: "text",
                                            text: format!("[ALERT: ERROR] {e}"),
                                        }],
                                        is_error: Some(true),
                                    },
                                }
                            } else {
                                // Block/Diff level AST dry-run simulation
                                let mut dry_tool_call = tool_call.clone();
                                dry_tool_call.arguments.insert("dry_run".to_string(), Value::Bool(true));
                                match crate::symbols::handle_ast_patch(backend, &dry_tool_call) {
                                    Ok(res) => res,
                                    Err(e) => ToolCallResult {
                                        content: vec![ContentBlock {
                                            kind: "text",
                                            text: format!("[ALERT: ERROR] {e}"),
                                        }],
                                        is_error: Some(true),
                                    },
                                }
                            }
                        }
                        "replace_symbol" => {
                            match crate::symbols::handle_replace_symbol(backend, &tool_call) {
                                Ok(res) => res,
                                Err(e) => ToolCallResult {
                                    content: vec![ContentBlock {
                                        kind: "text",
                                        text: format!("[ALERT: ERROR] {e}"),
                                    }],
                                    is_error: Some(true),
                                },
                            }
                        }
                        _ => {
                            match crate::symbols::handle_ast_patch(backend, &tool_call) {
                                Ok(res) => res,
                                Err(e) => ToolCallResult {
                                    content: vec![ContentBlock {
                                        kind: "text",
                                        text: format!("[ALERT: ERROR] {e}"),
                                    }],
                                    is_error: Some(true),
                                },
                            }
                        }
                    }
                }
                "ozy_plan" | "plan" => {
                    match crate::unified::handle_ozy_plan(backend, &tool_call).await {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_read_blob" | "read_blob" => {
                    match crate::tools::handle_read_blob(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_ast_patch" | "ast_patch" => {
                    match crate::symbols::handle_ast_patch(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_replace_symbol" | "replace_symbol" | "ozymem_replace_symbol" => {
                    match crate::symbols::handle_replace_symbol(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_diagnostics_quick" | "diagnostics_quick" | "check_syntax" => {
                    match crate::symbols::handle_diagnostics_quick(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_search_literal" | "search_literal" => {
                    match crate::symbols::handle_search_literal(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_find_references" | "find_references" => {
                    match crate::symbols::handle_find_references(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_view_skeleton" | "view_skeleton" | "skeleton" => {
                    match crate::symbols::handle_view_skeleton(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                "ozy_simulate_patch" | "simulate_patch" => {
                    match crate::symbols::handle_simulate_patch(backend, &tool_call) {
                        Ok(res) => res,
                        Err(e) => ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: format!("[ALERT: ERROR] {e}"),
                            }],
                            is_error: Some(true),
                        },
                    }
                }
                _ => {
                    let delegate_res = if let Some(res) = handle_memory_tool(id.clone(), backend, &tool_call, notifier, subscribed).await? {
                        Some(res)
                    } else if let Some(res) = handle_git_tool(id.clone(), backend, &tool_call, notifier, subscribed).await? {
                        Some(res)
                    } else if let Some(res) = handle_unified_tool(id.clone(), backend, &tool_call, notifier, subscribed).await? {
                        Some(res)
                    } else if let Some(res) = handle_graph_tool(id.clone(), backend, &tool_call, notifier, subscribed).await? {
                        Some(res)
                    } else {
                        None
                    };

                    if let Some(mut resp) = delegate_res {
                        if let Some(ref mut res_val) = resp.result {
                            let project_path = backend.project_path();
                            crate::formatters::compact_json_value(res_val, project_path.as_deref());
                        }
                        return Ok(Some(resp));
                    } else {
                        return Ok(Some(error_response(id, -32601, "Unknown tool")));
                    }
                }
            };

            let project_path = backend.project_path();
            // Never re-compact blob reads: the caller explicitly requested a bounded blob page.
            if !matches!(tool_call.name.as_str(), "ozy_read_blob" | "read_blob") {
                crate::formatters::compact_tool_output(&mut result.content, project_path.as_deref());
            }

            Some(ok_response(id, serde_json::to_value(result)?))
        }
        "resources/list" => return handle_resources_list(backend, id, &request).await,
        "resources/read" => return handle_resources_read(backend, id, &request).await,
        "resources/templates/list" => return handle_resource_templates(id),
        "resources/subscribe" => return handle_resource_subscribe(id, &request, subscribed),
        "resources/unsubscribe" => return handle_resource_unsubscribe(id, &request, subscribed),
        "completion/complete" | "completions/complete" => return handle_completion_complete(backend, id, &request),
        "prompts/list" => return handle_prompts_list(id),
        "prompts/get" => return handle_prompts_get(backend, id, &request).await,
        _ => Some(error_response(id, -32601, "Method not found")),
    };

    Ok(response)
}
