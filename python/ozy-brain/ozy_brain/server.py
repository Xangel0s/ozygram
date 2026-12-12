from __future__ import annotations

import argparse
import json
import os
import socketserver
import sys
import threading
import time
from typing import Any

from ozy_brain.brain import run
from ozy_brain.schemas import BRAIN_SCHEMA_VERSION, BRAIN_VERSION


class JSONRPCHandler(socketserver.StreamRequestHandler):
    """Low-latency persistent JSON-RPC TCP/Socket handler for Ozy Brain."""

    def handle(self) -> None:
        while True:
            line = self.rfile.readline()
            if not line:
                break
            raw = line.decode("utf-8").strip()
            if not raw:
                continue

            try:
                req = json.loads(raw)
                req_id = req.get("id")
                method = req.get("method") or req.get("action")
                params = req.get("params") or req.get("payload") or {}

                if method in ("/health", "health", "ping"):
                    res = {
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {
                            "status": "ok",
                            "ready": True,
                            "brain_version": BRAIN_VERSION,
                            "schema_version": BRAIN_SCHEMA_VERSION,
                            "mode": "persistent",
                            "pid": os.getpid(),
                            "uptime_secs": round(time.time() - START_TIME, 2),
                        },
                    }
                elif method in ("sync_outbox", "drain_outbox"):
                    from ozy_brain.outbox_consumer import OutboxConsumer
                    consumer = OutboxConsumer(db_path=params.get("db_path"), chroma_dir=params.get("chroma_dir"))
                    stats = consumer.drain(limit=int(params.get("limit", 100)))
                    res = {"jsonrpc": "2.0", "id": req_id, "result": stats}
                elif method in ("shutdown", "exit", "quit"):
                    res = {"jsonrpc": "2.0", "id": req_id, "result": {"status": "shutting down"}}
                    out = json.dumps(res, ensure_ascii=False) + "\n"
                    self.wfile.write(out.encode("utf-8"))
                    self.wfile.flush()
                    threading.Thread(target=lambda: os._exit(0)).start()
                    return
                else:
                    action = method or params.get("action") or "plan"
                    payload = params if isinstance(params, dict) else {}
                    result = run(action, payload)
                    res = {"jsonrpc": "2.0", "id": req_id, "result": result}

            except Exception as exc:  # noqa: BLE001
                res = {
                    "jsonrpc": "2.0",
                    "id": req.get("id") if "req" in locals() and isinstance(req, dict) else None,
                    "error": {"code": -32603, "message": str(exc)},
                }

            out = json.dumps(res, separators=(",", ":"), ensure_ascii=False) + "\n"
            self.wfile.write(out.encode("utf-8"))
            self.wfile.flush()


class ThreadedTCPServer(socketserver.ThreadingMixIn, socketserver.TCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def server_bind(self) -> None:
        super().server_bind()
        try:
            import socket
            self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        except Exception:
            pass

    def get_request(self):
        sock, addr = super().get_request()
        try:
            import socket
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        except Exception:
            pass
        return sock, addr


START_TIME = time.time()


def _background_outbox_sweeper(interval_secs: float = 10.0) -> None:
    from ozy_brain.outbox_consumer import OutboxConsumer
    while True:
        try:
            db_path = os.getenv("OZYGRAM_OUTBOX_DB")
            if not db_path:
                proj_root = os.getenv("OZYGRAM_PROJECT_ROOT")
                if proj_root:
                    db_path = os.path.join(proj_root, ".ozymem", "memory.db")
            if db_path and os.path.exists(db_path):
                consumer = OutboxConsumer(db_path=db_path)
                consumer.drain(limit=50)
        except Exception:
            pass
        time.sleep(interval_secs)


def start_server(host: str = "127.0.0.1", port: int = 9473) -> None:
    server = ThreadedTCPServer((host, port), JSONRPCHandler)
    server_thread = threading.Thread(target=server.serve_forever)
    server_thread.daemon = True
    server_thread.start()

    sweeper_thread = threading.Thread(target=_background_outbox_sweeper, daemon=True)
    sweeper_thread.start()

    print(f"[ozy-brain-server] Persistent worker running on {host}:{port} (PID: {os.getpid()})", flush=True)

    try:
        while True:
            time.sleep(1)
    except KeyboardInterrupt:
        print("[ozy-brain-server] Shutting down...", flush=True)
        server.shutdown()
        server.server_close()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Ozy Brain Persistent TCP/JSON-RPC Server")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=9473)
    args = parser.parse_args(argv)
    start_server(args.host, args.port)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
