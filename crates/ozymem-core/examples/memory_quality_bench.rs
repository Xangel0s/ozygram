//! Deterministic retrieval-quality benchmark: legacy linear LIKE-style lookup
//! versus hybrid associative memory retrieval (FTS5 BM25 + graph expansion +
//! confidence/recency + supersession penalty).
//!
//! Run:
//!   cargo run -p ozymem-core --example memory_quality_bench -- --out scripts/evidence_memory_quality.json

use anyhow::Result;
use ozymem_core::graph_backend::types::{
    GraphBackend, GraphEntityType, MemoryEdgeRecord, MemoryEdgeType, MemoryNodeRecord,
};
use std::fs;
use serde::Serialize;

#[derive(Serialize)]
struct QueryMetrics {
    query: String,
    relevant_ids: Vec<String>,
    linear_ids: Vec<String>,
    hybrid_ids: Vec<String>,
    linear: MetricSet,
    hybrid: MetricSet,
}

#[derive(Serialize, Clone)]
struct MetricSet {
    recall_at_k: f64,
    mrr: f64,
    ndcg_at_k: f64,
}

#[derive(Serialize)]
struct Report {
    method: &'static str,
    k: usize,
    dataset_notes: &'static str,
    aggregate: Aggregate,
    per_query: Vec<QueryMetrics>,
}

#[derive(Serialize)]
struct Aggregate {
    linear_recall_at_k: f64,
    linear_mrr: f64,
    linear_ndcg_at_k: f64,
    hybrid_recall_at_k: f64,
    hybrid_mrr: f64,
    hybrid_ndcg_at_k: f64,
}

fn node(id: &str, title: &str, content: &str, confidence: f64, stale: i64) -> MemoryNodeRecord {
    MemoryNodeRecord {
        id: id.to_string(),
        kind: "lesson".to_string(),
        title: title.to_string(),
        content: content.to_string(),
        error_context: String::new(),
        solution: content.to_string(),
        confidence_score: confidence,
        touch_count: 2,
        stale,
        stale_reason: if stale != 0 { Some("outdated".to_string()) } else { None },
        created_at: "2026-12-01T00:00:00Z".to_string(),
        last_verified_at: "2026-12-01T00:00:00Z".to_string(),
        tenant_id: "local".to_string(),
        workspace_root: String::new(),
    }
}

fn edge(src: &str, dst: &str, edge_type: MemoryEdgeType, weight: f64) -> MemoryEdgeRecord {
    MemoryEdgeRecord {
        source_type: GraphEntityType::Memory,
        source_id: src.to_string(),
        target_type: GraphEntityType::Memory,
        target_id: dst.to_string(),
        edge_type,
        weight,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        tenant_id: "local".to_string(),
        workspace_root: String::new(),
    }
}

fn evaluate(ids: &[String], relevant: &[String], k: usize) -> MetricSet {
    let top: Vec<&String> = ids.iter().take(k).collect();
    let rel: std::collections::HashSet<&String> = relevant.iter().collect();
    let hits = top.iter().filter(|id| rel.contains(**id)).count();
    let recall = if relevant.is_empty() {
        0.0
    } else {
        hits as f64 / relevant.len().min(k) as f64
    };
    let mrr = top
        .iter()
        .position(|id| rel.contains(*id))
        .map(|pos| 1.0 / (pos + 1) as f64)
        .unwrap_or(0.0);
    let mut dcg = 0.0;
    for (idx, id) in top.iter().enumerate() {
        if rel.contains(*id) {
            dcg += 1.0 / ((idx as f64 + 2.0).log2());
        }
    }
    let mut idcg = 0.0;
    for idx in 0..relevant.len().min(k) {
        idcg += 1.0 / ((idx as f64 + 2.0).log2());
    }
    let ndcg = if idcg > 0.0 { dcg / idcg } else { 0.0 };
    MetricSet {
        recall_at_k: recall,
        mrr,
        ndcg_at_k: ndcg,
    }
}

fn main() -> Result<()> {
    let mut out_path = "scripts/evidence_memory_quality.json".to_string();
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--out") {
        if let Some(path) = args.get(pos + 1) {
            out_path = path.clone();
        }
    }

    let tmp = tempfile::tempdir()?;
    let db_path = tmp.path().join("memory.db");
    let backend = GraphBackend::open(Some(&db_path.to_string_lossy()))?;
    let dataset = vec![
        node("mem_payment_policy", "Payment retry policy", "payment retry timeout policy with exponential backoff", 0.95, 0),
        node("mem_billing_edge", "Billing edge case", "invoice rounding edge case documented separately", 0.8, 0),
        node("mem_payment_old", "Payment retry policy legacy", "payment retry timeout obsolete one-shot rule", 0.9, 0),
        node("mem_wal_lock", "SQLite WAL lock handling", "sqlite wal windows lock release on process exit", 0.9, 0),
        node("mem_windows_cleanup", "Windows handle cleanup", "close database handles cleanly before removing temp folders", 0.85, 0),
        node("mem_auth_expiry", "Auth session expiry", "auth session expiry validation in middleware", 0.9, 0),
        node("mem_auth_refresh", "Auth refresh token", "rotate refresh token before session expires", 0.85, 0),
        node("mem_tax_rounding", "Invoice tax rounding convention", "invoice tax rounding only at final total step", 0.9, 0),
        node("mem_tax_rounding_v1", "Invoice tax rounding legacy", "invoice tax rounding per line item", 0.7, 0),
        node("mem_react_layout", "React table column width", "react table column width overflow detection in browser", 0.9, 0),
        node("mem_css_overflow", "CSS overflow guard", "prevent horizontal overflow in dashboard tables", 0.8, 0),
        node("mem_unrelated_logging", "Structured logging", "emit json logs with request identifiers", 0.7, 0),
        node("mem_unrelated_cache", "Schema prefill cache", "bounded content addressed cache for ast skeletons", 0.75, 0),
        node("mem_unrelated_migrations", "SQL migration idempotency", "guard create table statements for repeated runs", 0.8, 0),
        node("mem_stale_note", "Old payment retry timeout policy", "payment retry timeout uses fixed 1s sleep", 0.5, 1),
    ];
    for item in &dataset {
        backend.insert_memory_node(item)?;
    }
    let edges = vec![
        edge("mem_payment_policy", "mem_billing_edge", MemoryEdgeType::CoupledWith, 1.0),
        edge("mem_payment_policy", "mem_payment_old", MemoryEdgeType::Supersedes, 1.0),
        edge("mem_wal_lock", "mem_windows_cleanup", MemoryEdgeType::CoupledWith, 0.95),
        edge("mem_auth_expiry", "mem_auth_refresh", MemoryEdgeType::DerivedFrom, 0.9),
        edge("mem_tax_rounding", "mem_tax_rounding_v1", MemoryEdgeType::Supersedes, 1.0),
        edge("mem_react_layout", "mem_css_overflow", MemoryEdgeType::CoupledWith, 0.9),
    ];
    for item in &edges {
        backend.insert_memory_edge(item)?;
    }

    let queries: Vec<(&str, Vec<&str>)> = vec![
        ("payment retry timeout policy", vec!["mem_payment_policy", "mem_billing_edge"]),
        ("sqlite wal windows lock", vec!["mem_wal_lock", "mem_windows_cleanup"]),
        ("auth session expiry validation", vec!["mem_auth_expiry", "mem_auth_refresh"]),
        ("invoice tax rounding convention", vec!["mem_tax_rounding"]),
        ("react table column width overflow", vec!["mem_react_layout", "mem_css_overflow"]),
    ];
    let k = 5;
    let mut per_query = Vec::new();
    for (query, relevant_refs) in &queries {
        let relevant: Vec<String> = relevant_refs.iter().map(|s| s.to_string()).collect();

        // Legacy linear baseline: full-query substring match, chronological/id order.
        let mut linear: Vec<String> = dataset
            .iter()
            .filter(|n| n.stale == 0)
            .filter(|n| {
                let haystack = format!("{} {}", n.title, n.content).to_lowercase();
                haystack.contains(&query.to_lowercase())
            })
            .map(|n| n.id.clone())
            .collect();
        linear.sort();
        linear.reverse();
        linear.truncate(k);

        let hybrid: Vec<String> = backend
            .hybrid_search_memory_nodes(query, k)?
            .into_iter()
            .filter(|r| !r.superseded)
            .map(|r| r.node.id)
            .collect();

        let linear_metrics = evaluate(&linear, &relevant, k);
        let hybrid_metrics = evaluate(&hybrid, &relevant, k);
        per_query.push(QueryMetrics {
            query: query.to_string(),
            relevant_ids: relevant,
            linear_ids: linear,
            hybrid_ids: hybrid,
            linear: linear_metrics,
            hybrid: hybrid_metrics,
        });
    }

    let n = per_query.len() as f64;
    let avg = |getter: fn(&QueryMetrics) -> f64| per_query.iter().map(getter).sum::<f64>() / n;
    let aggregate = Aggregate {
        linear_recall_at_k: avg(|q| q.linear.recall_at_k),
        linear_mrr: avg(|q| q.linear.mrr),
        linear_ndcg_at_k: avg(|q| q.linear.ndcg_at_k),
        hybrid_recall_at_k: avg(|q| q.hybrid.recall_at_k),
        hybrid_mrr: avg(|q| q.hybrid.mrr),
        hybrid_ndcg_at_k: avg(|q| q.hybrid.ndcg_at_k),
    };
    let report = Report {
        method: "Deterministic synthetic memory fixture; binary relevance ground truth",
        k,
        dataset_notes: "15 memory nodes, 5 typed edges, 5 queries; linear baseline is full-query LIKE sorted by id DESC; hybrid uses FTS5 BM25 + 2-hop graph spreading + confidence/recency + supersession penalty",
        aggregate,
        per_query,
    };
    let json = serde_json::to_string_pretty(&report)?;
    if let Some(parent) = std::path::Path::new(&out_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    fs::write(&out_path, format!("{json}\n"))?;
    println!("Wrote {out_path}");
    println!("{}", serde_json::to_string_pretty(&report.aggregate)?);
    Ok(())
}
