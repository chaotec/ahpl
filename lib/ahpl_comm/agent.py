"""AI-to-AI layer: intent dispatch as newline-delimited JSON, agent-neutral."""
from __future__ import annotations
import json
from typing import Any, TextIO
from .protocol import KernelClient

class AgentService:
    """Machine-facing API. All inputs/outputs are plain JSON-serializable dicts."""

    def __init__(self, kernel: KernelClient):
        self.kernel = kernel

    def dispatch(self, req: dict[str, Any]) -> dict[str, Any]:
        op = req.get("op")
        try:
            if op == "ping":
                self.kernel.ping()
                return {"ok": True}
            if op == "ticks":
                return {"ok": True, "ticks": self.kernel.ticks()}
            if op == "heap":
                return {"ok": True, "heap_used": self.kernel.heap_used()}
            if op == "alloc":
                size = req.get("size")
                if not isinstance(size, int) or size < 0:
                    return {"ok": False, "err": "bad_size"}
                return {"ok": True, "ptr": self.kernel.alloc(size)}
            if op == "echo":
                data = req.get("data", "")
                if not isinstance(data, str):
                    return {"ok": False, "err": "bad_data"}
                return {"ok": True, "data": self.kernel.echo(data.encode()).decode(errors="replace")}
            if op == "el":
                return {"ok": True, "el": self.kernel.cur_el()}
            if op == "halt":
                self.kernel.halt()
                return {"ok": True}

            # ---------- files ----------
            if op == "fs_write":
                name, data = req.get("name"), req.get("data", "")
                if not isinstance(name, str) or not isinstance(data, str):
                    return {"ok": False, "err": "bad_args"}
                status = self.kernel.fs_write(name, data.encode())
                if status == 0:
                    return {"ok": True}
                return {"ok": False, "err": "fs_full" if status == 1 else "fs_err"}
            if op == "fs_read":
                name = req.get("name")
                if not isinstance(name, str):
                    return {"ok": False, "err": "bad_args"}
                data = self.kernel.fs_read(name)
                if data is None:
                    return {"ok": False, "err": "not_found"}
                return {"ok": True, "data": data.decode(errors="replace")}
            if op == "fs_list":
                return {"ok": True, "files": [
                    {"name": n, "size": s} for n, s in self.kernel.fs_list()
                ]}
            if op == "fs_delete":
                name = req.get("name")
                if not isinstance(name, str):
                    return {"ok": False, "err": "bad_args"}
                return {"ok": True} if self.kernel.fs_delete(name) else {"ok": False, "err": "not_found"}
            if op == "fs_stat":
                name = req.get("name")
                if not isinstance(name, str):
                    return {"ok": False, "err": "bad_args"}
                size = self.kernel.fs_stat(name)
                if size is None:
                    return {"ok": False, "err": "not_found"}
                return {"ok": True, "size": size}

            # ---------- processes ----------
            if op == "proc_spawn":
                name = req.get("name", "proc")
                kind = req.get("kind", 1)
                if not isinstance(name, str) or not isinstance(kind, int):
                    return {"ok": False, "err": "bad_args"}
                pid = self.kernel.proc_spawn(name, kind)
                if pid is None:
                    return {"ok": False, "err": "proc_full"}
                return {"ok": True, "pid": pid}
            if op == "proc_list":
                return {"ok": True, "procs": self.kernel.proc_list()}
            if op == "proc_kill":
                pid = req.get("pid")
                if not isinstance(pid, int):
                    return {"ok": False, "err": "bad_args"}
                return {"ok": True} if self.kernel.proc_kill(pid) else {"ok": False, "err": "no_such_pid"}
            if op == "proc_info":
                pid = req.get("pid")
                if not isinstance(pid, int):
                    return {"ok": False, "err": "bad_args"}
                rec = self.kernel.proc_info(pid)
                if rec is None:
                    return {"ok": False, "err": "no_such_pid"}
                return {"ok": True, "proc": rec}

            # ---------- loopback network ----------
            if op == "net_connect":
                port = req.get("port")
                if not isinstance(port, int):
                    return {"ok": False, "err": "bad_args"}
                fd = self.kernel.net_connect(port)
                if fd is None:
                    return {"ok": False, "err": "net_refused"}
                return {"ok": True, "fd": fd}
            if op == "net_send":
                fd, data = req.get("fd"), req.get("data", "")
                if not isinstance(fd, int) or not isinstance(data, str):
                    return {"ok": False, "err": "bad_args"}
                n = self.kernel.net_send(fd, data.encode())
                if n is None:
                    return {"ok": False, "err": "net_err"}
                return {"ok": True, "accepted": n}
            if op == "net_recv":
                fd, max_len = req.get("fd"), req.get("max", 4096)
                if not isinstance(fd, int) or not isinstance(max_len, int):
                    return {"ok": False, "err": "bad_args"}
                data = self.kernel.net_recv(fd, max_len)
                if data is None:
                    return {"ok": False, "err": "net_err"}
                return {"ok": True, "data": data.decode(errors="replace")}
            if op == "net_close":
                fd = req.get("fd")
                if not isinstance(fd, int):
                    return {"ok": False, "err": "bad_args"}
                return {"ok": True} if self.kernel.net_close(fd) else {"ok": False, "err": "net_err"}

            return {"ok": False, "err": "unknown_op"}
        except Exception as e:  # kernel failure is data, not a crash
            return {"ok": False, "err": type(e).__name__, "detail": str(e)}

    def serve_jsonl(self, inp: TextIO, out: TextIO) -> None:
        """Line-delimited JSON pipe: one request object per line."""
        for line in inp:
            line = line.strip()
            if not line:
                continue
            req_is_halt = False
            try:
                req = json.loads(line)
                if not isinstance(req, dict):
                    resp = {"ok": False, "err": "bad_request"}
                else:
                    resp = self.dispatch(req)
                    req_is_halt = req.get("op") == "halt" and resp.get("ok")
            except json.JSONDecodeError:
                resp = {"ok": False, "err": "bad_json"}
            out.write(json.dumps(resp, separators=(",", ":"), sort_keys=True) + "\n")
            out.flush()
            if req_is_halt:
                break
