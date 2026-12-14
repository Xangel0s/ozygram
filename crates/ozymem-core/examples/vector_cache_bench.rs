//! Vector cache benchmark: legacy O(N) full scan vs int8 cached candidate search
//! with exact f32 rescoring.
//!
//! Run:
//!   cargo run -p ozymem-core --example vector_cache_bench -- --out scripts/evidence_vector_cache.json

use anyhow::Result;
use ozymem_core::graph_backend::types::GraphBackend;
use ozymem_core::graph_backend::vector_cache::LessonVectorCache;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::time::Instant;

#[derive(Serialize)]
struct Report {
    vectors: usize,
    dim: usize,
    quantization: &'static str,
    baseline_full_scan_ms: f64,
    cache_build_ms: f64,
    approximate_search_mean_us: f64,
    backend_cached_search_median_ms: f64,
    backend_cached_search_p95_ms: f64,
    recall_at_10_vs_exact: f64,
    notes: &'static str,
}

fn lcg(state: &mut u64) -> f32 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let x = ((*state >> 33) as u32) as f32 / (u32::MAX as f32);
    x * 2.0 - 1.0
}

fn normalized_vec(state: &mut u64, dim: usize) -> Vec<f32> {
    let mut v: Vec<f32> = (0..dim).map(|_| lcg(state)).collect();
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    v.iter_mut().for_each(|x| *x /= norm);
    v
}

fn decode(blob: &[u8]) -> Vec<f32> {
    blob.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn main() -> Result<()> {
    let mut out_path = "scripts/evidence_vector_cache.json".to_string();
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--out") {
        if let Some(path) = args.get(pos + 1) {
            out_path = path.clone();
        }
    }
    let n = 10_000usize;
    let dim = 384usize;
    let tmp = tempfile::tempdir()?;
    let db_path = tmp.path().join("memory.db");
    let backend = GraphBackend::open(Some(&db_path.to_string_lossy()))?;

    let mut rng = 42_u64;
    let query = normalized_vec(&mut rng, dim);
    let mut all_vectors: Vec<(i64, Vec<f32>)> = Vec::with_capacity(n);
    {
        let mut conn = Connection::open(&db_path)?;
        conn.execute_batch("PRAGMA busy_timeout=10000; PRAGMA synchronous=OFF;")?;
        let tx = conn.transaction()?;
        for i in 0..n {
            let vec = normalized_vec(&mut rng, dim);
            let blob: Vec<u8> = vec.iter().flat_map(|v| v.to_le_bytes()).collect();
            tx.execute(
                "INSERT INTO lessons
                    (file_path, symbol_name, error_context, solution, created_at, tenant_id,
                     workspace_root, confidence_score, touch_count, last_verified_at, kind,
                     embedding, embedding_model)
                 VALUES (?1, 'fn', 'ctx', 'sol', '2026-12-01', 'local', '', 1.0, 0, '2026-12-01', 'lesson', ?2, 'manual')",
                params![format!("src/f{i}.rs"), blob],
            )?;
            all_vectors.push((i as i64 + 1, vec));
        }
        tx.commit()?;
    }

    // Legacy baseline: load all embeddings from SQLite and scan with exact cosine.
    let t0 = Instant::now();
    let conn = Connection::open(&db_path)?;
    let mut stmt = conn.prepare(
        "SELECT id, embedding FROM lessons
         WHERE stale = 0 AND tenant_id = 'local' AND workspace_root = '' AND embedding IS NOT NULL",
    )?;
    let mut exact: Vec<(i64, f32)> = stmt
        .query_map([], |row| {
            let id: i64 = row.get(0)?;
            let blob: Vec<u8> = row.get(1)?;
            Ok((id, blob))
        })?
        .filter_map(|r| r.ok())
        .map(|(id, blob)| {
            let vec = decode(&blob);
            let mut dot = 0.0_f32;
            for i in 0..dim {
                dot += query[i] * vec[i];
            }
            (id, dot)
        })
        .collect();
    exact.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    exact.truncate(10);
    let baseline_ms = t0.elapsed().as_secs_f64() * 1000.0;

    // Quantized cache build + pure approximate search timing.
    let t1 = Instant::now();
    let cache = LessonVectorCache::from_vectors(
        "bench".to_string(),
        "1".to_string(),
        dim,
        all_vectors.iter().cloned(),
    );
    let build_ms = t1.elapsed().as_secs_f64() * 1000.0;
    for _ in 0..3 {
        let _ = cache.search(&query, 40);
    }
    let mut approx_sum_us = 0.0_f64;
    for _ in 0..20 {
        let t = Instant::now();
        let _ = cache.search(&query, 40);
        approx_sum_us += t.elapsed().as_secs_f64() * 1_000_000.0;
    }
    let approximate_search_mean_us = approx_sum_us / 20.0;

    // Backend path: cold (build cache + SQL fetch/rerank) then warm median/p95.
    let warm_start = Instant::now();
    let first = backend.search_lessons_by_vector("query", &query, "manual", 10, -1.0)?;
    let cold_ms = warm_start.elapsed().as_secs_f64() * 1000.0;
    let mut warm: Vec<f64> = Vec::new();
    let mut last_ids: Vec<i64> = first.iter().map(|s| s.lesson.id).collect();
    for _ in 0..20 {
        let t = Instant::now();
        let res = backend.search_lessons_by_vector("query", &query, "manual", 10, -1.0)?;
        warm.push(t.elapsed().as_secs_f64() * 1000.0);
        last_ids = res.iter().map(|s| s.lesson.id).collect();
    }
    warm.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = warm[warm.len() / 2];
    let p95 = warm[(warm.len() as f64 * 0.95).floor() as usize].min(*warm.last().unwrap());
    let exact_ids: Vec<i64> = exact.iter().map(|(id, _)| *id).collect();
    let hits = last_ids
        .iter()
        .filter(|id| exact_ids.contains(id))
        .count();
    let recall = hits as f64 / exact_ids.len().max(1) as f64;

    let report = Report {
        vectors: n,
        dim,
        quantization: "int8 symmetric + exact f32 rescoring",
        baseline_full_scan_ms: (baseline_ms * 1000.0).round() / 1000.0,
        cache_build_ms: (build_ms * 1000.0).round() / 1000.0,
        approximate_search_mean_us: (approximate_search_mean_us * 100.0).round() / 100.0,
        backend_cached_search_median_ms: (median * 1000.0).round() / 1000.0,
        backend_cached_search_p95_ms: (p95 * 1000.0).round() / 1000.0,
        recall_at_10_vs_exact: (recall * 1000.0).round() / 1000.0,
        notes: "Debug build, synthetic 384d normalized vectors, one fixture process. Cold cached search includes cache build; warm repeats exclude build. Baseline includes SQLite fetch + full Rust scan without reranker/MMR.",
    };
    let _ = cold_ms;
    if let Some(parent) = std::path::Path::new(&out_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&out_path, serde_json::to_string_pretty(&report)? + "\n")?;
    println!("Wrote {out_path}");
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
