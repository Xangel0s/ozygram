use ozymem_server::brain::*;
use ozymem_server::state::*;
use ozymem_server::handle_request;
use ozymem_core::graph_backend::GraphBackend;
use ozymem_core::mcp_common;
use ozymem_core::McpBackend;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::RwLock;


    #[tokio::test]
    async fn test_tool_call_before_initialize_returns_error() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "tools/call".to_string(),
            params: Some(serde_json::json!({
                "name": "analyze_impact",
                "arguments": {
                    "file_path": "/test.rs",
                    "depth": 3
                }
            })),
        };

        let response = handle_request(&backend, request, None, None).await.unwrap();
        assert!(response.is_some(), "should return some response, not crash");

        let resp = response.unwrap();
        assert!(
            resp.error.is_some(),
            "should return a JSON-RPC error, not success"
        );
        let err = resp.error.as_ref().unwrap();
        assert_eq!(
            err.code, -32000,
            "error code should be -32000 for server-not-initialized"
        );
        assert!(
            err.message.contains("workspaceFolders"),
            "error message should tell client what to send"
        );
    }

    #[tokio::test]
    async fn test_initialize_sets_backend_and_returns_ok() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        // Create a temp dir manually (avoid tempfile dev-dep)
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_init_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{
                    "uri": proj_uri,
                    "name": "test-project"
                }]
            })),
        };

        let response = handle_request(&backend, request, None, None).await.unwrap();
        assert!(response.is_some(), "initialize should return a response");

        let resp = response.unwrap();
        assert!(
            resp.error.is_none(),
            "initialize should not error: {:?}",
            resp.error
        );

        // Verify backend was set
        let guard = backend.read().await;
        assert!(guard.is_some(), "backend should be set after initialize");

        // Cleanup
        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[test]
    fn test_simulation_timeout_verdict_formatting() {
        use ozymem_core::graph_backend::types::{SimulationResult, SimulationStatus};
        use ozymem_server::formatters::format_simulation_result;

        let sim = SimulationResult {
            target_symbol: "long_running_fn".to_string(),
            target_file: "service.py".to_string(),
            status: SimulationStatus::UnknownTimeout,
            breaks_dependents: false,
            arity_changed: false,
            async_changed: false,
            old_param_count: 2,
            new_param_count: 2,
            old_required_param_count: 2,
            new_required_param_count: 2,
            impacted_callers_count: 0,
            breakages: Vec::new(),
            execution_time_ms: 3001,
            isolation_guarantee: "SANDBOX_INVARIANT_COW_RAM_ONLY".to_string(),
        };

        let formatted = format_simulation_result(&sim);
        assert!(formatted.contains("Verdict: [STATUS: UNVERIFIED: TIMEOUT_EXCEEDED]"));
        assert!(formatted.contains("Caller verification timed out before scanning all references"));
        assert!(!formatted.contains("REJECTED: CONTRACT BREAKAGE"));
    }

    #[tokio::test]
    async fn test_initialize_with_root_uri() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_rooturi_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(101)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-rooturi", "version": "1" },
                "rootUri": proj_uri
            })),
        };

        let response = handle_request(&backend, request, None, None).await.unwrap();
        assert!(response.is_some());
        let resp = response.unwrap();
        assert!(resp.error.is_none(), "initialize with rootUri should succeed: {:?}", resp.error);
        assert!(backend.read().await.is_some());

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_initialize_with_root_path() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_rootpath_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(102)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-rootpath", "version": "1" },
                "rootPath": tmp_root.to_string_lossy().to_string()
            })),
        };

        let response = handle_request(&backend, request, None, None).await.unwrap();
        assert!(response.is_some());
        let resp = response.unwrap();
        assert!(resp.error.is_none(), "initialize with rootPath should succeed: {:?}", resp.error);
        assert!(backend.read().await.is_some());

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ancestor_project_root_discovery() {
        let tmp_parent =
            std::env::temp_dir().join(format!("ozymem_test_parent_{}", std::process::id()));
        let tmp_sub = tmp_parent.join("src").join("nested");
        let _ = std::fs::remove_dir_all(&tmp_parent);
        std::fs::create_dir_all(&tmp_sub).unwrap();
        // Create an AGENTS.md in the parent to mark it as the project root
        std::fs::write(tmp_parent.join("AGENTS.md"), "# Test Agent Guidelines").unwrap();

        assert!(ozymem_server::state::is_project_root(&tmp_parent));
        let discovered = ozymem_server::state::find_project_root_from(&tmp_sub);
        assert_eq!(discovered, Some(tmp_parent.clone()));

        std::fs::remove_dir_all(&tmp_parent).ok();
    }

    #[tokio::test]
    async fn test_ide_cwd_drift_protection_and_env_fallback() {
        let ide_fake_path = std::path::PathBuf::from("C:\\Users\\User\\AppData\\Local\\Programs\\Antigravity IDE");
        assert!(ozymem_server::state::is_ide_install_dir(&ide_fake_path));

        let non_ide_path = std::path::PathBuf::from("C:\\Users\\User\\Documents\\crmnew");
        assert!(!ozymem_server::state::is_ide_install_dir(&non_ide_path));
    }

    #[tokio::test]
    async fn test_context_for_task_empty_results() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_cft_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        // Create a dummy source file so full_scan has something to index
        std::fs::write(tmp_root.join("main.rs"), "fn main() {}").unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        // Initialize
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{
                    "uri": proj_uri,
                    "name": "test-project"
                }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        // Run a quick scan before calling context_for_task
        {
            let guard = backend.read().await;
            if let Some(ref gb) = *guard {
                gb.full_scan(&tmp_root.to_string_lossy(), None).ok();
            }
        }

        // context_for_task with query that matches nothing
        let cft_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "tools/call".to_string(),
            params: Some(serde_json::json!({
                "name": "context_for_task",
                "arguments": {
                    "query": "xyznonexistent_12345",
                    "max_tokens": 500
                }
            })),
        };
        let response = handle_request(&backend, cft_req, None, None).await.unwrap();
        assert!(
            response.is_some(),
            "context_for_task should return a response"
        );

        let resp = response.unwrap();
        assert!(
            resp.error.is_none(),
            "context_for_task should not error: {:?}",
            resp.error
        );

        let result = resp.result.unwrap();
        let text = result["content"][0]["text"].as_str().unwrap_or("");
        assert!(!text.is_empty(), "response text should not be empty");
        assert!(text.contains("(none)"), "should indicate no lessons found");

        // Verify truncation test: with max_tokens=500, output should be within budget
        assert!(
            text.len() / 4 <= 500,
            "output should be within token budget"
        );

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_context_for_task_stale_lessons_excluded() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_cft_stale_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        std::fs::write(tmp_root.join("main.rs"), "fn main() {}").unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        // Initialize
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{
                    "uri": proj_uri,
                    "name": "test-project"
                }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        let main_abs = tmp_root.join("main.rs").to_string_lossy().to_string();

        // Run scan, then record two lessons on the same file with overlapping query keywords
        {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).ok();

            // Fresh lesson — should appear in output
            gb.record_lesson(
                &main_abs,
                Some("main"),
                "overflow bug in main",
                "Use checked_add for overflow safety",
            )
            .await
            .unwrap();

            // Stale lesson (will be marked stale right after) — should be filtered out
            gb.record_lesson(
                &main_abs,
                Some("main"),
                "old overflow approach",
                "Use wrapping_add for overflow (deprecated)",
            )
            .await
            .unwrap();
        }

        // Manually mark the second lesson as stale via direct SQLite
        {
            let db_path = tmp_root.join(".ozymem").join("memory.db");
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            // lessons are ordered by created_at ascending, so id=2 is the second one
            conn.execute(
                "UPDATE lessons SET stale = 1, stale_reason = 'symbol_removed' WHERE id = 2",
                [],
            )
            .unwrap();
        }

        // context_for_task with "overflow" — both lessons match, but stale should be filtered
        let cft_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "tools/call".to_string(),
            params: Some(serde_json::json!({
                "name": "context_for_task",
                "arguments": {
                    "query": "overflow",
                    "max_tokens": 5000
                }
            })),
        };
        let response = handle_request(&backend, cft_req, None, None).await.unwrap();
        assert!(response.is_some());

        let resp = response.unwrap();
        assert!(resp.error.is_none(), "error: {:?}", resp.error);

        let result = resp.result.unwrap();
        let text = result["content"][0]["text"].as_str().unwrap_or("");

        // The fresh lesson's solution should appear
        assert!(
            text.contains("checked_add"),
            "output should contain the fresh lesson's solution, got:\n{}",
            text
        );

        // The stale lesson's solution should NOT appear anywhere in the output
        assert!(
            !text.contains("wrapping_add"),
            "output should NOT contain the stale lesson's content:\n{}",
            text
        );

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_context_for_task_truncation_boundary() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_cft_trunc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        std::fs::write(tmp_root.join("main.rs"), "fn main() {}").unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{
                    "uri": proj_uri,
                    "name": "test-project"
                }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        let main_abs = tmp_root.join("main.rs").to_string_lossy().to_string();

        // Run scan, then record lessons with modestly long content.
        // The handler writes all lessons inline, then chops per-file context
        // sections at the token boundary.  We keep lesson content short enough
        // to fit in the budget so the File context section triggers the cut.
        {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).ok();

            for i in 0..3 {
                gb.record_lesson(
                    &main_abs,
                    Some("main"),
                    &format!("overflow pattern {}", i),
                    &format!("short explanation for pattern {}", i),
                )
                .await
                .unwrap();
            }
        }

        // Also write a second source file to generate more file-context output
        std::fs::write(tmp_root.join("utils.rs"), "fn helper() {} fn compute() {}").unwrap();
        {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).ok();
        }

        // context_for_task with a tight budget — the lessons section fits,
        // but the per-file sections should be cut short.
        let cft_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "tools/call".to_string(),
            params: Some(serde_json::json!({
                "name": "context_for_task",
                "arguments": {
                    "query": "overflow",
                    "max_tokens": 200
                }
            })),
        };
        let response = handle_request(&backend, cft_req, None, None).await.unwrap();
        assert!(response.is_some());

        let resp = response.unwrap();
        assert!(resp.error.is_none(), "error: {:?}", resp.error);

        let result = resp.result.unwrap();
        let text = result["content"][0]["text"].as_str().unwrap_or("");

        // Output should be within the token budget (len/4 is approximate)
        // Allow a small overshoot because lessons-section content is written
        // before the per-file truncation check.
        let max_chars = (200 * 4) + 100;
        assert!(
            text.len() <= max_chars,
            "output {} chars (~{} tokens) exceeds budget, max ~{} chars:\n{}",
            text.len(),
            text.len() / 4,
            max_chars,
            &text[..text.len().min(300)]
        );

        // Should show the truncation message (unless by coincidence the
        // lessons + one file section fit exactly within budget)
        if text.len() >= 700 {
            assert!(
                text.contains("truncated at"),
                "output longer than expected should contain truncation message"
            );
        }

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_initialize_includes_resources_and_prompts_capabilities() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_init_caps_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_none());

        let result = resp.result.unwrap();
        assert!(
            result
                .get("capabilities")
                .and_then(|c| c.get("resources"))
                .is_some(),
            "initialize should declare resources capability"
        );
        assert!(
            result
                .get("capabilities")
                .and_then(|c| c.get("prompts"))
                .is_some(),
            "initialize should declare prompts capability"
        );
        assert!(
            result
                .get("capabilities")
                .and_then(|c| c.get("logging"))
                .is_some(),
            "initialize should declare logging capability"
        );
        assert!(
            result
                .get("capabilities")
                .and_then(|c| c.get("tools"))
                .is_some(),
            "initialize should declare tools capability"
        );

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_resources_list_before_initialize_returns_error() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "resources/list".to_string(),
            params: None,
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_some());
        assert_eq!(resp.error.as_ref().unwrap().code, -32000);
    }

    #[tokio::test]
    async fn test_resources_list_returns_resources() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_res_list_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        let list_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "resources/list".to_string(),
            params: None,
        };
        let response = handle_request(&backend, list_req, None, None)
            .await
            .unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_none(), "resources/list should not error");

        let result = resp.result.unwrap();
        let resources = result["resources"].as_array().unwrap();
        assert!(!resources.is_empty(), "should list at least one resource");

        let uris: Vec<&str> = resources.iter().filter_map(|r| r["uri"].as_str()).collect();
        assert!(uris.contains(&"ozymem://summary"), "should include summary");
        assert!(
            uris.contains(&"ozymem://recent-lessons"),
            "should include recent-lessons"
        );

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_resources_read_summary() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_res_sum_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        let read_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "resources/read".to_string(),
            params: Some(serde_json::json!({ "uri": "ozymem://summary" })),
        };
        let response = handle_request(&backend, read_req, None, None)
            .await
            .unwrap();
        let resp = response.unwrap();
        assert!(
            resp.error.is_none(),
            "resources/read summary should not error: {:?}",
            resp.error
        );

        let result = resp.result.unwrap();
        let contents = result["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 1);
        assert_eq!(contents[0]["uri"].as_str().unwrap(), "ozymem://summary");
        assert!(contents[0]["text"].as_str().unwrap().contains("file_count"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_resources_read_dream_insights() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_dream_insights_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        // 1. Read before dream cycle runs
        let read_req1 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "resources/read".to_string(),
            params: Some(serde_json::json!({ "uri": "ozygram://dream/insights" })),
        };
        let resp1 = handle_request(&backend, read_req1, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(resp1.error.is_none());
        let contents1 = resp1.result.unwrap()["contents"].as_array().unwrap().clone();
        assert_eq!(contents1.len(), 1);
        assert!(contents1[0]["text"].as_str().unwrap().contains("awaiting_dream_cycle"));

        // 2. Write synthetic dream_latest_insights.json
        let ozymem_dir = tmp_root.join(".ozymem");
        std::fs::create_dir_all(&ozymem_dir).unwrap();
        let insights_file = ozymem_dir.join("dream_latest_insights.json");
        std::fs::write(
            &insights_file,
            r#"{"status":"complete","top_insights":["[ALERT: HIGH_FRAGILITY] core/dispatch.rs has threat score 0.85"]}"#,
        ).unwrap();

        // 3. Read after dream cycle completed
        let read_req2 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(3)),
            method: "resources/read".to_string(),
            params: Some(serde_json::json!({ "uri": "ozygram://dream/insights" })),
        };
        let resp2 = handle_request(&backend, read_req2, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(resp2.error.is_none());
        let contents2 = resp2.result.unwrap()["contents"].as_array().unwrap().clone();
        assert_eq!(contents2.len(), 1);
        let text2 = contents2[0]["text"].as_str().unwrap();
        assert!(text2.contains("complete"));
        assert!(text2.contains("HIGH_FRAGILITY"));

        // 4. Test ozymem://dream/insights alias
        let read_req3 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(4)),
            method: "resources/read".to_string(),
            params: Some(serde_json::json!({ "uri": "ozymem://dream/insights" })),
        };
        let resp3 = handle_request(&backend, read_req3, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(resp3.error.is_none());
        let contents3 = resp3.result.unwrap()["contents"].as_array().unwrap().clone();
        assert!(contents3[0]["text"].as_str().unwrap().contains("HIGH_FRAGILITY"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_resources_read_blob_spillover() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_blob_read_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        // Write synthetic blob
        let blobs_dir = tmp_root.join(".ozymem").join("blobs");
        std::fs::create_dir_all(&blobs_dir).unwrap();
        let blob_file = blobs_dir.join("test_hash_123.txt");
        std::fs::write(&blob_file, "Full uncompressed output dump exceeding token limit.").unwrap();

        // Read using ozymem://blob/test_hash_123
        let read_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "resources/read".to_string(),
            params: Some(serde_json::json!({ "uri": "ozymem://blob/test_hash_123" })),
        };
        let resp = handle_request(&backend, read_req, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(resp.error.is_none());
        let contents = resp.result.unwrap()["contents"].as_array().unwrap().clone();
        assert_eq!(contents.len(), 1);
        assert_eq!(contents[0]["text"].as_str().unwrap(), "Full uncompressed output dump exceeding token limit.");

        // Read using blob://.ozymem/blobs/test_hash_123.txt
        let read_req2 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(3)),
            method: "resources/read".to_string(),
            params: Some(serde_json::json!({ "uri": "blob://.ozymem/blobs/test_hash_123.txt" })),
        };
        let resp2 = handle_request(&backend, read_req2, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(resp2.error.is_none());
        let contents2 = resp2.result.unwrap()["contents"].as_array().unwrap().clone();
        assert_eq!(contents2[0]["text"].as_str().unwrap(), "Full uncompressed output dump exceeding token limit.");

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_resources_read_file_context() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_res_ctx_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        std::fs::write(tmp_root.join("main.rs"), "fn hello() {}").unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        // Run scan
        {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).ok();
        }

        let main_abs = tmp_root.join("main.rs").to_string_lossy().to_string();
        let uri = format!("ozymem://file/{}", main_abs);
        let read_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "resources/read".to_string(),
            params: Some(serde_json::json!({ "uri": uri })),
        };
        let response = handle_request(&backend, read_req, None, None)
            .await
            .unwrap();
        let resp = response.unwrap();
        assert!(
            resp.error.is_none(),
            "resources/read file should not error: {:?}",
            resp.error
        );

        let result = resp.result.unwrap();
        let contents = result["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 1);
        let text = contents[0]["text"].as_str().unwrap();
        assert!(
            text.contains("hello"),
            "file context should contain function name"
        );

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_resources_read_unknown_uri_returns_error() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_res_bad_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        let read_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "resources/read".to_string(),
            params: Some(serde_json::json!({ "uri": "ozymem://nonexistent" })),
        };
        let response = handle_request(&backend, read_req, None, None)
            .await
            .unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_some(), "unknown URI should return error");
        assert_eq!(resp.error.as_ref().unwrap().code, -32602);

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_resource_templates_list() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "resources/templates/list".to_string(),
            params: None,
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_none());

        let result = resp.result.unwrap();
        let templates = result["resourceTemplates"].as_array().unwrap();
        assert!(!templates.is_empty(), "should list at least one template");

        let uri_templates: Vec<&str> = templates
            .iter()
            .filter_map(|t| t["uriTemplate"].as_str())
            .collect();
        assert!(
            uri_templates.contains(&"ozymem://file/{path}"),
            "should include file template"
        );
    }

    #[tokio::test]
    async fn test_prompts_list_returns_prompts() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "prompts/list".to_string(),
            params: None,
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_none());

        let result = resp.result.unwrap();
        let prompts = result["prompts"].as_array().unwrap();
        assert!(!prompts.is_empty(), "should list at least one prompt");

        let names: Vec<&str> = prompts.iter().filter_map(|p| p["name"].as_str()).collect();
        assert!(
            names.contains(&"analyze-file"),
            "should include analyze-file"
        );
        assert!(
            names.contains(&"review-lessons"),
            "should include review-lessons"
        );
    }

    #[tokio::test]
    async fn test_prompts_get_before_initialize_returns_error() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "prompts/get".to_string(),
            params: Some(
                serde_json::json!({ "name": "review-lessons", "arguments": { "file_path": "/test.rs" } }),
            ),
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_some());
        assert_eq!(resp.error.as_ref().unwrap().code, -32000);
    }

    #[tokio::test]
    async fn test_prompts_get_analyze_file() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_prompt_af_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        std::fs::write(tmp_root.join("main.rs"), "fn analyze_me() {}").unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();
        {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).ok();
        }

        let main_abs = tmp_root.join("main.rs").to_string_lossy().to_string();
        let prompt_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "prompts/get".to_string(),
            params: Some(
                serde_json::json!({ "name": "analyze-file", "arguments": { "path": main_abs, "depth": 1 } }),
            ),
        };
        let response = handle_request(&backend, prompt_req, None, None)
            .await
            .unwrap();
        let resp = response.unwrap();
        assert!(
            resp.error.is_none(),
            "prompts/get analyze-file should not error: {:?}",
            resp.error
        );

        let result = resp.result.unwrap();
        let messages = result["messages"].as_array().unwrap();
        assert!(!messages.is_empty(), "should return at least one message");
        let text = messages[0]["content"]["text"].as_str().unwrap_or("");
        assert!(
            text.contains("Analysis of"),
            "should contain analysis header"
        );
        assert!(text.contains("analyze_me"), "should mention function name");

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_prompts_get_review_lessons() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_prompt_rl_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        std::fs::write(tmp_root.join("main.rs"), "fn main() {}").unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();
        let main_abs = tmp_root.join("main.rs").to_string_lossy().to_string();

        {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).ok();
            gb.record_lesson(&main_abs, Some("main"), "test error", "test solution")
                .await
                .unwrap();
        }

        let prompt_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "prompts/get".to_string(),
            params: Some(
                serde_json::json!({ "name": "review-lessons", "arguments": { "file_path": main_abs } }),
            ),
        };
        let response = handle_request(&backend, prompt_req, None, None)
            .await
            .unwrap();
        let resp = response.unwrap();
        assert!(
            resp.error.is_none(),
            "prompts/get review-lessons should not error: {:?}",
            resp.error
        );

        let result = resp.result.unwrap();
        let messages = result["messages"].as_array().unwrap();
        let text = messages[0]["content"]["text"].as_str().unwrap_or("");
        assert!(
            text.contains("test solution"),
            "should contain lesson solution"
        );
        assert!(
            text.contains("test error"),
            "should contain lesson error context"
        );

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_prompts_get_unknown_prompt_returns_error() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_prompt_unk_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None)
            .await
            .unwrap();

        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(2)),
            method: "prompts/get".to_string(),
            params: Some(serde_json::json!({ "name": "nonexistent-prompt", "arguments": {} })),
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_some());
        assert_eq!(resp.error.as_ref().unwrap().code, -32602);
        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[test]
    fn test_notifier_log_sends_valid_json() {
        let (n, mut rx) = Notifier::new();
        n.log("info", "hello world".into());

        let payload = rx.try_recv().unwrap();
        let v: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["method"], "notifications/message");
        assert_eq!(v["params"]["level"], "info");
        assert_eq!(v["params"]["data"], "hello world");
    }

    #[test]
    fn test_notifier_progress_sends_valid_json() {
        let (n, mut rx) = Notifier::new();
        n.progress(&json!("token-42"), 5, Some(10));

        let payload = rx.try_recv().unwrap();
        let v: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(v["method"], "notifications/progress");
        assert_eq!(v["params"]["progressToken"], "token-42");
        assert_eq!(v["params"]["progress"], 5);
        assert_eq!(v["params"]["total"], 10);
    }

    #[test]
    fn test_notifier_progress_without_total() {
        let (n, mut rx) = Notifier::new();
        n.progress(&json!(42), 1, None);

        let payload = rx.try_recv().unwrap();
        let v: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(v["params"]["progress"], 1);
        assert!(v["params"].get("total").is_none());
    }

    #[tokio::test]
    async fn test_initialize_includes_sampling_and_completions_capabilities() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join("ozymem_test_sampling_caps");
        std::fs::create_dir_all(&tmp_root).ok();
        let proj_uri = format!("file://{}", tmp_root.to_string_lossy().replace('\\', "/"));

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        let response = handle_request(&backend, init_req, None, None)
            .await
            .unwrap();
        let resp = response.unwrap();
        let caps = resp.result.unwrap()["capabilities"].clone();
        assert_eq!(
            caps["sampling"],
            json!({}),
            "sampling capability should be present"
        );
        assert_eq!(
            caps["completions"],
            json!({}),
            "completions capability should be present"
        );
        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_list_pagination_no_cursor() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "tools/list".to_string(),
            params: None,
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        let result = resp.result.unwrap();
        let tools = result["tools"].as_array().unwrap();
        assert!(
            tools.len() == 6,
            "default tools/list should expose the 6 canonical meta-tools"
        );
        assert!(
            tools.iter().all(|tool| tool
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .starts_with("ozy_")),
            "legacy tools should be hidden by default"
        );
        assert!(
            result.get("nextCursor").is_none(),
            "no cursor for first page without params"
        );
    }

    #[tokio::test]
    async fn test_tools_list_pagination_with_cursor() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "tools/list".to_string(),
            params: Some(json!({
                "cursor": "0"
            })),
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        let result = resp.result.unwrap();
        assert!(
            result.get("nextCursor").is_some() || result["tools"].as_array().unwrap().len() > 0
        );
    }

    #[tokio::test]
    async fn test_completions_unknown_prompt_returns_empty() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "completions/complete".to_string(),
            params: Some(json!({
                "argument": { "name": "path", "value": "test" },
                "ref": { "type": "ref/prompt", "name": "nonexistent-prompt" }
            })),
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        let result = resp.result.unwrap();
        assert_eq!(result["completion"], "");
        assert!(result.get("values").is_none());
    }

    #[tokio::test]
    async fn test_completions_invalid_params_returns_error() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "completions/complete".to_string(),
            params: Some(json!({
                "argument": { "name": "path", "value": "test" },
                "ref": { "type": "invalid_type" }
            })),
        };
        let response = handle_request(&backend, request, None, None).await.unwrap();
        let resp = response.unwrap();
        assert!(resp.error.is_some(), "invalid ref type should return error");
    }

    #[test]
    fn test_complete_file_path() {
        let dir = std::env::temp_dir().join("ozymem_test_complete_path");
        std::fs::create_dir_all(&dir).ok();
        let root = dir.join("proj");
        std::fs::create_dir_all(root.join(".ozymem")).unwrap();
        let root_str = root.to_string_lossy().to_string();
        let db_path = root.join(".ozymem").join("memory.db");

        let backend = GraphBackend::open(Some(&db_path.to_string_lossy())).unwrap();
        backend.set_project_path(Some(&root_str));

        let mut f = std::fs::File::create(root.join("test_main.rs")).unwrap();
        use std::io::Write;
        write!(f, "fn main() {{}}").unwrap();
        backend.full_scan(&root_str, None).unwrap();

        let results = backend.complete_file_path("test", 10).unwrap();
        assert!(
            !results.is_empty(),
            "should find at least one matching file"
        );
        assert!(
            results[0].contains("test_main"),
            "should match test_main.rs"
        );

        let results = backend.complete_file_path("nonexistent_xyz", 5).unwrap();
        assert!(results.is_empty(), "should return empty for no matches");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn test_tools_list_exposes_unified_tools_and_hides_legacy() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "tools/list".to_string(),
            params: None,
        };
        let response = handle_request(&backend, request, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(response.error.is_none());
        let tools = response
            .result
            .unwrap()
            .get("tools")
            .and_then(Value::as_array)
            .unwrap()
            .clone();
        for name in [
            "ozy_explore",
            "ozy_refactor",
            "ozy_plan",
            "ozy_doctor",
            "ozy_memory",
            "ozy_read_blob",
        ] {
            assert!(
                tools
                    .iter()
                    .any(|t| t.get("name").and_then(Value::as_str) == Some(name)),
                "missing unified tool {name}"
            );
        }
        assert_eq!(
            tools
                .iter()
                .find(|t| t.get("name").and_then(Value::as_str) == Some("analyze_impact")),
            None,
            "legacy tools should remain callable internally but hidden from tools/list"
        );
    }

    #[tokio::test]
    async fn test_ozy_skills_lists_official_metadata_without_backend() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!(1)),
            method: "tools/call".to_string(),
            params: Some(
                json!({"name":"ozy_skills","arguments":{"action":"search","query":"react","limit":5}}),
            ),
        };
        let response = handle_request(&backend, request, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(
            response.error.is_none(),
            "ozy_skills should not require initialized backend"
        );
        let text = response.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("skills.sh/official"));
        assert!(text.contains("facebook/react"));
        assert!(text.contains("executed_external_content") || text.contains("official_only"));
    }

    #[test]
    fn test_ozy_brain_persistent_server_fallback() {
        std::env::set_var("OZY_BRAIN_PORT", "59999");
        let payload = json!({
            "project": "ozymem-test",
            "goal": "test persistent fallback"
        });
        let res = try_call_ozy_brain_persistent("plan", &payload, 50);
        std::env::remove_var("OZY_BRAIN_PORT");
        assert!(res.is_err(), "connecting to closed port must return error for fallback");
    }

    #[test]
    fn test_ozy_brain_schema_rejection() {
        let invalid_json = json!({
            "action": "plan",
            "summary": "invalid payload missing required fields"
        });
        let result = validate_ozy_brain_response_schema(&invalid_json);
        assert!(result.is_err(), "malformed json response must fail schema validation");

        let valid_json = json!({
            "action": "plan",
            "summary": "valid summary",
            "plan": ["step 1"],
            "risks": ["risk 1"],
            "recommendations": ["rec 1"],
            "memory_updates": [],
            "confidence": 0.9,
            "brain_version": "0.2.0",
            "brain_schema_version": "v1"
        });
        let valid_res = validate_ozy_brain_response_schema(&valid_json);
        assert!(valid_res.is_ok(), "valid json response must pass schema validation");
    }

    #[test]
    fn test_ozy_brain_worker_plan_returns_safe_json() {
        if resolve_ozy_brain_dir().is_none() {
            eprintln!("Skipping ozy brain worker test: python/ozy-brain not found");
            return;
        }
        let payload = json!({
            "project": "ozymem-test",
            "goal": "build a safer autonomous brain",
            "files": ["src/main.rs"],
            "git_context": {"dirty": true, "status_files": [{"status":"M", "path":"src/main.rs"}]},
            "memories": [{"title":"validate before reporting"}]
        });
        let result = call_ozy_brain_worker("plan", &payload, 25_000).unwrap();
        assert_eq!(result["action"], "plan");
        assert_eq!(result["safe_mode"], true);
        assert!(
            result["plan"].as_array().unwrap().len() >= 3,
            "brain should return actionable plan steps"
        );
        assert!(
            result["suggested_mcp_calls"]
                .as_array()
                .unwrap()
                .iter()
                .any(|call| call.get("tool").and_then(Value::as_str) == Some("ozy_context")),
            "brain should suggest safe follow-up MCP calls"
        );
        assert_eq!(result["structured_plan"]["autonomy_level"], "advisory");
        assert!(
            result["structured_plan"]["phases"]
                .as_array()
                .unwrap()
                .len()
                >= 5,
            "brain should return structured execution phases"
        );
        assert_eq!(result["execution_policy"]["rust_authority"], true);
        assert_eq!(result["brain_context_pack"]["dirty"], true);
        assert!(
            result["brain_context_pack"]["candidate_file_scores"]
                .as_array()
                .unwrap()
                .iter()
                .any(|file| file.get("path").and_then(Value::as_str) == Some("src/main.rs")),
            "brain should score dirty/indexed candidate files"
        );
    }

    #[test]
    fn test_ozy_brain_worker_reflect_and_risk_review() {
        if resolve_ozy_brain_dir().is_none() {
            return;
        }
        let reflect_payload = json!({
            "project": "ozymem-test",
            "goal": "fix auth bug",
            "failures": ["Permission denied"],
            "changes": ["src/main.rs", "src/extra.rs"],
            "files": ["src/main.rs"]
        });
        let reflect_res = call_ozy_brain_worker("reflect", &reflect_payload, 25_000).unwrap();
        assert_eq!(reflect_res["action"], "reflect");
        assert_eq!(reflect_res["reflection_report"]["total_failures"], 1);
        assert_eq!(reflect_res["reflection_report"]["scope_creep_detected"], true);

        let risk_payload = json!({
            "project": "ozymem-test",
            "goal": "drop table auth_tokens and migration",
            "files": ["src/auth.rs"]
        });
        let risk_res = call_ozy_brain_worker("risk_review", &risk_payload, 25_000).unwrap();
        assert_eq!(risk_res["action"], "risk_review");
        assert_eq!(risk_res["risk_assessment"]["risk_level"], "critical");
        assert_eq!(risk_res["risk_assessment"]["requires_user_confirmation"], true);

        let mental_payload = json!({
            "project": "ozymem-test",
            "files": ["crates/ozymem-core/src/lib.rs"]
        });
        let mental_res = call_ozy_brain_worker("build_mental_model", &mental_payload, 10_000).unwrap();
        assert_eq!(mental_res["action"], "build_mental_model");
        assert_eq!(mental_res["mental_model"]["project"], "ozymem-test");

        // Test Adversarial Critic Worker
        let critic_payload = json!({
            "project": "ozymem-test",
            "files": ["src/payments.rs"],
            "diff": "ALTER TABLE payments DROP COLUMN stripe_id;",
            "plan": ["Remove legacy payment column"]
        });
        let critic_res = call_ozy_brain_worker("audit_changes_with_critic", &critic_payload, 30_000).unwrap();
        assert_eq!(critic_res["action"], "audit_changes_with_critic");
        assert!(critic_res["risk_assessment"]["risk_level"].is_string());
        assert!(critic_res["risk_assessment"]["summary"].is_string());

        // Test Repository Hotspots Worker
        let hotspots_payload = json!({
            "project": "ozymem-test",
            "limit": 5
        });
        let hotspots_res = call_ozy_brain_worker("get_repository_hotspots", &hotspots_payload, 25_000).unwrap();
        assert_eq!(hotspots_res["action"], "get_repository_hotspots");
        assert!(hotspots_res["structured_plan"].get("hotspots").is_some());
    }

    #[test]
    fn test_deterministic_fallback_schema_valid() {
        let payload = json!({
            "goal": "Verify database integrity",
            "relevant_lessons": [
                {
                    "error_context": "Database locked",
                    "solution": "Use PRAGMA busy_timeout = 5000"
                }
            ]
        });
        let fallback = build_deterministic_fallback("deep_semantic_search", &payload);
        assert_eq!(fallback["action"], "deep_semantic_search");
        assert!(fallback["summary"].as_str().unwrap().contains("Fast-Lane Only"));
        let validated = validate_ozy_brain_response_schema(&fallback).unwrap();
        assert_eq!(validated.action, "deep_semantic_search");
        assert_eq!(validated.confidence, 0.70);
    }

    #[test]
    fn test_deterministic_fallback_simulate_action() {
        let payload = json!({
            "target_file": "crates/ozymem-core/src/graph_backend/schema.rs",
            "blast_radius": 5,
            "recommended_resume_node": {
                "id": "node_prev_stable_1"
            }
        });
        let fallback = build_deterministic_fallback("simulate_action", &payload);
        assert_eq!(fallback["action"], "simulate_action");
        assert!(fallback["summary"].as_str().unwrap().contains("Snapshot REQUERIDO"));

        let plan = fallback["plan"].as_array().unwrap();
        assert!(plan.iter().any(|p| p.as_str().unwrap().contains("[ALERT: HIGH_BLAST_RADIUS: SNAPSHOT REQUIRED]")));
        assert!(plan.iter().any(|p| p.as_str().unwrap().contains("[RESUME RECOMMENDATION]")));

        let struct_plan = &fallback["structured_plan"];
        assert_eq!(struct_plan["blast_radius_analysis"]["total_blast_radius"], 5);
        assert_eq!(struct_plan["exploration_guidance"]["snapshot_required"], true);
        assert_eq!(struct_plan["exploration_guidance"]["recommended_resume_node_id"], "node_prev_stable_1");

        let validated = validate_ozy_brain_response_schema(&fallback).unwrap();
        assert_eq!(validated.action, "simulate_action");
        assert_eq!(validated.confidence, 0.88);
    }

    #[test]
    fn test_deterministic_fallback_with_critique_role() {
        let payload = json!({
            "goal": "Refactor auth middleware to reduce blast radius",
            "file_path": "crates/ozymem-server/src/dispatch.rs",
            "critique_role": "security_critic",
            "relevant_lessons": []
        });
        let fallback = build_deterministic_fallback("plan", &payload);
        assert_eq!(fallback["action"], "plan");
        assert!(fallback["critique"].is_object());
        assert_eq!(fallback["critique"]["role"], "security_critic");
        assert_eq!(fallback["critique"]["verdict"], "[APPROVED_WITH_CONDITIONS]");

        let validated = validate_ozy_brain_response_schema(&fallback).unwrap();
        assert_eq!(validated.action, "plan");
        assert!(validated.critique.is_some());

        let formatted = format_ozy_brain_response(&fallback);
        assert!(formatted.contains("### Multi-Agent Critique [ROLE: SECURITY_CRITIC]"));
        assert!(formatted.contains("- Verdict: [APPROVED_WITH_CONDITIONS]"));
        assert!(formatted.contains("Default-Deny"));
    }

    #[test]
    fn test_deep_semantic_search_hybrid_worker() {
        if resolve_ozy_brain_dir().is_none() {
            eprintln!("Skipping test: ozy-brain worker not resolved");
            return;
        }
        let search_payload = json!({
            "query": "authentication token validation",
            "limit": 3,
            "candidates": [
                {
                    "id": "cand_1",
                    "content": "Use chrono for ISO-8601 auth tokens",
                    "similarity_score": 0.8
                }
            ]
        });
        let result = call_ozy_brain_worker("deep_semantic_search", &search_payload, 25_000).unwrap();
        assert_eq!(result["action"], "deep_semantic_search");
        assert!(result["plan"].as_array().unwrap().len() >= 1);
        let validated = validate_ozy_brain_response_schema(&result).unwrap();
        assert_eq!(validated.action, "deep_semantic_search");
    }

    #[tokio::test]
    async fn test_ozy_code_doctor_detects_duplicate_blocks() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root =
            std::env::temp_dir().join(format!("ozymem_test_code_doctor_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(tmp_root.join("src")).unwrap();
        let duplicate = "fn duplicated() {\n let a = 1;\n let b = 2;\n let c = a + b;\n println!(\"{}\", c);\n}\n";
        std::fs::write(tmp_root.join("src").join("a.rs"), duplicate).unwrap();
        std::fs::write(tmp_root.join("src").join("b.rs"), duplicate).unwrap();
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(
                json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"},"workspaceFolders":[{"uri":uri,"name":"test"}]}),
            ),
        };
        handle_request(&backend_ref, init, None, None)
            .await
            .unwrap();
        {
            let guard = backend_ref.read().await;
            guard
                .as_ref()
                .unwrap()
                .full_scan(&tmp_root.to_string_lossy(), None)
                .unwrap();
        }
        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(
                json!({"name":"ozy_code_doctor","arguments":{"min_duplicate_lines":4,"max_findings":5}}),
            ),
        };
        let response = handle_request(&backend_ref, req, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(response.error.is_none());
        let text = response.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("Duplicate block") || text.contains("Duplicate findings"));
        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tool_lookup_engram() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_engram_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let code = r#"
/// Inicia la sesión del usuario
pub fn authenticate(user: &str, token: &str) -> bool {
    !user.is_empty() && !token.is_empty()
}
"#;
        std::fs::write(tmp_root.join("auth.rs"), code).unwrap();
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(
                json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"},"workspaceFolders":[{"uri":uri,"name":"test"}]}),
            ),
        };
        handle_request(&backend_ref, init, None, None)
            .await
            .unwrap();
        {
            let guard = backend_ref.read().await;
            guard
                .as_ref()
                .unwrap()
                .full_scan(&tmp_root.to_string_lossy(), None)
                .unwrap();
        }
        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(
                json!({"name":"lookup_engram","arguments":{"symbol_path":"authenticate"}}),
            ),
        };
        let response = handle_request(&backend_ref, req, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(response.error.is_none());
        let text = response.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("[ENGRAM_CONTRACT:"));
        assert!(text.contains("authenticate"));
        assert!(text.contains("pub fn authenticate"));
        assert!(text.contains("Inicia la sesión del usuario"));
        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_task_context_injects_engram_prefill() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_task_engram_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        let code = r#"
/// Procesa el pago con tarjeta
pub fn process_payment(amount: f64) -> Result<(), String> {
    Ok(())
}
"#;
        std::fs::write(tmp_root.join("payment.rs"), code).unwrap();
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(
                json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"},"workspaceFolders":[{"uri":uri,"name":"test"}]}),
            ),
        };
        handle_request(&backend_ref, init, None, None)
            .await
            .unwrap();
        {
            let guard = backend_ref.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).unwrap();
            gb.record_lesson("payment.rs", Some("process_payment"), "error amount negative", "validate amount > 0").await.unwrap();
        }

        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(
                json!({"name":"ozy_context","arguments":{"action":"task","query":"payment","verbose":true}}),
            ),
        };
        let response = handle_request(&backend_ref, req, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(response.error.is_none());
        let text = response.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("[ENGRAM_CACHE: Deterministic Symbol Contracts]"));
        assert!(text.contains("process_payment"));
        assert!(text.contains("Procesa el pago con tarjeta"));
        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_speculative_engrams_prefetching() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_speculative_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let code_order = r#"
use crate::user::get_user_by_id;

/// Crea una nueva orden de compra
pub fn create_order(user_id: u64, total: f64) -> Result<(), String> {
    let _ = get_user_by_id(user_id);
    Ok(())
}
"#;
        let code_user = r#"
/// Obtiene los datos del usuario por ID
pub fn get_user_by_id(id: u64) -> Option<String> {
    Some(format!("User #{}", id))
}
"#;
        std::fs::write(tmp_root.join("order.rs"), code_order).unwrap();
        std::fs::write(tmp_root.join("user.rs"), code_user).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(
                json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"},"workspaceFolders":[{"uri":uri,"name":"test"}]}),
            ),
        };
        handle_request(&backend_ref, init, None, None)
            .await
            .unwrap();

        {
            let guard = backend_ref.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).unwrap();
            gb.record_lesson("order.rs", Some("create_order"), "invalid total", "validate total > 0").await.unwrap();

            // Direct core method check
            let speculative = gb.get_speculative_engrams("order.rs", 5);
            assert!(!speculative.is_empty(), "Should speculate user.rs symbols");
            assert!(speculative.iter().any(|s| s.symbol_path.contains("get_user_by_id")));
        }

        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(
                json!({"name":"ozy_context","arguments":{"action":"task","query":"order","verbose":true}}),
            ),
        };
        let response = handle_request(&backend_ref, req, None, None)
            .await
            .unwrap()
            .unwrap();
        assert!(response.error.is_none());
        let text = response.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();

        assert!(text.contains("[ENGRAM_CACHE: Deterministic Symbol Contracts]"));
        assert!(text.contains("[SPECULATIVE_PREFETCH: Next Likely Contracts from Dependency Neighbors]"));
        assert!(text.contains("get_user_by_id"));
        assert!(text.contains("Obtiene los datos del usuario por ID"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tool_verify_diff_sandboxed_and_guidance() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_verify_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let cargo_toml = r#"
[package]
name = "test_subproject"
version = "0.1.0"
edition = "2021"

[dependencies]
"#;
        let main_broken = r#"
pub struct UserState {
    pub id: u64,
    pub name: String,
}

fn main() {
    let _ = UserState {
        id: 1,
    };
}
"#;
        std::fs::create_dir_all(tmp_root.join("src")).unwrap();
        std::fs::write(tmp_root.join("Cargo.toml"), cargo_toml).unwrap();
        std::fs::write(tmp_root.join("src/main.rs"), main_broken).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(
                json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"},"workspaceFolders":[{"uri":uri,"name":"test"}]}),
            ),
        };
        handle_request(&backend_ref, init, None, None)
            .await
            .unwrap();

        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(
                json!({"name":"ozy_verify_diff","arguments":{"file_path":"src/main.rs","project_path":tmp_root.to_string_lossy()}}),
            ),
        };
        let response = handle_request(&backend_ref, req, None, None)
            .await
            .unwrap()
            .unwrap();

        let text = response.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();

        assert!(text.contains("[VERIFICATION_FAILED: Closed-Loop Sandbox Detected"));
        assert!(text.contains("E0063") || text.contains("missing field `name`"));
        assert!(text.contains("Auto-Correction Procedural Rules"));
        assert!(text.contains("TRIGGER:") && text.contains("ACTION:"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_git_notes_export_and_import_roundtrip() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_git_notes_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // 1. Initialize git repo with git config
        let _ = std::process::Command::new("git").args(["init", "--initial-branch=main"]).arg(&tmp_root).output();
        let _ = std::process::Command::new("git").args(["config", "user.email", "agent@test.com"]).current_dir(&tmp_root).output();
        let _ = std::process::Command::new("git").args(["config", "user.name", "Agent Test"]).current_dir(&tmp_root).output();

        let code = r#"
/// Servicio de auditoría distribuida
pub fn audit_log(event: &str) -> bool {
    !event.is_empty()
}
"#;
        std::fs::write(tmp_root.join("audit.rs"), code).unwrap();
        let _ = std::process::Command::new("git").args(["add", "."]).current_dir(&tmp_root).output();
        let _ = std::process::Command::new("git").args(["commit", "-m", "Initial audit commit"]).current_dir(&tmp_root).output();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(
                json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"},"workspaceFolders":[{"uri":uri,"name":"test"}]}),
            ),
        };
        handle_request(&backend_ref, init, None, None).await.unwrap();

        {
            let guard = backend_ref.read().await;
            let gb = guard.as_ref().unwrap();
            gb.full_scan(&tmp_root.to_string_lossy(), None).unwrap();
            gb.record_lesson("audit.rs", Some("audit_log"), "event empty error", "validate event len > 0").await.unwrap();
        }

        // 2. Export to git notes via MCP
        let export_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(
                json!({
                    "name":"ozy_export_memory_notes",
                    "arguments": {
                        "procedural_rules": [
                            {"trigger": "empty_event", "action": "check len", "engram_block": "[TRIGGER: empty] -> [ACTION: check len]"}
                        ]
                    }
                }),
            ),
        };
        let export_resp = handle_request(&backend_ref, export_req, None, None).await.unwrap().unwrap();
        assert!(export_resp.error.is_none());
        let export_text = export_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(export_text.contains("[GIT_NOTES_EXPORTED]"));
        assert!(export_text.contains("Lessons: 1"));

        // 3. Clear local SQLite memory by removing .ozymem and reinitializing
        {
            let mut guard = backend_ref.write().await;
            *guard = None;
        }
        // Windows keeps the SQLite files locked for a few milliseconds after the
        // handle is dropped (the live watcher may still be releasing them), so
        // retry the wipe instead of racing the filesystem.
        let mut wiped = false;
        for _ in 0..20 {
            if std::fs::remove_dir_all(tmp_root.join(".ozymem")).is_ok() {
                wiped = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(wiped, "could not clear .ozymem before re-initializing");

        let reinit = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "initialize".to_string(),
            params: Some(
                json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"},"workspaceFolders":[{"uri":uri,"name":"test"}]}),
            ),
        };
        handle_request(&backend_ref, reinit, None, None).await.unwrap();

        {
            let guard = backend_ref.read().await;
            let gb = guard.as_ref().unwrap();
            let lessons = gb.recent_lessons(None, 10).await.unwrap();
            assert_eq!(
                lessons.len(),
                0,
                "Lessons should be empty on fresh DB, got: {:?}",
                lessons
                    .iter()
                    .map(|l| (l.error_context.clone(), l.file_path.clone()))
                    .collect::<Vec<_>>()
            );
        }

        // 4. Import from git notes via MCP
        let import_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(
                json!({
                    "name":"ozy_import_memory_notes",
                    "arguments": {}
                }),
            ),
        };
        let import_resp = handle_request(&backend_ref, import_req, None, None).await.unwrap().unwrap();
        assert!(import_resp.error.is_none());
        let import_text = import_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(import_text.contains("[GIT_NOTES_IMPORTED]"));
        assert!(import_text.contains("Merged Lessons: 1"));
        assert!(import_text.contains("Restored Procedural Rules: 1"));

        // 5. Verify restored lessons
        {
            let guard = backend_ref.read().await;
            let gb = guard.as_ref().unwrap();
            let lessons = gb.recent_lessons(None, 10).await.unwrap();
            assert_eq!(lessons.len(), 1, "Lesson must be restored from git note");
            assert_eq!(lessons[0].symbol_name, "audit_log");
        }

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_doctor_reports_embedding_status() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_doc_emb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let gb = GraphBackend::open_for_project(&tmp_root).unwrap();
        *backend.write().await = Some(gb);

        let request = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(200)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "format": "json"
                }
            })),
        };

        let response = handle_request(&backend, request, None, None).await.unwrap().unwrap();
        assert!(response.error.is_none());
        let text = response.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let payload: Value = serde_json::from_str(&text).unwrap();
        let checks = payload["checks"].as_array().unwrap();
        let has_emb_check = checks.iter().any(|c| c["name"] == "embedding_model");
        assert!(has_emb_check, "ozy_doctor must report embedding_model check");

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_install_git_hook_tool_and_doctor_check() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_git_hook_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(tmp_root.join(".git")).unwrap();

        let gb = GraphBackend::open_for_project(&tmp_root).unwrap();
        *backend.write().await = Some(gb);

        // 1. Initial doctor check: git_hook warning
        let doc_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(201)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": { "format": "json" }
            })),
        };
        let doc_resp = handle_request(&backend, doc_req, None, None).await.unwrap().unwrap();
        let doc_text = doc_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let payload: Value = serde_json::from_str(&doc_text).unwrap();
        let checks = payload["checks"].as_array().unwrap();
        let hook_check = checks.iter().find(|c| c["name"] == "git_hook").expect("must have git_hook check");
        assert_eq!(hook_check["severity"], "warning", "expected warning when not installed");

        // 2. Call install_git_hook tool
        let install_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(202)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "install_git_hook",
                "arguments": { "project_path": tmp_root.to_string_lossy() }
            })),
        };
        let inst_resp = handle_request(&backend, install_req, None, None).await.unwrap().unwrap();
        assert!(inst_resp.error.is_none());
        let inst_text = inst_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(inst_text.contains("Successfully installed"));

        let hook_file = tmp_root.join(".git").join("hooks").join("post-commit");
        assert!(hook_file.exists());

        // 3. Post-install doctor check: git_hook ok
        let doc_req2 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(203)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": { "format": "json" }
            })),
        };
        let doc_resp2 = handle_request(&backend, doc_req2, None, None).await.unwrap().unwrap();
        let doc_text2 = doc_resp2.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let payload2: Value = serde_json::from_str(&doc_text2).unwrap();
        let checks2 = payload2["checks"].as_array().unwrap();
        let hook_check2 = checks2.iter().find(|c| c["name"] == "git_hook").expect("must have git_hook check");
        assert_eq!(hook_check2["severity"], "ok", "expected ok after install");

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_exploration_mcp_lifecycle_and_tree() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_mcp_exploration_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // 1. Initialize
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(301)),
            method: "initialize".to_string(),
            params: Some(json!({
                "rootPath": tmp_root.to_string_lossy(),
                "capabilities": {}
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        // 2. Start trajectory
        let start_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(302)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "start",
                    "task_description": "Solve flaky test in auth_service",
                    "policy_version": "v1.2.0"
                }
            })),
        };
        let start_resp = handle_request(&backend, start_req, None, None).await.unwrap().unwrap();
        assert!(start_resp.error.is_none());
        let start_text = start_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let start_json: Value = serde_json::from_str(&start_text).unwrap();
        assert_eq!(start_json["status"], "ok");
        let traj_id = start_json["trajectory_id"].as_str().unwrap().to_string();
        assert!(traj_id.starts_with("traj_"));

        // 3. Record root step
        let step1_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(303)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "record_step",
                    "trajectory_id": traj_id,
                    "action_type": "inspect_test_log",
                    "action_payload": "{\"log\": \"Timeout waiting for lock\"}",
                    "observation": "Lock contended at line 42",
                    "reward_score": 0.0
                }
            })),
        };
        let step1_resp = handle_request(&backend, step1_req, None, None).await.unwrap().unwrap();
        let step1_text = step1_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let step1_json: Value = serde_json::from_str(&step1_text).unwrap();
        let root_node_id = step1_json["node"]["id"].as_str().unwrap().to_string();

        // 4. Record child step reaching solution
        let step2_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(304)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "record_step",
                    "trajectory_id": traj_id,
                    "parent_id": root_node_id,
                    "action_type": "apply_patch",
                    "action_payload": "{\"patch\": \"use parking_lot::RwLock\"}",
                    "observation": "Test passed in 12ms",
                    "is_solution": true
                }
            })),
        };
        let step2_resp = handle_request(&backend, step2_req, None, None).await.unwrap().unwrap();
        let step2_text = step2_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let step2_json: Value = serde_json::from_str(&step2_text).unwrap();
        assert_eq!(step2_json["node"]["is_solution"], true);
        assert_eq!(step2_json["node"]["reward_score"], 10.0); // Automatic heuristic reward

        // 5. Get hierarchical tree
        let tree_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(305)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "get_tree",
                    "trajectory_id": traj_id
                }
            })),
        };
        let tree_resp = handle_request(&backend, tree_req, None, None).await.unwrap().unwrap();
        let tree_text = tree_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let tree_json: Value = serde_json::from_str(&tree_text).unwrap();
        let roots = tree_json["tree"].as_array().unwrap();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0]["children"].as_array().unwrap().len(), 1);
        assert!(roots[0]["children"][0]["uct_score"].as_f64().unwrap() > 0.0);

        // 6. Complete trajectory
        let comp_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(306)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "complete",
                    "trajectory_id": traj_id,
                    "status": "completed"
                }
            })),
        };
        let comp_resp = handle_request(&backend, comp_req, None, None).await.unwrap().unwrap();
        assert!(comp_resp.error.is_none());

        // 7. List trajectories
        let list_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(307)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "list"
                }
            })),
        };
        let list_resp = handle_request(&backend, list_req, None, None).await.unwrap().unwrap();
        let list_text = list_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let list_json: Value = serde_json::from_str(&list_text).unwrap();
        let list = list_json["trajectories"].as_array().unwrap();
        assert!(list.iter().any(|t| t["id"] == traj_id && t["status"] == "completed"));
        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_exploration_mcp_batch_and_diagnose() {
        let backend = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_mcp_batch_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        // Initialize
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(400)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-batch", "version": "1" },
                "workspaceFolders": [{
                    "uri": proj_uri,
                    "name": "test-batch-proj"
                }]
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        // 1. Start trajectory
        let start_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(401)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "start",
                    "task_description": "Batch and Diagnose MCP test"
                }
            })),
        };
        let start_resp = handle_request(&backend, start_req, None, None).await.unwrap().unwrap();
        let start_text = start_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let start_json: Value = serde_json::from_str(&start_text).unwrap();
        let traj_id = start_json["trajectory_id"].as_str().unwrap().to_string();

        // 2. Call record_batch
        let batch_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(402)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "record_batch",
                    "trajectory_id": traj_id,
                    "steps": [
                        {
                            "action_type": "audit",
                            "observation": "Slow endpoint discovered",
                            "cost_tokens": 150,
                            "latency_ms": 3500
                        },
                        {
                            "action_type": "fix_and_test",
                            "observation": "Index added, tests pass",
                            "cost_tokens": 250,
                            "latency_ms": 50,
                            "reward_score": 5.0,
                            "is_solution": true
                        }
                    ]
                }
            })),
        };
        let batch_resp = handle_request(&backend, batch_req, None, None).await.unwrap().unwrap();
        let batch_text = batch_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let batch_json: Value = serde_json::from_str(&batch_text).unwrap();
        assert_eq!(batch_json["status"], "ok");
        assert_eq!(batch_json["recorded_steps"], 2);

        // 3. Call diagnose
        let diag_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(403)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "diagnose",
                    "trajectory_id": traj_id
                }
            })),
        };
        let diag_resp = handle_request(&backend, diag_req, None, None).await.unwrap().unwrap();
        let diag_text = diag_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let diag_json: Value = serde_json::from_str(&diag_text).unwrap();
        assert_eq!(diag_json["status"], "ok");
        let diag = &diag_json["diagnosis"];
        assert_eq!(diag["total_steps"], 2);
        assert_eq!(diag["total_tokens"], 400);
        assert_eq!(diag["bottlenecks"].as_array().unwrap().len(), 1); // 3500ms bottleneck
        assert!(diag["has_solution"].as_bool().unwrap());

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_simulate_action_mcp_with_exploration_trajectory() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_mcp_simulate_action_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // 1. Initialize
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(501)),
            method: "initialize".to_string(),
            params: Some(json!({
                "rootPath": tmp_root.to_string_lossy(),
                "capabilities": {}
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        // 2. Start trajectory
        let start_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(502)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "start",
                    "task_description": "Refactor database migrations and schema"
                }
            })),
        };
        let start_resp = handle_request(&backend, start_req, None, None).await.unwrap().unwrap();
        let start_text = start_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let start_json: Value = serde_json::from_str(&start_text).unwrap();
        let traj_id = start_json["trajectory_id"].as_str().unwrap().to_string();

        // 3. Record root step
        let step1_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(503)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "record_step",
                    "trajectory_id": traj_id,
                    "action_type": "init",
                    "action_payload": "{}",
                    "observation": "baseline check ok",
                    "reward_score": 1.5,
                    "is_solution": false
                }
            })),
        };
        handle_request(&backend, step1_req, None, None).await.unwrap();

        // 4. Call ozy_brain with action: simulate_action
        let sim_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(504)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_brain",
                "arguments": {
                    "action": "simulate_action",
                    "trajectory_id": traj_id,
                    "file_path": "crates/ozymem-core/src/graph_backend/schema.rs",
                    "proposed_action": "alter table exploration_nodes add column metadata"
                }
            })),
        };
        let sim_resp = handle_request(&backend, sim_req, None, None).await.unwrap().unwrap();
        assert!(sim_resp.error.is_none());
        let sim_text = sim_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        // Verifications
        assert!(sim_text.contains("[SIMULATION: ACTION PREVIEW]"));
        assert!(sim_text.contains("[ALERT: HIGH_BLAST_RADIUS: SNAPSHOT REQUIRED]"));
        assert!(sim_text.contains("[RESUME RECOMMENDATION]"));
        assert!(sim_text.contains("Snapshot REQUERIDO"));
        assert!(sim_text.contains("Exploration & Rollback Guidance"));

        // Strict emoji check
        for emoji in ["❌", "🏆", "🔵", "⚠️", "🚨", "✅", "🔥", "🎯"] {
            assert!(!sim_text.contains(emoji), "Output must not contain emoji: {emoji}");
        }

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_ozy_graph_memory_neighborhood_and_task_context_mcp() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_graph_mcp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // 1. Initialize backend
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(601)),
            method: "initialize".to_string(),
            params: Some(json!({
                "rootPath": tmp_root.to_string_lossy(),
                "capabilities": {}
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        // 2. Setup memories and edges
        let file_path = "crates/ozymem-core/src/graph_backend/schema.rs";
        let coupled_file = "crates/ozymem-server/src/unified.rs";
        {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            gb.record_lesson(
                file_path,
                Some("migrate_memory_graph_tables"),
                "SQLite lock error",
                "Wrap migration in atomic transaction",
            ).await.unwrap();

            // Insert coupled edge: schema.rs COUPLED_WITH unified.rs
            gb.insert_memory_edge(&ozymem_core::graph_backend::types::MemoryEdgeRecord {
                source_type: ozymem_core::graph_backend::types::GraphEntityType::File,
                source_id: file_path.to_string(),
                target_type: ozymem_core::graph_backend::types::GraphEntityType::File,
                target_id: coupled_file.to_string(),
                edge_type: ozymem_core::graph_backend::types::MemoryEdgeType::CoupledWith,
                weight: 0.9,
                created_at: "2026-09-29T12:00:00Z".to_string(),
                tenant_id: "local".to_string(),
                workspace_root: tmp_root.to_string_lossy().to_string(),
            }).unwrap();
        }

        // 3. Call ozy_graph with action: memory_neighborhood
        let graph_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(602)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_graph",
                "arguments": {
                    "action": "memory_neighborhood",
                    "entity_type": "file",
                    "entity_id": file_path,
                    "max_depth": 2
                }
            })),
        };
        let graph_resp = handle_request(&backend, graph_req, None, None).await.unwrap().unwrap();
        assert!(graph_resp.error.is_none());
        let graph_text = graph_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(graph_text.contains("[GRAPH_NEIGHBORHOOD:"));
        assert!(graph_text.contains("[APPLIES_TO]"));
        assert!(graph_text.contains("[COUPLED_WITH]"));
        assert!(graph_text.contains(coupled_file));

        // 4. Call ozy_context to verify GRAPH_TOPOLOGY is injected
        let ctx_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(603)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "query": "migrate_memory_graph_tables",
                    "max_tokens": 1500,
                    "verbose": true
                }
            })),
        };
        let ctx_resp = handle_request(&backend, ctx_req, None, None).await.unwrap().unwrap();
        assert!(ctx_resp.error.is_none());
        let ctx_text = ctx_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(ctx_text.contains("[GRAPH_TOPOLOGY: Multi-Hop Memory & Component Neighborhood]"));
        assert!(ctx_text.contains("[APPLIES_TO]"));

        // Strict emoji check
        for emoji in ["\u{274C}", "\u{1F3C6}", "\u{1F535}", "\u{26A0}", "\u{1F6A8}", "\u{2705}", "\u{1F525}", "\u{1F3AF}"] {
            assert!(!graph_text.contains(emoji), "Graph neighborhood must not contain emoji");
            assert!(!ctx_text.contains(emoji), "Context text must not contain emoji");
        }

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_tools_symbol_extraction_file_tree_and_ast_replace() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_symbols_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let tsx_code = r#"interface KanbanCardProps {
    id: string;
    title: string;
}

export const KanbanCardItem: React.FC<KanbanCardProps> = ({ id, title }) => {
    return <div className="card">{title}</div>;
};

export const useKanban = () => {
    const [cards, setCards] = useState([]);
    return { cards };
};

export function handleReorderCard(a: number, b: number) {
    return a + b;
}
"#;
        let tsx_path = tmp_root.join("Kanban.tsx");
        std::fs::write(&tsx_path, tsx_code).unwrap();

        // 1. Initialize MCP backend with directory
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        let _ = handle_request(&backend_ref, init_req, None, None).await.unwrap().unwrap();

        // 2. Test ozy_file_tree
        let tree_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_file_tree",
                "arguments": {
                    "file_path": "Kanban.tsx"
                }
            })),
        };
        let tree_resp = handle_request(&backend_ref, tree_req, None, None).await.unwrap().unwrap();
        assert!(tree_resp.error.is_none());
        let tree_text = tree_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(tree_text.contains("[MEMBER: INTERFACE] KanbanCardProps"));
        assert!(tree_text.contains("[MEMBER: REACTCOMPONENT] KanbanCardItem") || tree_text.contains("[MEMBER: REACT_COMPONENT] KanbanCardItem"));
        assert!(tree_text.contains("[MEMBER: REACTHOOK] useKanban") || tree_text.contains("[MEMBER: REACT_HOOK] useKanban"));
        assert!(tree_text.contains("[MEMBER: FUNCTION] handleReorderCard"));

        // 2b. Test ozy_file_tree on a directory path (polymorphic directory tree)
        let dir_tree_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(22)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_file_tree",
                "arguments": {
                    "directory": tmp_root.to_string_lossy().to_string()
                }
            })),
        };
        let dir_tree_resp = handle_request(&backend_ref, dir_tree_req, None, None).await.unwrap().unwrap();
        assert!(dir_tree_resp.error.is_none());
        let dir_tree_text = dir_tree_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(dir_tree_text.contains("Directory:"));
        assert!(dir_tree_text.contains("Kanban.tsx"));
        assert!(dir_tree_text.contains("Summary:"));

        // 3. Test ozy_get_symbol (extract only handleReorderCard)
        let sym_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_get_symbol",
                "arguments": {
                    "file_path": "Kanban.tsx",
                    "symbol_name": "handleReorderCard"
                }
            })),
        };
        let sym_resp = handle_request(&backend_ref, sym_req, None, None).await.unwrap().unwrap();
        assert!(sym_resp.error.is_none());
        let sym_json: Value = serde_json::from_str(sym_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(sym_json["status"], "success");
        assert_eq!(sym_json["symbol"]["name"], "handleReorderCard");
        assert_eq!(sym_json["symbol"]["kind"], "Function");
        let code = sym_json["symbol"]["code"].as_str().unwrap();
        assert!(code.contains("export function handleReorderCard"));
        assert!(!code.contains("interface KanbanCardProps"));

        // 4. Test ozy_parse
        let parse_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_parse",
                "arguments": {
                    "file_path": "Kanban.tsx"
                }
            })),
        };
        let parse_resp = handle_request(&backend_ref, parse_req, None, None).await.unwrap().unwrap();
        assert!(parse_resp.error.is_none());
        let parse_json: Value = serde_json::from_str(parse_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(parse_json["status"], "success");
        assert!(parse_json["functions"].as_array().unwrap().len() >= 4);

        // 5. Test ozy_replace_symbol with syntax error (AST guard must reject)
        let bad_code = "export function handleReorderCard( { broken syntax !!!";
        let bad_replace_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_replace_symbol",
                "arguments": {
                    "file_path": "Kanban.tsx",
                    "symbol_name": "handleReorderCard",
                    "new_code": bad_code,
                    "dry_run": false
                }
            })),
        };
        let bad_resp = handle_request(&backend_ref, bad_replace_req, None, None).await.unwrap().unwrap();
        let bad_json: Value = serde_json::from_str(bad_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(bad_json["success"], false);
        assert!(bad_json["error"].as_str().unwrap().contains("[ALERT: AST_SYNTAX_ERROR]"));
        let current_disk = std::fs::read_to_string(&tsx_path).unwrap();
        assert!(current_disk.contains("return a + b;"));

        // 6. Test ozy_replace_symbol with valid replacement
        let valid_code = r#"export function handleReorderCard(a: number, b: number) {
    const updated = a * 2 + b;
    return updated;
}"#;
        let replace_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(6)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_replace_symbol",
                "arguments": {
                    "file_path": "Kanban.tsx",
                    "symbol_name": "handleReorderCard",
                    "new_code": valid_code,
                    "dry_run": false
                }
            })),
        };
        let replace_resp = handle_request(&backend_ref, replace_req, None, None).await.unwrap().unwrap();
        let replace_json: Value = serde_json::from_str(replace_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(replace_json["success"], true);
        assert_eq!(replace_json["ast_verified"], true);
        assert!(replace_json["preview_diff"].as_str().unwrap().contains("+    const updated = a * 2 + b;"));

        let modified_disk = std::fs::read_to_string(&tsx_path).unwrap();
        assert!(modified_disk.contains("const updated = a * 2 + b;"));
        assert!(!modified_disk.contains("return a + b;"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_diagnostics_quick_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_diag_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // Initialize MCP backend
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // 1. Test clean Python file on disk
        let clean_py_path = tmp_root.join("clean.py");
        std::fs::write(&clean_py_path, "def add(a: int, b: int) -> int:\n    return a + b\n").unwrap();

        let diag_clean_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_diagnostics_quick",
                "arguments": {
                    "file_path": "clean.py"
                }
            })),
        };
        let resp = handle_request(&backend_ref, diag_clean_req, None, None).await.unwrap().unwrap();
        let diag_json: Value = serde_json::from_str(resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(diag_json["status"], "clean");
        assert_eq!(diag_json["is_valid"], true);
        assert_eq!(diag_json["error_count"], 0);

        // 2. Test broken Python file on disk
        let broken_py_path = tmp_root.join("broken.py");
        std::fs::write(&broken_py_path, "def broken_func(:\n    return\n").unwrap();

        let diag_broken_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_diagnostics_quick",
                "arguments": {
                    "file_path": "broken.py"
                }
            })),
        };
        let resp_broken = handle_request(&backend_ref, diag_broken_req, None, None).await.unwrap().unwrap();
        let broken_json: Value = serde_json::from_str(resp_broken.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(broken_json["status"], "has_errors");
        assert_eq!(broken_json["is_valid"], false);
        assert!(broken_json["error_count"].as_u64().unwrap() > 0);
        let diags = broken_json["diagnostics"].as_array().unwrap();
        assert!(!diags.is_empty());
        assert_eq!(diags[0]["line_number"], 1);

        // 3. Test in-memory TSX syntax check (source_code without file on disk)
        let in_memory_tsx = "export const Component = () => {\n    const x: number = 42;\n    return <div>{x}</div>;\n};\n";
        let diag_mem_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_diagnostics_quick",
                "arguments": {
                    "file_path": "virtual_component.tsx",
                    "source_code": in_memory_tsx
                }
            })),
        };
        let resp_mem = handle_request(&backend_ref, diag_mem_req, None, None).await.unwrap().unwrap();
        let mem_json: Value = serde_json::from_str(resp_mem.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(mem_json["status"], "clean");
        assert_eq!(mem_json["is_valid"], true);
        assert_eq!(mem_json["error_count"], 0);

        // 4. Test in-memory TSX broken syntax
        let in_memory_broken_tsx = "export const BadComponent = () => {\n    const = ; \n};\n";
        let diag_mem_broken = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_diagnostics_quick",
                "arguments": {
                    "file_path": "bad.tsx",
                    "source_code": in_memory_broken_tsx
                }
            })),
        };
        let resp_mem_broken = handle_request(&backend_ref, diag_mem_broken, None, None).await.unwrap().unwrap();
        let broken_mem_json: Value = serde_json::from_str(resp_mem_broken.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(broken_mem_json["status"], "has_errors");
        assert_eq!(broken_mem_json["is_valid"], false);
        assert!(broken_mem_json["error_count"].as_u64().unwrap() > 0);

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_search_literal_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_search_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // Initialize MCP backend
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // Create sample project files
        let src_dir = tmp_root.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        let app_py = src_dir.join("app.py");
        std::fs::write(&app_py, "# 11. migration_11\n# 12. Insertar registros RAPK PARA ALMACENES\nroles = [{'role_id': 'sig'}]\ndef init():\n    pass\n").unwrap();

        // Create noise dir that should be ignored
        let node_modules = tmp_root.join("node_modules");
        std::fs::create_dir_all(&node_modules).unwrap();
        std::fs::write(node_modules.join("junk.js"), "RAPK PARA ALMACENES in noise").unwrap();

        // 1. Literal search for "RAPK PARA ALMACENES"
        let search_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_search_literal",
                "arguments": {
                    "query": "RAPK PARA ALMACENES",
                    "context_lines": 1
                }
            })),
        };
        let resp = handle_request(&backend_ref, search_req, None, None).await.unwrap().unwrap();
        let json_res: Value = serde_json::from_str(resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(json_res["status"], "success");
        assert_eq!(json_res["matches_count"], 1);
        let first_match = &json_res["matches"][0];
        assert_eq!(first_match["line_number"], 2);
        assert!(first_match["line_content"].as_str().unwrap().contains("RAPK PARA ALMACENES"));
        // Ensure path uses forward slashes and excludes node_modules
        let match_path = first_match["file_path"].as_str().unwrap();
        assert!(!match_path.contains('\\'));
        assert!(match_path.contains("src/app.py") || match_path.contains("app.py"));
        assert!(!match_path.contains("node_modules"));
        assert_eq!(first_match["before_context"].as_array().unwrap().len(), 1);

        // 2. Regex search for "migration_\d+"
        let regex_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_search_literal",
                "arguments": {
                    "query": r"migration_\d+",
                    "is_regex": true
                }
            })),
        };
        let resp_regex = handle_request(&backend_ref, regex_req, None, None).await.unwrap().unwrap();
        let regex_json: Value = serde_json::from_str(resp_regex.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(regex_json["status"], "success");
        assert_eq!(regex_json["matches_count"], 1);
        assert_eq!(regex_json["matches"][0]["line_number"], 1);

        // 3. Token budget restriction
        let budget_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_search_literal",
                "arguments": {
                    "query": "a",
                    "token_budget": 5
                }
            })),
        };
        let resp_budget = handle_request(&backend_ref, budget_req, None, None).await.unwrap().unwrap();
        let budget_json: Value = serde_json::from_str(resp_budget.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(budget_json["status"] == "budget_reached" || budget_json["status"] == "success");

        // 4. Overly rigid query with escaped double quotes fallback ("\"role_id\": \"sig\"" vs 'role_id': 'sig')
        let rigid_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_search_literal",
                "arguments": {
                    "query": "\"role_id\": \"sig\""
                }
            })),
        };
        let resp_rigid = handle_request(&backend_ref, rigid_req, None, None).await.unwrap().unwrap();
        let rigid_json: Value = serde_json::from_str(resp_rigid.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(rigid_json["matches_count"], 1, "Must find match via auto-fallback despite rigid escaped quotes");
        assert!(rigid_json["matches"][0]["line_content"].as_str().unwrap().contains("role_id"));

        // 5. Test search with file_path argument alias (scopes scan to single file and avoids output.txt overflow)
        let file_path_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(6)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_search_literal",
                "arguments": {
                    "query": "role_id",
                    "file_path": app_py.to_string_lossy()
                }
            })),
        };
        let resp_fp = handle_request(&backend_ref, file_path_req, None, None).await.unwrap().unwrap();
        let fp_json: Value = serde_json::from_str(resp_fp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(fp_json["total_scanned_files"], 1, "Must scan exactly 1 file when file_path is passed");
        assert_eq!(fp_json["matches_count"], 1, "Must find match in specified file");

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_doctor_excel_data_mcp() {
        use std::io::Write;
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_excel_data_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // Initialize MCP backend
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let xlsx_path = tmp_root.join("test_import.xlsx");
        let file = std::fs::File::create(&xlsx_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);

        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        zip.start_file("[Content_Types].xml", options).unwrap();
        zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
    <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
    <Default Extension="xml" ContentType="application/xml"/>
    <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
    <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#).unwrap();

        zip.start_file("xl/workbook.xml", options).unwrap();
        zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
    <sheets>
        <sheet name="Probetas" sheetId="1" r:id="rId1" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/>
    </sheets>
</workbook>"#).unwrap();

        zip.start_file("xl/worksheets/sheet1.xml", options).unwrap();
        zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
    <dimension ref="A1:N50"/>
    <sheetData>
        <row r="29">
            <c r="A29" t="s"><v>0</v></c>
            <c r="H29"><v>0.41666666666666669</v></c>
        </row>
        <row r="30">
            <c r="B30" t="e"><v>#REF!</v></c>
        </row>
    </sheetData>
</worksheet>"#).unwrap();

        zip.start_file("xl/worksheets/_rels/sheet1.xml.rels", options).unwrap();
        zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
    <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/>
</Relationships>"#).unwrap();

        zip.start_file("xl/drawings/drawing1.xml", options).unwrap();
        zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
    <xdr:twoCellAnchor editAs="oneCell">
        <xdr:from>
            <xdr:col>5</xdr:col>
            <xdr:colOff>0</xdr:colOff>
            <xdr:row>12</xdr:row>
            <xdr:rowOff>0</xdr:rowOff>
        </xdr:from>
        <xdr:to>
            <xdr:col>7</xdr:col>
            <xdr:colOff>0</xdr:colOff>
            <xdr:row>14</xdr:row>
            <xdr:rowOff>0</xdr:rowOff>
        </xdr:to>
        <xdr:sp macro="" textlink="">
            <xdr:nvSpPr>
                <xdr:cNvPr id="2" name="TextBox 1"/>
                <xdr:cNvSpPr/>
            </xdr:nvSpPr>
            <xdr:spPr/>
            <xdr:txBody>
                <a:bodyPr/>
                <a:p>
                    <a:r>
                        <a:t>LABORATORIO DE ENSAYO</a:t>
                    </a:r>
                </a:p>
            </xdr:txBody>
        </xdr:sp>
        <xdr:clientData/>
    </xdr:twoCellAnchor>
    <xdr:twoCellAnchor editAs="oneCell">
        <xdr:from>
            <xdr:col>2</xdr:col>
            <xdr:colOff>0</xdr:colOff>
            <xdr:row>40</xdr:row>
            <xdr:rowOff>0</xdr:rowOff>
        </xdr:from>
        <xdr:to>
            <xdr:col>9</xdr:col>
            <xdr:colOff>0</xdr:colOff>
            <xdr:row>44</xdr:row>
            <xdr:rowOff>0</xdr:rowOff>
        </xdr:to>
        <xdr:sp macro="" textlink="">
            <xdr:nvSpPr>
                <xdr:cNvPr id="7" name="Rectangle 5"/>
                <xdr:cNvSpPr/>
            </xdr:nvSpPr>
            <xdr:spPr/>
            <xdr:txBody>
                <a:bodyPr/>
                <a:p>
                    <a:r>
                        <a:t></a:t>
                    </a:r>
                </a:p>
            </xdr:txBody>
        </xdr:sp>
        <xdr:clientData/>
    </xdr:twoCellAnchor>
</xdr:wsDr>"#).unwrap();

        zip.finish().unwrap();

        // Call ozy_doctor with action="excel_data"
        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(10)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "excel_data",
                    "path": xlsx_path.to_string_lossy()
                }
            })),
        };

        let resp = handle_request(&backend_ref, req, None, None).await.unwrap().unwrap();
        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(text.contains("Ozy Doctor Excel Data Inspector"), "Must contain inspector header");
        assert!(text.contains("UNFORMATTED_FLOAT_TIME"), "Must flag float time in H29");
        assert!(text.contains("10:00:00"), "Must calculate equivalent time 10:00:00");
        assert!(text.contains("FORMULA_ERROR"), "Must flag formula error in B30");
        assert!(text.contains("ANOMALIES_FOUND"), "Summary must report anomalies");

        // Verify DrawingML extraction
        assert!(text.contains("Drawing Anchors & TextBoxes"), "Must contain drawing anchors section");
        assert!(text.contains("TextBox 1 (id: 2)"), "Must list TextBox 1 with id 2");
        assert!(text.contains("F13 - H15"), "Must translate from/to coords to F13 - H15");
        assert!(text.contains("LABORATORIO DE ENSAYO"), "Must extract text from run");
        assert!(text.contains("Rectangle 5 (id: 7)"), "Must list Rectangle 5 with id 7");
        assert!(text.contains("C41 - J45"), "Must translate from/to coords to C41 - J45");
        assert!(text.contains("[EMPTY / INPUT BOX]"), "Must identify empty input box");

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_doctor_scaffold_lab_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_scaffold_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // Populate isolated hermetic mock workspaces for CI runners
        let be_dir = tmp_root.join("api-geofal-crm").join("app").join("modules").join("ge_fino");
        let fe_dir = tmp_root.join("crm-geofal").join("src").join("components").join("dashboard").join("ge-fino");
        let fe_mod = tmp_root.join("crm-geofal").join("src").join("components").join("dashboard");
        std::fs::create_dir_all(&be_dir).unwrap();
        std::fs::create_dir_all(&fe_dir).unwrap();
        std::fs::write(be_dir.join("models.py"), "# ge_fino models\nclass GeFino:\n    pass\n").unwrap();
        std::fs::write(be_dir.join("schemas.py"), "# ge_fino schemas\nclass GeFinoSchema:\n    pass\n").unwrap();
        std::fs::write(be_dir.join("excel.py"), "# ge_fino excel\ndef generate_ge_fino_excel():\n    pass\n").unwrap();
        std::fs::write(be_dir.join("router.py"), "# ge_fino router\nrouter = APIRouter()\n").unwrap();
        std::fs::write(fe_dir.join("GeFinoForm.tsx"), "// GeFinoForm\nexport default function GeFinoForm() { return null; }\n").unwrap();
        std::fs::write(fe_mod.join("ge-fino-module.tsx"), "// ge-fino-module\nexport function GeFinoModule() { return null; }\n").unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(11)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "scaffold_lab",
                    "source_module": "ge_fino",
                    "target_module": "ge_solidos_test",
                    "module_code": "SU32",
                    "module_title": "Gravedad Específica de Sólidos",
                    "dry_run": true
                }
            })),
        };

        let resp = handle_request(&backend_ref, req, None, None).await.unwrap().unwrap();
        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(text.contains("Lab Module Scaffolding Preview"), "Must contain preview header: {}", text);
        assert!(text.contains("ge_solidos_test"), "Must mention target module");
        assert!(text.contains("SU32"), "Must mention test code SU32");
        assert!(text.contains("api-geofal-crm/app/modules/ge_solidos_test"), "Must preview backend module path");

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_doctor_excel_data_real_large_file_mcp() {
        let real_path = std::path::Path::new(r"C:\Users\Lenovo\Documents\crmnew\REC Nº 3707-26 TECSUR SA.xlsx");
        if !real_path.exists() {
            return;
        }

        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_real_large_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_root);
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let start = std::time::Instant::now();
        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(20)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "excel_data",
                    "path": real_path.to_string_lossy()
                }
            })),
        };

        let resp = handle_request(&backend_ref, req, None, None).await.unwrap().unwrap();
        let elapsed = start.elapsed();
        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(text.contains("H27"), "Must identify anomalous cell H27");
        assert!(text.contains("UNFORMATTED_FLOAT_TIME"), "Must flag float time in H27");
        assert!(text.contains("10:00:00"), "Must compute 10:00:00");
        assert!(elapsed.as_millis() < 3000, "Processing 30MB Excel must complete in < 3s, took: {:?}", elapsed);
        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_context_multi_token_cascade_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_cascade_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(tmp_root.join("app/modules/carga_puntual")).unwrap();
        std::fs::create_dir_all(tmp_root.join("app/utils")).unwrap();
        std::fs::create_dir_all(tmp_root.join("src/components")).unwrap();

        std::fs::write(
            tmp_root.join("app/modules/carga_puntual/excel.py"),
            "def generate_carga_puntual_excel():\n    pass\n"
        ).unwrap();
        std::fs::write(
            tmp_root.join("app/utils/export_filename.py"),
            "def build_formato_filename():\n    pass\n"
        ).unwrap();
        std::fs::write(
            tmp_root.join("src/components/CargaPuntualModule.tsx"),
            "export const CargaPuntualForm = () => null;\n"
        ).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // Ensure synchronous full_scan has completed indexing before querying context
        {
            let guard = backend_ref.read().await;
            if let Some(ref gb) = *guard {
                gb.full_scan(&tmp_root.to_string_lossy(), None).ok();
            }
        }

        // Call ozy_context with natural language multi-word query
        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "action": "task",
                    "query": "carga puntual exportar excel filename",
                    "verbose": true
                }
            })),
        };

        let resp = handle_request(&backend_ref, req, None, None).await.unwrap().unwrap();
        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        println!("--- CONTEXT OUTPUT ---\n{}\n----------------------", text);

        assert!(text.contains("no explicit lessons found"), "Must inform that explicit lessons were not found");
        assert!(text.contains("excel.py") || text.contains("export_filename.py"), "Must discover matching files");
        assert!(text.contains("CASCADE_PIPELINE"), "Must generate cascade pipeline preview");
        assert!(text.contains("FASE"), "Must provide topological phases");

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_ast_patch_indent_alignment_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_patch_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // Initialize MCP backend
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // Create Python class with indented method (4 spaces)
        let py_code = "class Calculator:\n    def calculate(self, x: int) -> int:\n        return x * 2\n\n    def other(self):\n        pass\n";
        let py_path = tmp_root.join("calc.py");
        std::fs::write(&py_path, py_code).unwrap();

        // Agent sends unindented new_code (0 spaces at root level)
        let unindented_new_code = "def calculate(self, x: int) -> int:\n    result = x * 10\n    return result\n";

        let patch_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_ast_patch",
                "arguments": {
                    "file_path": "calc.py",
                    "symbol_name": "calculate",
                    "new_code": unindented_new_code,
                    "dry_run": false
                }
            })),
        };
        let resp = handle_request(&backend_ref, patch_req, None, None).await.unwrap().unwrap();
        let patch_json: Value = serde_json::from_str(resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(patch_json["success"], true);
        assert_eq!(patch_json["ast_verified"], true);

        // Verify disk content has auto-aligned 4 spaces indentation
        let disk_content = std::fs::read_to_string(&py_path).unwrap();
        assert!(disk_content.contains("    def calculate(self, x: int) -> int:\n        result = x * 10\n        return result"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_ozy_patch_meta_tool_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_meta_patch_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let py_code = "def greet(name):\n    return f'Hello {name}'\n";
        let py_path = tmp_root.join("greet.py");
        std::fs::write(&py_path, py_code).unwrap();

        // Call unified ozy_patch with action='apply'
        let patch_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_patch",
                "arguments": {
                    "action": "apply",
                    "file_path": "greet.py",
                    "target_code": "return f'Hello {name}'",
                    "replacement": "return f'Welcome, {name}!'",
                    "dry_run": false
                }
            })),
        };
        let resp = handle_request(&backend_ref, patch_req, None, None).await.unwrap().unwrap();
        let patch_json: Value = serde_json::from_str(resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(patch_json["success"], true);

        let disk_content = std::fs::read_to_string(&py_path).unwrap();
        assert!(disk_content.contains("Welcome, {name}!"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }


    #[tokio::test]
    async fn test_tools_ozy_plan_meta_tool_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_meta_plan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // 1. Missing goal fails fast with structured error
        let bad_plan_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_plan",
                "arguments": {}
            })),
        };
        let resp_bad = handle_request(&backend_ref, bad_plan_req, None, None).await.unwrap().unwrap();
        let content_bad = resp_bad.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(content_bad.contains("[ALERT: BAD_REQUEST]"));

        // 2. Valid goal dispatches cleanly
        let good_plan_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_plan",
                "arguments": {
                    "goal": "Refactor CRM endpoints for resilience",
                    "project": "crmnew"
                }
            })),
        };
        let resp_good = handle_request(&backend_ref, good_plan_req, None, None).await.unwrap().unwrap();
        assert!(resp_good.result.is_some());
        let content_good = resp_good.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(!content_good.is_empty());

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_ast_patch_fuzzy_block_tolerance_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_fuzzy_patch_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let py_code = "def process(items):\n    result = []\n    for item in items:\n        val = item * 2\n        result.append(val)\n    return result\n";
        let py_path = tmp_root.join("process.py");
        std::fs::write(&py_path, py_code).unwrap();

        // Agent passes target_code with altered spacing and indentation
        let messy_target = "val  =   item * 2\nresult.append( val )";
        let clean_replacement = "val = item * 10\nif val > 0:\n    result.append(val)";

        let patch_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_ast_patch",
                "arguments": {
                    "file_path": "process.py",
                    "target_code": messy_target,
                    "replacement": clean_replacement,
                    "dry_run": false
                }
            })),
        };
        let resp = handle_request(&backend_ref, patch_req, None, None).await.unwrap().unwrap();
        let patch_json: Value = serde_json::from_str(resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(patch_json["success"], true);
        assert_eq!(patch_json["matched_by"], "fuzzy_whitespace");
        assert_eq!(patch_json["ast_verified"], true);

        let disk_content = std::fs::read_to_string(&py_path).unwrap();
        assert!(disk_content.contains("val = item * 10"));
        assert!(disk_content.contains("        if val > 0:"));
        assert!(disk_content.contains("            result.append(val)"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ozy_graph_incoming_dependencies_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_incoming_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // Write database.py and service.py
        let db_path = tmp_root.join("database.py");
        std::fs::write(&db_path, "def get_db():\n    return 'conn'\n").unwrap();

        let srv_path = tmp_root.join("service.py");
        std::fs::write(&srv_path, "from database import get_db\n\ndef run():\n    return get_db()\n").unwrap();

        // Initialize MCP backend (triggers full scan)
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // Ensure full_scan has completed synchronously for this test
        {
            let guard = backend_ref.read().await;
            if let Some(ref gb) = *guard {
                let _ = gb.full_scan(&tmp_root.to_string_lossy(), None);
            }
        }

        // Call ozy_graph with action: "incoming"
        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_graph",
                "arguments": {
                    "action": "incoming",
                    "file_path": "database.py",
                    "depth": 1
                }
            })),
        };
        let resp = handle_request(&backend_ref, req, None, None).await.unwrap().unwrap();
        let body: Value = serde_json::from_str(resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(body.is_array());
        let arr = body.as_array().unwrap();
        assert!(!arr.is_empty(), "Should find at least 1 incoming dependency for database.py");
        assert!(arr.iter().any(|item| {
            item["file_path"].as_str().unwrap().replace('\\', "/").ends_with("service.py") && item["depth"] == 1
        }));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_find_references_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_find_refs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // 1. Write TypeScript files with symbol definition, import, and call
        let db_ts = tmp_root.join("database.ts");
        std::fs::write(&db_ts, "export function initializeConnection(): string {\n    return 'connected';\n}\n").unwrap();

        let api_ts = tmp_root.join("api.ts");
        std::fs::write(&api_ts, "import { initializeConnection } from './database';\n\nexport function bootstrap() {\n    const conn = initializeConnection();\n    console.log(conn);\n}\n").unwrap();

        // 2. Initialize MCP
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        {
            let guard = backend_ref.read().await;
            if let Some(ref gb) = *guard {
                let _ = gb.full_scan(&tmp_root.to_string_lossy(), None);
            }
        }

        // 3. Call ozy_find_references
        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_find_references",
                "arguments": {
                    "symbol_name": "initializeConnection",
                    "file_path": "database.ts",
                    "max_references": 50,
                    "token_budget": 1000
                }
            })),
        };
        let resp = handle_request(&backend_ref, req, None, None).await.unwrap().unwrap();
        let body: Value = serde_json::from_str(resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body["symbol_name"], "initializeConnection");
        assert!(body["references_count"].as_u64().unwrap() >= 2);

        let refs = body["references"].as_array().unwrap();
        assert!(refs.iter().any(|r| r["reference_kind"] == "definition"));
        assert!(refs.iter().any(|r| r["reference_kind"] == "import"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ozy_doctor_audit_migrations_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_doctor_sql_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let mig_dir = tmp_root.join("migrations");
        std::fs::create_dir_all(&mig_dir).unwrap();

        let mig_bad = mig_dir.join("001_bad.sql");
        std::fs::write(&mig_bad, "CREATE TABLE users (id INT PRIMARY KEY);\n").unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "audit_migrations",
                    "migrations_path": mig_dir.to_string_lossy()
                }
            })),
        };
        let resp = handle_request(&backend_ref, req, None, None).await.unwrap().unwrap();
        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text.contains("[AUDIT: SQL_MIGRATIONS]"));
        assert!(text.contains("[ALERT: NON_IDEMPOTENT_SQL]"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_view_skeleton_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_skel_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let ts_file = tmp_root.join("RecepcionService.ts");
        let ts_content = r#"import { BaseService } from './base';
export interface RecepcionPayload { id: string; fecha: string; total: number; }
export class RecepcionService extends BaseService {
    async processRecepcion(payload: RecepcionPayload): Promise<boolean> {
        console.log("Starting heavy validation step 1...");
        let valid = true;
        for (let i = 0; i < 50; i++) {
            if (i % 2 === 0) {
                valid = !valid;
            }
        }
        return valid;
    }
}
"#;
        std::fs::write(&ts_file, ts_content).unwrap();

        let call_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_view_skeleton",
                "arguments": {
                    "file_path": ts_file.to_string_lossy()
                }
            })),
        };

        let resp = handle_request(&backend_ref, call_req, None, None).await.unwrap().unwrap();
        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        let report: Value = serde_json::from_str(&text).unwrap();

        assert_eq!(report["language"], "TypeScript");
        assert!(report["skeleton_code"].as_str().unwrap().contains("export interface RecepcionPayload"));
        assert!(report["skeleton_code"].as_str().unwrap().contains("class RecepcionService extends BaseService"));
        assert!(report["skeleton_code"].as_str().unwrap().contains("async processRecepcion(payload: RecepcionPayload): Promise<boolean> { /* [omitted"));
        assert!(!report["skeleton_code"].as_str().unwrap().contains("Starting heavy validation step 1..."));
        assert!(report["reduction_percentage"].as_f64().unwrap() >= 40.0);

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_context_and_exploration_lod_levels() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_lod_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let ts_file = tmp_root.join("CalculationService.ts");
        let ts_content = r#"export class CalculationService {
    calculateTotal(base: number, rate: number): number {
        const factor = 1.18;
        let sum = 0;
        for (let i = 0; i < 100; i++) {
            sum += base * rate * factor;
        }
        return sum;
    }
}
"#;
        std::fs::write(&ts_file, ts_content).unwrap();

        // 1. LOD = "macro"
        let req_macro = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "action": "file",
                    "file_path": ts_file.to_string_lossy(),
                    "lod": "macro"
                }
            })),
        };
        let resp_macro = handle_request(&backend_ref, req_macro, None, None).await.unwrap().unwrap();
        let text_macro = resp_macro.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text_macro.contains("[LOD 0: MACRO CONTEXT]"));
        assert!(!text_macro.contains("const factor = 1.18;"));
        assert!(!text_macro.contains("=== CONTRACTS SKELETON ==="));

        // 2. LOD = "contracts" (default)
        let req_contracts = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "action": "file",
                    "file_path": ts_file.to_string_lossy(),
                    "lod": "contracts"
                }
            })),
        };
        let resp_contracts = handle_request(&backend_ref, req_contracts, None, None).await.unwrap().unwrap();
        let text_contracts = resp_contracts.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text_contracts.contains("[LOD 1: CONTRACTS / SKELETON"));
        assert!(text_contracts.contains("=== CONTRACTS SKELETON ==="));
        assert!(text_contracts.contains("calculateTotal(base: number, rate: number): number { /* [omitted"));
        assert!(!text_contracts.contains("const factor = 1.18;"));

        // 3. LOD = "full"
        let req_full = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "action": "file",
                    "file_path": ts_file.to_string_lossy(),
                    "lod": "full"
                }
            })),
        };
        let resp_full = handle_request(&backend_ref, req_full, None, None).await.unwrap().unwrap();
        let text_full = resp_full.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text_full.contains("[LOD 2: FULL SOURCE CONTEXT]"));
        assert!(text_full.contains("const factor = 1.18;"));

        // 4. Test ozy_exploration get_tree with LOD
        let start_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "start",
                    "task_description": "Test LOD tree exploration"
                }
            })),
        };
        let start_resp = handle_request(&backend_ref, start_req, None, None).await.unwrap().unwrap();
        let start_body: Value = serde_json::from_str(start_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        let traj_id = start_body["trajectory_id"].as_str().unwrap();

        let step_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(6)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "record_step",
                    "trajectory_id": traj_id,
                    "action_type": "ast_query",
                    "action_payload": "{\"query\": \"find calculateTotal references across components\"}",
                    "observation": "Detailed AST search returned 5 matches across 2 modules with full signatures."
                }
            })),
        };
        handle_request(&backend_ref, step_req, None, None).await.unwrap();

        let tree_macro_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(7)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "get_tree",
                    "trajectory_id": traj_id,
                    "lod": "macro"
                }
            })),
        };
        let tree_macro_resp = handle_request(&backend_ref, tree_macro_req, None, None).await.unwrap().unwrap();
        let tree_macro_body: Value = serde_json::from_str(tree_macro_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(tree_macro_body["lod"], "macro");
        let first_node = &tree_macro_body["tree"][0]["node"];
        assert_eq!(first_node["observation"], "");

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_tools_get_symbol_session_deduplicator() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_dedup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        let ts_file = tmp_root.join("PricingEngine.ts");
        let ts_content = r#"export function computeInvoicePrice(amount: number, taxRate: number): number {
    return amount * (1.0 + taxRate);
}
"#;
        std::fs::write(&ts_file, ts_content).unwrap();

        {
            let guard = backend_ref.read().await;
            let b = guard.as_ref().unwrap();
            b.full_scan(&tmp_root.to_string_lossy(), None).unwrap();
        }

        // 1. Primera llamada: Entrega el simbolo completo
        let req1 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_get_symbol",
                "arguments": {
                    "file_path": ts_file.to_string_lossy(),
                    "symbol_name": "computeInvoicePrice"
                }
            })),
        };
        let resp1 = handle_request(&backend_ref, req1, None, None).await.unwrap().unwrap();
        let body1: Value = serde_json::from_str(resp1.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body1["status"], "success");
        assert!(body1["symbol"]["code"].as_str().unwrap().contains("amount * (1.0 + taxRate)"));

        // 2. Segunda llamada: Debe responder con [STATUS: CACHED_IN_CONTEXT]
        let req2 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_get_symbol",
                "arguments": {
                    "file_path": ts_file.to_string_lossy(),
                    "symbol_name": "computeInvoicePrice"
                }
            })),
        };
        let resp2 = handle_request(&backend_ref, req2, None, None).await.unwrap().unwrap();
        let body2: Value = serde_json::from_str(resp2.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body2["status"], "cached");
        assert!(body2["message"].as_str().unwrap().contains("[STATUS: CACHED_IN_CONTEXT: Symbol"));
        assert!(body2["message"].as_str().unwrap().contains("computeInvoicePrice"));

        // 3. Tercera llamada con force: true -> Debe saltarse la deduplicacion
        let req3 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_get_symbol",
                "arguments": {
                    "file_path": ts_file.to_string_lossy(),
                    "symbol_name": "computeInvoicePrice",
                    "force": true
                }
            })),
        };
        let resp3 = handle_request(&backend_ref, req3, None, None).await.unwrap().unwrap();
        let body3: Value = serde_json::from_str(resp3.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body3["status"], "success");
        assert!(body3["symbol"]["code"].as_str().unwrap().contains("amount * (1.0 + taxRate)"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ozy_graph_endpoint_dependents_mcp() {
        let backend_ref = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_endpoint_test_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&tmp_root).unwrap();

        let py_dir = tmp_root.join("api").join("routers");
        std::fs::create_dir_all(&py_dir).unwrap();
        let py_file = py_dir.join("sig.py");
        std::fs::write(
            &py_file,
            r#"from fastapi import APIRouter
router = APIRouter(prefix="/api/sig")

@router.get("/sctr")
def get_sctr_records():
    return []

@router.post("/sctr")
def create_sctr():
    return {}
"#,
        ).unwrap();

        let tsx_dir = tmp_root.join("frontend").join("src").join("pages");
        std::fs::create_dir_all(&tsx_dir).unwrap();
        let tsx_file = tsx_dir.join("ControlSig.tsx");
        std::fs::write(
            &tsx_file,
            r#"import React from 'react';
export function ControlSig() {
    const load = () => {
        fetch("/api/sig/sctr").then(r => r.json());
    };
    return <button onClick={load}>Load</button>;
}
"#,
        ).unwrap();

        // 1. Initialize MCP backend with directory
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        let _ = handle_request(&backend_ref, init_req, None, None).await.unwrap().unwrap();

        // 2. Index files
        {
            let guard = backend_ref.read().await;
            let backend = guard.as_ref().unwrap();
            backend.index_file_delta(&py_file, &tmp_root).unwrap();
            backend.index_file_delta(&tsx_file, &tmp_root).unwrap();
        }

        // 3. Test ozy_graph(action="endpoint_dependents", endpoint="/api/sig/sctr") text format
        let req1 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_graph",
                "arguments": {
                    "action": "endpoint_dependents",
                    "endpoint": "/api/sig/sctr"
                }
            })),
        };
        let resp1 = handle_request(&backend_ref, req1, None, None).await.unwrap().unwrap();
        assert!(resp1.error.is_none());
        let text1 = resp1.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text1.contains("[CROSS-LANGUAGE IMPACT: ENDPOINT]"));
        assert!(text1.contains("Canonical Endpoint: /api/sig/sctr"));
        assert!(text1.contains("[BACKEND DEFINITIONS] (2)"));
        assert!(text1.contains("[IMPACTED FRONTEND CONSUMERS] (1 files, 1 call sites)"));
        assert!(text1.contains("ControlSig.tsx"));

        // 4. Test ozy_graph(action="endpoint_dependents", format="json")
        let req2 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_graph",
                "arguments": {
                    "action": "endpoint_dependents",
                    "endpoint": "/api/sig/sctr",
                    "format": "json"
                }
            })),
        };
        let resp2 = handle_request(&backend_ref, req2, None, None).await.unwrap().unwrap();
        assert!(resp2.error.is_none());
        let body2: Value = serde_json::from_str(resp2.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body2["canonical_path"], "/api/sig/sctr");
        assert_eq!(body2["total_consumer_files"], 1);
        assert_eq!(body2["backend_definitions"].as_array().unwrap().len(), 2);
        assert_eq!(body2["consumers"].as_array().unwrap().len(), 1);

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ozy_graph_table_lineage_mcp() {
        let backend_ref = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_mcp_tbl_lineage_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&tmp_root).unwrap();

        let mig_dir = tmp_root.join("migrations");
        std::fs::create_dir_all(&mig_dir).unwrap();
        let sql_file = mig_dir.join("067_clasificar_jinshi_antiguo_silvia.sql");
        std::fs::write(
            &sql_file,
            r#"-- Migration 067
CREATE TABLE IF NOT EXISTS public.control_probetas (
    id SERIAL PRIMARY KEY,
    codigo VARCHAR(50) NOT NULL
);

ALTER TABLE control_probetas ADD COLUMN costo_servicio NUMERIC(10, 2);
"#,
        ).unwrap();

        let mod_dir = tmp_root.join("api").join("models");
        std::fs::create_dir_all(&mod_dir).unwrap();
        let py_model = mod_dir.join("probeta.py");
        std::fs::write(
            &py_model,
            r#"from sqlmodel import SQLModel, Field

class ControlProbeta(SQLModel, table=True):
    __tablename__ = "control_probetas"
    id: int = Field(primary_key=True)
"#,
        ).unwrap();

        // 1. Initialize MCP backend with directory
        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        let _ = handle_request(&backend_ref, init_req, None, None).await.unwrap().unwrap();

        // 2. Index files
        {
            let guard = backend_ref.read().await;
            let backend = guard.as_ref().unwrap();
            backend.index_file_delta(&sql_file, &tmp_root).unwrap();
            backend.index_file_delta(&py_model, &tmp_root).unwrap();
        }

        // 1. Text format
        let req1 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(10)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_graph",
                "arguments": {
                    "action": "table_lineage",
                    "table": "control_probetas"
                }
            })),
        };
        let resp1 = handle_request(&backend_ref, req1, None, None).await.unwrap().unwrap();
        assert!(resp1.error.is_none());
        let text1 = resp1.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text1.contains("[DATABASE TABLE LINEAGE]"));
        assert!(text1.contains("Table: control_probetas"));
        assert!(text1.contains("[MIGRATIONS & DDL DEFINITIONS] (2)"));
        assert!(text1.contains("[BACKEND MODELS & SERVICES] (1)"));
        assert!(text1.contains("Total Referencing Files: 2"));

        // 2. JSON format
        let req2 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(11)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_graph",
                "arguments": {
                    "action": "table_lineage",
                    "table": "control_probetas",
                    "format": "json"
                }
            })),
        };
        let resp2 = handle_request(&backend_ref, req2, None, None).await.unwrap().unwrap();
        assert!(resp2.error.is_none());
        let body2: Value = serde_json::from_str(resp2.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body2["table_name"], "control_probetas");
        assert_eq!(body2["total_referencing_files"], 2);
        assert_eq!(body2["migration_definitions"].as_array().unwrap().len(), 2);
        assert_eq!(body2["backend_models"].as_array().unwrap().len(), 1);

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ozy_simulate_patch_mcp() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_ghost_mcp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let calcs_file = tmp_root.join("calcs.py");
        let orig_calcs = "def compute_fee(base_amount: float) -> float:\n    return base_amount * 0.18\n";
        std::fs::write(&calcs_file, orig_calcs).unwrap();

        let service_file = tmp_root.join("service.py");
        let service_content = "from calcs import compute_fee\n\ndef execute_service(order_id: int, total: float):\n    fee = compute_fee(total)\n    return fee\n";
        std::fs::write(&service_file, service_content).unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test-ghost" }]
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        {
            let guard = backend_ref.read().await;
            let backend = guard.as_ref().unwrap();
            backend.index_file_delta(&calcs_file, &tmp_root).unwrap();
            backend.index_file_delta(&service_file, &tmp_root).unwrap();
        }

        // 1. Compatible candidate (optional parameter added)
        let compatible_patch = "def compute_fee(base_amount: float, tax_rate: float = 0.18) -> float:\n    return base_amount * tax_rate\n";
        let req1 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_simulate_patch",
                "arguments": {
                    "target_symbol": "compute_fee",
                    "candidate_code": compatible_patch,
                    "format": "text"
                }
            })),
        };
        let resp1 = handle_request(&backend_ref, req1, None, None).await.unwrap().unwrap();
        assert!(resp1.error.is_none());
        let text1 = resp1.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text1.contains("[SPECULATIVE GHOST PATCH REPORT]"));
        assert!(text1.contains("Verdict: [STATUS: APPROVED: NO CONTRACT BREAKAGE]"));
        assert!(text1.contains("Breaks Callers: false"));
        assert!(text1.contains("Isolation: [SANDBOX_INVARIANT_COW_RAM_ONLY]"));

        // Verify disk is untouched
        let on_disk_calcs = std::fs::read_to_string(&calcs_file).unwrap();
        assert_eq!(on_disk_calcs, orig_calcs, "Disk file must remain untouched during simulation");

        // 2. Breaking candidate (mandatory second parameter added)
        let breaking_patch = "def compute_fee(base_amount: float, required_code: str) -> float:\n    return base_amount * 0.18\n";
        let req2 = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_simulate_patch",
                "arguments": {
                    "target_symbol": "compute_fee",
                    "candidate_code": breaking_patch,
                    "format": "json"
                }
            })),
        };
        let resp2 = handle_request(&backend_ref, req2, None, None).await.unwrap().unwrap();
        assert!(resp2.error.is_none());
        let body2: Value = serde_json::from_str(resp2.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body2["breaks_dependents"], true);
        assert_eq!(body2["old_required_param_count"], 1);
        assert_eq!(body2["new_required_param_count"], 2);
        assert_eq!(body2["breakages"].as_array().unwrap().len(), 1);
        assert!(body2["breakages"][0]["caller_file"].as_str().unwrap().contains("service.py"));
        assert!(body2["breakages"][0]["reason"].as_str().unwrap().contains("updated signature requires at least 2"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ozy_doctor_code_action_consolidation() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_doctor_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/")),
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // 1. Verify tools/list has updated schemas and descriptions
        //    (legacy aliases live in the full catalog, exposed with all=true)
        let list_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/list".to_string(),
            params: Some(json!({"all": true})),
        };
        let list_resp = handle_request(&backend_ref, list_req, None, None).await.unwrap().unwrap();
        let tools = list_resp.result.unwrap()["tools"].as_array().unwrap().clone();

        let ozy_doc = tools.iter().find(|t| t["name"] == "ozy_doctor").expect("ozy_doctor must exist");
        let desc = ozy_doc["description"].as_str().unwrap();
        assert!(desc.contains("action='code'"));

        let replace_sym = tools.iter().find(|t| t["name"] == "ozy_replace_symbol").expect("ozy_replace_symbol must exist");
        assert!(replace_sym["description"].as_str().unwrap().contains("[DEPRECATED: Prefer ozy_ast_patch]"));

        // 2. Call ozy_doctor with action="code" (consolidated path)
        let call_doctor_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "code",
                    "min_duplicate_lines": 4
                }
            })),
        };
        let doc_resp = handle_request(&backend_ref, call_doctor_req, None, None).await.unwrap().unwrap();
        assert!(doc_resp.error.is_none());
        let text = doc_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text.contains("# Ozy Doctor Code"));

        // 3. Call legacy ozy_code_doctor to verify backwards compatibility
        let call_legacy_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_code_doctor",
                "arguments": {
                    "min_duplicate_lines": 4
                }
            })),
        };
        let legacy_resp = handle_request(&backend_ref, call_legacy_req, None, None).await.unwrap().unwrap();
        assert!(legacy_resp.error.is_none());
        let legacy_text = legacy_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(legacy_text.contains("# Ozy Doctor Code"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_git_first_markdown_memories_mcp_flow() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_git_mem_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // Create sample file app/db.py
        let app_dir = tmp_root.join("app");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::write(app_dir.join("db.py"), "def get_db():\n    pass\n").unwrap();

        // 1. Initialize MCP server
        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // 2. Create markdown gotcha file in .ozy/memories/gotcha/
        let ozy_mem_dir = tmp_root.join(".ozy").join("memories").join("gotcha");
        std::fs::create_dir_all(&ozy_mem_dir).unwrap();
        let md_content = r#"---
id: "mem_20261019_leak"
kind: "gotcha"
topic_key: "db-pool-exhaustion"
title: "SQLAlchemy connection pool leak"
author: "diego"
date: "2026-10-19"
severity: "critical"
applies_to:
  - "app/db.py"
tags:
  - "database"
---

Always use context manager with SessionLocal() as db.
"#;
        std::fs::write(ozy_mem_dir.join("db_pool.md"), md_content).unwrap();

        // 3. Call ozy_memory action=scan_markdown
        let scan_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_memory",
                "arguments": {
                    "action": "scan_markdown"
                }
            })),
        };
        let scan_resp = handle_request(&backend_ref, scan_req, None, None).await.unwrap().unwrap();
        assert!(scan_resp.error.is_none());
        let scan_text = scan_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(scan_text.contains("[STATUS: ACTIVE]"));
        assert!(scan_text.contains("SQLAlchemy connection pool leak"));

        // 4. Call ozy_memory action=sync_markdown
        let sync_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_memory",
                "arguments": {
                    "action": "sync_markdown"
                }
            })),
        };
        let sync_resp = handle_request(&backend_ref, sync_req, None, None).await.unwrap().unwrap();
        assert!(sync_resp.error.is_none());
        let sync_text = sync_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(sync_text.contains("Synchronized 1 markdown memories"));

        // 5. Call ozy_context action=file to verify preventive gotcha injection
        let ctx_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "action": "file",
                    "file_path": "app/db.py"
                }
            })),
        };
        let ctx_resp = handle_request(&backend_ref, ctx_req, None, None).await.unwrap().unwrap();
        assert!(ctx_resp.error.is_none());
        let ctx_text = ctx_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(ctx_text.contains("[ALERT: GOTCHA_PREVENTION"));
        assert!(ctx_text.contains("SQLAlchemy connection pool leak"));
        assert!(ctx_text.contains("Always use context manager with SessionLocal() as db."));

        // 5b. Canonical ozy_explore(contracts) must expose the same preventive gotcha alert.
        let explore_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(6)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_explore",
                "arguments": {
                    "action": "contracts",
                    "file_path": "app/db.py"
                }
            })),
        };
        let explore_resp = handle_request(&backend_ref, explore_req, None, None).await.unwrap().unwrap();
        assert!(explore_resp.error.is_none());
        let explore_text = explore_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(
            explore_text.contains("[ALERT: GOTCHA_PREVENTION"),
            "canonical explore must inject gotcha alerts: {explore_text}"
        );
        assert!(explore_text.contains("SQLAlchemy connection pool leak"));

        // 6. Call ozy_memory action=export_markdown to export all lessons of kind gotcha
        let export_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_memory",
                "arguments": {
                    "action": "export_markdown",
                    "kind": "gotcha"
                }
            })),
        };
        let export_resp = handle_request(&backend_ref, export_req, None, None).await.unwrap().unwrap();
        assert!(export_resp.error.is_none());
        let export_text = export_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(export_text.contains("[STATUS: OK] Exported"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ozy_brain_fails_fast_when_goal_is_missing() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_brain_failfast_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // 1. Initialize
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "rootPath": tmp_root.to_string_lossy(),
                "capabilities": {}
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        // 2. Call ozy_brain with empty arguments
        let empty_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_brain",
                "arguments": {}
            })),
        };
        let empty_resp = handle_request(&backend, empty_req, None, None).await.unwrap().unwrap();
        assert!(empty_resp.error.is_none());
        let res_val = empty_resp.result.unwrap();
        assert_eq!(res_val["isError"], true);
        let text = res_val["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("[OZY_BRAIN] Invocación sin parámetros"));

        // 3. Call ozy_brain with action=plan but no goal
        let plan_no_goal_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_brain",
                "arguments": {
                    "action": "plan"
                }
            })),
        };
        let plan_resp = handle_request(&backend, plan_no_goal_req, None, None).await.unwrap().unwrap();
        assert!(plan_resp.error.is_none());
        let plan_res_val = plan_resp.result.unwrap();
        assert_eq!(plan_res_val["isError"], true);
        let plan_text = plan_res_val["content"][0]["text"].as_str().unwrap();
        assert!(plan_text.contains("[ERROR: MISSING_GOAL]"));
        assert!(plan_text.contains("No se generó un plan genérico"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_exploration_auto_resolves_active_trajectory_and_fails_fast() {
        let tmp_root = std::env::temp_dir().join(format!("test_expl_auto_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&tmp_root).unwrap();

        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        // 1. Initialize
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "rootPath": tmp_root.to_string_lossy().to_string(),
                "capabilities": {}
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap().unwrap();

        // 2. Start trajectory without task_description -> Fail fast
        let start_empty_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "start"
                }
            })),
        };
        let start_resp = handle_request(&backend, start_empty_req, None, None).await.unwrap().unwrap();
        let res_val = start_resp.result.unwrap();
        assert_eq!(res_val["isError"], true);
        let text = res_val["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("[ERROR: MISSING_TASK_DESCRIPTION]"));

        // 3. record_step without trajectory_id when none is active -> Fail fast
        let record_no_traj_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "record_step",
                    "action_type": "tool_call",
                    "observation": "some output"
                }
            })),
        };
        let rec_resp = handle_request(&backend, record_no_traj_req, None, None).await.unwrap().unwrap();
        let rec_val = rec_resp.result.unwrap();
        assert_eq!(rec_val["isError"], true);
        let rec_text = rec_val["content"][0]["text"].as_str().unwrap();
        assert!(rec_text.contains("[ERROR: MISSING_TRAJECTORY_ID]"));

        // 4. Start trajectory with valid task_description
        let start_valid_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "start",
                    "task_description": "Auto resolution feature test"
                }
            })),
        };
        let valid_resp = handle_request(&backend, start_valid_req, None, None).await.unwrap().unwrap();
        let valid_val = valid_resp.result.unwrap();
        assert!(valid_val.get("isError").is_none() || valid_val["isError"] == false);
        let valid_text = valid_val["content"][0]["text"].as_str().unwrap();
        let parsed_start: serde_json::Value = serde_json::from_str(valid_text).unwrap();
        assert_eq!(parsed_start["status"], "ok");
        let active_traj_id = parsed_start["trajectory_id"].as_str().unwrap();
        assert!(!active_traj_id.is_empty());

        // 5. record_step WITHOUT trajectory_id -> should auto-resolve active trajectory
        let auto_record_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "record_step",
                    "action_type": "patch",
                    "observation": "exit code: 0"
                }
            })),
        };
        let auto_rec_resp = handle_request(&backend, auto_record_req, None, None).await.unwrap().unwrap();
        let auto_rec_val = auto_rec_resp.result.unwrap();
        assert!(auto_rec_val.get("isError").is_none() || auto_rec_val["isError"] == false);
        let auto_rec_text = auto_rec_val["content"][0]["text"].as_str().unwrap();
        let parsed_node: serde_json::Value = serde_json::from_str(auto_rec_text).unwrap();
        assert_eq!(parsed_node["status"], "ok");
        assert_eq!(parsed_node["node"]["trajectory_id"], active_traj_id);

        // 6. complete WITHOUT trajectory_id -> should auto-resolve and complete
        let auto_complete_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(6)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "complete",
                    "status": "completed"
                }
            })),
        };
        let auto_comp_resp = handle_request(&backend, auto_complete_req, None, None).await.unwrap().unwrap();
        let auto_comp_val = auto_comp_resp.result.unwrap();
        assert!(auto_comp_val.get("isError").is_none() || auto_comp_val["isError"] == false);
        let auto_comp_text = auto_comp_val["content"][0]["text"].as_str().unwrap();
        let parsed_comp: serde_json::Value = serde_json::from_str(auto_comp_text).unwrap();
        assert_eq!(parsed_comp["status"], "ok");
        assert_eq!(parsed_comp["trajectory_id"], active_traj_id);

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[test]
    fn test_ozy_brain_format_compact_and_verbose() {
        use ozymem_server::brain::format_ozy_brain_response;

        let payload = json!({
            "action": "plan",
            "summary": "Topological refactor plan",
            "confidence": 0.88,
            "plan": [
                "1. [PRE-FLIGHT] Baseline check",
                "2. [TOPOLOGY] Topological edit sequence"
            ],
            "execution_policy": {
                "mode": "advisory",
                "rust_authority": true,
                "python_role": "consultative_copilot",
                "can_do_without_confirmation": ["read_source", "search_literal"],
                "requires_confirmation": ["write_source"],
                "forbidden_for_python_worker": ["rm_rf"]
            }
        });

        // 1. Compact / default mode (verbose false/omitted) -> NO Execution Policy boilerplate
        let compact_output = format_ozy_brain_response(&payload);
        assert!(compact_output.contains("## Recommended Plan"));
        assert!(compact_output.contains("Confidence: 0.88"));
        assert!(!compact_output.contains("Execution Policy"));
        assert!(!compact_output.contains("can_do_without_confirmation"));

        // 2. Verbose mode -> Execution Policy included
        let mut verbose_payload = payload.clone();
        verbose_payload["verbose"] = json!(true);
        let verbose_output = format_ozy_brain_response(&verbose_payload);
        assert!(verbose_output.contains("## Execution Policy"));
        assert!(verbose_output.contains("rust_authority: true"));
        assert!(verbose_output.contains("Can Do Without Confirmation"));
    }

    #[test]
    fn test_ozy_brain_plan_budget_and_no_targets() {
        use ozymem_server::brain::{format_ozy_brain_response_budget, truncate_to_token_budget};

        let steps: Vec<Value> = (1..=40)
            .map(|i| {
                json!({
                    "step": i,
                    "file": format!("C:/repo/src/very/long/path/module_{i}.ts"),
                    "action": "Refactor service with a long descriptive action ".repeat(3)
                })
            })
            .collect();
        let payload = json!({
            "action": "plan",
            "summary": "Large plan",
            "confidence": 0.88,
            "structured_plan": {
                "goal": "Refactor payments",
                "topological_edit_sequence": steps,
                "blast_radius_analysis": { "risk_tier": "high", "total_blast_radius": 40 }
            }
        });
        let bounded = format_ozy_brain_response_budget(&payload, 120);
        assert!(
            bounded.len() <= 120 * 4,
            "plan exceeded max_tokens budget: {} chars",
            bounded.len()
        );
        assert!(bounded.contains("truncated"), "expected truncation marker: {bounded}");
        assert!(bounded.contains("**Goal**: Refactor payments"));

        let empty = json!({
            "action": "plan",
            "confidence": 0.88,
            "structured_plan": {
                "goal": "Nothing matches",
                "topological_edit_sequence": []
            }
        });
        let empty_output = format_ozy_brain_response_budget(&empty, 400);
        assert!(empty_output.contains("[ALERT: NO_TARGETS_FOUND]"));

        let huge = "a".repeat(1000);
        assert!(truncate_to_token_budget(huge, 50).len() <= 50 * 4);
    }

    #[tokio::test]
    async fn test_workspace_selection_prefers_initialize_and_reports_env_conflict() {
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_ws_pref_{}", std::process::id()));
        let other_root = std::env::temp_dir().join(format!("ozymem_test_ws_other_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        let _ = std::fs::remove_dir_all(&other_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        std::fs::create_dir_all(&other_root).unwrap();
        std::fs::write(tmp_root.join("Cargo.toml"), "[package]\nname=\"ws\"\n").unwrap();
        std::fs::write(other_root.join("Cargo.toml"), "[package]\nname=\"other\"\n").unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let params = json!({
            "workspaceFolders": [{ "uri": uri, "name": "ws" }]
        });
        let resolved = requested_workspace_from_params(Some(&params)).unwrap();
        assert_eq!(resolved.canonicalize().unwrap(), tmp_root.canonicalize().unwrap());
        assert!(workspace_env_conflict(&resolved, Some(&other_root.to_string_lossy())).is_some());
        assert!(workspace_env_conflict(&resolved, Some(&tmp_root.to_string_lossy())).is_none());

        let _ = std::fs::remove_dir_all(&tmp_root);
        let _ = std::fs::remove_dir_all(&other_root);
    }

    #[tokio::test]
    async fn test_ozy_refactor_failed_apply_does_not_claim_applied() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_failed_apply_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();
        std::fs::write(tmp_root.join("app.py"), "def hello():\n    return 1\n").unwrap();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_refactor",
                "arguments": {
                    "action": "apply",
                    "file_path": "app.py",
                    "target_code": "def missing():\n    return 0",
                    "replacement": "def missing():\n    return 1"
                }
            })),
        };
        let resp = handle_request(&backend, req, None, None).await.unwrap().unwrap();
        let result = resp.result.unwrap();
        assert_eq!(result["isError"], true);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("[OZY_REFACTOR: FAILED]"), "got: {text}");
        assert!(!text.contains("[OZY_REFACTOR: APPLIED]"), "failed apply claimed success: {text}");
        assert!(text.contains("[DIG: NOT_WRITTEN]"));
        let disk_content = std::fs::read_to_string(tmp_root.join("app.py")).unwrap();
        assert_eq!(disk_content, "def hello():\n    return 1\n");

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_consolidated_mcp_actions_exploration_and_git_notes() {
        let backend_ref: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_consolidated_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // 1. Git init for git notes test
        let _ = std::process::Command::new("git").args(["init", "--initial-branch=main"]).arg(&tmp_root).output();
        let _ = std::process::Command::new("git").args(["config", "user.email", "agent@test.com"]).current_dir(&tmp_root).output();
        let _ = std::process::Command::new("git").args(["config", "user.name", "Agent Test"]).current_dir(&tmp_root).output();
        std::fs::write(tmp_root.join("pool.rs"), "pub fn check_pool() -> bool { true }\n").unwrap();
        let _ = std::process::Command::new("git").args(["add", "."]).current_dir(&tmp_root).output();
        let _ = std::process::Command::new("git").args(["commit", "-m", "init pool"]).current_dir(&tmp_root).output();

        let uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": uri,
                "capabilities": {}
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap();

        // 2. Test ozy_exploration with action: "start" and goal (alias for task_description)
        let start_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "start",
                    "goal": "Refactor database pool to avoid lock contention"
                }
            })),
        };
        let start_resp = handle_request(&backend_ref, start_req, None, None).await.unwrap().unwrap();
        assert!(start_resp.error.is_none());
        let start_json: Value = serde_json::from_str(start_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(start_json["status"], "ok");
        let traj_id = start_json["trajectory_id"].as_str().unwrap().to_string();

        // 3. Test ozy_exploration with action: "step" (alias for record_step)
        let step_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "step",
                    "trajectory_id": traj_id,
                    "action_type": "tool_call",
                    "action_payload": "run_command",
                    "observation": "Pool connection validated without contention"
                }
            })),
        };
        let step_resp = handle_request(&backend_ref, step_req, None, None).await.unwrap().unwrap();
        assert!(step_resp.error.is_none());
        let step_json: Value = serde_json::from_str(step_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(step_json["status"], "ok");

        // 4. Test ozy_exploration with action: "finish" (alias for complete)
        let finish_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_exploration",
                "arguments": {
                    "action": "finish",
                    "trajectory_id": traj_id,
                    "status": "completed"
                }
            })),
        };
        let finish_resp = handle_request(&backend_ref, finish_req, None, None).await.unwrap().unwrap();
        assert!(finish_resp.error.is_none());
        let finish_json: Value = serde_json::from_str(finish_resp.result.unwrap()["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(finish_json["status"], "ok");
        assert_eq!(finish_json["final_status"], "completed");

        // 5. Test ozy_memory with consolidated action: "export_git_notes" and "import_git_notes"
        {
            let guard = backend_ref.read().await;
            let gb = guard.as_ref().unwrap();
            gb.record_lesson("pool.rs", Some("check_pool"), "lock timeout", "use non-blocking pool acquire").await.unwrap();
        }

        let export_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_memory",
                "arguments": {
                    "action": "export_git_notes"
                }
            })),
        };
        let export_resp = handle_request(&backend_ref, export_req, None, None).await.unwrap().unwrap();
        assert!(export_resp.error.is_none());
        let export_text = export_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(export_text.contains("[GIT_NOTES_EXPORTED]"));

        let import_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(6)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_memory",
                "arguments": {
                    "action": "import_git_notes"
                }
            })),
        };
        let import_resp = handle_request(&backend_ref, import_req, None, None).await.unwrap().unwrap();
        assert!(import_resp.error.is_none());
        let import_text = import_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(import_text.contains("[GIT_NOTES_IMPORTED]"));

        std::fs::remove_dir_all(&tmp_root).ok();
    }

    #[tokio::test]
    async fn test_ozy_context_amygdala_reflex_interception() {
        let backend_ref = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_amygdala_mcp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(tmp_root.join("src")).unwrap();

        let target_file = tmp_root.join("src").join("service.rs");
        std::fs::write(&target_file, "pub fn process_order() { println!(\"ok\"); }\n").unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        // Initialize MCP
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1" },
                "workspaceFolders": [{
                    "uri": proj_uri,
                    "name": "amygdala-test"
                }]
            })),
        };
        let init_resp = handle_request(&backend_ref, init_req, None, None).await.unwrap().unwrap();
        assert!(init_resp.error.is_none());

        // Insert Amygdala reflex directly into backend
        {
            let guard = backend_ref.read().await;
            let b = guard.as_ref().unwrap();
            let reflex = ozymem_core::graph_backend::types::AmygdalaReflexEntry {
                id: String::new(),
                file_path: "src/service.rs".to_string(),
                symbol_name: "process_order".to_string(),
                threat_score: 0.85,
                pain_trigger: "Deadlock in service dispatch under concurrent orders".to_string(),
                antidote_directive: "Always verify locks before dispatching concurrent transactions".to_string(),
                occurrences: 2,
                clean_runs: 0,
                extinction_score: 0.0,
                last_triggered: "2026-10-20T16:00:00Z".to_string(),
                created_at: "2026-10-20T16:00:00Z".to_string(),
                tenant_id: "local".to_string(),
                workspace_root: tmp_root.to_string_lossy().to_string(),
            };
            b.record_amygdala_reflex(&reflex).unwrap();
        }

        // Call ozy_context with action="file"
        let ctx_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "action": "file",
                    "file_path": "src/service.rs",
                    "lod": "contracts"
                }
            })),
        };

        let ctx_resp = handle_request(&backend_ref, ctx_req, None, None).await.unwrap().unwrap();
        assert!(ctx_resp.error.is_none());

        let text = ctx_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(
            text.contains("[ALERT: AMYGDALA_REFLEX - HIGH_FRAGILITY]"),
            "Expected Amygdala reflex alert badge in response, got:\n{}", text
        );
        assert!(text.contains("Deadlock in service dispatch under concurrent orders"));
        assert!(text.contains("Always verify locks before dispatching concurrent transactions"));

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_ozy_context_procedural_playbook_interception() {
        let backend_ref = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_habits_mcp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(tmp_root.join("src")).unwrap();

        let trigger_file = tmp_root.join("src").join("router.rs");
        std::fs::write(&trigger_file, "pub fn route() {}\n").unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));

        // Initialize MCP
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1" },
                "workspaceFolders": [{
                    "uri": proj_uri,
                    "name": "habits-test"
                }]
            })),
        };
        handle_request(&backend_ref, init_req, None, None).await.unwrap().unwrap();

        // Insert procedural habit
        {
            let guard = backend_ref.read().await;
            let b = guard.as_ref().unwrap();
            let habit = ozymem_core::graph_backend::types::ProceduralHabitEntry {
                id: String::new(),
                trigger_file: "src/router.rs".to_string(),
                subsequent_files: vec![
                    "src/handlers.rs".to_string(),
                    "src/schemas.rs".to_string(),
                ],
                confidence: 0.95,
                occurrences: 6,
                updated_at: "2026-10-20T17:00:00Z".to_string(),
                tenant_id: "local".to_string(),
                workspace_root: tmp_root.to_string_lossy().to_string(),
            };
            b.record_procedural_habit(&habit).unwrap();
        }

        // Call ozy_context with action="file"
        let ctx_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "action": "file",
                    "file_path": "src/router.rs",
                    "lod": "contracts"
                }
            })),
        };

        let ctx_resp = handle_request(&backend_ref, ctx_req, None, None).await.unwrap().unwrap();
        assert!(ctx_resp.error.is_none());

        let text = ctx_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(
            text.contains("[PROCEDURAL_PLAYBOOK_DETECTED (Confidence: 95% | Occurrences: 6)]"),
            "Expected Procedural Playbook badge in response, got:\n{}", text
        );
        assert!(text.contains("1. src/router.rs (Current)"));
        assert!(text.contains("2. src/handlers.rs (Pending)"));
        assert!(text.contains("3. src/schemas.rs (Pending)"));

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_ozy_memory_save_with_data_fallback_and_auto_title() {
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_mem_fallback_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let proj_uri = format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/"));
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1.0" },
                "workspaceFolders": [{ "uri": proj_uri, "name": "test" }]
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        // Call ozy_memory with 'data' object instead of 'content' string, and without 'title'
        let save_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_memory",
                "arguments": {
                    "action": "save",
                    "topic_key": "performance/loops",
                    "data": {
                        "issue": "DOM linear scan inside loop",
                        "fix": "pre-index rows map before loop"
                    }
                }
            })),
        };

        let resp = handle_request(&backend, save_req, None, None).await.unwrap().unwrap();
        assert!(resp.error.is_none(), "ozy_memory save with data fallback should succeed without error");

        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text.contains("DOM linear scan inside loop") || text.contains("performance/loops"));

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_fuzzy_task_context_and_excel_template_doctor() {
        use std::io::Write;

        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_fuzzy_excel_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        // 1. Create realistic source files imitating Carga Puntual
        let carga_dir = tmp_root.join("api-geofal-crm").join("app").join("modules").join("carga_puntual");
        std::fs::create_dir_all(&carga_dir).unwrap();
        let py_code = r#"
def generate_carga_puntual_excel(payload):
    return "ok"

def build_formato_filename(muestra, codigo, nombre):
    return f"{codigo}_{nombre}_{muestra}"
"#;
        std::fs::write(carga_dir.join("excel.py"), py_code).unwrap();

        // Create templates directory
        let tpl_dir = tmp_root.join("api-geofal-crm").join("app").join("templates").join("informes").join("CargaPuntual");
        std::fs::create_dir_all(&tpl_dir).unwrap();

        // 2. Create a corrupted .xlsx template with undeclared Ignorable namespaces (The exact bug)
        let corrupted_xlsx_path = tpl_dir.join("1- Inf N 001-26 RO01 CARGA PUNTUAL-1.xlsx");
        {
            let file = std::fs::File::create(&corrupted_xlsx_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("xl/worksheets/sheet1.xml", options).unwrap();
            let bad_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" mc:Ignorable="x14ac xr xr2 xr3">
    <sheetData/>
</worksheet>"#;
            zip.write_all(bad_xml.as_bytes()).unwrap();
            zip.finish().unwrap();
        }

        // 3. Create a healthy .xlsx template
        let healthy_xlsx_path = tmp_root.join("templates").join("healthy_template.xlsx");
        std::fs::create_dir_all(tmp_root.join("templates")).unwrap();
        {
            let file = std::fs::File::create(&healthy_xlsx_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("xl/worksheets/sheet1.xml", options).unwrap();
            let good_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">
    <sheetData/>
</worksheet>"#;
            zip.write_all(good_xml.as_bytes()).unwrap();
            zip.finish().unwrap();
        }

        // 4. Initialize MCP backend and scan directory
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "rootUri": format!("file:///{}", tmp_root.to_string_lossy().replace('\\', "/")),
                "capabilities": {}
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        // Ensure synchronous full_scan has completed indexing before querying context
        {
            let guard = backend.read().await;
            if let Some(ref gb) = *guard {
                gb.full_scan(&tmp_root.to_string_lossy(), None).ok();
            }
        }

        // 5. Test multi-token fuzzy search with ozy_context task query "carga puntual excel"
        let ctx_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_context",
                "arguments": {
                    "action": "task",
                    "query": "carga puntual excel"
                }
            })),
        };
        let ctx_resp = handle_request(&backend, ctx_req, None, None).await.unwrap().unwrap();
        assert!(ctx_resp.error.is_none());
        let ctx_text = ctx_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(!ctx_text.contains("No matching memories found."), "Must NOT return cold 'No matching memories found'");
        assert!(ctx_text.contains("Matching Repository Files / Modules") || ctx_text.contains("AST Symbols matching query"));
        assert!(ctx_text.contains("excel.py"));
        assert!(ctx_text.contains("generate_carga_puntual_excel") || ctx_text.contains("carga_puntual"));

        // 6. Test ozy_doctor with action="templates"
        let doc_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "templates"
                }
            })),
        };
        let doc_resp = handle_request(&backend, doc_req, None, None).await.unwrap().unwrap();
        assert!(doc_resp.error.is_none());
        let doc_text = doc_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(doc_text.contains("# OpenXML Excel Template Audit Report"));
        assert!(doc_text.contains("[FAIL]"), "Must detect corrupted template");
        assert!(doc_text.contains("UNDECLARED_NAMESPACE"));
        assert!(doc_text.contains("x14ac"));
        assert!(doc_text.contains("Status: ACTION_REQUIRED"));

        // 7. Test ozy_doctor targeting only the healthy template
        let healthy_doc_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "templates",
                    "path": healthy_xlsx_path.to_string_lossy().to_string()
                }
            })),
        };
        let healthy_doc_resp = handle_request(&backend, healthy_doc_req, None, None).await.unwrap().unwrap();
        assert!(healthy_doc_resp.error.is_none());
        let healthy_text = healthy_doc_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(healthy_text.contains("[PASS]"));
        assert!(healthy_text.contains("Status: HEALTHY"));

        // 8. Test ozy_doctor with auto_fix=true repairing the corrupted template
        let fix_doc_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "templates",
                    "path": corrupted_xlsx_path.to_string_lossy().to_string(),
                    "auto_fix": true
                }
            })),
        };
        let fix_doc_resp = handle_request(&backend, fix_doc_req, None, None).await.unwrap().unwrap();
        assert!(fix_doc_resp.error.is_none());
        let fix_text = fix_doc_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(fix_text.contains("[AUTO_FIX: REPAIRED]"));

        // Verify the template is now healthy when audited again
        let audit_again_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(6)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_doctor",
                "arguments": {
                    "action": "templates",
                    "path": corrupted_xlsx_path.to_string_lossy().to_string()
                }
            })),
        };
        let audit_again_resp = handle_request(&backend, audit_again_req, None, None).await.unwrap().unwrap();
        assert!(audit_again_resp.error.is_none());
        let audit_again_text = audit_again_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(audit_again_text.contains("[PASS]"));
        assert!(audit_again_text.contains("Status: HEALTHY"));

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_ozy_dream_replay_sweep_mcp() {
        let tmp_root = std::env::temp_dir().join(format!(
            "ozymem_test_dream_replay_{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&tmp_root).unwrap();

        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(None));

        // 1. Initialize
        let init_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1.0.0" },
                "rootUri": format!("file://{}", tmp_root.to_string_lossy().replace('\\', "/"))
            })),
        };
        handle_request(&backend, init_req, None, None).await.unwrap();

        // 2. Start trajectory and record nodes
        let traj_id = {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            let id = gb.start_trajectory(&tmp_root.to_string_lossy(), "Task to optimize via Dream-RSI", Some("v1.0")).unwrap();
            gb.record_exploration_node(ozymem_core::graph_backend::RecordNodeParams {
                trajectory_id: id.clone(),
                parent_id: None,
                action_type: "command".to_string(),
                action_payload: "init setup".to_string(),
                observation: "ok".to_string(),
                cost_tokens: Some(200),
                latency_ms: Some(50),
                reward_score: Some(0.1),
                is_solution: Some(false),
                is_pruned: Some(false),
                rollback_snapshot: None,
                execution_receipt: None,
            }).unwrap();
            gb.record_exploration_node(ozymem_core::graph_backend::RecordNodeParams {
                trajectory_id: id.clone(),
                parent_id: None,
                action_type: "command".to_string(),
                action_payload: "cargo build failed with compile error".to_string(),
                observation: "error[E0432]: unresolved import".to_string(),
                cost_tokens: Some(3000),
                latency_ms: Some(500),
                reward_score: Some(-0.9),
                is_solution: Some(false),
                is_pruned: Some(false),
                rollback_snapshot: None,
                execution_receipt: None,
            }).unwrap();
            gb.record_exploration_node(ozymem_core::graph_backend::RecordNodeParams {
                trajectory_id: id.clone(),
                parent_id: None,
                action_type: "patch".to_string(),
                action_payload: "import fixed, cargo test passed".to_string(),
                observation: "test result: ok. 10 passed; 0 failed".to_string(),
                cost_tokens: Some(400),
                latency_ms: Some(100),
                reward_score: Some(1.0),
                is_solution: Some(true),
                is_pruned: Some(false),
                rollback_snapshot: None,
                execution_receipt: None,
            }).unwrap();
            id
        };

        // 3. Call ozy_dream with action="replay_sweep"
        let dream_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_dream",
                "arguments": {
                    "action": "replay_sweep"
                }
            })),
        };

        let dream_resp = handle_request(&backend, dream_req, None, None).await.unwrap().unwrap();
        assert!(dream_resp.error.is_none());
        let text = dream_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(text.contains("[OZY_DREAM_RSI: Counterfactual Replay Simulation Results]"));
        assert!(text.contains("Google Dream-RSI"));
        assert!(text.contains("Candidate Policy"));
        assert!(text.contains(&traj_id));

        // 4. Verify that simulations are persisted to SQLite table dream_counterfactual_simulations
        {
            let guard = backend.read().await;
            let gb = guard.as_ref().unwrap();
            let sims = gb.get_counterfactual_simulations(&traj_id).unwrap();
            assert!(!sims.is_empty(), "Must persist counterfactual simulations to SQLite");
        }

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_ozy_read_blob_paginated() {
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_blob_{}_{}", std::process::id(), 101));
        let _ = std::fs::remove_dir_all(&tmp_root);
        let blobs_dir = tmp_root.join(".ozymem").join("blobs");
        std::fs::create_dir_all(&blobs_dir).unwrap();

        let blob_content = (1..=10).map(|i| format!("Line {i}")).collect::<Vec<_>>().join("\n");
        std::fs::write(blobs_dir.join("test_hash_456.txt"), &blob_content).unwrap();

        let gb = GraphBackend::open_for_project(&tmp_root).unwrap();
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(Some(gb)));

        // Test valid read with pagination offset=2, limit=3
        let req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_read_blob",
                "arguments": {
                    "blob_id": "test_hash_456",
                    "offset": 2,
                    "limit": 3
                }
            })),
        };
        let resp = handle_request(&backend, req, None, None).await.unwrap().unwrap();
        assert!(resp.error.is_none());
        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text.contains("[OZY_BLOB: test_hash_456]"));
        assert!(text.contains("Lines 3-5 of 10, has_more: true"));
        assert!(text.contains("Line 3\nLine 4\nLine 5"));
        assert!(text.contains("ozy_read_blob(blob_id=\"test_hash_456\", offset=5, limit=3)"));

        // Test reading with string offset and limit
        let str_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_read_blob",
                "arguments": {
                    "blob_id": "test_hash_456",
                    "offset": "2",
                    "limit": "3"
                }
            })),
        };
        let str_resp = handle_request(&backend, str_req, None, None).await.unwrap().unwrap();
        assert!(str_resp.error.is_none());
        let str_text = str_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(str_text.contains("Lines 3-5 of 10"));

        // Test nonexistent blob returns alert
        let bad_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(3)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_read_blob",
                "arguments": {
                    "blob_id": "nonexistent_hash"
                }
            })),
        };
        let bad_resp = handle_request(&backend, bad_req, None, None).await.unwrap().unwrap();
        let bad_text = bad_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(bad_text.contains("[ALERT: BLOB_NOT_FOUND]"));

        // Test uri alias + start_line/end_line pagination.
        let alias_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(4)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_read_blob",
                "arguments": {
                    "uri": "ozymem://blob/test_hash_456",
                    "start_line": 2,
                    "end_line": 4
                }
            })),
        };
        let alias_resp = handle_request(&backend, alias_req, None, None).await.unwrap().unwrap();
        let alias_text = alias_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(alias_text.contains("Lines 2-4 of 10"));
        assert!(alias_text.contains("Line 2\nLine 3\nLine 4"));

        // Large pages must NOT be re-compacted into another blob.
        let large_content = (1..=300)
            .map(|i| format!("Large blob line {i}: {}", "x".repeat(120)))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(blobs_dir.join("large_hash_789.txt"), &large_content).unwrap();
        let large_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(5)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_read_blob",
                "arguments": {
                    "blob_id": "large_hash_789",
                    "offset": 0,
                    "limit": 200
                }
            })),
        };
        let large_resp = handle_request(&backend, large_req, None, None).await.unwrap().unwrap();
        let large_text = large_resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(large_text.contains("[OZY_BLOB: large_hash_789]"), "got: {large_text}");
        assert!(!large_text.contains("OUTPUT_COMPACTED"), "blob read was re-compacted: {large_text}");
        assert!(large_text.contains("max_chars: 12000"));
        assert!(large_text.contains("has_more: true"));
        assert!(large_text.contains("Large blob line 1:"));

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn test_extract_domain_with_root_various_architectures() {
        use ozymem_server::formatters::extract_domain_with_root;

        // 1. Rust crate monorepo
        let c1 = extract_domain_with_root("C:/projects/ozygram/crates/ozymem-core/src/lib.rs", Some("C:/projects/ozygram"));
        assert_eq!(c1, "crates/ozymem-core");

        // 2. Fullstack mixed monorepo (e.g. crmnew)
        let c2 = extract_domain_with_root("C:/workspace/crmnew/api-geofal-crm/routes/orders.py", Some("C:/workspace/crmnew"));
        assert_eq!(c2, "api-geofal-crm");

        let c3 = extract_domain_with_root("C:/workspace/crmnew/crm-geofal/src/App.tsx", Some("C:/workspace/crmnew"));
        assert_eq!(c3, "crm-geofal");

        // 3. Linux path with apps/
        let c4 = extract_domain_with_root("/repo/apps/web/main.ts", Some("/repo"));
        assert_eq!(c4, "apps/web");

        // 4. Relative paths without root
        let c5 = extract_domain_with_root("packages/client/index.js", None);
        assert_eq!(c5, "packages/client");

        let c6 = extract_domain_with_root("main.rs", None);
        assert_eq!(c6, "root");
    }

    #[tokio::test]
    async fn test_ozy_plan_dynamic_subagent_partition() {
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_plan_{}_{}", std::process::id(), 202));
        let _ = std::fs::remove_dir_all(&tmp_root);
        let core_dir = tmp_root.join("crates").join("core");
        let web_dir = tmp_root.join("apps").join("web");
        std::fs::create_dir_all(&core_dir).unwrap();
        std::fs::create_dir_all(&web_dir).unwrap();

        std::fs::write(core_dir.join("lib.rs"), "pub fn compute() {}").unwrap();
        std::fs::write(web_dir.join("main.ts"), "export function render() {}").unwrap();

        let gb = GraphBackend::open_for_project(&tmp_root).unwrap();
        gb.full_scan(tmp_root.to_str().unwrap(), None).unwrap();
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(Some(gb)));

        let plan_req = mcp_common::JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "ozy_plan",
                "arguments": {
                    "goal": "Refactor compute algorithm and update web UI",
                    "multi_agent": true
                }
            })),
        };

        let resp = handle_request(&backend, plan_req, None, None).await.unwrap().unwrap();
        assert!(resp.error.is_none());
        let text = resp.result.unwrap()["content"][0]["text"].as_str().unwrap().to_string();

        assert!(text.contains("=== OZY MULTI-AGENT DOMAIN PARTITION ==="));
        assert!(text.contains("\"domains_detected\""));
        assert!(text.contains("\"domains_affected\""));
        assert!(text.contains("\"subagent_tasks\""));
        assert!(text.contains("crates/core"));
        assert!(text.contains("apps/web"));

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_concurrent_reads_tokio_rwlock() {
        let tmp_root = std::env::temp_dir().join(format!("ozymem_test_concurrent_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_root);
        std::fs::create_dir_all(&tmp_root).unwrap();

        let gb = GraphBackend::open_for_project(&tmp_root).unwrap();
        let backend: Arc<RwLock<Option<GraphBackend>>> = Arc::new(RwLock::new(Some(gb)));

        // Spawn 10 concurrent requests to tools/list
        let mut handles = Vec::new();
        for i in 0..10 {
            let b = backend.clone();
            handles.push(tokio::spawn(async move {
                let req = mcp_common::JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(json!(i)),
                    method: "tools/list".to_string(),
                    params: None,
                };
                let resp = handle_request(&b, req, None, None).await.unwrap().unwrap();
                assert!(resp.error.is_none());
            }));
        }

        for h in handles {
            h.await.unwrap();
        }

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

