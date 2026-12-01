---
id: gotcha_impact_warmup_race_5b0d2c7e
kind: gotcha
topic_key: gotcha_prevention
title: "[GOTCHA] impact can report ZERO_BLAST_RADIUS for a few hundred ms after initialize because import edges hydrate after nodes."
author: agent
date: "2026-12-01"
severity: medium
applies_to:
  - "crates/ozymem-server/src/unified.rs"
  - "crates/ozymem-server/src/graph.rs"
  - "crates/ozymem-core/src/graph_backend/indexing.rs"
  - "crates/ozymem-core/src/graph_backend/queries.rs"
tags:
  - impact
  - blast_radius
  - warmup_race
  - indexing
  - false_negative
---

# Symptom

Immediately after `initialize` (or a cold `GraphBackend`), the first
`ozy_explore(action="impact", file_path=...)` returns
`[INFO: ZERO_BLAST_RADIUS] No impact found for <file>`. Roughly 500 ms later the
same query correctly reports the dependent files.

Reproducer: a two-file workspace where `src/consumer.ts` imports `src/app.ts`.
`impact src/app.ts` at `t+0s` -> `ZERO_BLAST_RADIUS`; at `t+0.5s` -> `LOW_BLAST_RADIUS`
with `D1 consumer.ts`.

# Root Cause

The in-memory petgraph is hydrated in two phases that do not complete atomically:

1. File/symbol nodes are inserted and `scanning`/`scan_progress.total`/`processed`
   are marked complete (`indexing.rs` hydrate step swaps `inner.graph`,
   `inner.file_index`, `inner.token_index`).
2. Import edges are derived from the `file_dependencies` SQLite table and added to
   the graph via `graph.add_edge(from, to)`.

There is a window where the graph has **nodes but no edges**, so
`analyze_impact` (which walks `neighbors_directed(Incoming)` over the in-memory
graph) finds nothing, even though `backend.scanning == false`,
`processed >= total`, and `is_empty() == false`. None of the readiness signals
cover the "edges not yet hydrated" phase.

# Why the INDEX_WARMING guard was reverted

A guard was attempted that prefixed `impact` with `[ALERT: INDEX_WARMING]` when the
graph looked unready. It was reverted because no existing signal
(`backend.scanning` atomic, `scan_progress.{total,processed}`, `is_empty()`) can
distinguish "no dependents (true zero)" from "dependents not yet hydrated
(false zero)" during the edge-hydration window.

# Prescriptive Antidote

- Make `initialize` (or the first scan) block until nodes AND edges are fully
  hydrated before answering, so no tool call observes the half-built graph.
- Or have `analyze_impact` consult the SQLite `file_dependencies` table as the
  authoritative edge source when the in-memory graph reports zero but the table
  contains rows for the target path.

Do not reintroduce a readiness check based on `scanning`/`total`/`processed`:
those flags already read "complete" while edges are still pending.
