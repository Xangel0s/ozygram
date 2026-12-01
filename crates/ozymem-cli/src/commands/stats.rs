use crate::client::build_backend_client;
use crate::commands::scan::resolve_project_root;
use ozymem_server::telemetry::{self, TelemetryReport};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct StatsJsonOutput {
    pub status: String,
    pub project_root: String,
    pub telemetry: Option<TelemetryReport>,
    pub graph: GraphSnapshot,
    pub message: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GraphSnapshot {
    pub files_indexed: i64,
    pub functions_mapped: i64,
    pub graph_nodes: i64,
    pub graph_edges: i64,
}

fn project_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    resolve_project_root(&cwd)
}

pub async fn run_stats(json_output: bool) -> anyhow::Result<()> {
    let root = project_root();

    let mut graph = GraphSnapshot {
        files_indexed: 0,
        functions_mapped: 0,
        graph_nodes: 0,
        graph_edges: 0,
    };
    if let Ok(client) = build_backend_client().await {
        if let Ok(summary) = client.get_graph_summary().await {
            graph.files_indexed = summary.file_count;
            graph.functions_mapped = summary.function_count;
            graph.graph_nodes = summary
                .vertex_count
                .max(summary.file_count + summary.function_count);
            graph.graph_edges = summary.edge_count;
        }
    }

    let (report, message) = match telemetry::load_report(&root) {
        Ok(report) => (Some(report), None),
        Err(err) => (
            None,
            Some(format!(
                "{err}\nTelemetry is recorded automatically by ozymem-server in \
                 <project>/.ozymem/telemetry.db while the MCP is in use."
            )),
        ),
    };

    if json_output {
        let output = StatsJsonOutput {
            status: "ok".to_string(),
            project_root: root.to_string_lossy().to_string(),
            telemetry: report,
            graph,
            message,
        };
        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }

    println!("[OZYMEM TELEMETRY]");
    println!("Project: {}", root.display());
    println!(
        "Graph: {} files | {} functions | {} nodes | {} edges",
        format_number(graph.files_indexed as usize),
        format_number(graph.functions_mapped as usize),
        format_number(graph.graph_nodes as usize),
        format_number(graph.graph_edges as usize)
    );

    let Some(report) = report else {
        println!();
        if let Some(msg) = message {
            println!("[ALERT: NO_TELEMETRY] {msg}");
        }
        return Ok(());
    };

    println!("Telemetry DB: {}", report.db_path);
    println!(
        "Calls: {} | Sessions: {} | Calls/session: {:.1} | Repeated: {} ({:.1}%)",
        format_number(report.total_calls as usize),
        report.total_sessions,
        report.calls_per_session,
        format_number(report.repeated_calls as usize),
        report.repetition_rate_pct
    );
    println!(
        "Tokens: input {} | output {} | pre-compaction {} | saved by compaction {}",
        format_number(report.total_input_tokens as usize),
        format_number(report.total_output_tokens as usize),
        format_number(report.total_raw_output_tokens as usize),
        format_number(report.compaction_saved_tokens as usize)
    );

    println!();
    println!("[PARETO: TOOLS THAT CONSUME 80% OF OUTPUT TOKENS]");
    if report.pareto.is_empty() {
        println!("(no calls recorded yet)");
    } else {
        println!(
            "{:<34} | {:>6} | {:>10} | {:>11} | {:>9} | {:>6} | {:>6}",
            "TOOL(ACTION)", "CALLS", "IN_TOK", "OUT_TOK", "AVG_OUT", "%", "CUM%"
        );
        for (index, stat) in report.pareto.iter().enumerate() {
            let label = format!("{}({})", stat.tool, stat.action);
            println!(
                "{:<34} | {:>6} | {:>10} | {:>11} | {:>9} | {:>5.1}% | {:>5.1}%",
                truncate(&label, 34),
                stat.calls,
                format_number(stat.input_tokens as usize),
                format_number(stat.output_tokens as usize),
                format_number(stat.avg_output_tokens as usize),
                stat.pct_of_output,
                stat.cumulative_pct
            );
            if stat.cumulative_pct >= 80.0 {
                println!(
                    "Pareto: {} of {} tool/actions produce >=80% of the output tokens \
                     ({} of {} tokens).",
                    index + 1,
                    report.pareto.len(),
                    format_number(stat.output_tokens as usize),
                    format_number(report.total_output_tokens as usize)
                );
                break;
            }
        }
    }

    println!();
    println!("[FIXED SCHEMA COST PER TURN (tools/list)]");
    match &report.schema {
        Some(schema) => println!(
            "mode={} | tools={} | chars={} | ~{} tokens/turn | recorded {}",
            schema.mode,
            schema.tool_count,
            format_number(schema.schema_chars as usize),
            format_number(schema.schema_tokens as usize),
            schema.ts
        ),
        None => println!("(no tools/list snapshot recorded yet)"),
    }

    println!();
    println!("[LOOP-PRONE CALLS (identical query repeated in same session)]");
    if report.loop_prone.is_empty() {
        println!("(none: the agent is not repeating identical tool calls)");
    } else {
        println!(
            "{:<34} | {:>9} | {:>6} | {:>11} | {:>9}",
            "TOOL(ACTION)", "REPEATED", "CALLS", "OUT_TOK", "AVG_OUT"
        );
        for stat in &report.loop_prone {
            let label = format!("{}({})", stat.tool, stat.action);
            println!(
                "{:<34} | {:>9} | {:>6} | {:>11} | {:>9}",
                truncate(&label, 34),
                stat.repeated,
                stat.calls,
                format_number(stat.output_tokens as usize),
                format_number(stat.avg_output_tokens as usize)
            );
        }
    }

    Ok(())
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

fn format_number(n: usize) -> String {
    let s = n.to_string();
    let mut result = String::new();
    let len = s.len();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            result.push(',');
        }
        result.push(c);
    }
    result
}
