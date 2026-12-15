use ozymem_core::graph_backend::GraphBackend;
use ozymem_core::mcp_common::{self, ContentBlock, ToolCallResult};
use ozymem_core::McpBackend;
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use crate::doctor::build_code_doctor_report;
use crate::formatters::{build_architecture_report, get_last_commit, build_ozy_project_context, build_ozy_task_context, format_file_context_enriched, format_impact, format_lessons_list, format_summary};
use crate::projects::handle_ozy_project_readonly;
use crate::state::{error_response, ok_response, resolve_project_root, Notifier};

fn truncate_alert_text(text: &str, max_chars: usize) -> String {
    if text.len() <= max_chars {
        return text.to_string();
    }
    let mut cut = max_chars.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}\n...[alert truncated]", &text[..cut])
}

/// Shared preventive-alert block for canonical exploration/refactor flows.
/// Wires gotchas, amygdala reflexes and one procedural playbook into a bounded prefix.
pub(crate) fn attach_project_alerts(
    backend: &GraphBackend,
    file_path: &str,
    base_text: String,
    max_tokens: usize,
) -> String {
    let mut alerts = String::new();
    if let Some(gotchas_alert) = backend.format_applicable_gotchas_alert(file_path) {
        alerts.push_str(&gotchas_alert);
    }
    if let Ok(reflexes) = backend.get_amygdala_reflexes_for_file(file_path) {
        let active: Vec<_> = reflexes.into_iter().filter(|r| r.threat_score >= 0.70).take(3).collect();
        if !active.is_empty() {
            if !alerts.is_empty() {
                alerts.push_str("\n\n");
            }
            alerts.push_str("[ALERT: AMYGDALA_REFLEX - HIGH_FRAGILITY]\n");
            for reflex in active {
                let symbol_label = if reflex.symbol_name.trim().is_empty() {
                    "file-level"
                } else {
                    &reflex.symbol_name
                };
                alerts.push_str(&format!(
                    "- Symbol: '{}' | Threat Score: {:.2} (Occurrences: {})\n  Pain Trigger: {}\n  Antidote Directive: {}\n",
                    symbol_label, reflex.threat_score, reflex.occurrences, reflex.pain_trigger, reflex.antidote_directive
                ));
            }
        }
    }
    if let Ok(habits) = backend.get_procedural_habits_for_file(file_path) {
        if let Some(habit) = habits
            .into_iter()
            .find(|h| h.confidence >= 0.70 && !h.subsequent_files.is_empty())
        {
            if !alerts.is_empty() {
                alerts.push_str("\n\n");
            }
            alerts.push_str(&format!(
                "[PROCEDURAL_PLAYBOOK_DETECTED (Confidence: {:.0}% | Occurrences: {})]\nWhen modifying '{}', this repository follows the sequential workflow:\n1. {} (Current)\n",
                habit.confidence * 100.0,
                habit.occurrences,
                file_path,
                file_path
            ));
            for (idx, sub_file) in habit.subsequent_files.iter().take(6).enumerate() {
                alerts.push_str(&format!("{}. {} (Pending)\n", idx + 2, sub_file));
            }
        }
    }
    if alerts.is_empty() {
        return base_text;
    }
    let alerts = truncate_alert_text(&alerts, max_tokens.max(128).saturating_mul(4));
    format!("{}\n\n{}", alerts, base_text)
}

pub async fn handle_unified_tool(
    id: Value,
    backend: &GraphBackend,
    tool_call: &mcp_common::ToolCallParams,
    notifier: Option<&Notifier>,
    _subscribed: Option<&Arc<Mutex<HashSet<String>>>>,
) -> anyhow::Result<Option<mcp_common::JsonRpcResponse>> {
    let res = match tool_call.name.as_str() {
                    "search" => {
                        
                        let gb = backend;
                        gb.reload_if_stale();
                        let query = tool_call
                            .arguments
                            .get("query")
                            .and_then(Value::as_str)
                            .ok_or_else(|| anyhow::anyhow!("missing query"))?;
                        let scope = tool_call.arguments.get("scope").and_then(Value::as_str);
                        let mode = tool_call.arguments.get("mode").and_then(Value::as_str);
                        let limit = tool_call
                            .arguments
                            .get("limit")
                            .and_then(Value::as_u64)
                            .unwrap_or(20) as usize;

                        let res: Vec<ozymem_core::graph_backend::UnifiedSearchResult> = gb.unified_search(query, scope, mode, limit).await?;
                        let body = serde_json::to_string_pretty(&res)?;
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: body,
                            }],
                            is_error: None,
                        }
                    }
                    "context" => {
                        
                        let gb = backend;
                        gb.reload_if_stale();
                        let file_path = tool_call
                            .arguments
                            .get("file_path")
                            .and_then(Value::as_str)
                            .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                        let ctx = gb.get_file_context(file_path).await?;
                        let history: Vec<String> = gb.get_historical_engram_solutions(file_path).await?;
                        let neighbor_info = gb.get_graph_neighbors(file_path).await.ok();
                        let last_git = get_last_commit(file_path).await;

                        let mut body = format_file_context_enriched(
                            ctx.as_ref(),
                            file_path,
                            &history,
                            neighbor_info.as_ref(),
                            last_git.as_deref(),
                        );
                        if let Some(gotchas_alert) = gb.format_applicable_gotchas_alert(file_path) {
                            body = format!("{}\n\n{}", gotchas_alert, body);
                        }
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: body,
                            }],
                            is_error: None,
                        }
                    }
                    "impact" => {
                        
                        let gb = backend;
                        gb.reload_if_stale();
                        let file_path = tool_call
                            .arguments
                            .get("file_path")
                            .and_then(Value::as_str)
                            .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                        let depth = tool_call
                            .arguments
                            .get("depth")
                            .and_then(Value::as_u64)
                            .unwrap_or(3) as u32;

                        let impacts = gb.analyze_impact(file_path, depth);
                        let body = format_impact(&impacts, file_path);
                        ToolCallResult {
                            content: vec![ContentBlock {
                                kind: "text",
                                text: body,
                            }],
                            is_error: None,
                        }
                    }
                "ozy_context" => {
                    backend.reload_if_stale();
                    let action = tool_call
                        .arguments
                        .get("action")
                        .and_then(Value::as_str)
                        .or_else(|| {
                            if tool_call.arguments.get("file_path").is_some() {
                                Some("file")
                            } else if tool_call.arguments.get("project_name").is_some()
                                || tool_call.arguments.get("project_id").is_some()
                                || tool_call.arguments.get("project").is_some()
                            {
                                Some("project")
                            } else {
                                None
                            }
                        })
                        .unwrap_or("task");
                    match action {
                        "summary" => {
                            let subpath = tool_call
                                .arguments
                                .get("subpath")
                                .or_else(|| tool_call.arguments.get("scope"))
                                .and_then(Value::as_str);
                            let summary = if let Some(sub) = subpath {
                                backend.get_subpath_graph_summary(sub)?
                            } else {
                                backend.get_graph_summary().await?
                            };
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format_summary(&summary),
                                }],
                                is_error: None,
                            }
                        }
                        "files" => {
                            let files = backend.list_all_files()?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!(
                                        "Indexed files ({}):\n\n{}",
                                        files.len(),
                                        files.join("\n")
                                    ),
                                }],
                                is_error: None,
                            }
                        }
                        "recent" => {
                            let limit = tool_call
                                .arguments
                                .get("limit")
                                .and_then(Value::as_u64)
                                .unwrap_or(20) as usize;
                            let results = backend.recent_lessons(None, limit).await?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format_lessons_list(&results),
                                }],
                                is_error: None,
                            }
                        }
                        "file" => {
                            let file_path = tool_call
                                .arguments
                                .get("file_path")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                            let lod = tool_call
                                .arguments
                                .get("lod")
                                .and_then(Value::as_str)
                                .unwrap_or("contracts");
                            let ctx = backend.get_file_context(file_path).await?;
                            let history =
                                backend.get_historical_engram_solutions(file_path).await?;
                            let neighbors = backend.get_graph_neighbors(file_path).await.ok();
                            let last_git = get_last_commit(file_path).await;
                            let mut base_text = format_file_context_enriched(
                                ctx.as_ref(),
                                file_path,
                                &history,
                                neighbors.as_ref(),
                                last_git.as_deref(),
                            );
                            if let Some(gotchas_alert) = backend.format_applicable_gotchas_alert(file_path) {
                                base_text = format!("{}\n\n{}", gotchas_alert, base_text);
                            }

                            if let Ok(reflexes) = backend.get_amygdala_reflexes_for_file(file_path) {
                                let active: Vec<_> = reflexes.into_iter().filter(|r| r.threat_score >= 0.70).collect();
                                if !active.is_empty() {
                                    let mut alert = String::from("[ALERT: AMYGDALA_REFLEX - HIGH_FRAGILITY]\n");
                                    for reflex in active {
                                        let symbol_label = if reflex.symbol_name.trim().is_empty() {
                                            "file-level"
                                        } else {
                                            &reflex.symbol_name
                                        };
                                        alert.push_str(&format!(
                                            "• Symbol: '{}' | Threat Score: {:.2} (Occurrences: {})\n  Pain Trigger: {}\n  Antidote Directive: {}\n",
                                            symbol_label, reflex.threat_score, reflex.occurrences, reflex.pain_trigger, reflex.antidote_directive
                                        ));
                                    }
                                    alert.push_str("──────────────────────────────────────────────────────────────────────────────");
                                    base_text = format!("{}\n\n{}", alert, base_text);
                                }
                            }

                            if let Ok(habits) = backend.get_procedural_habits_for_file(file_path) {
                                let active_habits: Vec<_> = habits.into_iter().filter(|h| h.confidence >= 0.70 && !h.subsequent_files.is_empty()).collect();
                                if let Some(habit) = active_habits.first() {
                                    let mut playbook = format!(
                                        "[PROCEDURAL_PLAYBOOK_DETECTED (Confidence: {:.0}% | Occurrences: {})]\nWhen modifying '{}', this repository follows the sequential workflow:\n1. {} (Current)\n",
                                        habit.confidence * 100.0,
                                        habit.occurrences,
                                        file_path,
                                        file_path
                                    );
                                    for (idx, sub_file) in habit.subsequent_files.iter().enumerate() {
                                        playbook.push_str(&format!("{}. {} (Pending)\n", idx + 2, sub_file));
                                    }
                                    playbook.push_str("──────────────────────────────────────────────────────────────────────────────");
                                    base_text = format!("{}\n\n{}", playbook, base_text);
                                }
                            }

                            let resolved = backend.resolve_target_path(file_path).unwrap_or_else(|| file_path.to_string());
                            let path_obj = std::path::Path::new(&resolved);
                            let effective = if path_obj.exists() {
                                path_obj.to_path_buf()
                            } else if let Some(root) = backend.project_path() {
                                std::path::Path::new(&root).join(&resolved)
                            } else {
                                std::path::PathBuf::from(&resolved)
                            };

                            let text = match lod {
                                "macro" => format!("[LOD 0: MACRO CONTEXT]\n{}\n", base_text),
                                "full" => {
                                    let full_code = std::fs::read_to_string(&effective).unwrap_or_default();
                                    format!("[LOD 2: FULL SOURCE CONTEXT]\n{}\n\n=== SOURCE CODE ===\n{}", base_text, full_code)
                                }
                                _ => {
                                    let source = std::fs::read_to_string(&effective).unwrap_or_default();
                                    let lang = ozymem_parser::SupportedLanguage::from_path(&effective);
                                    let report = ozymem_parser::generate_skeleton_cached(&resolved, lang, &source);
                                    format!(
                                        "[LOD 1: CONTRACTS / SKELETON (Saved {:.1}% lines)]\n{}\n\n=== CONTRACTS SKELETON ===\n{}",
                                        report.reduction_percentage, base_text, report.skeleton_code
                                    )
                                }
                            };

                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text,
                                }],
                                is_error: None,
                            }
                        }
                        "project" => {
                            let mut project_name_resolved = tool_call
                                .arguments
                                .get("project_name")
                                .or_else(|| tool_call.arguments.get("project"))
                                .and_then(Value::as_str)
                                .map(|s| s.to_string());

                            if project_name_resolved.is_none() {
                                if let Some(id_val) = tool_call.arguments.get("project_id").and_then(Value::as_i64) {
                                    if let Ok(reg) = ozymem_core::registry::ProjectRegistry::open() {
                                        if let Ok(projects) = reg.list_projects() {
                                            if let Some(p) = projects.into_iter().find(|p| p.id == id_val) {
                                                project_name_resolved = Some(p.name);
                                            }
                                        }
                                    }
                                }
                            }
                            let project_name = project_name_resolved.as_deref();
                            let query = tool_call.arguments.get("query").and_then(Value::as_str);
                            let limit = tool_call
                                .arguments
                                .get("limit")
                                .and_then(Value::as_u64)
                                .unwrap_or(10) as usize;
                            let max_tokens = tool_call
                                .arguments
                                .get("max_tokens")
                                .and_then(Value::as_u64)
                                .unwrap_or(4000)
                                as usize;
                            let body =
                                build_ozy_project_context(project_name, query, limit, max_tokens)
                                    .await?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: body,
                                }],
                                is_error: None,
                            }
                        }
                        _ => {
                            let query = tool_call
                                .arguments
                                .get("query")
                                .and_then(Value::as_str)
                                .unwrap_or("project context");
                            let max_tokens = tool_call
                                .arguments
                                .get("max_tokens")
                                .and_then(Value::as_u64)
                                .unwrap_or(4000)
                                as usize;
                            let verbose = tool_call
                                .arguments
                                .get("verbose")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let body =
                                build_ozy_task_context(backend, query, max_tokens, verbose).await?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: body,
                                }],
                                is_error: None,
                            }
                        }
                    }
                }
                "ozy_graph" => {
                    backend.reload_if_stale();
                    let action = tool_call
                        .arguments
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("summary");
                    let body = match action {
                        "neighbors" => {
                            let file_path = tool_call
                                .arguments
                                .get("file_path")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                            let info = backend.get_graph_neighbors(file_path).await?;
                            serde_json::to_string_pretty(&info)?
                        }
                        "incoming" | "incoming_dependencies" => {
                            let file_path = tool_call
                                .arguments
                                .get("file_path")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                            let depth = tool_call
                                .arguments
                                .get("depth")
                                .and_then(Value::as_u64)
                                .unwrap_or(1) as usize;
                            let deps = backend.get_incoming_dependencies_detailed(file_path, depth);
                            serde_json::to_string_pretty(&deps)?
                        }
                        "impact" => {
                            let file_path = tool_call
                                .arguments
                                .get("file_path")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                            let depth = tool_call
                                .arguments
                                .get("depth")
                                .and_then(Value::as_u64)
                                .unwrap_or(3) as u32;
                            format_impact(&backend.analyze_impact(file_path, depth), file_path)
                        }
                        "path" => {
                            let from = tool_call
                                .arguments
                                .get("from")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing from"))?;
                            let to = tool_call
                                .arguments
                                .get("to")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing to"))?;
                            serde_json::to_string_pretty(
                                &backend.find_graph_path(
                                    from,
                                    to,
                                    tool_call
                                        .arguments
                                        .get("max_paths")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(1) as usize,
                                    tool_call
                                        .arguments
                                        .get("max_hops")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(10) as usize,
                                ),
                            )?
                        }
                        "architecture_report" => {
                            let scope = tool_call.arguments.get("scope").and_then(Value::as_str);
                            build_architecture_report(backend, scope).await?
                        }
                        "memory_neighborhood" | "neighborhood" => {
                            let entity_type_str = tool_call
                                .arguments
                                .get("entity_type")
                                .and_then(Value::as_str)
                                .unwrap_or("file");
                            let entity_type = entity_type_str
                                .parse::<ozymem_core::graph_backend::types::GraphEntityType>()
                                .unwrap_or(ozymem_core::graph_backend::types::GraphEntityType::File);
                            let entity_id = tool_call
                                .arguments
                                .get("entity_id")
                                .or_else(|| tool_call.arguments.get("file_path"))
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing entity_id or file_path"))?;
                            let depth = tool_call
                                .arguments
                                .get("depth")
                                .or_else(|| tool_call.arguments.get("max_depth"))
                                .and_then(Value::as_u64)
                                .unwrap_or(2) as usize;
                            let neighborhood = backend.get_memory_neighborhood(&entity_type, entity_id, depth)?;
                            if tool_call.arguments.get("format").and_then(Value::as_str) == Some("json") {
                                serde_json::to_string_pretty(&neighborhood)?
                            } else {
                                crate::formatters::format_memory_neighborhood(&entity_type, entity_id, &neighborhood)
                            }
                        }
                        "api_routes" => {
                            let file_path = tool_call.arguments.get("file_path").and_then(Value::as_str);
                            let routes = backend.map_api_routes(file_path)?;
                            serde_json::to_string_pretty(&routes)?
                        }
                        "endpoint_dependents" | "endpoint_impact" => {
                            let endpoint = tool_call
                                .arguments
                                .get("endpoint")
                                .or_else(|| tool_call.arguments.get("file_path"))
                                .or_else(|| tool_call.arguments.get("entity_id"))
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing endpoint parameter for endpoint_dependents"))?;
                            let report = backend.get_endpoint_dependents(endpoint)?;
                            if tool_call.arguments.get("format").and_then(Value::as_str) == Some("json") {
                                serde_json::to_string_pretty(&report)?
                            } else {
                                crate::formatters::format_endpoint_dependents(&report)
                            }
                        }
                        "table_lineage" | "table_impact" => {
                            let table = tool_call
                                .arguments
                                .get("table")
                                .or_else(|| tool_call.arguments.get("entity_id"))
                                .or_else(|| tool_call.arguments.get("file_path"))
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing table parameter for table_lineage"))?;
                            let report = backend.get_table_lineage(table)?;
                            if tool_call.arguments.get("format").and_then(Value::as_str) == Some("json") {
                                serde_json::to_string_pretty(&report)?
                            } else {
                                crate::formatters::format_table_lineage(&report)
                            }
                        }
                        "render_mermaid" | "mermaid" => {
                            let module = tool_call.arguments.get("module").and_then(Value::as_str);
                            backend.render_mermaid_memory_graph(module)?
                        }
                        "impact_mermaid" => {
                            let file_path = tool_call
                                .arguments
                                .get("file_path")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing file_path for impact_mermaid"))?;
                            let max_hops = tool_call
                                .arguments
                                .get("max_hops")
                                .and_then(Value::as_u64)
                                .unwrap_or(2) as usize;
                            let diagram = backend.render_mermaid_impact_graph(file_path, max_hops)?;
                            // Wrap in markdown fences for immediate rendering in MCP clients
                            format!("```mermaid\n{}\n```", diagram)
                        }
                        _ => {
                            let subpath = tool_call
                                .arguments
                                .get("subpath")
                                .or_else(|| tool_call.arguments.get("scope"))
                                .and_then(Value::as_str);
                            let summary = if let Some(sub) = subpath {
                                backend.get_subpath_graph_summary(sub)?
                            } else {
                                backend.get_graph_summary().await?
                            };
                            format_summary(&summary)
                        }
                    };
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: body,
                        }],
                        is_error: None,
                    }
                }
                "ozy_code_doctor" => {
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
                        build_code_doctor_report(backend, scope, min_lines, max_findings).await?;
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: report,
                        }],
                        is_error: None,
                    }
                }
                "ozy_project" => {
                    let action = tool_call
                        .arguments
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("list");
                    match action {
                        "refresh" => {
                            let project_path = tool_call
                                .arguments
                                .get("project_path")
                                .and_then(Value::as_str)
                                .map(|s| s.to_string())
                                .or_else(|| backend.project_path());
                            let resolved = resolve_project_root(project_path, None)
                                .map_err(|m| anyhow::anyhow!(m))?;
                            let resolved_str = resolved.to_string_lossy().to_string();
                            backend.full_scan(&resolved_str, None)?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!(
                                        "Project index refreshed for {}",
                                        resolved.display()
                                    ),
                                }],
                                is_error: None,
                            }
                        }
                        "create_ignore" => {
                            let patterns = match tool_call
                                .arguments
                                .get("patterns")
                                .and_then(Value::as_array)
                            {
                                Some(arr) => arr
                                    .iter()
                                    .filter_map(|v| v.as_str().map(String::from))
                                    .collect::<Vec<_>>(),
                                None => {
                                    return Ok(Some(error_response(
                                        id,
                                        -32602,
                                        "Missing required parameter: patterns",
                                    )));
                                }
                            };
                            if patterns.is_empty() {
                                return Ok(Some(error_response(
                                    id,
                                    -32602,
                                    "patterns must not be empty",
                                )));
                            }
                            let explicit_path = tool_call
                                .arguments
                                .get("project_path")
                                .and_then(Value::as_str)
                                .map(|s| s.to_string());
                            let resolved = match resolve_project_root(explicit_path.clone(), None) {
                                Ok(p) => p,
                                Err(_) if explicit_path.is_none() => match backend.project_path() {
                                    Some(p) => PathBuf::from(p),
                                    None => {
                                        return Ok(Some(error_response(
                                            id,
                                            -32602,
                                            "No project path set. Provide project_path or ensure initialize was sent with workspaceFolders.",
                                        )));
                                    }
                                },
                                Err(msg) => return Ok(Some(error_response(id, -32602, &msg))),
                            };
                            let ozymemignore_path = resolved.join(".ozymignore");
                            let mut existing = Vec::new();
                            if ozymemignore_path.exists() {
                                if let Ok(content) = std::fs::read_to_string(&ozymemignore_path) {
                                    for line in content.lines() {
                                        let t = line.trim();
                                        if !t.is_empty() && !t.starts_with('#') {
                                            existing.push(t.to_string());
                                        }
                                    }
                                }
                            }
                            let mut added = Vec::new();
                            for p in &patterns {
                                if !existing.contains(p) {
                                    existing.push(p.clone());
                                    added.push(p.clone());
                                }
                            }
                            let mut content = String::from(
                                "# OzyMem ignore patterns\n# Lines starting with # are comments\n\n",
                            );
                            for p in &existing {
                                content.push_str(p);
                                content.push('\n');
                            }
                            std::fs::write(&ozymemignore_path, content)?;
                            let resolved_str = resolved.to_string_lossy().to_string();
                            let progress = tool_call.arguments.get("_meta").and_then(|m| m.get("progressToken"));
                            backend.full_scan(
                                &resolved_str,
                                Some(&|processed, total| {
                                    if let Some(n) = notifier {
                                        if let Some(pt) = progress {
                                            n.progress(pt, processed, Some(total));
                                        }
                                    }
                                }),
                            )?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!(
                                        "Created/updated .ozymignore at {}.\n  Total patterns: {}\n  Newly added: {}\n  The project has been re-scanned ignoring these patterns.",
                                        ozymemignore_path.display(),
                                        existing.len(),
                                        if added.is_empty() {
                                            "none (all already present)".to_string()
                                        } else {
                                            added.join(", ")
                                        },
                                    ),
                                }],
                                is_error: None,
                            }
                        }
                        _ => handle_ozy_project_readonly(tool_call).await?,
                    }
                }
        _ => return Ok(None),
    };
    let mut res = res;
    crate::formatters::compact_tool_output(&mut res.content, backend.project_path().as_deref());
    Ok(Some(ok_response(id, serde_json::to_value(res)?)))
}

pub async fn handle_ozy_plan(
    backend: &GraphBackend,
    tool_call: &mcp_common::ToolCallParams,
) -> anyhow::Result<ToolCallResult> {
    let goal = tool_call
        .arguments
        .get("goal")
        .or_else(|| tool_call.arguments.get("query"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("[ALERT: BAD_REQUEST] 'goal' es requerido para ozy_plan."))?;

    let max_tokens = tool_call
        .arguments
        .get("max_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(4000) as usize;

    let brain_report = match crate::brain::handle_ozy_brain(backend, tool_call, "plan").await {
        Ok(r) => r,
        Err(e) => format!("[ALERT: BRAIN_FALLBACK] Could not execute brain planner: {e}"),
    };

    // Detect root & filter external paths
    let root_opt = backend.project_path();
    let norm_root_opt = root_opt.as_ref().map(|r| r.replace('\\', "/").to_lowercase());

    // Determine target/affected files
    let mut affected_files = Vec::new();
    if let Some(fp) = tool_call.arguments.get("file_path").and_then(Value::as_str) {
        affected_files.push(fp.to_string());
    }
    if let Some(files_arr) = tool_call.arguments.get("files").and_then(Value::as_array) {
        for f in files_arr.iter().filter_map(Value::as_str) {
            if !affected_files.contains(&f.to_string()) {
                affected_files.push(f.to_string());
            }
        }
    }

    // Expand blast radius using analyze_impact
    let mut all_affected = affected_files.clone();
    for f in &affected_files {
        let impacts = backend.analyze_impact(f, 2);
        for imp in impacts {
            if !all_affected.contains(&imp.file_path) {
                all_affected.push(imp.file_path);
            }
        }
    }

    // Fallback: search unified search if no affected files specified
    if all_affected.is_empty() {
        if let Ok(search_res) = backend.unified_search(goal, None, None, 6).await {
            for res in search_res {
                if !all_affected.contains(&res.path) {
                    all_affected.push(res.path);
                }
            }
        }
    }

    // Filter out any path that belongs to another repository
    if let Some(ref norm_root) = norm_root_opt {
        all_affected.retain(|p| {
            let norm_p = p.replace('\\', "/").to_lowercase();
            let is_abs = norm_p.starts_with('/') || (norm_p.len() > 2 && norm_p.as_bytes()[1] == b':');
            !is_abs || norm_p.starts_with(norm_root)
        });
    }

    let mut final_text = brain_report;

    // Enrich with compact AST contracts & 1-hop direct callers for top 3 matched files
    if !all_affected.is_empty() {
        let mut contract_notes = String::new();
        for f in all_affected.iter().take(3) {
            if let Ok(Some(ctx)) = backend.get_file_context(f).await {
                let callers = backend.analyze_impact(f, 1).len();
                let fns: Vec<String> = ctx
                    .functions
                    .iter()
                    .take(6)
                    .map(|func| format!("{}(L{}-{})", func.name, func.start_line, func.end_line))
                    .collect();
                let rel = norm_root_opt
                    .as_ref()
                    .and_then(|r| {
                        let nf = f.replace('\\', "/");
                        if nf.to_lowercase().starts_with(r) {
                            Some(nf[r.len()..].trim_start_matches('/').to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| f.clone());
                contract_notes.push_str(&format!("- `{}` ({} direct callers): {}\n", rel, callers, if fns.is_empty() { "no AST symbols".to_string() } else { fns.join(", ") }));
            }
        }
        if !contract_notes.is_empty() {
            final_text.push_str("\n### Key Contracts & Direct Callers\n");
            final_text.push_str(&contract_notes);
        }
    }

    // Only emit heavy multi-agent JSON partition when explicitly requested
    let multi_agent = tool_call
        .arguments
        .get("multi_agent")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if multi_agent {
        let all_files = backend.list_all_files().unwrap_or_default();
        let mut detected_set = std::collections::BTreeSet::new();
        for f in &all_files {
            detected_set.insert(crate::formatters::extract_domain_with_root(f, root_opt.as_deref()));
        }
        let domains_detected: Vec<String> = detected_set.into_iter().collect();

        let mut domain_to_files: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
        for f in &all_affected {
            let dom = crate::formatters::extract_domain_with_root(f, root_opt.as_deref());
            domain_to_files.entry(dom).or_default().push(f.clone());
        }
        if domain_to_files.is_empty() {
            domain_to_files.insert("root".to_string(), Vec::new());
        }
        let domains_affected: Vec<String> = domain_to_files.keys().cloned().collect();
        let subagent_tasks: Vec<Value> = domain_to_files
            .into_iter()
            .map(|(domain, files)| {
                serde_json::json!({
                    "domain": domain,
                    "files": files,
                    "prompt": format!(
                        "Orchestrate implementation in domain '{}' for goal: '{}'. Inspect AST contracts via ozy_explore, simulate/apply patches via ozy_refactor, and run domain tests.",
                        domain, goal
                    )
                })
            })
            .collect();

        let partition_json = serde_json::json!({
            "domains_detected": domains_detected,
            "domains_affected": domains_affected,
            "subagent_tasks": subagent_tasks
        });
        final_text.push_str("\n\n=== OZY MULTI-AGENT DOMAIN PARTITION ===\n```json\n");
        final_text.push_str(&serde_json::to_string_pretty(&partition_json)?);
        final_text.push_str("\n```\n");
    }

    if all_affected.is_empty() {
        let root_label = root_opt.unwrap_or_else(|| "unknown".to_string());
        if !final_text.contains("NO_TARGETS_FOUND") {
            final_text.push_str(&format!(
                "\n> [ALERT: NO_TARGETS_FOUND] No se identificaron archivos objetivo en {} (root={}). Usa ozy_explore(action='task', query=goal) o pasa file_path.\n",
                goal, root_label
            ));
        } else {
            final_text.push_str(&format!("\n> Root analizado: {} (sin archivos objetivo).\n", root_label));
        }
    }
    let final_text = crate::brain::truncate_to_token_budget(final_text, max_tokens);

    Ok(ToolCallResult {
        content: vec![ContentBlock {
            kind: "text",
            text: final_text,
        }],
        is_error: None,
    })
}

