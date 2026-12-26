"""Machine-native wire protocol for AHPL OS over PL011 UART."""
from __future__ import annotations
import os, select, struct, subprocess, time
from enum import IntEnum
from typing import List, Optional, Tuple

class Op(IntEnum):
    PING = 0x00
    TICKS = 0x01
    HEAP = 0x02
    ALLOC = 0x03
    ECHO = 0x04
    HALT = 0x05
    CUR_EL = 0x06
    FS_WRITE = 0x10
    FS_READ = 0x11
    FS_LIST = 0x12
    FS_DELETE = 0x13
    FS_STAT = 0x14
    PROC_SPAWN = 0x20
    PROC_LIST = 0x21
    PROC_KILL = 0x22
    PROC_INFO = 0x23
    NET_CONNECT = 0x30
    NET_SEND = 0x31
    NET_RECV = 0x32
    NET_CLOSE = 0x33

STATUS_OK = 0x00
STATUS_ERR = 0x01
STATUS_BAD_OP = 0xFF

QEMU_ARGS = [
    "qemu-system-aarch64", "-M", "virt", "-cpu", "cortex-a72",
    "-display", "none", "-serial", "stdio", "-monitor", "none", "-kernel",
]

def build_kernel(root: str = ".", out: str = "/tmp/ahpl-os.bin") -> None:
    r = subprocess.run(
        [os.path.join(root, "target/release/ahpl"), "build",
         os.path.join(root, "examples/os/ahpl.ahpl"),
         "--target", "arm64-baremetal", "-o", out],
        capture_output=True, text=True,
    )
    if r.returncode != 0:
        raise RuntimeError(r.stderr.strip() or r.stdout.strip())

class KernelClient:
    """Binary RPC client: request op:u8 [args], reply status:u8 [payload]."""

    def __init__(self, kernel_path: str = "/tmp/ahpl-os.bin", timeout: float = 3.0):
        self.timeout = timeout
        self.proc = subprocess.Popen(
            QEMU_ARGS + [kernel_path],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        )

    def close(self) -> None:
        if self.proc.poll() is None:
            self.proc.kill()
        try:
            self.proc.wait(timeout=1)
        except Exception:
            pass

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def _read_exact(self, n: int) -> bytes:
        out = b""
        end = time.time() + self.timeout
        fd = self.proc.stdout.fileno()
        while len(out) < n and time.time() < end:
            ready, _, _ = select.select([fd], [], [], 0.1)
            if ready:
                chunk = os.read(fd, n - len(out))
                if not chunk:
                    break
                out += chunk
        if len(out) < n:
            raise TimeoutError(f"short read {len(out)}/{n}")
        return out

    def _write(self, op: int, args: bytes = b"") -> None:
        self.proc.stdin.write(bytes([op]) + args)
        self.proc.stdin.flush()

    def _status(self) -> int:
        return self._read_exact(1)[0]

    def _expect_ok(self) -> None:
        status = self._status()
        if status == STATUS_BAD_OP:
            raise ValueError("bad op")
        if status != STATUS_OK:
            raise RuntimeError(f"status {status:#x}")

    def _u16(self) -> int:
        return struct.unpack("<H", self._read_exact(2))[0]

    def _u32(self) -> int:
        return struct.unpack("<I", self._read_exact(4))[0]

    def _u64(self) -> int:
        return struct.unpack("<Q", self._read_exact(8))[0]

    def raw(self, op: int, args: bytes = b"") -> None:
        self._write(op, args)
        self._expect_ok()

    def ping(self) -> None:
        self.raw(Op.PING)

    def ticks(self) -> int:
        self._write(Op.TICKS)
        self._expect_ok()
        return self._u64()

    def heap_used(self) -> int:
        self._write(Op.HEAP)
        self._expect_ok()
        return self._u64()

    def alloc(self, size: int) -> int:
        self._write(Op.ALLOC, struct.pack("<Q", size))
        self._expect_ok()
        return self._u64()

    def cur_el(self) -> int:
        self._write(Op.CUR_EL)
        self._expect_ok()
        return self._u64()

    def echo(self, data: bytes) -> bytes:
        self._write(Op.ECHO, bytes([len(data)]) + data)
        self._expect_ok()
        return self._read_exact(len(data))

    def halt(self) -> None:
        self.raw(Op.HALT)

    # ---------- files ----------
    def fs_write(self, name: str, data: bytes) -> int:
        nb = name.encode()
        self._write(Op.FS_WRITE,
                    struct.pack("<H", len(nb)) + nb +
                    struct.pack("<I", len(data)) + data)
        return self._status()

    def fs_read(self, name: str) -> Optional[bytes]:
        nb = name.encode()
        self._write(Op.FS_READ, struct.pack("<H", len(nb)) + nb)
        if self._status() != STATUS_OK:
            return None
        n = self._u32()
        return self._read_exact(n)

    def fs_list(self) -> List[Tuple[str, int]]:
        self._write(Op.FS_LIST)
        self._expect_ok()
        count = self._u32()
        out: List[Tuple[str, int]] = []
        for _ in range(count):
            nlen = self._u16()
            name = self._read_exact(nlen).decode(errors="replace")
            size = self._u32()
            out.append((name, size))
        return out

    def fs_delete(self, name: str) -> bool:
        nb = name.encode()
        self._write(Op.FS_DELETE, struct.pack("<H", len(nb)) + nb)
        return self._status() == STATUS_OK

    def fs_stat(self, name: str) -> Optional[int]:
        nb = name.encode()
        self._write(Op.FS_STAT, struct.pack("<H", len(nb)) + nb)
        if self._status() != STATUS_OK:
            return None
        return self._u32()

    # ---------- processes ----------
    def proc_spawn(self, name: str, kind: int = 1) -> Optional[int]:
        nb = name.encode()
        self._write(Op.PROC_SPAWN, struct.pack("<H", len(nb)) + nb + bytes([kind]))
        if self._status() != STATUS_OK:
            return None
        return self._u32()

    def _read_proc_record(self) -> dict:
        pid = self._u32()
        state = self._u32()
        nlen = self._u16()
        name = self._read_exact(nlen).decode(errors="replace")
        counter = self._u64()
        return {"pid": pid, "state": state, "name": name, "counter": counter}

    def proc_list(self) -> List[dict]:
        self._write(Op.PROC_LIST)
        self._expect_ok()
        count = self._u32()
        return [self._read_proc_record() for _ in range(count)]

    def proc_kill(self, pid: int) -> bool:
        self._write(Op.PROC_KILL, struct.pack("<I", pid))
        return self._status() == STATUS_OK

    def proc_info(self, pid: int) -> Optional[dict]:
        self._write(Op.PROC_INFO, struct.pack("<I", pid))
        if self._status() != STATUS_OK:
            return None
        return self._read_proc_record()

    # ---------- loopback network ----------
    def net_connect(self, port: int) -> Optional[int]:
        self._write(Op.NET_CONNECT, struct.pack("<I", port))
        if self._status() != STATUS_OK:
            return None
        return self._u32()

    def net_send(self, fd: int, data: bytes) -> Optional[int]:
        self._write(Op.NET_SEND, struct.pack("<II", fd, len(data)) + data)
        if self._status() != STATUS_OK:
            return None
        return self._u32()

    def net_recv(self, fd: int, max_len: int = 4096) -> Optional[bytes]:
        self._write(Op.NET_RECV, struct.pack("<II", fd, max_len))
        if self._status() != STATUS_OK:
            return None
        n = self._u32()
        return self._read_exact(n)

    def net_close(self, fd: int) -> bool:
        self._write(Op.NET_CLOSE, struct.pack("<I", fd))
        return self._status() == STATUS_OK
