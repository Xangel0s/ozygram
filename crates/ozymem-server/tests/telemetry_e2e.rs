//! End-to-end verification that the MCP server records real per-call telemetry
//! (Pareto rows, schema snapshots, duplicate detection) into
//! `<project>/.ozymem/telemetry.db` and that `load_report` can read it back.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn unique_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("ozymem_telemetry_e2e_{nanos}"))
}

fn send(stdin: &mut impl Write, payload: &Value) {
    writeln!(stdin, "{payload}").unwrap();
    stdin.flush().unwrap();
}

fn read_response(reader: &mut impl BufRead, expected_id: i64) -> Value {
    let mut line = String::new();
    for _ in 0..200 {
        line.clear();
        let read = reader.read_line(&mut line).expect("read line");
        if read == 0 {
            panic!("server closed stdout before responding to id {expected_id}");
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
            if value.get("id").and_then(Value::as_i64) == Some(expected_id) {
                return value;
            }
        }
    }
    panic!("no response for id {expected_id}");
}

fn spawn_server(project: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_ozymem-server"))
        .current_dir(project)
        .env("OZYGRAM_PROJECT_ROOT", project)
        .env("OZYMEM_DISABLE_WATCHER", "1")
        .env("OZYMEM_TOOL_TIMEOUT_SECS", "30")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn ozymem-server")
}

#[test]
fn telemetry_records_calls_and_reports_pareto() {
    let project = unique_dir();
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(
        project.join("src").join("app.ts"),
        "export function handleSave(id: string) { return id; }\n\
         export function exportExcel(rows: number[]) { return rows.length; }\n",
    )
    .unwrap();

    let mut child = spawn_server(&project);
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    send(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "workspaceFolders": [{ "uri": format!("file:///{}", project.to_string_lossy().replace('\\', "/")) }]
            }
        }),
    );
    let init = read_response(&mut reader, 1);
    assert!(init.get("result").is_some(), "initialize must succeed: {init}");

    send(
        &mut stdin,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }),
    );
    let tools = read_response(&mut reader, 2);
    let visible = tools["result"]["tools"].as_array().expect("tools array");
    assert_eq!(visible.len(), 6, "canonical suite must expose exactly 6 tools");
    let names: Vec<&str> = visible
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str))
        .collect();
    for expected in ["ozy_explore", "ozy_refactor", "ozy_plan", "ozy_doctor", "ozy_memory"] {
        assert!(names.contains(&expected), "missing canonical tool {expected}");
    }

    // First call: fresh.
    send(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "ozy_skills", "arguments": {} }
        }),
    );
    let first = read_response(&mut reader, 3);
    let first_text = first["result"]["content"][0]["text"].as_str().unwrap_or("");
    assert!(
        !first_text.contains("DUPLICATE_QUERY_DETECTED"),
        "first call must not be flagged as duplicate"
    );

    // Second identical call: loop breaker must inject the alert prefix.
    send(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "ozy_skills", "arguments": {} }
        }),
    );
    let second = read_response(&mut reader, 4);
    let second_text = second["result"]["content"][0]["text"].as_str().unwrap_or("");
    assert!(
        second_text.contains("[ALERT: DUPLICATE_QUERY_DETECTED]"),
        "identical repeat must be flagged, got: {second_text}"
    );

    // Blast-radius call exercises the compact impact formatter.
    send(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {
                "name": "ozy_explore",
                "arguments": { "action": "impact", "file_path": "src/app.ts", "depth": 2 }
            }
        }),
    );
    let impact = read_response(&mut reader, 5);
    assert!(impact.get("result").is_some(), "impact call must succeed");

    let _ = child.kill();
    let _ = child.wait();

    // Verify the persisted telemetry.
    let report = ozymem_server::telemetry::load_report(&project)
        .expect("telemetry report must load after tool calls");

    assert!(
        report.total_calls >= 3,
        "expected at least 3 recorded calls, got {}",
        report.total_calls
    );
    assert!(
        report.repeated_calls >= 1,
        "expected at least 1 repeated call, got {}",
        report.repeated_calls
    );
    assert!(
        report.pareto.iter().any(|stat| stat.tool == "ozy_skills"),
        "pareto must contain ozy_skills, got {:?}",
        report.pareto.iter().map(|s| &s.tool).collect::<Vec<_>>()
    );
    let schema = report.schema.expect("schema snapshot must be recorded");
    assert_eq!(schema.tool_count, 6);
    assert!(schema.schema_chars > 0);
    assert!(
        schema.schema_tokens > 0 && schema.schema_tokens < 2_500,
        "canonical schema should be compact, got {} tokens",
        schema.schema_tokens
    );
    assert!(
        report.pareto.iter().any(|stat| stat.tool == "ozy_explore" && stat.action == "impact"),
        "pareto must break down by action"
    );

    let _ = std::fs::remove_dir_all(&project);
}
