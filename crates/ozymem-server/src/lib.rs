pub mod state;
pub mod formatters;
pub mod doctor;
pub mod scaffold;
pub mod sql_linter;
pub mod skills;
pub mod brain;
pub mod projects;
pub mod packages;
pub mod git;
pub mod schemas;
pub mod resources;
pub mod prompts;
pub mod memory;
pub mod graph;
pub mod unified;
pub mod tools;
pub mod verifier;
pub mod exploration;
pub mod dispatch;
pub mod symbols;
pub mod refactor;
pub mod idle_watcher;
pub mod telemetry;

use ozymem_core::graph_backend::GraphBackend;
use ozymem_core::mcp_common;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::RwLock;

pub use dispatch::handle_request;
pub use state::Notifier;

pub type SharedBackend = Arc<RwLock<Option<GraphBackend>>>;

pub async fn run_mcp_server() -> anyhow::Result<()> {
    let backend: SharedBackend = Arc::new(RwLock::new(None));
    let (notifier, rx) = Notifier::new();
    let subscribed: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));

    let _idle_watcher_handle = idle_watcher::start_idle_watcher(backend.clone());

    let mut stdin = BufReader::new(io::stdin());

    let (stdout_tx, mut stdout_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let stdout_tx_notifier = stdout_tx.clone();

    let writer_handle = tokio::spawn(async move {
        let mut stdout = io::stdout();
        while let Some(msg) = stdout_rx.recv().await {
            let _ = stdout.write_all(msg.as_bytes()).await;
            let _ = stdout.write_all(b"\n").await;
            let _ = stdout.flush().await;
        }
    });

    let stop_notifier = Arc::new(AtomicBool::new(false));
    let stop_notifier_clone = stop_notifier.clone();
    let notifier_handle = tokio::spawn(async move {
        let mut rx = rx;
        while !stop_notifier_clone.load(Ordering::Relaxed) {
            match tokio::time::timeout(std::time::Duration::from_millis(200), rx.recv()).await {
                Ok(Some(payload)) => {
                    let _ = stdout_tx_notifier.send(payload);
                }
                Ok(None) => break,
                Err(_) => {}
            }
        }
    });

    let mut line = String::new();

    while {
        line.clear();
        stdin.read_line(&mut line).await? > 0
    } {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Ok(request) = serde_json::from_str::<mcp_common::JsonRpcRequest>(trimmed) {
            let backend_clone = backend.clone();
            let notifier_clone = notifier.clone();
            let subscribed_clone = subscribed.clone();
            let stdout_tx_clone = stdout_tx.clone();

            tokio::spawn(async move {
                let req_id = request.id.clone();
                let timeout_secs = std::env::var("OZYMEM_TOOL_TIMEOUT_SECS")
                    .ok()
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .unwrap_or(15);
                let call_meta = telemetry::extract_call_meta(&request);
                let started = std::time::Instant::now();

                // The task-local carries the pre-compaction output size from the
                // formatter layer back to this dispatcher wrapper.
                let work = async {
                    let timeout_res = tokio::time::timeout(
                        std::time::Duration::from_secs(timeout_secs),
                        handle_request(&backend_clone, request, Some(&notifier_clone), Some(&subscribed_clone)),
                    )
                    .await;
                    let raw_chars = telemetry::RAW_OUTPUT_CHARS
                        .try_with(|cell| cell.get())
                        .unwrap_or(0);
                    (timeout_res, raw_chars)
                };
                let (timeout_res, raw_chars) =
                    telemetry::RAW_OUTPUT_CHARS.scope(std::cell::Cell::new(0), work).await;

                match timeout_res {
                    Ok(Ok(Some(mut response))) => {
                        if let Some(meta) = call_meta {
                            let project_root = {
                                let guard = backend_clone.read().await;
                                guard.as_ref().and_then(|gb| gb.project_path())
                            };
                            let repeated = telemetry::was_called_before(
                                project_root.as_deref(),
                                &meta.tool,
                                &meta.action,
                                &meta.args_hash,
                            );
                            if repeated {
                                telemetry::prepend_duplicate_alert(
                                    &mut response,
                                    &meta.tool,
                                    &meta.action,
                                );
                            }
                            let out_chars = telemetry::response_size_chars(&response);
                            let raw_chars = raw_chars.max(out_chars);
                            telemetry::record_call(&telemetry::CallRecord {
                                project_root: project_root.as_deref(),
                                tool: &meta.tool,
                                action: &meta.action,
                                args_hash: &meta.args_hash,
                                input_tokens: meta.input_tokens,
                                output_tokens: (out_chars / 4) as i64,
                                raw_output_tokens: (raw_chars / 4) as i64,
                                latency_ms: started.elapsed().as_millis() as i64,
                                is_repeated: repeated,
                                is_error: telemetry::response_is_error(&response),
                            });
                        }
                        if let Ok(payload) = serde_json::to_string(&response) {
                            let _ = stdout_tx_clone.send(payload);
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(e)) => {
                        let id = req_id.unwrap_or(Value::Null);
                        let err_resp = state::error_response(id, -32603, &e.to_string());
                        if let Ok(payload) = serde_json::to_string(&err_resp) {
                            let _ = stdout_tx_clone.send(payload);
                        }
                    }
                    Err(_timeout) => {
                        let id = req_id.unwrap_or(Value::Null);
                        let err_resp = state::error_response(
                            id,
                            -32000,
                            "[TIMEOUT_PREVENTED]: Tool execution took longer than 15s. Returning early to maintain Antigravity 2.0 agent responsiveness.",
                        );
                        if let Ok(payload) = serde_json::to_string(&err_resp) {
                            let _ = stdout_tx_clone.send(payload);
                        }
                    }
                }
            });
        } else {
            let err_resp = state::error_response(Value::Null, -32700, "Parse error: invalid JSON-RPC payload");
            if let Ok(payload) = serde_json::to_string(&err_resp) {
                let _ = stdout_tx.send(payload);
            }
            eprintln!("[ozymem-server] invalid JSON-RPC: {trimmed}");
        }
    }

    stop_notifier.store(true, Ordering::Relaxed);
    let _ = notifier_handle.await;
    drop(stdout_tx);
    let _ = writer_handle.await;

    // Clean exit to immediately release all SQLite file locks and prevent Windows zombie processes
    std::process::exit(0);
}
