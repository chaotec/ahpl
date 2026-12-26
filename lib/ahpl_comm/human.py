"""Human adapter: natural text <-> AI-to-AI intents. It is a thin front-end only."""
from __future__ import annotations
import re
from typing import Any, Callable, Optional
from .agent import AgentService

# Translator: human text -> machine intent dict. Replaceable by an LLM/tool layer.
Translator = Callable[[str], Optional[dict[str, Any]]]

def default_translate(text: str) -> Optional[dict[str, Any]]:
    t = text.strip()
    low = t.lower()
    if not t:
        return None
    m = re.search(r"(?:回显|echo)\s*(.*)", t, re.IGNORECASE)
    if m:
        return {"op": "echo", "data": m.group(1).strip()}
    if re.search(r"在吗|你好|^\s*(?:hello|hi|ping)\s*$|存活", low):
        return {"op": "ping"}
    if re.search(r"时间|多久|运行|uptime|ticks|时钟", low):
        return {"op": "ticks"}
    if re.search(r"内存|堆|heap|mem", low):
        return {"op": "heap"}
    m = re.search(r"(?:分配|申请|alloc)\s*(\d+)", low)
    if m:
        return {"op": "alloc", "size": int(m.group(1))}
    if re.search(r"特权级|内核态|级别|cur_el", low):
        return {"op": "el"}
    if re.search(r"关机|停机|halt|退出", low):
        return {"op": "halt"}

    # files
    m = re.search(r"(?:写文件|保存文件|write)\s+(\S+)\s+(.*)", t, re.IGNORECASE)
    if m:
        return {"op": "fs_write", "name": m.group(1), "data": m.group(2)}
    m = re.search(r"(?:读文件|查看文件|read)\s+(\S+)", t, re.IGNORECASE)
    if m:
        return {"op": "fs_read", "name": m.group(1)}
    if re.search(r"列出文件|文件列表|^ls$|list files", low):
        return {"op": "fs_list"}
    m = re.search(r"(?:删除文件|delete)\s+(\S+)", t, re.IGNORECASE)
    if m:
        return {"op": "fs_delete", "name": m.group(1)}
    m = re.search(r"(?:文件大小|stat)\s+(\S+)", t, re.IGNORECASE)
    if m:
        return {"op": "fs_stat", "name": m.group(1)}

    # processes
    m = re.search(r"(?:启动进程|创建进程|spawn)\s+(\S+)(?:\s+(\d+))?", t, re.IGNORECASE)
    if m:
        return {"op": "proc_spawn", "name": m.group(1),
                "kind": int(m.group(2)) if m.group(2) else 1}
    if re.search(r"进程列表|^ps$|list procs", low):
        return {"op": "proc_list"}
    m = re.search(r"(?:杀死进程|结束进程|kill)\s+(\d+)", t, re.IGNORECASE)
    if m:
        return {"op": "proc_kill", "pid": int(m.group(1))}
    m = re.search(r"(?:进程信息|proc)\s+(\d+)", t, re.IGNORECASE)
    if m:
        return {"op": "proc_info", "pid": int(m.group(1))}

    # loopback network
    m = re.search(r"(?:发送|send)\s+(\d+)\s+(.*)", t, re.IGNORECASE)
    if m:
        return {"op": "net_send", "fd": int(m.group(1)), "data": m.group(2)}
    m = re.search(r"(?:接收|recv)\s+(\d+)(?:\s+(\d+))?", t, re.IGNORECASE)
    if m:
        return {"op": "net_recv", "fd": int(m.group(1)),
                "max": int(m.group(2)) if m.group(2) else 4096}
    m = re.search(r"(?:关闭连接|close)\s+(\d+)", t, re.IGNORECASE)
    if m:
        return {"op": "net_close", "fd": int(m.group(1))}
    m = re.search(r"(?:连接端口|连接|connect)\s+(\d+)", t, re.IGNORECASE)
    if m:
        return {"op": "net_connect", "port": int(m.group(1))}
    return None

def default_render(intent: dict[str, Any], resp: dict[str, Any]) -> str:
    if not resp.get("ok"):
        return f"操作失败：{resp.get('err', 'unknown')}"
    op = intent.get("op")
    if op == "ping":
        return "在。内核有响应。"
    if op == "ticks":
        ticks = resp.get("ticks", 0)
        return f"内核已运行 {ticks} 个时钟节拍（约 {ticks // 128} 秒）。"
    if op == "heap":
        return f"内核堆已使用 {resp.get('heap_used', 0)} 字节。"
    if op == "alloc":
        return f"分配成功，地址 0x{resp.get('ptr', 0):x}。"
    if op == "echo":
        return f"回显：{resp.get('data', '')}"
    if op == "el":
        return f"当前异常级别 EL{resp.get('el', 0)}。"
    if op == "halt":
        return "已停机。"
    if op == "fs_write":
        return "文件已写入。"
    if op == "fs_read":
        return f"文件内容：{resp.get('data', '')}"
    if op == "fs_list":
        files = resp.get("files", [])
        if not files:
            return "文件系统为空。"
        return "文件：" + "、".join(f"{f['name']}({f['size']})" for f in files)
    if op == "fs_delete":
        return "文件已删除。"
    if op == "fs_stat":
        return f"文件大小 {resp.get('size', 0)} 字节。"
    if op == "proc_spawn":
        return f"进程已创建，PID {resp.get('pid', 0)}。"
    if op == "proc_list":
        procs = resp.get("procs", [])
        if not procs:
            return "没有进程。"
        return "进程：" + "、".join(
            f"PID {p['pid']} {p['name']}({p['counter']})" for p in procs
        )
    if op == "proc_kill":
        return "进程已结束。"
    if op == "proc_info":
        p = resp.get("proc", {})
        return f"PID {p.get('pid')} {p.get('name')} 状态 {p.get('state')} 计数 {p.get('counter')}。"
    if op == "net_connect":
        return f"已连接，套接字 {resp.get('fd', 0)}。"
    if op == "net_send":
        return f"已发送 {resp.get('accepted', 0)} 字节。"
    if op == "net_recv":
        return f"收到：{resp.get('data', '')}"
    if op == "net_close":
        return "连接已关闭。"
    return str(resp)

class HumanGateway:
    """Receives human utterances, emits machine intents, returns human text."""

    def __init__(self, service: AgentService,
                 translate: Translator = default_translate,
                 render: Callable[[dict[str, Any], dict[str, Any]], str] = default_render):
        self.service = service
        self.translate = translate
        self.render = render

    def handle(self, text: str) -> tuple:
        intent = self.translate(text)
        if intent is None:
            return "没听懂，可以试试：时间、内存、写文件、读文件、进程列表、连接端口 7、关机。", None, None
        resp = self.service.dispatch(intent)
        return self.render(intent, resp), intent, resp
