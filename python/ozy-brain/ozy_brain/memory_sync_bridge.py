"""Durable JSONL bridge for canonical Ozygram memory sync events.

Rust core writes `<project>/.ozymem/sync/<adapter>_outbox.jsonl` with
`CanonicalMemoryEventV1` envelopes. Python adapters (ChromaDB, Postgres) can
consume them idempotently with their own callbacks while offline/online.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable, Dict, Iterable, List, Optional

SCHEMA_VERSION = 1
SUPPORTED_OPERATIONS = {"UPSERT", "DELETE"}


@dataclass(frozen=True)
class CanonicalMemoryEvent:
    schema_version: int
    adapter: str
    event_id: int
    entity_type: str
    entity_id: str
    operation: str
    payload: Dict[str, Any]
    created_at: str

    @classmethod
    def from_dict(cls, raw: Dict[str, Any]) -> "CanonicalMemoryEvent":
        if int(raw.get("schema_version", 0)) != SCHEMA_VERSION:
            raise ValueError(f"unsupported schema_version: {raw.get('schema_version')}")
        operation = str(raw.get("operation", "")).upper()
        if operation not in SUPPORTED_OPERATIONS:
            raise ValueError(f"unsupported operation: {operation}")
        payload = raw.get("payload")
        if not isinstance(payload, dict):
            payload = {"value": payload}
        return cls(
            schema_version=SCHEMA_VERSION,
            adapter=str(raw.get("adapter", "")),
            event_id=int(raw.get("event_id", 0)),
            entity_type=str(raw.get("entity_type", "")),
            entity_id=str(raw.get("entity_id", "")),
            operation=operation,
            payload=payload,
            created_at=str(raw.get("created_at", "")),
        )


def read_bridge_events(path: Path) -> List[CanonicalMemoryEvent]:
    """Reads valid events, skipping malformed/partial JSONL lines."""
    events: List[CanonicalMemoryEvent] = []
    if not path.exists():
        return events
    with path.open("r", encoding="utf-8") as handle:
        for line in handle:
            line = line.strip()
            if not line:
                continue
            try:
                events.append(CanonicalMemoryEvent.from_dict(json.loads(line)))
            except (json.JSONDecodeError, ValueError, TypeError):
                continue
    return events


def consume_bridge(
    path: Path,
    upsert: Callable[[CanonicalMemoryEvent], None],
    delete: Callable[[CanonicalMemoryEvent], None],
    skip: Optional[Callable[[CanonicalMemoryEvent], bool]] = None,
) -> Dict[str, int]:
    """Replays events through callbacks and returns summary counts.

    `skip` can implement adapter-side dedupe (entity_id + payload hash); the
    bridge itself is append-only so replay is always safe if callbacks are
    idempotent.
    """
    stats = {"processed": 0, "upserted": 0, "deleted": 0, "skipped": 0, "failed": 0}
    for event in read_bridge_events(path):
        try:
            if skip and skip(event):
                stats["skipped"] += 1
                continue
            if event.operation == "DELETE":
                delete(event)
                stats["deleted"] += 1
            else:
                upsert(event)
                stats["upserted"] += 1
            stats["processed"] += 1
        except Exception:
            stats["failed"] += 1
    return stats


def bridge_metadata(path: Path) -> Dict[str, Any]:
    """Returns lightweight diagnostics for a bridge file."""
    events = read_bridge_events(path)
    adapters = sorted({event.adapter for event in events if event.adapter})
    return {
        "path": str(path),
        "exists": path.exists(),
        "events": len(events),
        "adapters": adapters,
        "last_event_id": events[-1].event_id if events else 0,
    }
