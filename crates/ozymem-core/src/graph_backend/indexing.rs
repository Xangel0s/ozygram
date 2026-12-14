use crate::graph_backend::helpers::mark_stale_lessons;
use crate::graph_backend::helpers::{
    detect_language, file_mtime, is_noise_dir, is_noise_path_with_root, load_ignore_patterns,
    path_matches_ignore,
};
use crate::graph_backend::types::{FileEdge, FileNode, GraphBackend};
use crate::sync::{
    check_noise_or_huge_file_with_root, DeltaIndexResult, NoiseFilterDecision,
    DEFAULT_MAX_DELTA_FILE_BYTES,
};
use crate::StoredFunction;
use anyhow::Result;
use ozymem_parser::{
    extract_dependency_hints, is_binary_file, is_internal_dependency_hint, parse_source,
    resolve_dependency_target,
};
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

impl GraphBackend {
    pub fn is_empty(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.graph.node_count() == 0
    }

    pub fn reload_if_stale(&self) {
        if self.scanning.load(Ordering::SeqCst) {
            return;
        }

        // LiveWatcher handles file modifications in real-time via OS filesystem events.
        // Synchronous WalkDir sweeps across the filesystem freeze agent tool queries on large repositories.
        if std::env::var("OZYMEM_SYNC_RELOAD").is_err()
            && std::env::var("OZYMEM_DISABLE_WATCHER").is_err()
        {
            return;
        }

        let debounce = if std::env::var("OZYMEM_SYNC_RELOAD").is_ok() || cfg!(test) {
            std::time::Duration::from_millis(500)
        } else {
            std::time::Duration::from_secs(30)
        };

        {
            let mut last = self.last_check.lock().unwrap();
            if last.elapsed() < debounce {
                return;
            }
            *last = Instant::now();
        }

        let proj_path = {
            let inner = self.inner.lock().unwrap();
            inner.project_path.clone()
        };
        let Some(ref proj_path) = proj_path else {
            return;
        };
        if !Path::new(proj_path).exists() {
            return;
        }

        let sqlite_snapshot = {
            let inner = self.inner.lock().unwrap();
            let mut stmt = inner
                .sqlite
                .prepare("SELECT path, mtime FROM files WHERE tenant_id = ?1")
                .ok();
            let file_mtimes: HashMap<String, String> = match stmt {
                Some(ref mut s) => s
                    .query_map(params![self.tenant_id], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .ok()
                    .map(|rows| rows.filter_map(|r| r.ok()).collect())
                    .unwrap_or_default(),
                None => HashMap::new(),
            };
            file_mtimes
        };

        if sqlite_snapshot.is_empty() {
            return;
        }

        let mut changed = false;
        let proj_ref = Path::new(proj_path);
        let ignore_patterns = load_ignore_patterns(proj_ref);
        let has_ignores = !ignore_patterns.is_empty();
        for entry in walkdir::WalkDir::new(proj_path)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() > 0 && is_noise_dir(e.path()) {
                    return false;
                }
                if has_ignores && path_matches_ignore(e.path(), &ignore_patterns, proj_ref) {
                    return false;
                }
                true
            })
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() || is_binary_file(path) {
                continue;
            }
            if check_noise_or_huge_file_with_root(
                path,
                DEFAULT_MAX_DELTA_FILE_BYTES,
                Some(proj_ref),
            ) != NoiseFilterDecision::Process
            {
                continue;
            }
            let abs_path = path.to_string_lossy().to_string();
            let current_mtime = file_mtime(path).unwrap_or_default();
            let stored = sqlite_snapshot.get(&abs_path);
            if stored.is_none_or(|s| *s != current_mtime) {
                changed = true;
                break;
            }
        }

        if changed {
            eprintln!("[graph] changes detected, rescanning...");
            self.scanning.store(true, Ordering::SeqCst);
            if let Err(e) = self.full_scan(proj_path, None) {
                eprintln!("[graph] scan error: {e}");
            }
            self.scanning.store(false, Ordering::SeqCst);
        }
    }

    pub fn full_scan(&self, project_path: &str, progress: Option<&dyn Fn(u64, u64)>) -> Result<()> {
        self.scanning.store(true, Ordering::SeqCst);

        // Collect scanned file paths for staleness comparison
        let mut scanned_files: HashSet<String> = HashSet::new();

        // Load ignore patterns from .ozymignore and .gitignore
        let ignore_patterns = load_ignore_patterns(Path::new(project_path));
        let has_ignores = !ignore_patterns.is_empty();

        let proj_root = Path::new(project_path);

        // Load cached (path -> mtime) in one query for O(1) fast-skip of unchanged files
        let existing_mtimes: HashMap<String, String> = {
            let inner = self.inner.lock().unwrap();
            let mut map = HashMap::new();
            if let Ok(mut stmt) = inner
                .sqlite
                .prepare("SELECT path, mtime FROM files WHERE tenant_id = ?1")
            {
                if let Ok(rows) = stmt.query_map(params![self.tenant_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                }) {
                    for (p, m) in rows.flatten() {
                        map.insert(p, m);
                    }
                }
            }
            map
        };

        let mut file_count = 0i64;
        let mut skipped_unchanged = 0u64;
        let mut skipped_noise = 0u64;
        let mut skipped_file_noise = 0u64;
        let mut skipped_ignore = 0u64;
        let mut skipped_binary = 0u64;
        let mut skipped_read = 0u64;
        let mut skipped_parse = 0u64;
        let mut processed: u64 = 0;

        // Single-pass WalkDir (eliminates redundant pre-count disk traversal)
        let mut candidate_paths: Vec<std::path::PathBuf> = Vec::new();
        for entry in walkdir::WalkDir::new(project_path)
            .into_iter()
            .filter_entry(|e| {
                let noise = e.depth() > 0 && is_noise_dir(e.path());
                if noise && e.path().is_dir() {
                    skipped_noise += 1;
                }
                if !noise
                    && has_ignores
                    && path_matches_ignore(e.path(), &ignore_patterns, proj_root)
                {
                    if e.path().is_dir() {
                        skipped_ignore += 1;
                    }
                    return false;
                }
                !noise
            })
            .filter_map(|e| e.ok())
        {
            if entry.path().is_file() {
                candidate_paths.push(entry.into_path());
            }
        }
        let total_file_count = candidate_paths.len() as u64;

        {
            let inner = self.inner.lock().unwrap();
            let _ = inner.sqlite.execute_batch("BEGIN IMMEDIATE;");
        }
        for path_buf in candidate_paths {
            let path = path_buf.as_path();
            let abs_path = {
                let raw = crate::normalize_path(&path.to_string_lossy());
                std::fs::canonicalize(path)
                    .map(|c| crate::normalize_path(&c.to_string_lossy()))
                    .unwrap_or(raw)
            };
            if is_binary_file(path) {
                skipped_binary += 1;
                if let Some(cb) = progress {
                    processed += 1;
                    cb(processed, total_file_count);
                }
                continue;
            }
            if check_noise_or_huge_file_with_root(
                path,
                DEFAULT_MAX_DELTA_FILE_BYTES,
                Some(proj_root),
            ) != NoiseFilterDecision::Process
            {
                skipped_file_noise += 1;
                if let Some(cb) = progress {
                    processed += 1;
                    cb(processed, total_file_count);
                }
                continue;
            }
            scanned_files.insert(abs_path.clone());
            let mtime = file_mtime(path).unwrap_or_default();

            // Adaptive fast-skip: if non-empty mtime matches SQLite, skip disk read, Tree-Sitter parse, and writes
            if !mtime.is_empty() && existing_mtimes.get(&abs_path).map(String::as_str) == Some(mtime.as_str()) {
                skipped_unchanged += 1;
                if let Some(cb) = progress {
                    processed += 1;
                    cb(processed, total_file_count);
                }
                continue;
            }

            let source = match std::fs::read_to_string(path) {
                Ok(s) => s,
                Err(_) => {
                    skipped_read += 1;
                    if let Some(cb) = progress {
                        processed += 1;
                        cb(processed, total_file_count);
                    }
                    continue;
                }
            };
            let lang = detect_language(path);
            let parsed = match parse_source(&abs_path, lang, &source) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("[graph] parse error {abs_path}: {e}");
                    skipped_parse += 1;
                    if let Some(cb) = progress {
                        processed += 1;
                        cb(processed, total_file_count);
                    }
                    continue;
                }
            };

            let engram_contracts =
                ozymem_parser::extract_engram_contracts(&abs_path, lang, &source);
            self.engram_store
                .update_file_incremental(&abs_path, engram_contracts);

            let sha256_hash = {
                let mut hasher = Sha256::new();
                hasher.update(source.as_bytes());
                hex::encode(hasher.finalize())
            };

            let inner = self.inner.lock().unwrap();
            let _ = inner.sqlite.execute(
                "DELETE FROM functions WHERE file_path = ?1 AND tenant_id = ?2",
                params![abs_path, self.tenant_id],
            );
            let _ = inner.sqlite.execute(
                "DELETE FROM file_dependencies WHERE origin_path = ?1 AND tenant_id = ?2",
                params![abs_path, self.tenant_id],
            );
            let _ = inner.sqlite.execute(
                "DELETE FROM ast_diagnostics WHERE file_path = ?1 AND tenant_id = ?2",
                params![abs_path, self.tenant_id],
            );
            inner.sqlite.execute(
                "INSERT OR REPLACE INTO files (path, language, strategy, mtime, tenant_id, workspace_root, sha256) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![abs_path, parsed.language, parsed.strategy.as_str(), mtime, self.tenant_id, inner.workspace_root, sha256_hash],
            )?;

            for fn_data in &parsed.functions {
                let kind_str = fn_data.kind.as_str();
                inner.sqlite.execute(
                    "INSERT OR REPLACE INTO functions (name, kind, start_line, end_line, strategy, file_path, tenant_id, workspace_root) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![fn_data.name, kind_str, fn_data.start_line as i64, fn_data.end_line as i64, parsed.strategy.as_str(), abs_path, self.tenant_id, inner.workspace_root],
                )?;
            }

            let hints = extract_dependency_hints(&abs_path, lang, &source).unwrap_or_default();
            for hint in &hints {
                if !is_internal_dependency_hint(hint) {
                    continue;
                }
                if let Some(target) = resolve_dependency_target(hint, &abs_path) {
                    let target_str = crate::normalize_path(&target.to_string_lossy());
                    inner.sqlite.execute(
                        "INSERT OR IGNORE INTO file_dependencies (origin_path, destination_path, tenant_id, workspace_root) VALUES (?1, ?2, ?3, ?4)",
                        params![abs_path, target_str, self.tenant_id, inner.workspace_root],
                    )?;
                }
            }

            let diags = ozymem_parser::extract_ast_diagnostics(&abs_path, lang, &source);
            for d in &diags {
                inner.sqlite.execute(
                    "INSERT INTO ast_diagnostics (file_path, line_number, severity, message, tenant_id, workspace_root) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![abs_path, d.line_number as i64, d.severity, d.message, self.tenant_id, inner.workspace_root],
                )?;
            }

            if abs_path.ends_with(".tsx")
                || abs_path.ends_with(".ts")
                || abs_path.ends_with(".jsx")
                || abs_path.ends_with(".js")
            {
                let consumers =
                    ozymem_parser::parse_frontend_endpoint_consumers(&source, &abs_path);
                let now = chrono::Utc::now().to_rfc3339();
                for c in consumers {
                    let canon = &c.canonical_path;
                    let _ = inner.sqlite.execute(
                        "INSERT OR IGNORE INTO memory_edges (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id, workspace_root)
                         VALUES ('file', ?1, 'endpoint', ?2, 'consumes_endpoint', 1.0, ?3, ?4, ?5)",
                        params![abs_path, canon, now, self.tenant_id, inner.workspace_root],
                    );
                }
            } else if abs_path.ends_with(".py") {
                let routes = ozymem_parser::parse_api_routes(&source, &abs_path, lang);
                let now = chrono::Utc::now().to_rfc3339();
                for r in routes {
                    let canon = ozymem_parser::canonicalize_endpoint_path(&r.path);
                    let _ = inner.sqlite.execute(
                        "INSERT OR IGNORE INTO memory_edges (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id, workspace_root)
                         VALUES ('file', ?1, 'endpoint', ?2, 'applies_to', 1.0, ?3, ?4, ?5)",
                        params![abs_path, canon, now, self.tenant_id, inner.workspace_root],
                    );
                }
            }

            if abs_path.ends_with(".sql") {
                let sql_refs = ozymem_parser::parse_sql_ddl_tables(&source, &abs_path);
                let now = chrono::Utc::now().to_rfc3339();
                for r in sql_refs {
                    let _ = inner.sqlite.execute(
                        "INSERT OR IGNORE INTO memory_edges (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id, workspace_root)
                         VALUES ('file', ?1, 'database_table', ?2, 'touches_table', 1.0, ?3, ?4, ?5)",
                        params![abs_path, r.table_name, now, self.tenant_id, inner.workspace_root],
                    );
                }
            } else if abs_path.ends_with(".py")
                || abs_path.ends_with(".ts")
                || abs_path.ends_with(".prisma")
            {
                let model_refs = ozymem_parser::parse_model_tables(&source, &abs_path);
                let now = chrono::Utc::now().to_rfc3339();
                for r in model_refs {
                    let _ = inner.sqlite.execute(
                        "INSERT OR IGNORE INTO memory_edges (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id, workspace_root)
                         VALUES ('file', ?1, 'database_table', ?2, 'touches_table', 1.0, ?3, ?4, ?5)",
                        params![abs_path, r.table_name, now, self.tenant_id, inner.workspace_root],
                    );
                }
            }

            drop(inner);
            file_count += 1;
            if file_count % 100 == 0 {
                let inner = self.inner.lock().unwrap();
                let _ = inner.sqlite.execute_batch("COMMIT; BEGIN IMMEDIATE;");
            }
            if let Some(cb) = progress {
                processed += 1;
                cb(processed, total_file_count);
            }
        }

        {
            let inner = self.inner.lock().unwrap();
            let _ = inner.sqlite.execute_batch("COMMIT;");
        }

        // Non-destructive cleanup: purge only deleted files from disk that were previously indexed
        if !scanned_files.is_empty() {
            let inner = self.inner.lock().unwrap();
            let _ = inner.sqlite.execute_batch("BEGIN IMMEDIATE;");
            let existing_files: Vec<String> = if let Ok(mut stmt) = inner
                .sqlite
                .prepare("SELECT path FROM files WHERE tenant_id = ?1")
            {
                if let Ok(rows) = stmt.query_map(params![self.tenant_id], |r| r.get(0)) {
                    rows.filter_map(|r| r.ok()).collect()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            for old_path in existing_files {
                if !scanned_files.contains(&old_path) {
                    let _ = inner.sqlite.execute(
                        "DELETE FROM files WHERE path = ?1 AND tenant_id = ?2",
                        params![old_path, self.tenant_id],
                    );
                    let _ = inner.sqlite.execute(
                        "DELETE FROM functions WHERE file_path = ?1 AND tenant_id = ?2",
                        params![old_path, self.tenant_id],
                    );
                    let _ = inner.sqlite.execute("DELETE FROM file_dependencies WHERE (origin_path = ?1 OR destination_path = ?1) AND tenant_id = ?2", params![old_path, self.tenant_id]);
                    let _ = inner.sqlite.execute(
                        "DELETE FROM ast_diagnostics WHERE file_path = ?1 AND tenant_id = ?2",
                        params![old_path, self.tenant_id],
                    );
                }
            }
            let _ = inner.sqlite.execute_batch("COMMIT;");
        }

        // Mark stale lessons — only for files that were part of this scan
        if !scanned_files.is_empty() {
            let inner = self.inner.lock().unwrap();
            let marked = mark_stale_lessons(
                &inner.sqlite,
                &self.tenant_id,
                &scanned_files,
                &inner.workspace_root,
            )?;
            if marked > 0 {
                eprintln!("[graph] marked {marked} lessons as stale");
            }
        }

        self.rebuild_graph()?;

        *self.last_check.lock().unwrap() = Instant::now();
        self.scanning.store(false, Ordering::SeqCst);
        let inner = self.inner.lock().unwrap();
        let total_noise = skipped_noise + skipped_file_noise;
        eprintln!(
            "[graph] scan complete: indexed={file_count}, unchanged={skipped_unchanged}, noise_dirs={total_noise}, ignore_pat={skipped_ignore}, binary={skipped_binary}, read_err={skipped_read}, parse_err={skipped_parse}; graph: {} nodes, {} edges",
            inner.graph.node_count(),
            inner.graph.edge_count()
        );
        Ok(())
    }

    pub fn rebuild_graph(&self) -> Result<()> {
        let rows: Vec<(String, String, String, i64, i64)>;
        let deps: Vec<(String, String)>;
        let funcs: Vec<(String, String)>;

        {
            let inner = self.inner.lock().unwrap();

            let mut stmt = inner.sqlite.prepare(
                 "SELECT f.path, f.language, f.strategy,
                        (SELECT COUNT(*) FROM functions fn WHERE fn.file_path = f.path AND fn.tenant_id = f.tenant_id) AS fc,
                        (SELECT COUNT(*) FROM lessons l WHERE l.file_path = f.path AND l.tenant_id = f.tenant_id) AS lc
                 FROM files f WHERE f.tenant_id = ?1 ORDER BY f.path ASC"
            )?;
            rows = stmt
                .query_map(params![self.tenant_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                })?
                .filter_map(|r| r.ok())
                .collect();

            let mut dep_stmt = inner.sqlite.prepare(
                "SELECT origin_path, destination_path FROM file_dependencies WHERE tenant_id = ?1",
            )?;
            deps = dep_stmt
                .query_map(params![self.tenant_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .filter_map(|r| r.ok())
                .collect();

            let mut func_stmt = inner
                .sqlite
                .prepare("SELECT name, file_path FROM functions WHERE tenant_id = ?1")?;
            funcs = func_stmt
                .query_map(params![self.tenant_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .filter_map(|r| r.ok())
                .collect();
        }

        let mut graph = DiGraph::new();
        let mut file_index = HashMap::new();
        let mut token_index: HashMap<String, Vec<NodeIndex>> = HashMap::new();

        for (path, language, strategy, fc, lc) in &rows {
            let idx = graph.add_node(FileNode {
                path: path.clone(),
                language: language.clone(),
                strategy: strategy.clone(),
                function_count: *fc,
                lesson_count: *lc,
            });
            file_index.insert(path.clone(), idx);

            for token in path
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .filter(|t| t.len() >= 3)
            {
                let lower = token.to_lowercase();
                let list = token_index.entry(lower).or_default();
                if !list.contains(&idx) {
                    list.push(idx);
                }
            }
        }

        // Hydrate function tokens directly into RAM token_index
        for (func_name, file_path) in &funcs {
            if let Some(&idx) = file_index.get(file_path) {
                for token in func_name
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .filter(|t| t.len() >= 3)
                {
                    let lower = token.to_lowercase();
                    let list = token_index.entry(lower).or_default();
                    if !list.contains(&idx) {
                        list.push(idx);
                    }
                }
            }
        }

        for (origin, destination) in &deps {
            if let (Some(&from_idx), Some(&to_idx)) =
                (file_index.get(origin), file_index.get(destination))
            {
                graph.add_edge(from_idx, to_idx, FileEdge);
            }
        }

        let mut inner_w = self.inner.lock().unwrap();
        inner_w.graph = graph;
        inner_w.file_index = file_index;
        inner_w.token_index = token_index;
        drop(inner_w);

        let _ = self.engram_store.compact_and_persist();

        Ok(())
    }

    /// Incrementally indexes a single file if modified (Live Delta Indexing).
    /// Skips files that match ignore patterns, noise dirs, minified/lockfiles, or unchanged SHA-256.
    pub fn index_file_delta(
        &self,
        file_path: &Path,
        project_root: &Path,
    ) -> Result<DeltaIndexResult> {
        // 1. Noise, Lockfile, Minified, Size limit check
        match check_noise_or_huge_file_with_root(
            file_path,
            DEFAULT_MAX_DELTA_FILE_BYTES,
            Some(project_root),
        ) {
            NoiseFilterDecision::Process => {}
            NoiseFilterDecision::NoiseDir
            | NoiseFilterDecision::MinifiedOrBundle
            | NoiseFilterDecision::LockFile
            | NoiseFilterDecision::LargeOrBinaryData => {
                return Ok(DeltaIndexResult::SkippedNoise);
            }
            NoiseFilterDecision::ExceedsSizeLimit(size_bytes) => {
                return Ok(DeltaIndexResult::SkippedTooLarge { size_bytes });
            }
        }

        // 2. Binary file check
        if is_binary_file(file_path) {
            return Ok(DeltaIndexResult::SkippedBinary);
        }

        // 3. Ignore patterns check
        let ignore_patterns = load_ignore_patterns(project_root);
        if !ignore_patterns.is_empty()
            && path_matches_ignore(file_path, &ignore_patterns, project_root)
        {
            return Ok(DeltaIndexResult::SkippedNoise);
        }

        // 4. Read source content and calculate SHA-256 (with Windows lock backoff)
        let source = match crate::sync::read_file_with_backoff(file_path, 3) {
            Ok(s) => s,
            Err(_) => return Ok(DeltaIndexResult::SkippedNoise),
        };

        let sha256_hash = {
            let mut hasher = Sha256::new();
            hasher.update(source.as_bytes());
            hex::encode(hasher.finalize())
        };

        let raw_path = crate::normalize_path(&file_path.to_string_lossy());
        let abs_path = std::fs::canonicalize(file_path)
            .map(|c| crate::normalize_path(&c.to_string_lossy()))
            .unwrap_or_else(|_| raw_path.clone());
        let mtime = file_mtime(file_path).unwrap_or_default();

        // 5. Compare with existing SHA-256 in SQLite
        {
            let inner = self.inner.lock().unwrap();
            let mut stmt = inner.sqlite.prepare(
                "SELECT sha256 FROM files WHERE (path = ?1 OR path = ?2) AND tenant_id = ?3",
            )?;
            let mut rows = stmt.query(params![abs_path, raw_path, self.tenant_id])?;
            if let Some(row) = rows.next()? {
                let existing_sha: String = row.get(0)?;
                if !existing_sha.is_empty() && existing_sha == sha256_hash {
                    return Ok(DeltaIndexResult::Unchanged);
                }
            }
        }

        // 6. Parse AST
        let lang = detect_language(file_path);
        let parsed = match parse_source(&abs_path, lang, &source) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("[delta] parse error for {abs_path}: {e}");
                return Ok(DeltaIndexResult::SkippedNoise);
            }
        };

        let hints = extract_dependency_hints(&abs_path, lang, &source).unwrap_or_default();
        let mut resolved_deps: Vec<String> = Vec::new();
        for hint in &hints {
            if is_internal_dependency_hint(hint) {
                if let Some(target) = resolve_dependency_target(hint, &abs_path) {
                    resolved_deps.push(crate::normalize_path(&target.to_string_lossy()));
                }
            }
        }

        // 7. Update SQLite atomically
        {
            let inner = self.inner.lock().unwrap();
            inner.sqlite.execute(
                "DELETE FROM functions WHERE (file_path = ?1 OR file_path = ?2) AND tenant_id = ?3",
                params![abs_path, raw_path, self.tenant_id],
            )?;
            inner.sqlite.execute(
                "DELETE FROM file_dependencies WHERE (origin_path = ?1 OR origin_path = ?2) AND tenant_id = ?3",
                params![abs_path, raw_path, self.tenant_id],
            )?;
            inner.sqlite.execute(
                "DELETE FROM ast_diagnostics WHERE (file_path = ?1 OR file_path = ?2) AND tenant_id = ?3",
                params![abs_path, raw_path, self.tenant_id],
            )?;

            inner.sqlite.execute(
                "INSERT OR REPLACE INTO files (path, language, strategy, mtime, tenant_id, workspace_root, sha256) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![abs_path, parsed.language, parsed.strategy.as_str(), mtime, self.tenant_id, inner.workspace_root, sha256_hash],
            )?;

            for fn_data in &parsed.functions {
                let kind_str = fn_data.kind.as_str();
                inner.sqlite.execute(
                    "INSERT OR REPLACE INTO functions (name, kind, start_line, end_line, strategy, file_path, tenant_id, workspace_root) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![fn_data.name, kind_str, fn_data.start_line as i64, fn_data.end_line as i64, parsed.strategy.as_str(), abs_path, self.tenant_id, inner.workspace_root],
                )?;
            }

            for dep in &resolved_deps {
                inner.sqlite.execute(
                    "INSERT OR IGNORE INTO file_dependencies (origin_path, destination_path, tenant_id, workspace_root) VALUES (?1, ?2, ?3, ?4)",
                    params![abs_path, dep, self.tenant_id, inner.workspace_root],
                )?;
            }

            let diags = ozymem_parser::extract_ast_diagnostics(&abs_path, lang, &source);
            for d in &diags {
                inner.sqlite.execute(
                    "INSERT INTO ast_diagnostics (file_path, line_number, severity, message, tenant_id, workspace_root) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![abs_path, d.line_number as i64, d.severity, d.message, self.tenant_id, inner.workspace_root],
                )?;
            }

            for dep in &resolved_deps {
                inner.sqlite.execute(
                    "INSERT OR IGNORE INTO file_dependencies (origin_path, destination_path, tenant_id, workspace_root) VALUES (?1, ?2, ?3, ?4)",
                    params![abs_path, dep, self.tenant_id, inner.workspace_root],
                )?;
            }

            if abs_path.ends_with(".tsx")
                || abs_path.ends_with(".ts")
                || abs_path.ends_with(".jsx")
                || abs_path.ends_with(".js")
            {
                let consumers =
                    ozymem_parser::parse_frontend_endpoint_consumers(&source, &abs_path);
                let now = chrono::Utc::now().to_rfc3339();
                let _ = inner.sqlite.execute(
                    "DELETE FROM memory_edges WHERE source_type = 'file' AND (source_id = ?1 OR source_id = ?2) AND edge_type = 'consumes_endpoint' AND tenant_id = ?3",
                    params![abs_path, raw_path, self.tenant_id],
                );
                for c in consumers {
                    let canon = &c.canonical_path;
                    let _ = inner.sqlite.execute(
                        "INSERT OR IGNORE INTO memory_edges (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id, workspace_root)
                         VALUES ('file', ?1, 'endpoint', ?2, 'consumes_endpoint', 1.0, ?3, ?4, ?5)",
                        params![abs_path, canon, now, self.tenant_id, inner.workspace_root],
                    );
                }
            } else if abs_path.ends_with(".py") {
                let routes = ozymem_parser::parse_api_routes(&source, &abs_path, lang);
                let now = chrono::Utc::now().to_rfc3339();
                let _ = inner.sqlite.execute(
                    "DELETE FROM memory_edges WHERE source_type = 'file' AND (source_id = ?1 OR source_id = ?2) AND target_type = 'endpoint' AND tenant_id = ?3",
                    params![abs_path, raw_path, self.tenant_id],
                );
                for r in routes {
                    let canon = ozymem_parser::canonicalize_endpoint_path(&r.path);
                    let _ = inner.sqlite.execute(
                        "INSERT OR IGNORE INTO memory_edges (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id, workspace_root)
                         VALUES ('file', ?1, 'endpoint', ?2, 'applies_to', 1.0, ?3, ?4, ?5)",
                        params![abs_path, canon, now, self.tenant_id, inner.workspace_root],
                    );
                }
            }

            if abs_path.ends_with(".sql") {
                let sql_refs = ozymem_parser::parse_sql_ddl_tables(&source, &abs_path);
                let now = chrono::Utc::now().to_rfc3339();
                let _ = inner.sqlite.execute(
                    "DELETE FROM memory_edges WHERE source_type = 'file' AND (source_id = ?1 OR source_id = ?2) AND edge_type = 'touches_table' AND tenant_id = ?3",
                    params![abs_path, raw_path, self.tenant_id],
                );
                for r in sql_refs {
                    let _ = inner.sqlite.execute(
                        "INSERT OR IGNORE INTO memory_edges (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id, workspace_root)
                         VALUES ('file', ?1, 'database_table', ?2, 'touches_table', 1.0, ?3, ?4, ?5)",
                        params![abs_path, r.table_name, now, self.tenant_id, inner.workspace_root],
                    );
                }
            } else if abs_path.ends_with(".py")
                || abs_path.ends_with(".ts")
                || abs_path.ends_with(".prisma")
            {
                let model_refs = ozymem_parser::parse_model_tables(&source, &abs_path);
                if !model_refs.is_empty() {
                    let now = chrono::Utc::now().to_rfc3339();
                    let _ = inner.sqlite.execute(
                        "DELETE FROM memory_edges WHERE source_type = 'file' AND (source_id = ?1 OR source_id = ?2) AND edge_type = 'touches_table' AND tenant_id = ?3",
                        params![abs_path, raw_path, self.tenant_id],
                    );
                    for r in model_refs {
                        let _ = inner.sqlite.execute(
                            "INSERT OR IGNORE INTO memory_edges (source_type, source_id, target_type, target_id, edge_type, weight, created_at, tenant_id, workspace_root)
                             VALUES ('file', ?1, 'database_table', ?2, 'touches_table', 1.0, ?3, ?4, ?5)",
                            params![abs_path, r.table_name, now, self.tenant_id, inner.workspace_root],
                        );
                    }
                }
            }
        }

        let engram_contracts = ozymem_parser::extract_engram_contracts(&abs_path, lang, &source);
        self.engram_store
            .update_file_incremental(&abs_path, engram_contracts);

        // 8. Update In-Memory Graph and File Index directly
        {
            let mut inner = self.inner.lock().unwrap();
            let strategy_str = parsed.strategy.as_str().to_string();
            let func_len = parsed.functions.len() as i64;
            let current_tenant = self.tenant_id.clone();
            let mut lesson_count = 0i64;
            if let Ok(mut lstmt) = inner
                .sqlite
                .prepare("SELECT COUNT(*) FROM lessons WHERE file_path = ?1 AND tenant_id = ?2")
            {
                if let Ok(mut lrows) = lstmt.query(params![abs_path, current_tenant]) {
                    if let Ok(Some(lrow)) = lrows.next() {
                        lesson_count = lrow.get(0).unwrap_or(0);
                    }
                }
            }

            let node_idx = if let Some(&existing_idx) = inner.file_index.get(&abs_path) {
                if let Some(weight) = inner.graph.node_weight_mut(existing_idx) {
                    weight.language = lang.as_str().to_string();
                    weight.strategy = strategy_str;
                    weight.function_count = func_len;
                    weight.lesson_count = lesson_count;
                }
                existing_idx
            } else {
                let new_idx = inner.graph.add_node(FileNode {
                    path: abs_path.clone(),
                    language: lang.as_str().to_string(),
                    strategy: strategy_str,
                    function_count: func_len,
                    lesson_count,
                });
                inner.file_index.insert(abs_path.clone(), new_idx);
                new_idx
            };

            for token in abs_path
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .filter(|t| t.len() >= 3)
            {
                let lower = token.to_lowercase();
                let list = inner.token_index.entry(lower).or_default();
                if !list.contains(&node_idx) {
                    list.push(node_idx);
                }
            }
            for func in &parsed.functions {
                for token in func
                    .name
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .filter(|t| t.len() >= 3)
                {
                    let lower = token.to_lowercase();
                    let list = inner.token_index.entry(lower).or_default();
                    if !list.contains(&node_idx) {
                        list.push(node_idx);
                    }
                }
            }

            let edges_to_remove: Vec<_> = inner
                .graph
                .edges_directed(node_idx, petgraph::Direction::Outgoing)
                .map(|e| e.id())
                .collect();
            for edge_id in edges_to_remove {
                inner.graph.remove_edge(edge_id);
            }

            for dep in &resolved_deps {
                if let Some(&dest_idx) = inner.file_index.get(dep) {
                    inner.graph.add_edge(node_idx, dest_idx, FileEdge);
                }
            }
        }

        Ok(DeltaIndexResult::Indexed {
            symbols: parsed.functions.len(),
            dependencies: resolved_deps.len(),
        })
    }

    /// Removes a file and its relations from SQLite and in-memory graph (Delta Indexing).
    pub fn remove_file_delta(&self, file_path: &Path, _project_root: &Path) -> Result<bool> {
        let raw_path = crate::normalize_path(&file_path.to_string_lossy());
        let abs_path = if let Ok(c) = std::fs::canonicalize(file_path) {
            crate::normalize_path(&c.to_string_lossy())
        } else if let Some(parent) = file_path.parent() {
            if let Ok(c_parent) = std::fs::canonicalize(parent) {
                if let Some(file_name) = file_path.file_name() {
                    crate::normalize_path(&c_parent.join(file_name).to_string_lossy())
                } else {
                    raw_path.clone()
                }
            } else {
                raw_path.clone()
            }
        } else {
            raw_path.clone()
        };

        self.engram_store.remove_file_incremental(&abs_path);
        self.engram_store.remove_file_incremental(&raw_path);

        let affected = {
            let inner = self.inner.lock().unwrap();

            inner.sqlite.execute(
                "DELETE FROM file_dependencies WHERE (origin_path = ?1 OR origin_path = ?2 OR destination_path = ?1 OR destination_path = ?2) AND tenant_id = ?3",
                params![abs_path, raw_path, self.tenant_id],
            )?;
            inner.sqlite.execute(
                "DELETE FROM functions WHERE (file_path = ?1 OR file_path = ?2) AND tenant_id = ?3",
                params![abs_path, raw_path, self.tenant_id],
            )?;
            inner.sqlite.execute(
                "DELETE FROM ast_diagnostics WHERE (file_path = ?1 OR file_path = ?2) AND tenant_id = ?3",
                params![abs_path, raw_path, self.tenant_id],
            )?;
            inner.sqlite.execute(
                "DELETE FROM files WHERE (path = ?1 OR path = ?2) AND tenant_id = ?3",
                params![abs_path, raw_path, self.tenant_id],
            )?
        };

        if affected > 0 {
            self.rebuild_graph()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Scans a project directory in the background and indexes files.
    pub async fn scan_project_background(self: Arc<Self>, project_path: String) {
        self.set_project_path(Some(&project_path));
        self.full_scan(&project_path, None).ok();
        eprintln!("[scan] complete for {project_path}");
    }

    /// Autocomplete a file path fragment against the indexed files table.
    /// Returns up to `limit` matching paths.
    pub fn complete_file_path(&self, fragment: &str, limit: usize) -> Result<Vec<String>> {
        let inner = self.inner.lock().unwrap();
        let pattern = format!("%{}%", fragment);
        let mut stmt = inner.sqlite.prepare(
            "SELECT path FROM files WHERE tenant_id = ?1 AND path LIKE ?2 ORDER BY path ASC LIMIT ?3"
        )?;
        let rows = stmt.query_map(params![self.tenant_id, pattern, limit as i64], |row| {
            row.get::<_, String>(0)
        })?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }
        Ok(results)
    }

    /// Return all indexed file paths for the current tenant.
    pub fn list_all_files(&self) -> Result<Vec<String>> {
        let inner = self.inner.lock().unwrap();
        let mut stmt = inner
            .sqlite
            .prepare("SELECT path FROM files WHERE tenant_id = ?1 ORDER BY path")?;
        let rows = stmt.query_map(params![self.tenant_id], |row| row.get::<_, String>(0))?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }
        Ok(results)
    }

    /// Search AST indexed symbols (functions, classes, structs) with multi-token fuzzy matching.
    pub fn search_ast_symbols(&self, query: &str, limit: usize) -> Result<Vec<StoredFunction>> {
        let inner = self.inner.lock().unwrap();
        let limit = (limit as i64).clamp(1, 50);
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let tokens: Vec<String> = trimmed
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect();

        if tokens.is_empty() {
            return Ok(Vec::new());
        }

        if tokens.len() == 1 {
            let like_pattern = format!("%{}%", tokens[0]);
            let mut stmt = inner.sqlite.prepare(
                "SELECT name, kind, start_line, end_line, strategy, file_path \
                 FROM functions \
                 WHERE (name LIKE ?1 OR file_path LIKE ?1) AND tenant_id = ?2 \
                 ORDER BY CASE WHEN name LIKE ?1 THEN 0 ELSE 1 END, name ASC \
                 LIMIT ?3",
            )?;

            let funcs: Vec<StoredFunction> = stmt
                .query_map(params![like_pattern, self.tenant_id, limit], |row| {
                    Ok(StoredFunction {
                        name: row.get(0)?,
                        kind: row.get(1)?,
                        start_line: row.get(2)?,
                        end_line: row.get(3)?,
                        strategy: format!(
                            "{} in {}",
                            row.get::<_, String>(4)?,
                            row.get::<_, String>(5)?
                        ),
                    })
                })?
                .filter_map(|r| r.ok())
                .collect();

            return Ok(funcs);
        }

        let search_tokens: Vec<String> = tokens.into_iter().take(6).collect();
        let chained_pattern = format!("%{}%", search_tokens.join("%"));

        let mut score_clauses = Vec::new();
        let mut or_clauses = Vec::new();
        let mut params_vec: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        params_vec.push(Box::new(self.tenant_id.clone())); // ?1
        params_vec.push(Box::new(limit)); // ?2
        params_vec.push(Box::new(chained_pattern)); // ?3

        for token in &search_tokens {
            let token_like = format!("%{}%", token);
            params_vec.push(Box::new(token_like));
            let idx = params_vec.len();
            score_clauses.push(format!(
                "(CASE WHEN name LIKE ?{0} THEN 15 WHEN file_path LIKE ?{0} THEN 10 ELSE 0 END)",
                idx
            ));
            or_clauses.push(format!("(name LIKE ?{0} OR file_path LIKE ?{0})", idx));
        }

        let score_expr = score_clauses.join(" + ");
        let or_expr = or_clauses.join(" OR ");

        let sql = format!(
            "SELECT name, kind, start_line, end_line, strategy, file_path, \
                    ((CASE WHEN name LIKE ?3 THEN 100 WHEN file_path LIKE ?3 THEN 50 ELSE 0 END) + {score_expr}) AS match_score \
             FROM functions \
             WHERE tenant_id = ?1 \
               AND (name LIKE ?3 OR file_path LIKE ?3 OR {or_expr}) \
             ORDER BY match_score DESC, CASE WHEN name LIKE ?3 THEN 0 ELSE 1 END, name ASC \
             LIMIT ?2"
        );

        let mut stmt = inner.sqlite.prepare(&sql)?;
        let params_refs: Vec<&dyn rusqlite::ToSql> =
            params_vec.iter().map(|b| b.as_ref()).collect();

        let funcs: Vec<StoredFunction> = stmt
            .query_map(rusqlite::params_from_iter(params_refs), |row| {
                Ok(StoredFunction {
                    name: row.get(0)?,
                    kind: row.get(1)?,
                    start_line: row.get(2)?,
                    end_line: row.get(3)?,
                    strategy: format!(
                        "{} in {}",
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?
                    ),
                })
            })?
            .filter_map(|r| r.ok())
            .collect();

        Ok(funcs)
    }

    /// Search indexed files matching multi-token queries.
    pub fn search_files(&self, query: &str, limit: usize) -> Result<Vec<String>> {
        let inner = self.inner.lock().unwrap();
        let limit = (limit as i64).clamp(1, 50);

        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let tokens: Vec<String> = trimmed
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect();

        if tokens.is_empty() {
            return Ok(Vec::new());
        }

        if tokens.len() == 1 {
            let pattern = format!("%{}%", tokens[0]);
            let mut stmt = inner.sqlite.prepare(
                "SELECT path FROM files WHERE tenant_id = ?1 AND path LIKE ?2 ORDER BY path ASC LIMIT ?3"
            )?;
            let rows = stmt.query_map(params![self.tenant_id, pattern, limit], |row| {
                row.get::<_, String>(0)
            })?;
            let mut results = Vec::new();
            for row in rows {
                results.push(row?);
            }
            return Ok(results);
        }

        let search_tokens: Vec<String> = tokens.into_iter().take(6).collect();
        let chained_pattern = format!("%{}%", search_tokens.join("%"));

        let mut score_clauses = Vec::new();
        let mut or_clauses = Vec::new();
        let mut params_vec: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        params_vec.push(Box::new(self.tenant_id.clone())); // ?1
        params_vec.push(Box::new(limit)); // ?2
        params_vec.push(Box::new(chained_pattern)); // ?3

        for token in &search_tokens {
            let token_like = format!("%{}%", token);
            params_vec.push(Box::new(token_like));
            let idx = params_vec.len();
            score_clauses.push(format!(
                "(CASE WHEN path LIKE ?{0} THEN 10 ELSE 0 END)",
                idx
            ));
            or_clauses.push(format!("path LIKE ?{0}", idx));
        }

        let score_expr = score_clauses.join(" + ");
        let or_expr = or_clauses.join(" OR ");

        let sql = format!(
            "SELECT path, \
                    ((CASE WHEN path LIKE ?3 THEN 50 ELSE 0 END) + {score_expr}) AS match_score \
             FROM files \
             WHERE tenant_id = ?1 \
               AND (path LIKE ?3 OR {or_expr}) \
             ORDER BY match_score DESC, path ASC \
             LIMIT ?2"
        );

        let mut stmt = inner.sqlite.prepare(&sql)?;
        let params_refs: Vec<&dyn rusqlite::ToSql> =
            params_vec.iter().map(|b| b.as_ref()).collect();

        let rows = stmt.query_map(rusqlite::params_from_iter(params_refs), |row| {
            row.get::<_, String>(0)
        })?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }
        Ok(results)
    }

    /// Returns recent AST diagnostics.
    pub fn get_ast_diagnostics(&self, limit: usize) -> Result<Vec<ozymem_parser::AstDiagnostic>> {
        let inner = self.inner.lock().unwrap();
        let limit = (limit as i64).clamp(1, 100);
        let mut stmt = inner.sqlite.prepare(
            "SELECT file_path, line_number, severity, message FROM ast_diagnostics WHERE tenant_id = ?1 ORDER BY id DESC LIMIT ?2"
        )?;
        let diags = stmt
            .query_map(params![self.tenant_id, limit], |row| {
                Ok(ozymem_parser::AstDiagnostic {
                    file_path: row.get(0)?,
                    line_number: row.get::<_, i64>(1)? as usize,
                    severity: row.get(2)?,
                    message: row.get(3)?,
                })
            })?
            .filter_map(|r| r.ok())
            .collect();
        Ok(diags)
    }

    /// Count total static AST diagnostics.
    pub fn count_ast_diagnostics(&self) -> Result<i64> {
        let inner = self.inner.lock().unwrap();
        inner
            .sqlite
            .query_row(
                "SELECT COUNT(*) FROM ast_diagnostics WHERE tenant_id = ?1",
                params![self.tenant_id],
                |r| r.get(0),
            )
            .map_err(Into::into)
    }

    /// Count lessons for the current tenant.
    pub fn lesson_count(&self) -> Result<i64> {
        let inner = self.inner.lock().unwrap();
        inner
            .sqlite
            .query_row(
                "SELECT COUNT(*) FROM lessons WHERE tenant_id = ?1",
                params![self.tenant_id],
                |row| row.get(0),
            )
            .map_err(Into::into)
    }

    /// Spawns an asynchronous filesystem watcher using `notify` with automatic debouncing.
    /// Captures external file changes (e.g. terminal scripts, git checkouts, external editors)
    /// and performs transparent incremental delta indexing without blocking the caller or MCP server.
    pub fn spawn_live_watcher(
        self: &Arc<Self>,
        root_path: &Path,
        debounce: Option<std::time::Duration>,
    ) -> Result<LiveWatcherHandle> {
        let root_buf = root_path.to_path_buf();
        let watcher = crate::sync::LiveWatcher::watch(&root_buf, debounce)?;
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let backend = Arc::clone(self);

        std::thread::Builder::new()
            .name("ozymem-live-watcher".to_string())
            .spawn(move || loop {
                if stop_rx.try_recv().is_ok() {
                    break;
                }
                if let Some(event) = watcher.recv_timeout(std::time::Duration::from_millis(150)) {
                    match event {
                        crate::sync::DeltaFileEvent::Modified(path) => {
                            if !is_noise_path_with_root(&path, Some(&root_buf)) {
                                let _ = backend.index_file_delta(&path, &root_buf);
                            }
                        }
                        crate::sync::DeltaFileEvent::Removed(path) => {
                            if !is_noise_path_with_root(&path, Some(&root_buf)) {
                                let _ = backend.remove_file_delta(&path, &root_buf);
                            }
                        }
                    }
                }
            })?;

        Ok(LiveWatcherHandle::new(stop_tx))
    }
}

/// Handle to control the background live filesystem watcher.
pub struct LiveWatcherHandle {
    stop_tx: std::sync::mpsc::Sender<()>,
}

impl LiveWatcherHandle {
    pub fn new(stop_tx: std::sync::mpsc::Sender<()>) -> Self {
        Self { stop_tx }
    }

    pub fn stop(&self) {
        let _ = self.stop_tx.send(());
    }
}

impl Drop for LiveWatcherHandle {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(());
    }
}
