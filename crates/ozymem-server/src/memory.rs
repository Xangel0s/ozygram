use ozymem_core::graph_backend::GraphBackend;
use ozymem_core::mcp_common::{self, ContentBlock, ToolCallResult};
use ozymem_core::McpBackend;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use crate::formatters::{format_lessons_list, format_observations_list};
use crate::state::{error_response, notify_subscribed, ok_response, Notifier};

fn clip_text(value: &str, max_chars: usize) -> String {
    let mut out: String = value.chars().take(max_chars).collect();
    if value.chars().count() > max_chars {
        out.push_str("...");
    }
    out.replace(['\r', '\n'], " ")
}

pub async fn handle_memory_tool(
    id: Value,
    backend: &GraphBackend,
    tool_call: &mcp_common::ToolCallParams,
    notifier: Option<&Notifier>,
    subscribed: Option<&Arc<Mutex<HashSet<String>>>>,
) -> anyhow::Result<Option<mcp_common::JsonRpcResponse>> {
    let res = match tool_call.name.as_str() {
                    "memory" => {
                        
                        let gb = backend;
                        gb.reload_if_stale();
                        let action = tool_call
                            .arguments
                            .get("action")
                            .and_then(Value::as_str)
                            .unwrap_or("search");
                        let kind = tool_call
                            .arguments
                            .get("kind")
                            .and_then(Value::as_str)
                            .unwrap_or("lesson");
                        if action == "record" {
                            let file_path = tool_call
                                .arguments
                                .get("file_path")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let error_context = tool_call
                                .arguments
                                .get("error_context")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let solution = tool_call
                                .arguments
                                .get("solution")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            gb.record_entry(file_path, None, error_context, solution, kind)
                                .await?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!(
                                        "Record [{kind}] saved successfully for {file_path}"
                                    ),
                                }],
                                is_error: None,
                            }
                        } else {
                            let query = tool_call
                                .arguments
                                .get("query")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let res: Vec<ozymem_core::graph_backend::LessonEntry> = gb.search_lessons(query, Some(kind), 20).await?;
                            let body = serde_json::to_string_pretty(&res)?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: body,
                                }],
                                is_error: None,
                            }
                        }
                    }
                "ozy_memory" => {
                    let action = tool_call
                        .arguments
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("search");
                    let kind = tool_call
                        .arguments
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("lesson");
                    match action {
                        "session_start" => {
                            let session_id = tool_call
                                .arguments
                                .get("session_id")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing session_id"))?;
                            let project = tool_call
                                .arguments
                                .get("project")
                                .and_then(Value::as_str)
                                .unwrap_or("default");
                            let directory = tool_call
                                .arguments
                                .get("directory")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            backend.memory_session_start(session_id, project, directory)?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("Session started: {session_id} ({project})"),
                                }],
                                is_error: None,
                            }
                        }
                        "session_end" => {
                            let session_id = tool_call
                                .arguments
                                .get("session_id")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing session_id"))?;
                            let summary =
                                tool_call.arguments.get("content").and_then(Value::as_str);
                            backend.memory_session_end(session_id, summary)?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("Session completed: {session_id}"),
                                }],
                                is_error: None,
                            }
                        }
                        "save" => {
                            let session_id = tool_call
                                .arguments
                                .get("session_id")
                                .and_then(Value::as_str)
                                .unwrap_or("manual");
                            let content_owned: String;
                            let content = match tool_call.arguments.get("content") {
                                Some(Value::String(s)) => s.as_str(),
                                Some(val) => {
                                    content_owned = serde_json::to_string_pretty(val).unwrap_or_else(|_| val.to_string());
                                    &content_owned
                                }
                                None => {
                                    if let Some(val) = tool_call.arguments.get("data")
                                        .or_else(|| tool_call.arguments.get("body"))
                                        .or_else(|| tool_call.arguments.get("text"))
                                    {
                                        if let Some(s) = val.as_str() {
                                            s
                                        } else {
                                            content_owned = serde_json::to_string_pretty(val).unwrap_or_else(|_| val.to_string());
                                            &content_owned
                                        }
                                    } else {
                                        return Err(anyhow::anyhow!("missing content"));
                                    }
                                }
                            };
                            let title_owned: String;
                            let title = match tool_call.arguments.get("title").and_then(Value::as_str) {
                                Some(t) if !t.trim().is_empty() => t,
                                _ => {
                                    if let Some(topic) = tool_call.arguments.get("topic_key").and_then(Value::as_str) {
                                        topic
                                    } else {
                                        let first_line = content.lines().next().unwrap_or("Untitled Memory").trim();
                                        title_owned = first_line.chars().take(60).collect();
                                        if title_owned.is_empty() {
                                            "Untitled Memory"
                                        } else {
                                            &title_owned
                                        }
                                    }
                                }
                            };
                            let project =
                                tool_call.arguments.get("project").and_then(Value::as_str);
                            let scope = tool_call.arguments.get("scope").and_then(Value::as_str);
                            let topic_key =
                                tool_call.arguments.get("topic_key").and_then(Value::as_str);
                            backend.memory_session_start(
                                session_id,
                                project.unwrap_or("default"),
                                "",
                            )?;
                            let obs = backend.save_observation(
                                session_id,
                                kind,
                                title,
                                content,
                                project,
                                scope,
                                topic_key,
                                Some("ozy_memory"),
                            )?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!(
                                        "[STATUS: SAVED] #{} [{}] {}\ncontent: {}\nproject: {}/{} topic: {}",
                                        obs.id,
                                        obs.observation_type,
                                        obs.title,
                                        clip_text(&obs.content, 400),
                                        obs.project,
                                        obs.scope,
                                        obs.topic_key.as_deref().unwrap_or("-")
                                    ),
                                }],
                                is_error: None,
                            }
                        }
                        "get" => {
                            let id = tool_call
                                .arguments
                                .get("id")
                                .and_then(Value::as_i64)
                                .ok_or_else(|| anyhow::anyhow!("missing id"))?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format_observations_list(&[backend.get_observation(id)?]),
                                }],
                                is_error: None,
                            }
                        }
                        "timeline" => {
                            let id = tool_call
                                .arguments
                                .get("id")
                                .and_then(Value::as_i64)
                                .ok_or_else(|| anyhow::anyhow!("missing id"))?;
                            let before = tool_call
                                .arguments
                                .get("before")
                                .and_then(Value::as_u64)
                                .unwrap_or(5) as usize;
                            let after = tool_call
                                .arguments
                                .get("after")
                                .and_then(Value::as_u64)
                                .unwrap_or(5) as usize;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format_observations_list(
                                        &backend.observation_timeline(id, before, after)?,
                                    ),
                                }],
                                is_error: None,
                            }
                        }
                        "delete" => {
                            let id = tool_call
                                .arguments
                                .get("id")
                                .and_then(Value::as_i64)
                                .ok_or_else(|| anyhow::anyhow!("missing id"))?;
                            let deleted = backend.soft_delete_observation(id)?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("Observation {id} soft-deleted: {deleted}"),
                                }],
                                is_error: None,
                            }
                        }
                        "prompt" => {
                            let session_id = tool_call
                                .arguments
                                .get("session_id")
                                .and_then(Value::as_str)
                                .unwrap_or("manual");
                            let content_owned: String;
                            let content = match tool_call.arguments.get("content") {
                                Some(Value::String(s)) => s.as_str(),
                                Some(val) => {
                                    content_owned = serde_json::to_string_pretty(val).unwrap_or_else(|_| val.to_string());
                                    &content_owned
                                }
                                None => {
                                    if let Some(val) = tool_call.arguments.get("prompt")
                                        .or_else(|| tool_call.arguments.get("text"))
                                        .or_else(|| tool_call.arguments.get("data"))
                                    {
                                        if let Some(s) = val.as_str() {
                                            s
                                        } else {
                                            content_owned = serde_json::to_string_pretty(val).unwrap_or_else(|_| val.to_string());
                                            &content_owned
                                        }
                                    } else {
                                        return Err(anyhow::anyhow!("missing content"));
                                    }
                                }
                            };
                            let project =
                                tool_call.arguments.get("project").and_then(Value::as_str);
                            backend.memory_session_start(
                                session_id,
                                project.unwrap_or("default"),
                                "",
                            )?;
                            let id = backend.save_user_prompt(session_id, content, project)?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("Prompt saved: {id}"),
                                }],
                                is_error: None,
                            }
                        }
                        "passive" => {
                            let session_id = tool_call
                                .arguments
                                .get("session_id")
                                .and_then(Value::as_str)
                                .unwrap_or("manual");
                            let content_owned: String;
                            let content = match tool_call.arguments.get("content") {
                                Some(Value::String(s)) => s.as_str(),
                                Some(val) => {
                                    content_owned = serde_json::to_string_pretty(val).unwrap_or_else(|_| val.to_string());
                                    &content_owned
                                }
                                None => {
                                    if let Some(val) = tool_call.arguments.get("data")
                                        .or_else(|| tool_call.arguments.get("body"))
                                        .or_else(|| tool_call.arguments.get("text"))
                                    {
                                        if let Some(s) = val.as_str() {
                                            s
                                        } else {
                                            content_owned = serde_json::to_string_pretty(val).unwrap_or_else(|_| val.to_string());
                                            &content_owned
                                        }
                                    } else {
                                        return Err(anyhow::anyhow!("missing content"));
                                    }
                                }
                            };
                            let project =
                                tool_call.arguments.get("project").and_then(Value::as_str);
                            backend.memory_session_start(
                                session_id,
                                project.unwrap_or("default"),
                                "",
                            )?;
                            let saved = backend.passive_capture(session_id, content, project)?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format_observations_list(&saved),
                                }],
                                is_error: None,
                            }
                        }
                        "record" => {
                            let file_path = tool_call
                                .arguments
                                .get("file_path")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                            let symbol_name = tool_call
                                .arguments
                                .get("symbol_name")
                                .and_then(Value::as_str);
                            let context = tool_call
                                .arguments
                                .get("context")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let content = tool_call
                                .arguments
                                .get("content")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            backend
                                .record_entry(file_path, symbol_name, context, content, kind)
                                .await?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("Recorded {kind} for {file_path}"),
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
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format_lessons_list(
                                        &backend.get_file_lessons(file_path).await?,
                                    ),
                                }],
                                is_error: None,
                            }
                        }
                        "symbol" => {
                            let file_path = tool_call
                                .arguments
                                .get("file_path")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                            let symbol_name = tool_call
                                .arguments
                                .get("symbol_name")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing symbol_name"))?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format_lessons_list(
                                        &backend.get_symbol_lessons(file_path, symbol_name).await?,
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
                                .unwrap_or(10) as usize;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format_lessons_list(
                                        &backend.recent_lessons(Some(kind), limit).await?,
                                    ),
                                }],
                                is_error: None,
                            }
                        }
                        "similar" => {
                            let query = tool_call
                                .arguments
                                .get("query")
                                .and_then(Value::as_str)
                                .ok_or_else(|| anyhow::anyhow!("missing query"))?;
                            let limit = tool_call
                                .arguments
                                .get("limit")
                                .and_then(Value::as_u64)
                                .unwrap_or(10) as usize;
                            let min_score = tool_call
                                .arguments
                                .get("min_score")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.5) as f32;
                            let results = backend.similar_lessons(query, limit, min_score)?;
                            let mut text = format!("Similar memories for {query}:\n");
                            for (i, sl) in results.iter().enumerate() {
                                text.push_str(&format!(
                                    "{}. [score {:.3}] [{}] {} :: {}\n   {}\n",
                                    i + 1,
                                    sl.score,
                                    sl.lesson.kind,
                                    sl.lesson.file_path,
                                    sl.lesson.symbol_name,
                                    sl.lesson.solution
                                ));
                            }
                            ToolCallResult {
                                content: vec![ContentBlock { kind: "text", text }],
                                is_error: None,
                            }
                        }
                        "sync_markdown" => {
                            let synced = backend.sync_markdown_memories_to_sqlite()?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("[STATUS: OK] Synchronized {synced} markdown memories from .ozy/memories to SQLite"),
                                }],
                                is_error: None,
                            }
                        }
                        "sync_all" => {
                            let adapters: Option<Vec<String>> = match tool_call.arguments.get("adapters") {
                                Some(Value::Array(items)) => Some(
                                    items
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .map(|s| s.to_string())
                                        .collect(),
                                ),
                                Some(Value::String(s)) => Some(
                                    s.split(',')
                                        .map(|part| part.trim().to_string())
                                        .filter(|part| !part.is_empty())
                                        .collect(),
                                ),
                                _ => None,
                            };
                            let report = backend.sync_all_memory(adapters.as_deref())?;
                            let text = serde_json::to_string_pretty(&report)?;
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text: format!("[STATUS: OK] Canonical memory sync\n{text}"),
                                }],
                                is_error: None,
                            }
                        }
                        "export_markdown" => {
                            let id = tool_call.arguments.get("id").and_then(Value::as_i64);
                            if let Some(lesson_id) = id {
                                let lesson = backend.get_lesson(lesson_id)?
                                    .ok_or_else(|| anyhow::anyhow!("Lesson with id {lesson_id} not found"))?;
                                let path = backend.export_lesson_to_markdown(&lesson)?;
                                ToolCallResult {
                                    content: vec![ContentBlock {
                                        kind: "text",
                                        text: format!("[STATUS: OK] Exported lesson #{lesson_id} to markdown: {}", path.to_string_lossy().replace('\\', "/")),
                                    }],
                                    is_error: None,
                                }
                            } else {
                                let limit = tool_call.arguments.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize;
                                let lessons = backend.recent_lessons(Some(kind), limit).await?;
                                let mut count = 0;
                                for l in &lessons {
                                    if backend.export_lesson_to_markdown(l).is_ok() {
                                        count += 1;
                                    }
                                }
                                ToolCallResult {
                                    content: vec![ContentBlock {
                                        kind: "text",
                                        text: format!("[STATUS: OK] Exported {count} lessons of kind '{kind}' to .ozy/memories/"),
                                    }],
                                    is_error: None,
                                }
                            }
                        }
                        "scan_markdown" => {
                            let memories = backend.scan_project_markdown_memories()?;
                            let text = if memories.is_empty() {
                                "[STATUS: EMPTY] No markdown memories found in .ozy/memories".to_string()
                            } else {
                                let mut out = format!("[STATUS: ACTIVE] Found {} markdown memories:\n", memories.len());
                                for m in &memories {
                                    let status_badge = m.metadata.status.as_deref().unwrap_or("ACTIVE").to_uppercase();
                                    out.push_str(&format!(
                                        "- [STATUS: {}] [{}] [{}] {} (file: {:?}, applies_to: {:?})\n",
                                        status_badge,
                                        m.metadata.kind.to_uppercase(),
                                        m.metadata.severity.as_deref().unwrap_or("MEDIUM").to_uppercase(),
                                        m.metadata.title,
                                        m.file_path,
                                        m.metadata.applies_to
                                    ));
                                }
                                out
                            };
                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text,
                                }],
                                is_error: None,
                            }
                        }
                        "export_git_notes" | "export_notes" => {
                            crate::git::handle_export_memory_notes(backend, tool_call).await?
                        }
                        "import_git_notes" | "import_notes" => {
                            crate::git::handle_import_memory_notes(backend, tool_call).await?
                        }
                        _ => {
                            let query = tool_call
                                .arguments
                                .get("query")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let limit = tool_call
                                .arguments
                                .get("limit")
                                .and_then(Value::as_u64)
                                .unwrap_or(10)
                                .clamp(1, 50) as usize;
                            let max_tokens = tool_call
                                .arguments
                                .get("max_tokens")
                                .and_then(Value::as_u64)
                                .unwrap_or(900)
                                .clamp(150, 8000) as usize;
                            let project =
                                tool_call.arguments.get("project").and_then(Value::as_str);
                            let scope =
                                tool_call.arguments.get("scope").and_then(Value::as_str);
                            let kind_filter =
                                tool_call.arguments.get("kind").and_then(Value::as_str);

                            let obs = backend.search_observations(
                                query,
                                project,
                                scope,
                                kind_filter,
                                limit,
                            ).unwrap_or_default();

                            let lessons = backend
                                .search_lessons(query, kind_filter, limit)
                                .await
                                .unwrap_or_default();

                            // Associative memory-node retrieval (FTS5 + graph spreading + decay).
                            let memory_nodes = if !query.trim().is_empty() {
                                backend
                                    .hybrid_search_memory_nodes(query, limit)
                                    .unwrap_or_default()
                                    .into_iter()
                                    .filter(|m| !m.node.id.starts_with("legacy_lesson_"))
                                    .collect::<Vec<_>>()
                            } else {
                                Vec::new()
                            };

                            // Semantic candidates are fused with lexical hits, not used only as a fallback.
                            let semantic = if !query.trim().is_empty() {
                                backend.similar_lessons(query, limit, 0.40).unwrap_or_default()
                            } else {
                                Vec::new()
                            };

                            // Build a fused candidate list using Reciprocal Rank Fusion (RRF).
                            // Each source contributes independently; duplicate lessons sum their ranks.
                            #[derive(Debug)]
                            enum Candidate {
                                Observation(ozymem_core::graph_backend::ObservationEntry),
                                Lesson {
                                    lesson: ozymem_core::graph_backend::LessonEntry,
                                    semantic_score: f64,
                                },
                                MemoryNode(ozymem_core::graph_backend::RankedMemory),
                            }
                            struct Fused {
                                candidate: Candidate,
                                score: f64,
                                sources: Vec<String>,
                            }
                            let mut fused: Vec<Fused> = Vec::new();
                            let rrf_k = 60.0_f64;
                            let use_rrf_scale = 80.0_f64; // Keeps RRF scores comparable to [0,1] node scores.
                            for (rank, entry) in obs.iter().enumerate() {
                                fused.push(Fused {
                                    candidate: Candidate::Observation(entry.clone()),
                                    score: (1.0 / (rrf_k + rank as f64 + 1.0)) * use_rrf_scale * 0.8,
                                    sources: vec!["fts5_bm25".to_string()],
                                });
                            }
                            let mut lesson_positions: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
                            for (rank, entry) in lessons.iter().enumerate() {
                                let score = (1.0 / (rrf_k + rank as f64 + 1.0)) * use_rrf_scale;
                                lesson_positions.insert(entry.id, fused.len());
                                fused.push(Fused {
                                    candidate: Candidate::Lesson {
                                        lesson: entry.clone(),
                                        semantic_score: 0.0,
                                    },
                                    score,
                                    sources: vec!["fts5_bm25".to_string()],
                                });
                            }
                            for (rank, sim) in semantic.iter().enumerate() {
                                if let Some(&idx) = lesson_positions.get(&sim.lesson.id) {
                                    fused[idx].score += (1.0 / (rrf_k + rank as f64 + 1.0)) * use_rrf_scale;
                                    if let Candidate::Lesson { semantic_score, .. } = &mut fused[idx].candidate {
                                        *semantic_score = sim.score as f64;
                                    }
                                    if !fused[idx].sources.iter().any(|s| s == "vector_semantic") {
                                        fused[idx].sources.push("vector_semantic".to_string());
                                    }
                                } else {
                                    lesson_positions.insert(sim.lesson.id, fused.len());
                                    fused.push(Fused {
                                        candidate: Candidate::Lesson {
                                            lesson: sim.lesson.clone(),
                                            semantic_score: sim.score as f64,
                                        },
                                        score: (1.0 / (rrf_k + rank as f64 + 1.0)) * use_rrf_scale,
                                        sources: vec!["vector_semantic".to_string()],
                                    });
                                }
                            }
                            for mem in memory_nodes {
                                fused.push(Fused {
                                    candidate: Candidate::MemoryNode(mem),
                                    score: 0.0,
                                    sources: Vec::new(),
                                });
                            }

                            let mut seen_ids: std::collections::HashSet<String> =
                                std::collections::HashSet::new();
                            for item in fused.iter_mut() {
                                match &mut item.candidate {
                                    Candidate::Observation(o) => {
                                        seen_ids.insert(format!("obs:{}", o.id));
                                    }
                                    Candidate::Lesson { lesson, .. } => {
                                        if !seen_ids.insert(format!("lesson:{}", lesson.id)) {
                                            item.score = 0.0;
                                        }
                                    }
                                    Candidate::MemoryNode(mem) => {
                                        item.score = mem.score;
                                        item.sources = mem.sources.clone();
                                    }
                                }
                            }
                            fused.retain(|f| {
                                if let Candidate::MemoryNode(mem) = &f.candidate {
                                    // Superseded nodes stay visible only when no better alternative.
                                    !mem.superseded
                                } else {
                                    true
                                }
                            });
                            fused.sort_by(|a, b| {
                                b.score
                                    .partial_cmp(&a.score)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            });

                            let budget_chars = max_tokens.saturating_mul(4);
                            let mut out = String::new();
                            let mut emitted = 0usize;
                            let mut truncated = false;
                            for item in fused.iter() {
                                if item.score <= 0.0 {
                                    continue;
                                }
                                let line = match &item.candidate {
                                    Candidate::Observation(o) => format!(
                                        "{}. [score {:.2}] [obs:{}] {} — {}\n",
                                        emitted + 1,
                                        item.score,
                                        o.observation_type,
                                        o.title,
                                        clip_text(&o.content, 220)
                                    ),
                                    Candidate::Lesson { lesson, .. } => {
                                        let stale = if lesson.stale != 0 {
                                            format!(
                                                " [ALERT: STALE_MEMORY: {}]",
                                                lesson.stale_reason.as_deref().unwrap_or("unknown")
                                            )
                                        } else {
                                            String::new()
                                        };
                                        format!(
                                            "{}. [score {:.2}] [{}]{} {}::{} — {}\n   sources: {}\n",
                                            emitted + 1,
                                            item.score,
                                            lesson.kind,
                                            stale,
                                            lesson.file_path,
                                            lesson.symbol_name,
                                            clip_text(&lesson.solution, 220),
                                            item.sources.join("+")
                                        )
                                    }
                                    Candidate::MemoryNode(mem) => {
                                        let conflict = if mem.contradicted {
                                            " [ALERT: CONTRADICTED_MEMORY]"
                                        } else {
                                            ""
                                        };
                                        format!(
                                            "{}. [score {:.2}] [{}]{} {} — {}\n   sources: {}\n",
                                            emitted + 1,
                                            item.score,
                                            mem.node.kind,
                                            conflict,
                                            mem.node.title,
                                            clip_text(&mem.node.content, 220),
                                            item.sources.join("+")
                                        )
                                    }
                                };
                                if !out.is_empty() && out.len() + line.len() > budget_chars {
                                    truncated = true;
                                    break;
                                }
                                out.push_str(&line);
                                emitted += 1;
                                if emitted >= limit {
                                    break;
                                }
                            }
                            let text = if emitted == 0 {
                                let root_label = backend
                                    .project_path()
                                    .unwrap_or_else(|| "unknown".to_string());
                                let db_hint = format!(
                                    "{}/.ozymem/memory.db",
                                    root_label.replace('\\', "/").trim_end_matches('/')
                                );
                                format!(
                                    "No entries found. query='{}' root={} db={} scope={} kind={}\n[NOTE: Seed or save a lesson with ozy_memory(action='save', kind='gotcha', title='...', content='...').]",
                                    clip_text(query, 80),
                                    root_label,
                                    db_hint,
                                    scope.unwrap_or("project"),
                                    kind_filter.unwrap_or("any")
                                )
                            } else {
                                let mut header = format!(
                                    "[STATUS: ACTIVE] Hybrid memory results for '{}' ({} shown, sources fused by RRF: fts5_bm25/vector_semantic/graph)\n",
                                    clip_text(query, 80),
                                    emitted
                                );
                                if truncated {
                                    header.push_str("[NOTE: output capped by token budget; narrow query or raise max_tokens]\n");
                                }
                                header.push_str(&out);
                                header
                            };

                            ToolCallResult {
                                content: vec![ContentBlock {
                                    kind: "text",
                                    text,
                                }],
                                is_error: None,
                            }
                        }
                    }
                }
                "record_lesson" => {
                    let file_path = tool_call
                        .arguments
                        .get("file_path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                    let symbol_name = tool_call
                        .arguments
                        .get("symbol_name")
                        .and_then(Value::as_str);
                    let error_context = tool_call
                        .arguments
                        .get("error_context")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing error_context"))?;
                    let solution = tool_call
                        .arguments
                        .get("solution")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing solution"))?;

                    backend
                        .record_lesson(file_path, symbol_name, error_context, solution)
                        .await?;
                    notify_subscribed(
                        subscribed,
                        notifier,
                        &["ozymem://summary", "ozymem://recent-lessons"],
                    );
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: format!(
                                "Recorded lesson for {}{}",
                                file_path,
                                symbol_name.map(|s| format!("::{}", s)).unwrap_or_default()
                            ),
                        }],
                        is_error: None,
                    }
                }
                "search_lessons" => {
                    let query = tool_call
                        .arguments
                        .get("query")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing query"))?;
                    let kind = tool_call.arguments.get("kind").and_then(Value::as_str);
                    let limit = tool_call
                        .arguments
                        .get("limit")
                        .and_then(Value::as_u64)
                        .unwrap_or(10) as usize;

                    let results = backend.search_lessons(query, kind, limit).await?;
                    let mut body = String::new();
                    if results.is_empty() {
                        body = format!("No results for \"{query}\"");
                    } else {
                        for (i, entry) in results.iter().enumerate() {
                            body.push_str(&format!(
                                "{}. [{}] {} :: {}\n   context: {}\n   solution: {}\n",
                                i + 1,
                                entry.kind,
                                entry.file_path,
                                entry.symbol_name,
                                entry.error_context,
                                entry.solution
                            ));
                        }
                    }
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: body,
                        }],
                        is_error: None,
                    }
                }
                "get_file_lessons" => {
                    let file_path = tool_call
                        .arguments
                        .get("file_path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                    let results = backend.get_file_lessons(file_path).await?;
                    let body = format_lessons_list(&results);
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: body,
                        }],
                        is_error: None,
                    }
                }
                "get_symbol_lessons" => {
                    let file_path = tool_call
                        .arguments
                        .get("file_path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                    let symbol_name = tool_call
                        .arguments
                        .get("symbol_name")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing symbol_name"))?;
                    let results = backend.get_symbol_lessons(file_path, symbol_name).await?;
                    let body = format_lessons_list(&results);
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: body,
                        }],
                        is_error: None,
                    }
                }
                "recent_lessons" => {
                    let kind = tool_call.arguments.get("kind").and_then(Value::as_str);
                    let limit = tool_call
                        .arguments
                        .get("limit")
                        .and_then(Value::as_u64)
                        .unwrap_or(10) as usize;
                    let results = backend.recent_lessons(kind, limit).await?;
                    let body = format_lessons_list(&results);
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: body,
                        }],
                        is_error: None,
                    }
                }
                "similar_lessons" => {
                    let query = match tool_call.arguments.get("query").and_then(Value::as_str) {
                        Some(q) => q,
                        None => {
                            return Ok(Some(error_response(
                                id,
                                -32602,
                                "Missing required parameter: query",
                            )));
                        }
                    };
                    let limit = tool_call
                        .arguments
                        .get("limit")
                        .and_then(Value::as_u64)
                        .unwrap_or(10) as usize;
                    let min_score = tool_call
                        .arguments
                        .get("min_score")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.5) as f32;
                    let kind_filter = tool_call.arguments.get("kind").and_then(Value::as_str);
                    match backend.similar_lessons_with_windows(query, limit, min_score) {
                        Ok(results) => {
                            let filtered: Vec<&ozymem_core::graph_backend::SimilarLesson> =
                                if let Some(kind) = kind_filter {
                                    results.iter().filter(|r| r.lesson.kind == kind).collect()
                                } else {
                                    results.iter().collect()
                                };
                            if filtered.is_empty() {
                                ToolCallResult {
                                    content: vec![ContentBlock {
                                        kind: "text",
                                        text: format!(
                                            "No semantically similar lessons found for \"{query}\"{}",
                                            kind_filter
                                                .map_or(String::new(), |k| format!(" (kind: {k})"))
                                        ),
                                    }],
                                    is_error: None,
                                }
                            } else {
                                let mut body = format!(
                                    "Lessons semantically similar to \"{query}\" (min score {min_score}):\n"
                                );
                                for (i, sl) in filtered.iter().enumerate() {
                                    if let Some(snip) = &sl.snippet {
                                        body.push_str(&format!(
                                            "\n{}. [score: {:.3}] [{}] {} :: {}\n   [EXTRACTIVE SNIPPET: {}:L{}-L{} (Peak Match L{}, ~{} tokens)]\n{}\n   solution: {}\n   created: {}\n",
                                            i + 1, sl.score, sl.lesson.kind, sl.lesson.file_path, sl.lesson.symbol_name,
                                            snip.file_path, snip.start_line, snip.end_line, snip.match_line, snip.token_estimate,
                                            snip.content, sl.lesson.solution, sl.lesson.created_at,
                                        ));
                                    } else {
                                        body.push_str(&format!(
                                            "\n{}. [score: {:.3}] [{}] {} :: {}\n   context: {}\n   solution: {}\n   created: {}\n",
                                            i + 1, sl.score, sl.lesson.kind, sl.lesson.file_path, sl.lesson.symbol_name,
                                            sl.lesson.error_context, sl.lesson.solution, sl.lesson.created_at,
                                        ));
                                    }
                                }
                                ToolCallResult {
                                    content: vec![ContentBlock {
                                        kind: "text",
                                        text: body,
                                    }],
                                    is_error: None,
                                }
                            }
                        }
                        Err(e) => {
                            return Ok(Some(error_response(
                                id,
                                -32603,
                                &format!("similar_lessons error: {e}"),
                            )));
                        }
                    }
                }
                "record_decision" => {
                    let file_path = tool_call
                        .arguments
                        .get("file_path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                    let symbol_name = tool_call
                        .arguments
                        .get("symbol_name")
                        .and_then(Value::as_str);
                    let context = tool_call
                        .arguments
                        .get("context")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing context"))?;
                    let decision = tool_call
                        .arguments
                        .get("decision")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing decision"))?;
                    backend
                        .record_entry(file_path, symbol_name, context, decision, "decision")
                        .await?;
                    notify_subscribed(
                        subscribed,
                        notifier,
                        &["ozymem://summary", "ozymem://recent-lessons"],
                    );
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: format!("Recorded decision for {file_path}"),
                        }],
                        is_error: None,
                    }
                }
                "record_convention" => {
                    let file_path = tool_call
                        .arguments
                        .get("file_path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                    let symbol_name = tool_call
                        .arguments
                        .get("symbol_name")
                        .and_then(Value::as_str);
                    let context = tool_call
                        .arguments
                        .get("context")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing context"))?;
                    let convention = tool_call
                        .arguments
                        .get("convention")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing convention"))?;
                    backend
                        .record_entry(file_path, symbol_name, context, convention, "convention")
                        .await?;
                    notify_subscribed(
                        subscribed,
                        notifier,
                        &["ozymem://summary", "ozymem://recent-lessons"],
                    );
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: format!("Recorded convention for {file_path}"),
                        }],
                        is_error: None,
                    }
                }
                "record_gotcha" => {
                    let file_path = tool_call
                        .arguments
                        .get("file_path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                    let symbol_name = tool_call
                        .arguments
                        .get("symbol_name")
                        .and_then(Value::as_str);
                    let context = tool_call
                        .arguments
                        .get("context")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing context"))?;
                    let gotcha = tool_call
                        .arguments
                        .get("gotcha")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing gotcha"))?;
                    backend
                        .record_entry(file_path, symbol_name, context, gotcha, "gotcha")
                        .await?;
                    notify_subscribed(
                        subscribed,
                        notifier,
                        &["ozymem://summary", "ozymem://recent-lessons"],
                    );
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: format!("Recorded gotcha for {file_path}"),
                        }],
                        is_error: None,
                    }
                }
                "record_module_rule" => {
                    let file_path = tool_call
                        .arguments
                        .get("file_path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing file_path"))?;
                    let context = tool_call
                        .arguments
                        .get("context")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing context"))?;
                    let rule = tool_call
                        .arguments
                        .get("rule")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow::anyhow!("missing rule"))?;
                    backend
                        .record_entry(file_path, None, context, rule, "module_rule")
                        .await?;
                    notify_subscribed(
                        subscribed,
                        notifier,
                        &["ozymem://summary", "ozymem://recent-lessons"],
                    );
                    ToolCallResult {
                        content: vec![ContentBlock {
                            kind: "text",
                            text: format!("Recorded module rule for {file_path}"),
                        }],
                        is_error: None,
                    }
                }
        _ => return Ok(None),
    };
    Ok(Some(ok_response(id, serde_json::to_value(res)?)))
}
