//! Real per-call MCP telemetry (Pareto, fixed schema cost, repetition detector).
//!
//! Every `tools/call` and `tools/list` is recorded into `<project>/.ozymem/telemetry.db`
//! (SQLite WAL). This replaces the hardcoded metrics that used to live in
//! `crates/ozymem-cli/src/commands/stats.rs`.
//!
//! Design constraints:
//! - Zero network I/O, single local SQLite file, WAL mode, sub-millisecond inserts.
//! - Never breaks a tool call: every failure is swallowed silently.
//! - Disableable with `OZYMEM_DISABLE_TELEMETRY=1` (used by tests/benchmarks).

use anyhow::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ozymem_core::mcp_common;

pub const TELEMETRY_DB_FILE: &str = "telemetry.db";
const DUPLICATE_PREFIX: &str = "[ALERT: DUPLICATE_QUERY_DETECTED]";

tokio::task_local! {
    /// Raw (pre-compaction) output character count for the current tool call.
    /// Written by the output compactor, read by the dispatcher wrapper.
    pub static RAW_OUTPUT_CHARS: Cell<usize>;
}

/// Records the raw (pre-compaction) size of a payload. Keeps the maximum seen
/// within the current task so multi-block responses report the true cost.
pub fn note_raw_output(chars: usize) {
    let _ = RAW_OUTPUT_CHARS.try_with(|cell| {
        if chars > cell.get() {
            cell.set(chars);
        }
    });
}

fn disabled() -> bool {
    matches!(
        std::env::var("OZYMEM_DISABLE_TELEMETRY").ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES")
    )
}

/// Stable session identifier generated once per server process.
pub fn session_id() -> &'static str {
    static SESSION_ID: OnceLock<String> = OnceLock::new();
    SESSION_ID.get_or_init(|| {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("ses_{ms:x}_{:x}", std::process::id())
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn now_iso() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// Resolves the telemetry database path for a project root (falls back to cwd).
pub fn db_path_for_root(project_root: Option<&str>) -> PathBuf {
    let root = project_root
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("OZYGRAM_PROJECT_ROOT")
                .ok()
                .map(PathBuf::from)
        })
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    root.join(".ozymem").join(TELEMETRY_DB_FILE)
}

fn schema_initialized(path: &Path) -> bool {
    static INITIALIZED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    let set = INITIALIZED.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = match set.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    let key = path.to_path_buf();
    if guard.contains(&key) {
        return false;
    }
    guard.insert(key);
    true
}

fn open_conn(path: &Path) -> Option<Connection> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = Connection::open(path).ok()?;
    // DDL/PRAGMA setup runs once per database path per process; hot calls only touch WAL pragmas.
    if !schema_initialized(path) {
        let _ = conn.execute_batch("PRAGMA busy_timeout=2000;");
        return Some(conn);
    }
    let _ = conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA busy_timeout=2000;
         CREATE TABLE IF NOT EXISTS mcp_telemetry_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts TEXT NOT NULL,
            ts_ms INTEGER NOT NULL,
            session_id TEXT NOT NULL,
            tool TEXT NOT NULL,
            action TEXT NOT NULL,
            args_hash TEXT NOT NULL,
            input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0,
            raw_output_tokens INTEGER NOT NULL DEFAULT 0,
            latency_ms INTEGER NOT NULL DEFAULT 0,
            is_repeated INTEGER NOT NULL DEFAULT 0,
            is_error INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_telemetry_tool ON mcp_telemetry_log(tool, action);
         CREATE INDEX IF NOT EXISTS idx_telemetry_session ON mcp_telemetry_log(session_id);
         CREATE INDEX IF NOT EXISTS idx_telemetry_repeat ON mcp_telemetry_log(session_id, tool, args_hash);
         CREATE TABLE IF NOT EXISTS mcp_schema_snapshot (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts TEXT NOT NULL,
            mode TEXT NOT NULL,
            tool_count INTEGER NOT NULL,
            schema_chars INTEGER NOT NULL
         );",
    );
    Some(conn)
}

/// Opens the project telemetry database for one operation.
///
/// The connection is intentionally *not* cached: on Windows an open SQLite
/// handle keeps the `.ozymem` directory locked, which breaks workflows (and
/// tests) that delete or move `.ozymem` between sessions. Opening a WAL
/// database costs tens of microseconds, so per-call open is safe here.
fn with_conn<T>(project_root: Option<&str>, f: impl FnOnce(&Connection) -> T) -> Option<T> {
    if disabled() {
        return None;
    }
    let path = db_path_for_root(project_root);
    let conn = open_conn(&path)?;
    Some(f(&conn))
}

/// Metadata extracted from a `tools/call` request before dispatch consumes it.
#[derive(Debug, Clone)]
pub struct CallMeta {
    pub tool: String,
    pub action: String,
    pub args_hash: String,
    pub input_tokens: i64,
}

/// Extracts the tool name, action and normalized argument hash from a JSON-RPC request.
pub fn extract_call_meta(request: &mcp_common::JsonRpcRequest) -> Option<CallMeta> {
    if request.method != "tools/call" {
        return None;
    }
    let params = request.params.as_ref()?;
    let tool = params.get("name")?.as_str()?.to_string();
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();

    let canonical = canonical_json(&args);
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string().as_bytes());
    let args_hash = format!("{:x}", hasher.finalize())[..16].to_string();

    let input_chars = serde_json::to_string(params).map(|s| s.len()).unwrap_or(0);
    Some(CallMeta {
        tool,
        action,
        args_hash,
        input_tokens: (input_chars / 4) as i64,
    })
}

/// Stable, order-independent JSON canonicalization for argument hashing.
fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = serde_json::Map::new();
            for key in keys {
                out.insert(key.clone(), canonical_json(&map[key]));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_json).collect()),
        other => other.clone(),
    }
}

#[derive(Clone, Copy)]
struct RecentCall {
    ts_ms: i64,
    output_tokens: i64,
    is_error: bool,
}

fn recent_key(project_root: Option<&str>, tool: &str, action: &str, args_hash: &str) -> String {
    format!("{}|{}|{}|{}|{}", project_root.unwrap_or(""), session_id(), tool, action, args_hash)
}

fn recent_calls() -> &'static Mutex<HashMap<String, RecentCall>> {
    static RECENT: OnceLock<Mutex<HashMap<String, RecentCall>>> = OnceLock::new();
    RECENT.get_or_init(|| Mutex::new(HashMap::new()))
}

fn duplicate_alerts_disabled() -> bool {
    matches!(
        std::env::var("OZYGRAM_DISABLE_DUPLICATE_ALERTS").ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES")
    )
}

/// True when the same tool+action+args was already executed with meaningful output
/// within the recent loop-breaker window (120s) in this session.
///
/// Uses the process-local recent-call cache so duplicate detection does not open
/// SQLite on every tool call. Set `OZYGRAM_DISABLE_DUPLICATE_ALERTS=1` to disable
/// cross-call alert injection while keeping telemetry.
pub fn was_called_before(
    project_root: Option<&str>,
    tool: &str,
    action: &str,
    args_hash: &str,
) -> bool {
    if duplicate_alerts_disabled() {
        return false;
    }
    let now = now_ms();
    let cutoff_ms = now.saturating_sub(120_000);
    let key = recent_key(project_root, tool, action, args_hash);
    let map = match recent_calls().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    map.get(&key)
        .map(|entry| entry.ts_ms >= cutoff_ms && !entry.is_error && entry.output_tokens > 30)
        .unwrap_or(false)
}

/// Inserts a prefix warning so the agent stops looping on an identical query.
pub fn prepend_duplicate_alert(
    response: &mut mcp_common::JsonRpcResponse,
    tool: &str,
    action: &str,
) {
    let Some(result) = response.result.as_mut() else {
        return;
    };
    let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(first) = content.get_mut(0) else {
        return;
    };
    let Some(text) = first.get("text").and_then(Value::as_str) else {
        return;
    };
    let updated = format!(
        "{DUPLICATE_PREFIX} You already called {tool}({action}) with identical arguments in this \
         session. Do not repeat; proceed to the next step.\n\n{text}"
    );
    first["text"] = Value::String(updated);
}

/// Serialized size of the JSON-RPC result, in characters.
pub fn response_size_chars(response: &mcp_common::JsonRpcResponse) -> usize {
    response
        .result
        .as_ref()
        .and_then(|result| serde_json::to_string(result).ok())
        .map(|s| s.len())
        .unwrap_or(0)
}

pub fn response_is_error(response: &mcp_common::JsonRpcResponse) -> bool {
    if response.error.is_some() {
        return true;
    }
    response
        .result
        .as_ref()
        .and_then(|result| result.get("isError"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub struct CallRecord<'a> {
    pub project_root: Option<&'a str>,
    pub tool: &'a str,
    pub action: &'a str,
    pub args_hash: &'a str,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub raw_output_tokens: i64,
    pub latency_ms: i64,
    pub is_repeated: bool,
    pub is_error: bool,
}

/// Persists one tool call. Silent on failure by design.
pub fn record_call(record: &CallRecord<'_>) {
    let now = now_ms();
    {
        let key = recent_key(
            record.project_root,
            record.tool,
            record.action,
            record.args_hash,
        );
        let mut map = match recent_calls().lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if map.len() > 512 {
            let cutoff = now.saturating_sub(120_000);
            map.retain(|_, entry| entry.ts_ms >= cutoff);
        }
        map.insert(
            key,
            RecentCall {
                ts_ms: now,
                output_tokens: record.output_tokens,
                is_error: record.is_error,
            },
        );
    }
    with_conn(record.project_root, |conn| {
        let _ = conn.execute(
            "INSERT INTO mcp_telemetry_log \
             (ts, ts_ms, session_id, tool, action, args_hash, input_tokens, output_tokens, \
              raw_output_tokens, latency_ms, is_repeated, is_error) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                now_iso(),
                now,
                session_id(),
                record.tool,
                record.action,
                record.args_hash,
                record.input_tokens,
                record.output_tokens,
                record.raw_output_tokens,
                record.latency_ms,
                record.is_repeated as i64,
                record.is_error as i64,
            ],
        );
    });
}

/// Persists the size of the `tools/list` payload served in this turn.
pub fn record_schema_snapshot(
    project_root: Option<&str>,
    mode: &str,
    tool_count: usize,
    schema_chars: usize,
) {
    with_conn(project_root, |conn| {
        let _ = conn.execute(
            "INSERT INTO mcp_schema_snapshot (ts, mode, tool_count, schema_chars) \
             VALUES (?1, ?2, ?3, ?4)",
            params![now_iso(), mode, tool_count as i64, schema_chars as i64],
        );
    });
}

// ---------------------------------------------------------------------------
// Reporting (consumed by `ozymem stats`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ToolActionStat {
    pub tool: String,
    pub action: String,
    pub calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub raw_output_tokens: i64,
    pub avg_output_tokens: i64,
    pub repeated: i64,
    pub pct_of_output: f64,
    pub cumulative_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SchemaSnapshot {
    pub ts: String,
    pub mode: String,
    pub tool_count: i64,
    pub schema_chars: i64,
    pub schema_tokens: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelemetryReport {
    pub db_path: String,
    pub total_calls: i64,
    pub total_sessions: i64,
    pub calls_per_session: f64,
    pub repeated_calls: i64,
    pub repetition_rate_pct: f64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_raw_output_tokens: i64,
    pub compaction_saved_tokens: i64,
    pub pareto: Vec<ToolActionStat>,
    pub loop_prone: Vec<ToolActionStat>,
    pub schema: Option<SchemaSnapshot>,
}

fn build_stat(
    tool: String,
    action: String,
    calls: i64,
    input_tokens: i64,
    output_tokens: i64,
    raw_output_tokens: i64,
    total_output: i64,
) -> ToolActionStat {
    ToolActionStat {
        tool,
        action,
        calls,
        input_tokens,
        output_tokens,
        raw_output_tokens,
        avg_output_tokens: output_tokens / calls.max(1),
        repeated: 0,
        pct_of_output: if total_output > 0 {
            (output_tokens as f64 / total_output as f64) * 100.0
        } else {
            0.0
        },
        cumulative_pct: 0.0,
    }
}

/// Loads the aggregate Pareto report from a project telemetry database.
pub fn load_report(project_root: &Path) -> Result<TelemetryReport> {
    let db_path = project_root.join(".ozymem").join(TELEMETRY_DB_FILE);
    if !db_path.exists() {
        anyhow::bail!(
            "No telemetry database at {}. Run a few MCP tool calls first.",
            db_path.display()
        );
    }
    let conn = Connection::open(&db_path)?;
    let _ = conn.execute_batch("PRAGMA busy_timeout=2000;");

    let (total_calls, repeated_calls, total_input, total_output, total_raw): (
        i64,
        i64,
        i64,
        i64,
        i64,
    ) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(is_repeated), 0), COALESCE(SUM(input_tokens), 0), \
         COALESCE(SUM(output_tokens), 0), COALESCE(SUM(raw_output_tokens), 0) \
         FROM mcp_telemetry_log",
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;

    let total_sessions: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT session_id) FROM mcp_telemetry_log",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);

    let mut pareto = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT tool, action, COUNT(*) AS calls, \
             COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0), \
             COALESCE(SUM(raw_output_tokens), 0) \
             FROM mcp_telemetry_log GROUP BY tool, action \
             ORDER BY SUM(output_tokens) DESC, calls DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })?;
        let mut cumulative = 0.0f64;
        for row in rows.flatten() {
            let mut stat = build_stat(row.0, row.1, row.2, row.3, row.4, row.5, total_output);
            cumulative += stat.pct_of_output;
            stat.cumulative_pct = cumulative;
            pareto.push(stat);
        }
    }

    let mut loop_prone = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT tool, action, SUM(is_repeated) AS reps, COUNT(*) AS calls, \
             COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0), \
             COALESCE(SUM(raw_output_tokens), 0) \
             FROM mcp_telemetry_log GROUP BY tool, action \
             HAVING reps > 0 ORDER BY reps DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
            ))
        })?;
        for row in rows.flatten() {
            let mut stat = build_stat(row.0, row.1, row.3, row.4, row.5, row.6, total_output);
            stat.repeated = row.2;
            loop_prone.push(stat);
        }
    }

    let schema = conn
        .query_row(
            "SELECT ts, mode, tool_count, schema_chars FROM mcp_schema_snapshot \
             ORDER BY id DESC LIMIT 1",
            [],
            |row| {
                let chars: i64 = row.get(3)?;
                Ok(SchemaSnapshot {
                    ts: row.get(0)?,
                    mode: row.get(1)?,
                    tool_count: row.get(2)?,
                    schema_chars: chars,
                    schema_tokens: chars / 4,
                })
            },
        )
        .ok();

    Ok(TelemetryReport {
        db_path: db_path.to_string_lossy().to_string(),
        total_calls,
        total_sessions,
        calls_per_session: if total_sessions > 0 {
            total_calls as f64 / total_sessions as f64
        } else {
            0.0
        },
        repeated_calls,
        repetition_rate_pct: if total_calls > 0 {
            (repeated_calls as f64 / total_calls as f64) * 100.0
        } else {
            0.0
        },
        total_input_tokens: total_input,
        total_output_tokens: total_output,
        total_raw_output_tokens: total_raw,
        compaction_saved_tokens: (total_raw - total_output).max(0),
        pareto,
        loop_prone,
        schema,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_json_is_key_order_independent() {
        let a: Value = serde_json::from_str(r#"{"b":1,"a":{"d":2,"c":[1,2]}}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"a":{"c":[1,2],"d":2},"b":1}"#).unwrap();
        assert_eq!(canonical_json(&a), canonical_json(&b));
    }

    #[test]
    fn recent_call_cache_detects_duplicates() {
        let dir = std::env::temp_dir().join(format!(
            "ozymem_telemetry_cache_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().to_string();
        let tool = "ozy_test_recent_cache";
        let action = "duplicate_check";
        let hash = "hash-cache-test";
        assert!(!was_called_before(Some(&root), tool, action, hash));
        record_call(&CallRecord {
            project_root: Some(&root),
            tool,
            action,
            args_hash: hash,
            input_tokens: 1,
            output_tokens: 120,
            raw_output_tokens: 120,
            latency_ms: 1,
            is_repeated: false,
            is_error: false,
        });
        assert!(was_called_before(Some(&root), tool, action, hash));
        // Small or failed outputs must not trigger the loop breaker.
        let small_tool = "ozy_test_recent_cache_small";
        record_call(&CallRecord {
            project_root: Some(&root),
            tool: small_tool,
            action,
            args_hash: hash,
            input_tokens: 1,
            output_tokens: 5,
            raw_output_tokens: 5,
            latency_ms: 1,
            is_repeated: false,
            is_error: false,
        });
        assert!(!was_called_before(Some(&root), small_tool, action, hash));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn report_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "ozymem_telemetry_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().to_string();

        let db_path = db_path_for_root(Some(&root));
        {
            let conn = open_conn(&db_path).unwrap();
            conn.execute(
                "INSERT INTO mcp_telemetry_log \
                 (ts, ts_ms, session_id, tool, action, args_hash, input_tokens, output_tokens, \
                  raw_output_tokens, latency_ms, is_repeated, is_error) \
                 VALUES ('t', 0, 'ses_test', 'ozy_explore', 'view', 'abc', 10, 100, 400, 5, 0, 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO mcp_telemetry_log \
                 (ts, ts_ms, session_id, tool, action, args_hash, input_tokens, output_tokens, \
                  raw_output_tokens, latency_ms, is_repeated, is_error) \
                 VALUES ('t', 0, 'ses_test', 'ozy_explore', 'view', 'abc', 10, 100, 400, 5, 1, 0)",
                [],
            )
            .unwrap();
        }

        let report = load_report(&dir).unwrap();
        assert_eq!(report.total_calls, 2);
        assert_eq!(report.total_sessions, 1);
        assert_eq!(report.repeated_calls, 1);
        assert!((report.repetition_rate_pct - 50.0).abs() < 0.01);
        assert_eq!(report.pareto.len(), 1);
        assert!((report.pareto[0].pct_of_output - 100.0).abs() < 0.01);
        assert_eq!(report.compaction_saved_tokens, 600);
        assert_eq!(report.loop_prone.len(), 1);
        assert_eq!(report.loop_prone[0].repeated, 1);
        assert_eq!(report.loop_prone[0].calls, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
