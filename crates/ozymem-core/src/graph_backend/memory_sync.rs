//! Canonical memory synchronization and outbox bridge.
//!
//! SQLite remains the local source of truth. Markdown files under
//! `.ozy/memories` are synchronized bidirectionally using revision/hash state
//! in `memory_sync_state`; ChromaDB/Postgres adapters consume durable JSONL
//! outbox bridge files under `.ozymem/sync/` (offline-safe, replayable).

use anyhow::Result;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use crate::graph_backend::helpers::{normalized_hash, now_ts};
use crate::graph_backend::types::{GraphBackend, Inner, MemoryEdgeType};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncAdapterReport {
    pub adapter: String,
    pub processed: usize,
    pub created: usize,
    pub updated: usize,
    pub deleted: usize,
    pub skipped: usize,
    pub conflicts: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MemorySyncReport {
    pub adapters: Vec<SyncAdapterReport>,
    pub bridge_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonicalMemoryEventV1 {
    pub schema_version: u32,
    pub adapter: String,
    pub event_id: i64,
    pub entity_type: String,
    pub entity_id: String,
    pub operation: String,
    pub payload: serde_json::Value,
    pub created_at: String,
}

#[derive(Debug, Clone)]
struct SyncState {
    last_hash: String,
    status: String,
}

fn get_sync_state(
    inner: &Inner,
    adapter: &str,
    entity_type: &str,
    entity_id: &str,
) -> Option<SyncState> {
    inner
        .sqlite
        .query_row(
            "SELECT last_hash, status FROM memory_sync_state
             WHERE adapter = ?1 AND entity_type = ?2 AND entity_id = ?3",
            params![adapter, entity_type, entity_id],
            |row| {
                Ok(SyncState {
                    last_hash: row.get(0)?,
                    status: row.get(1)?,
                })
            },
        )
        .ok()
}

fn upsert_sync_state(
    inner: &Inner,
    adapter: &str,
    entity_type: &str,
    entity_id: &str,
    hash: &str,
    status: &str,
    error: Option<&str>,
) -> Result<()> {
    inner.sqlite.execute(
        "INSERT INTO memory_sync_state
            (adapter, entity_type, entity_id, last_hash, last_revision, synced_at, status, retry_count, last_error)
         VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, 0, ?7)
         ON CONFLICT(adapter, entity_type, entity_id) DO UPDATE SET
            last_hash = excluded.last_hash,
            last_revision = memory_sync_state.last_revision + 1,
            synced_at = excluded.synced_at,
            status = excluded.status,
            retry_count = CASE WHEN excluded.status = 'failed' THEN memory_sync_state.retry_count + 1 ELSE 0 END,
            last_error = excluded.last_error",
        params![adapter, entity_type, entity_id, hash, now_ts(), status, error],
    )?;
    Ok(())
}

impl GraphBackend {
    fn memory_project_root(&self, inner: &Inner) -> Option<PathBuf> {
        inner
            .project_path
            .clone()
            .or_else(|| {
                if inner.workspace_root.is_empty() {
                    None
                } else {
                    Some(inner.workspace_root.clone())
                }
            })
            .map(PathBuf::from)
    }

    fn markdown_canonical_hash(
        kind: &str,
        error_context: &str,
        body: &str,
    ) -> String {
        normalized_hash(&format!("{kind}\n{error_context}\n{body}"))
    }

    fn sync_markdown_lessons(&self) -> Result<SyncAdapterReport> {
        let mut report = SyncAdapterReport {
            adapter: "markdown".to_string(),
            ..Default::default()
        };

        // 0. Apply deletion tombstones before scanning Markdown so deleted lessons
        // are not resurrected by the inbound scan.
        let deleted_events: Vec<String> = {
            let inner = self.inner.lock().unwrap();
            let mut stmt = inner.sqlite.prepare(
                "SELECT CAST(entity_id AS TEXT) FROM memory_outbox
                 WHERE entity_type = 'lesson' AND operation = 'DELETE'
                 ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            rows.flatten().collect()
        };
        for entity_id in deleted_events {
            if get_sync_state(
                &self.inner.lock().unwrap(),
                "markdown",
                "lesson",
                &entity_id,
            )
            .map(|st| st.status == "deleted")
            .unwrap_or(false)
            {
                continue;
            }
            let marked_id = format!("mem_{entity_id}");
            let removed = self.delete_markdown_by_ids(&[marked_id, entity_id.clone()])?;
            {
                let inner = self.inner.lock().unwrap();
                let _ = upsert_sync_state(
                    &inner,
                    "markdown",
                    "lesson",
                    &entity_id,
                    &format!("deleted:{entity_id}"),
                    "deleted",
                    None,
                );
            }
            if removed {
                report.deleted += 1;
                report.processed += 1;
            } else {
                report.skipped += 1;
            }
        }

        let memories = match self.scan_project_markdown_memories() {
            Ok(items) => items,
            Err(_) => return Ok(report),
        };

        // 1. Inbound: reconcile Markdown -> canonical SQLite lessons.
        for mem in &memories {
            let primary_file = mem
                .metadata
                .applies_to
                .first()
                .cloned()
                .unwrap_or_else(|| "global".to_string());
            let symbol_name = mem.metadata.topic_key.clone();
            let error_context = format!("[ID: {}] {}", mem.metadata.id, mem.metadata.title);
            let body = mem.body.clone();
            let kind = match mem.metadata.kind.as_str() {
                "gotcha" | "convention" | "decision" | "module_rule" => mem.metadata.kind.as_str(),
                _ => "lesson",
            };
            let file_hash = Self::markdown_canonical_hash(kind, &error_context, &body);
            let marked_lesson_id = mem
                .metadata
                .id
                .strip_prefix("mem_")
                .and_then(|s| s.parse::<i64>().ok());

            let existing: Option<(i64, String, String)> = {
                let inner = self.inner.lock().unwrap();
                let by_id = marked_lesson_id.and_then(|lesson_id| {
                    inner
                        .sqlite
                        .query_row(
                            "SELECT id, solution, error_context FROM lessons
                             WHERE id = ?1 AND tenant_id = ?2",
                            params![lesson_id, self.tenant_id],
                            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                        )
                        .ok()
                });
                by_id.or_else(|| {
                    inner
                        .sqlite
                        .query_row(
                            "SELECT id, solution, error_context FROM lessons
                             WHERE tenant_id = ?1 AND error_context = ?2
                             ORDER BY id ASC LIMIT 1",
                            params![self.tenant_id, error_context],
                            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                        )
                        .ok()
                })
            };

            match existing {
                None => {
                    let before: i64 = {
                        let inner = self.inner.lock().unwrap();
                        inner
                            .sqlite
                            .query_row("SELECT COALESCE(MAX(id), 0) FROM lessons", [], |r| r.get(0))
                            .unwrap_or(0)
                    };
                    self.record_entry_sync(
                        &primary_file,
                        Some(&symbol_name),
                        &error_context,
                        &body,
                        kind,
                    )?;
                    let new_id: Option<i64> = {
                        let inner = self.inner.lock().unwrap();
                        inner
                            .sqlite
                            .query_row(
                                "SELECT id FROM lessons
                                 WHERE tenant_id = ?1 AND error_context = ?2 AND id > ?3
                                 ORDER BY id ASC LIMIT 1",
                                params![self.tenant_id, error_context, before],
                                |r| r.get(0),
                            )
                            .ok()
                    };
                    if let Some(id) = new_id {
                        let inner = self.inner.lock().unwrap();
                        let _ = upsert_sync_state(
                            &inner,
                            "markdown",
                            "lesson",
                            &id.to_string(),
                            &file_hash,
                            "synced",
                            None,
                        );
                    }
                    report.created += 1;
                    report.processed += 1;
                }
                Some((id, solution, canonical_error_context)) => {
                    let effective_file_hash = if marked_lesson_id == Some(id) {
                        Self::markdown_canonical_hash(kind, &canonical_error_context, &body)
                    } else {
                        file_hash.clone()
                    };
                    let canonical_hash =
                        Self::markdown_canonical_hash(kind, &canonical_error_context, &solution);
                    let state = {
                        let inner = self.inner.lock().unwrap();
                        get_sync_state(&inner, "markdown", "lesson", &id.to_string())
                    };
                    match state {
                        None => {
                            // Legacy row synced before state tracking: adopt current canonical hash.
                            let inner = self.inner.lock().unwrap();
                            let _ = upsert_sync_state(
                                &inner,
                                "markdown",
                                "lesson",
                                &id.to_string(),
                                &canonical_hash,
                                "synced",
                                None,
                            );
                            report.skipped += 1;
                        }
                        Some(st) if canonical_hash == effective_file_hash => {
                            if st.last_hash != effective_file_hash {
                                let inner = self.inner.lock().unwrap();
                                let _ = upsert_sync_state(
                                    &inner,
                                    "markdown",
                                    "lesson",
                                    &id.to_string(),
                                    &effective_file_hash,
                                    "synced",
                                    None,
                                );
                            }
                            report.skipped += 1;
                        }
                        Some(st)
                            if canonical_hash == st.last_hash && effective_file_hash != st.last_hash =>
                        {
                            // Only Markdown changed: update canonical lesson.
                            {
                                let inner = self.inner.lock().unwrap();
                                let _ = inner.sqlite.execute(
                                    "UPDATE lessons SET solution = ?1, kind = ?2, file_path = ?3, symbol_name = ?4
                                     WHERE id = ?5 AND tenant_id = ?6",
                                    params![body, kind, primary_file, symbol_name, id, self.tenant_id],
                                )?;
                                let _ = upsert_sync_state(
                                    &inner,
                                    "markdown",
                                    "lesson",
                                    &id.to_string(),
                                    &effective_file_hash,
                                    "synced",
                                    None,
                                );
                            }
                            report.updated += 1;
                            report.processed += 1;
                        }
                        Some(st) if canonical_hash != st.last_hash && effective_file_hash != st.last_hash => {
                            // Both sides changed since last sync: keep canonical, record conflict.
                            let inner = self.inner.lock().unwrap();
                            let _ = upsert_sync_state(
                                &inner,
                                "markdown",
                                "lesson",
                                &id.to_string(),
                                &st.last_hash,
                                "conflict",
                                Some("both Markdown and SQLite changed since last sync; canonical kept"),
                            );
                            report.conflicts += 1;
                        }
                        Some(_) => {
                            // Canonical changed only: outbound pass will export it.
                            report.skipped += 1;
                        }
                    }
                }
            }
        }

        // 2. Outbound: replay lesson outbox events to Markdown files atomically/idempotently.
        let events: Vec<(i64, String, String)> = {
            let inner = self.inner.lock().unwrap();
            let mut stmt = inner.sqlite.prepare(
                "SELECT id, CAST(entity_id AS TEXT), operation
                 FROM memory_outbox
                 WHERE entity_type = 'lesson'
                 ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
            rows.flatten().collect()
        };
        for (_event_id, entity_id, operation) in events {
            if operation == "DELETE" {
                // Already handled by the tombstone pass before the inbound scan.
                continue;
            }
            let lesson = {
                let inner = self.inner.lock().unwrap();
                inner
                    .sqlite
                    .query_row(
                        "SELECT id, file_path, symbol_name, error_context, solution, kind, created_at,
                                COALESCE(stale,0), stale_reason, COALESCE(confidence_score,1.0),
                                COALESCE(touch_count,0), COALESCE(last_verified_at,'')
                         FROM lessons WHERE id = ?1 AND tenant_id = ?2",
                        params![entity_id.parse::<i64>().unwrap_or(-1), self.tenant_id],
                        |row| crate::graph_backend::types::LessonEntry::from_row(row),
                    )
                    .ok()
            };
            let Some(lesson) = lesson else {
                report.skipped += 1;
                continue;
            };
            let canonical_hash =
                Self::markdown_canonical_hash(&lesson.kind, &lesson.error_context, &lesson.solution);
            let state = {
                let inner = self.inner.lock().unwrap();
                get_sync_state(&inner, "markdown", "lesson", &entity_id)
            };
            if let Some(st) = state {
                if st.last_hash == canonical_hash && st.status == "synced" {
                    report.skipped += 1;
                    continue;
                }
                if st.status == "conflict" {
                    report.skipped += 1;
                    continue;
                }
            }
            match self.export_lesson_to_markdown(&lesson) {
                Ok(_path) => {
                    let inner = self.inner.lock().unwrap();
                    let _ = upsert_sync_state(
                        &inner,
                        "markdown",
                        "lesson",
                        &entity_id,
                        &canonical_hash,
                        "synced",
                        None,
                    );
                    report.updated += 1;
                    report.processed += 1;
                }
                Err(e) => {
                    let inner = self.inner.lock().unwrap();
                    let _ = upsert_sync_state(
                        &inner,
                        "markdown",
                        "lesson",
                        &entity_id,
                        "",
                        "failed",
                        Some(&e.to_string()),
                    );
                    report.failed += 1;
                }
            }
        }
        Ok(report)
    }

    fn delete_markdown_by_ids(&self, ids: &[String]) -> Result<bool> {
        let memories = self.scan_project_markdown_memories()?;
        let mut removed = false;
        for mem in memories {
            if ids.iter().any(|id| id == &mem.metadata.id) {
                if let Some(path) = mem.file_path {
                    if std::fs::remove_file(&path).is_ok() {
                        removed = true;
                    }
                }
            }
        }
        Ok(removed)
    }

    fn export_outbox_bridge(&self, adapter: &str) -> Result<(SyncAdapterReport, Option<String>)> {
        let mut report = SyncAdapterReport {
            adapter: adapter.to_string(),
            ..Default::default()
        };
        let root = {
            let inner = self.inner.lock().unwrap();
            self.memory_project_root(&inner)
        };
        let Some(root) = root else {
            return Ok((report, None));
        };
        let sync_dir = root.join(".ozymem").join("sync");
        std::fs::create_dir_all(&sync_dir)?;
        let bridge_path = sync_dir.join(format!("{adapter}_outbox.jsonl"));

        let events: Vec<(i64, String, String, String, String, String)> = {
            let inner = self.inner.lock().unwrap();
            let mut stmt = inner.sqlite.prepare(
                "SELECT id, entity_type, CAST(entity_id AS TEXT), operation, payload, created_at
                 FROM memory_outbox ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })?;
            rows.flatten().collect()
        };

        let mut lines_to_append = Vec::new();
        let mut state_updates: Vec<(String, String, String, String)> = Vec::new();
        for (event_id, entity_type, entity_id, operation, payload, created_at) in events {
            let hash = normalized_hash(&format!("{entity_type}\n{entity_id}\n{operation}\n{payload}"));
            let state = {
                let inner = self.inner.lock().unwrap();
                get_sync_state(&inner, adapter, &entity_type, &entity_id)
            };
            if let Some(st) = state {
                if st.last_hash == hash && st.status == "synced" {
                    report.skipped += 1;
                    continue;
                }
            }
            let envelope = CanonicalMemoryEventV1 {
                schema_version: 1,
                adapter: adapter.to_string(),
                event_id,
                entity_type: entity_type.clone(),
                entity_id: entity_id.clone(),
                operation: operation.clone(),
                payload: serde_json::from_str(&payload)
                    .unwrap_or(serde_json::Value::String(payload.clone())),
                created_at,
            };
            match serde_json::to_string(&envelope) {
                Ok(line) => {
                    lines_to_append.push(line);
                    state_updates.push((entity_type, entity_id, hash, "synced".to_string()));
                    report.processed += 1;
                }
                Err(e) => {
                    state_updates.push((
                        entity_type,
                        entity_id,
                        String::new(),
                        format!("failed:{e}"),
                    ));
                    report.failed += 1;
                }
            }
        }

        if !lines_to_append.is_empty() {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&bridge_path)?;
            for line in &lines_to_append {
                writeln!(file, "{line}")?;
            }
            file.flush()?;
        }
        {
            let inner = self.inner.lock().unwrap();
            for (entity_type, entity_id, hash, status) in state_updates {
                let (db_status, err) = if let Some(msg) = status.strip_prefix("failed:") {
                    ("failed", Some(msg))
                } else {
                    ("synced", None)
                };
                let _ = upsert_sync_state(
                    &inner,
                    adapter,
                    &entity_type,
                    &entity_id,
                    &hash,
                    db_status,
                    err,
                );
            }
        }
        Ok((
            report,
            if bridge_path.exists() {
                Some(bridge_path.to_string_lossy().to_string())
            } else {
                None
            },
        ))
    }

    /// Runs the canonical sync pipeline for the requested adapters.
    /// Supported adapters: `markdown`, `chroma`, `postgres`, `git_notes`.
    pub fn sync_all_memory(&self, adapters: Option<&[String]>) -> Result<MemorySyncReport> {
        let requested: Vec<String> = adapters
            .map(|list| list.iter().cloned().collect())
            .unwrap_or_else(|| {
                vec![
                    "markdown".to_string(),
                    "chroma".to_string(),
                    "postgres".to_string(),
                ]
            });
        let mut summary = MemorySyncReport::default();
        let unique: std::collections::BTreeSet<String> = requested.into_iter().collect();
        for adapter in unique {
            match adapter.as_str() {
                "markdown" => {
                    summary.adapters.push(self.sync_markdown_lessons()?);
                }
                "chroma" | "postgres" | "git_notes" => {
                    let (rep, path) = self.export_outbox_bridge(&adapter)?;
                    summary.adapters.push(rep);
                    if let Some(p) = path {
                        summary.bridge_files.push(p);
                    }
                }
                other => {
                    summary.adapters.push(SyncAdapterReport {
                        adapter: other.to_string(),
                        failed: 1,
                        ..Default::default()
                    });
                }
            }
        }
        Ok(summary)
    }

    /// Summarizes sync state per adapter for diagnostics (`ozy_doctor`).
    pub fn memory_sync_status(&self) -> Result<BTreeMap<String, BTreeMap<String, i64>>> {
        let inner = self.inner.lock().unwrap();
        let mut out: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
        let mut stmt = inner.sqlite.prepare(
            "SELECT adapter, status, COUNT(*) FROM memory_sync_state GROUP BY adapter, status",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows.flatten() {
            out.entry(row.0)
                .or_default()
                .insert(row.1, row.2);
        }
        Ok(out)
    }

    /// Canonical typed edge helper used by sync and callers to insert `contradicts`.
    pub fn record_contradiction(
        &self,
        source_memory_id: &str,
        target_memory_id: &str,
        workspace_root: &str,
    ) -> Result<()> {
        let edge = crate::graph_backend::types::MemoryEdgeRecord {
            source_type: crate::graph_backend::types::GraphEntityType::Memory,
            source_id: source_memory_id.to_string(),
            target_type: crate::graph_backend::types::GraphEntityType::Memory,
            target_id: target_memory_id.to_string(),
            edge_type: MemoryEdgeType::Contradicts,
            weight: 1.0,
            created_at: now_ts(),
            tenant_id: self.tenant_id.clone(),
            workspace_root: workspace_root.to_string(),
        };
        self.insert_memory_edge(&edge)
    }
}
