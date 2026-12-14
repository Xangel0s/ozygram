use anyhow::Result;
use ozymem_core::McpBackend;
use ozymem_core::graph_backend::types::{
    GraphBackend, GraphEntityType, MemoryEdgeRecord, MemoryEdgeType, MemoryNodeRecord,
};
use rusqlite::{params, Connection};
use tempfile::tempdir;

fn make_node(id: &str, title: &str, content: &str) -> MemoryNodeRecord {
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
fn migrates_v5_db_to_v6_with_contradicts_and_backup() -> Result<()> {
    let tmp = tempdir()?;
    let db_path = tmp.path().join("memory.db");
    {
        let conn = Connection::open(&db_path)?;
        conn.execute_batch(
            "CREATE TABLE memory_nodes (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL DEFAULT 'lesson',
                title TEXT NOT NULL DEFAULT '',
                content TEXT NOT NULL,
                error_context TEXT NOT NULL DEFAULT '',
                solution TEXT NOT NULL DEFAULT '',
                confidence_score REAL NOT NULL DEFAULT 1.0,
                touch_count INTEGER NOT NULL DEFAULT 0,
                stale INTEGER NOT NULL DEFAULT 0,
                stale_reason TEXT NULL,
                created_at TEXT NOT NULL,
                last_verified_at TEXT NOT NULL DEFAULT '',
                tenant_id TEXT NOT NULL,
                workspace_root TEXT NOT NULL DEFAULT '',
                embedding BLOB NULL,
                embedding_model TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE memory_edges (
                source_type TEXT NOT NULL CHECK(source_type IN ('memory','file','symbol','trajectory_node','endpoint','database_table')),
                source_id TEXT NOT NULL,
                target_type TEXT NOT NULL CHECK(target_type IN ('memory','file','symbol','trajectory_node','endpoint','database_table')),
                target_id TEXT NOT NULL,
                edge_type TEXT NOT NULL CHECK(edge_type IN (
                    'applies_to','coupled_with','causes_regression','supersedes','reinforces','derived_from','consumes_endpoint','touches_table'
                )),
                weight REAL NOT NULL DEFAULT 1.0,
                created_at TEXT NOT NULL,
                tenant_id TEXT NOT NULL,
                workspace_root TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (source_type, source_id, target_type, target_id, edge_type, tenant_id)
            );
            CREATE TABLE lessons (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_path TEXT NOT NULL,
                symbol_name TEXT NOT NULL DEFAULT '',
                error_context TEXT NOT NULL,
                solution TEXT NOT NULL,
                created_at TEXT NOT NULL,
                tenant_id TEXT NOT NULL,
                workspace_root TEXT NOT NULL DEFAULT '',
                confidence_score REAL NOT NULL DEFAULT 1.0,
                touch_count INTEGER NOT NULL DEFAULT 0,
                last_verified_at TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL DEFAULT 'lesson',
                embedding BLOB NULL,
                embedding_model TEXT NOT NULL DEFAULT ''
            );
            INSERT INTO memory_nodes (id, kind, title, content, created_at, tenant_id)
            VALUES ('mem_a', 'lesson', 'A', 'content a', '2026-12-01', 'local');
            INSERT INTO memory_nodes (id, kind, title, content, created_at, tenant_id)
            VALUES ('mem_b', 'lesson', 'B', 'content b', '2026-12-01', 'local');
            INSERT INTO memory_edges
                (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id)
            VALUES ('memory', 'mem_a', 'file', 'src/app.rs', 'applies_to', 1.0, '2026-12-01', 'local');
            PRAGMA user_version = 5;",
        )?;
    }

    let backend = GraphBackend::open(Some(&db_path.to_string_lossy()))?;
    assert!(
        tmp.path().join("memory.db.bak").exists(),
        "migration must create a .bak backup before altering an existing db"
    );

    backend.insert_memory_edge(&MemoryEdgeRecord {
        source_type: GraphEntityType::Memory,
        source_id: "mem_a".to_string(),
        target_type: GraphEntityType::Memory,
        target_id: "mem_b".to_string(),
        edge_type: MemoryEdgeType::Contradicts,
        weight: 1.0,
        created_at: "2026-12-01T00:00:00Z".to_string(),
        tenant_id: "local".to_string(),
        workspace_root: String::new(),
    })?;

    let edges = backend.list_edges_for_node(&GraphEntityType::Memory, "mem_a")?;
    assert!(edges.iter().any(|e| e.edge_type == MemoryEdgeType::Contradicts));
    assert!(edges.iter().any(|e| e.edge_type == MemoryEdgeType::AppliesTo));

    {
        let conn = Connection::open(&db_path)?;
        let version: i32 = conn.query_row("PRAGMA user_version;", [], |r| r.get(0))?;
        assert_eq!(version, 6);
        let meta: String = conn.query_row(
            "SELECT value FROM memory_meta WHERE key='embeddings_version'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(meta, "0");
    }

    // Idempotent reopen: no error, no second migration side effect.
    drop(backend);
    let _again = GraphBackend::open(Some(&db_path.to_string_lossy()))?;
    Ok(())
}

#[test]
fn contradiction_penalizes_both_ranked_memories() -> Result<()> {
    let tmp = tempdir()?;
    let db_path = tmp.path().join("memory.db");
    let backend = GraphBackend::open(Some(&db_path.to_string_lossy()))?;
    backend.insert_memory_node(&make_node(
        "mem_rule_a",
        "Payment retry timeout rule A",
        "payment retry timeout is three attempts",
    ))?;
    backend.insert_memory_node(&make_node(
        "mem_rule_b",
        "Payment retry timeout rule B",
        "payment retry timeout is one attempt",
    ))?;
    // Baseline score without contradiction.
    let before = backend.hybrid_search_memory_nodes("payment retry timeout", 5)?;
    let baseline = before
        .iter()
        .find(|r| r.node.id == "mem_rule_a")
        .unwrap()
        .score;
    backend.record_contradiction("mem_rule_a", "mem_rule_b", "")?;
    let after = backend.hybrid_search_memory_nodes("payment retry timeout", 5)?;
    let a = after.iter().find(|r| r.node.id == "mem_rule_a").unwrap();
    let b = after.iter().find(|r| r.node.id == "mem_rule_b").unwrap();
    assert!(a.contradicted && b.contradicted);
    assert!(a.sources.iter().any(|s| s == "contradicts"));
    assert!(a.score < baseline, "contradiction must penalize score");
    Ok(())
}

#[test]
fn vector_cache_reuses_index_and_invalidates_on_insert() -> Result<()> {
    let tmp = tempdir()?;
    let db_path = tmp.path().join("memory.db");
    let backend = GraphBackend::open(Some(&db_path.to_string_lossy()))?;
    let dim = 384usize;
    let query_vec: Vec<f32> = {
        let mut v = vec![0.0_f32; dim];
        v[7] = 1.0;
        v
    };
    let query_blob: Vec<u8> = query_vec.iter().flat_map(|v| v.to_le_bytes()).collect();

    let mut conn = Connection::open(&db_path)?;
    conn.execute_batch("PRAGMA busy_timeout=5000;")?;
    let tx = conn.transaction()?;
    for i in 0..24 {
        let vec = {
            let mut v = vec![0.0_f32; dim];
            v[i % dim] = 1.0;
            if i % dim == 7 {
                v[8] = 0.01;
            }
            v
        };
        let blob: Vec<u8> = vec.iter().flat_map(|v| v.to_le_bytes()).collect();
        tx.execute(
            "INSERT INTO lessons
                (file_path, symbol_name, error_context, solution, created_at, tenant_id,
                 workspace_root, confidence_score, touch_count, last_verified_at, kind,
                 embedding, embedding_model)
             VALUES (?1, ?2, ?3, ?4, '2026-12-01', 'local', '', 1.0, 0, '2026-12-01', 'lesson', ?5, ?6)",
            params![format!("src/f{i}.rs"), format!("fn_{i}"), "ctx", "sol", blob, "manual"],
        )?;
    }
    tx.commit()?;

    let first = backend.search_lessons_by_vector("sol", &query_vec, "manual", 5, 0.5)?;
    assert!(!first.is_empty());
    assert!(
        (first[0].score - 1.0).abs() < 0.02,
        "exact rescore should surface the query-aligned vector, got {}",
        first[0].score
    );

    // Update happens on a different connection; trigger bumps embeddings_version and invalidates cache.
    conn.execute(
        "INSERT INTO lessons
            (file_path, symbol_name, error_context, solution, created_at, tenant_id,
             workspace_root, confidence_score, touch_count, last_verified_at, kind,
             embedding, embedding_model)
         VALUES ('src/best.rs', 'best', 'ctx', 'sol', '2026-12-02', 'local', '', 1.0, 0, '2026-12-02', 'lesson', ?1, 'manual')",
        params![query_blob],
    )?;
    let second = backend.search_lessons_by_vector("sol", &query_vec, "manual", 5, 0.5)?;
    assert!(!second.is_empty());
    assert_eq!(second[0].lesson.file_path, "src/best.rs");
    assert!((second[0].score - 1.0).abs() < 0.001);
    Ok(())
}

#[tokio::test]
async fn sync_all_reconciles_markdown_outbox_and_tombstones() -> Result<()> {
    let tmp = tempdir()?;
    let backend = GraphBackend::open_for_project(tmp.path())?;
    backend
        .record_lesson("src/app.py", Some("compute"), "old context", "original solution")
        .await?;

    let adapters = vec![
        "markdown".to_string(),
        "chroma".to_string(),
        "postgres".to_string(),
    ];
    let first = backend.sync_all_memory(Some(&adapters))?;
    let md = first
        .adapters
        .iter()
        .find(|a| a.adapter == "markdown")
        .unwrap();
    assert!(md.updated + md.created >= 1, "lesson should be exported to markdown");
    assert!(tmp.path().join(".ozymem/sync/chroma_outbox.jsonl").exists());
    assert!(tmp.path().join(".ozymem/sync/postgres_outbox.jsonl").exists());

    let md_files: Vec<_> = walkdir::WalkDir::new(tmp.path().join(".ozy/memories"))
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("md"))
        .map(|e| e.path().to_path_buf())
        .collect();
    assert_eq!(md_files.len(), 1, "expected one exported markdown memory");
    let md_path = &md_files[0];

    // Idempotent second pass: no duplicate markdown file or duplicate bridge lines.
    let chroma_path = tmp.path().join(".ozymem/sync/chroma_outbox.jsonl");
    let lines_before = std::fs::read_to_string(&chroma_path)?.lines().count();
    let second = backend.sync_all_memory(Some(&adapters))?;
    let lines_after = std::fs::read_to_string(&chroma_path)?.lines().count();
    assert_eq!(lines_before, lines_after, "outbox bridge must be idempotent");
    let md2 = second
        .adapters
        .iter()
        .find(|a| a.adapter == "markdown")
        .unwrap();
    assert!(md2.skipped >= 1);

    // Inbound edit from Markdown updates canonical lesson.
    let edited = std::fs::read_to_string(md_path)?
        .replace("original solution", "edited from markdown");
    std::fs::write(md_path, edited)?;
    let third = backend.sync_all_memory(Some(&["markdown".to_string()]))?;
    let md3 = &third.adapters[0];
    assert!(md3.updated >= 1, "markdown edit should update canonical lesson: {md3:?}");
    {
        let conn = Connection::open(tmp.path().join(".ozymem/memory.db"))?;
        let solution: String = conn.query_row(
            "SELECT solution FROM lessons ORDER BY id ASC LIMIT 1",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(solution, "edited from markdown");
    }

    // Tombstone: deleting canonical lesson removes the Markdown projection.
    let lesson_id: i64 = {
        let conn = Connection::open(tmp.path().join(".ozymem/memory.db"))?;
        conn.query_row("SELECT id FROM lessons ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?
    };
    {
        let conn = Connection::open(tmp.path().join(".ozymem/memory.db"))?;
        conn.execute("DELETE FROM lessons WHERE id = ?1", params![lesson_id])?;
    }
    let fourth = backend.sync_all_memory(Some(&["markdown".to_string()]))?;
    assert!(
        fourth.adapters[0].deleted >= 1,
        "tombstone should delete markdown file: {:?}",
        fourth.adapters[0]
    );
    assert!(!md_path.exists(), "deleted lesson markdown should be removed");
    Ok(())
}
