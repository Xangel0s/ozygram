import json
import tempfile
import unittest
from pathlib import Path

from ozy_brain.memory_sync_bridge import bridge_metadata, consume_bridge


class MemorySyncBridgeTest(unittest.TestCase):
    def test_bridge_replays_upsert_delete_and_skips_malformed(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "chroma_outbox.jsonl"
            lines = [
                {"schema_version": 1, "adapter": "chroma", "event_id": 1, "entity_type": "lesson",
                 "entity_id": "7", "operation": "UPSERT", "payload": {"solution": "a"}, "created_at": "t"},
                "not-json",
                {"schema_version": 99, "adapter": "chroma", "event_id": 2, "entity_type": "lesson",
                 "entity_id": "8", "operation": "UPSERT", "payload": {}, "created_at": "t"},
                {"schema_version": 1, "adapter": "chroma", "event_id": 3, "entity_type": "lesson",
                 "entity_id": "7", "operation": "DELETE", "payload": {"id": 7}, "created_at": "t"},
            ]
            path.write_text(
                "\n".join(line if isinstance(line, str) else json.dumps(line) for line in lines) + "\n",
                encoding="utf-8",
            )
            seen = {"upsert": [], "delete": []}
            stats = consume_bridge(
                path,
                upsert=lambda ev: seen["upsert"].append((ev.entity_id, ev.payload)),
                delete=lambda ev: seen["delete"].append(ev.entity_id),
            )
            self.assertEqual(
                stats,
                {"processed": 2, "upserted": 1, "deleted": 1, "skipped": 0, "failed": 0},
            )
            self.assertEqual(seen, {"upsert": [("7", {"solution": "a"})], "delete": ["7"]})
            meta = bridge_metadata(path)
            self.assertEqual(meta["events"], 2)
            self.assertEqual(meta["last_event_id"], 3)


if __name__ == "__main__":
    unittest.main()
