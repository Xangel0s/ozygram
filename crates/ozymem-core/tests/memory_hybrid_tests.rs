use anyhow::Result;
use ozymem_core::graph_backend::types::{
    GraphBackend, GraphEntityType, MemoryEdgeRecord, MemoryEdgeType, MemoryNodeRecord,
};
use tempfile::tempdir;

fn sample_node(id: &str, title: &str, content: &str) -> MemoryNodeRecord {
    MemoryNodeRecord {
        id: id.to_string(),
        kind: "lesson".to_string(),
        title: title.to_string(),
        content: content.to_string(),
        error_context: String::new(),
        solution: content.to_string(),
        confidence_score: 0.9,
        touch_count: 1,
        stale: 0,
        stale_reason: None,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        last_verified_at: "2026-12-01T00:00:00Z".to_string(),
        tenant_id: "local".to_string(),
        workspace_root: String::new(),
    }
}

#[test]
fn observations_search_uses_fts_bm25_and_handles_punctuation() -> Result<()> {
    let tmp = tempdir()?;
    let db_path = tmp.path().join("memory.db");
    let backend = GraphBackend::open(Some(&db_path.to_string_lossy()))?;
    backend.memory_session_start("session-fts", "default", "")?;

    for (i, (title, content)) in [
        ("Payment timeout retry policy", "Retry payment when gateway timeout occurs"),
        ("Invoice tax rounding convention", "Round invoice tax only at final step"),
        ("Frontend save validation", "Validate save button before request"),
    ]
    .iter()
    .enumerate()
    {
        backend.save_observation(
            "session-fts",
            "learning",
            title,
            content,
            Some("default"),
            Some("project"),
            Some(&format!("topic-{i}")),
            Some("test"),
        )?;
    }

    let hits = backend.search_observations(
        "payment timeout",
        Some("default"),
        Some("project"),
        None,
        10,
    )?;
    assert!(!hits.is_empty(), "FTS search should return matching observations");
    assert_eq!(hits[0].title, "Payment timeout retry policy");
    assert!(
        !hits.iter().any(|o| o.title.contains("Invoice")),
        "BM25 AND search should not return unrelated observations"
    );

    // Raw punctuation from natural-language queries must not break FTS syntax.
    let weird = backend.search_observations(
        "payment: (timeout) \"retry\"",
        Some("default"),
        Some("project"),
        None,
        10,
    )?;
    assert_eq!(weird[0].title, "Payment timeout retry policy");
    Ok(())
}

#[test]
fn hybrid_search_expands_through_memory_graph() -> Result<()> {
    let tmp = tempdir()?;
    let db_path = tmp.path().join("memory.db");
    let backend = GraphBackend::open(Some(&db_path.to_string_lossy()))?;

    backend.insert_memory_node(&sample_node(
        "mem_payment_retry",
        "Payment retry policy",
        "payment retry timeout policy with exponential backoff",
    ))?;
    backend.insert_memory_node(&sample_node(
        "mem_billing_edge",
        "Billing edge case",
        "invoice rounding edge case documented separately",
    ))?;
    backend.insert_memory_edge(&MemoryEdgeRecord {
        source_type: GraphEntityType::Memory,
        source_id: "mem_payment_retry".to_string(),
        target_type: GraphEntityType::Memory,
        target_id: "mem_billing_edge".to_string(),
        edge_type: MemoryEdgeType::CoupledWith,
        weight: 1.0,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        tenant_id: "local".to_string(),
        workspace_root: String::new(),
    })?;

    let results = backend.hybrid_search_memory_nodes("payment retry", 10)?;
    let ids: Vec<&str> = results.iter().map(|r| r.node.id.as_str()).collect();
    assert!(ids.contains(&"mem_payment_retry"));
    assert!(
        ids.contains(&"mem_billing_edge"),
        "coupled memory should be surfaced via graph expansion: {ids:?}"
    );
    let edge = results
        .iter()
        .find(|r| r.node.id == "mem_billing_edge")
        .unwrap();
    assert!(
        edge.sources.iter().any(|s| s.starts_with("graph:")),
        "graph-expanded memory should carry graph provenance: {:?}",
        edge.sources
    );
    assert!(results[0].score >= edge.score);
    Ok(())
}

#[test]
fn hybrid_search_penalizes_superseded_memory() -> Result<()> {
    let tmp = tempdir()?;
    let db_path = tmp.path().join("memory.db");
    let backend = GraphBackend::open(Some(&db_path.to_string_lossy()))?;

    backend.insert_memory_node(&sample_node(
        "mem_old_policy",
        "Payment retry policy v1",
        "payment retry timeout old rule",
    ))?;
    backend.insert_memory_node(&sample_node(
        "mem_new_policy",
        "Payment retry policy v2",
        "payment retry timeout current rule",
    ))?;
    backend.insert_memory_edge(&MemoryEdgeRecord {
        source_type: GraphEntityType::Memory,
        source_id: "mem_new_policy".to_string(),
        target_type: GraphEntityType::Memory,
        target_id: "mem_old_policy".to_string(),
        edge_type: MemoryEdgeType::Supersedes,
        weight: 1.0,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        tenant_id: "local".to_string(),
        workspace_root: String::new(),
    })?;

    let results = backend.hybrid_search_memory_nodes("payment retry timeout", 10)?;
    let old = results
        .iter()
        .find(|r| r.node.id == "mem_old_policy")
        .expect("old memory should still be retrievable");
    let new = results
        .iter()
        .find(|r| r.node.id == "mem_new_policy")
        .expect("new memory should be retrievable");
    assert!(old.superseded, "superseded node must be marked");
    assert!(old.sources.iter().any(|s| s == "superseded"));
    assert!(
        old.score < new.score,
        "superseded memory must rank below its replacement ({} vs {})",
        old.score,
        new.score
    );
    Ok(())
}
