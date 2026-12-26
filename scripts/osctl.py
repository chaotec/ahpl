#!/usr/bin/env python3
"""osctl — host-side client for the AHPL OS binary UART protocol."""
import json, os, select, struct, subprocess, sys, time

QEMU = ["qemu-system-aarch64", "-M", "virt", "-cpu", "cortex-a72",
        "-display", "none", "-serial", "stdio", "-monitor", "none", "-kernel"]

def build():
    r = subprocess.run(["./target/release/ahpl", "build", "examples/os/ahpl.ahpl",
                        "--target", "arm64-baremetal", "-o", "/tmp/ahpl-os.bin"],
                       capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(r.stderr.strip() or r.stdout.strip())

def read_exact(p, n, timeout=3.0):
    out = b""
    end = time.time() + timeout
    fd = p.stdout.fileno()
    while len(out) < n and time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.1)
        if r:
            b = os.read(fd, n - len(out))
            if not b:
                break
            out += b
    if len(out) < n:
        raise TimeoutError(f"short read: got {len(out)}/{n}")
    return out

def rpc(p, op, args=b"", rlen=0):
    p.stdin.write(bytes([op]) + args)
    p.stdin.flush()
    st = read_exact(p, 1)[0]
    if st != 0:
        raise RuntimeError(f"status={st:#x}")
    return read_exact(p, rlen) if rlen else b""

def main():
    if len(sys.argv) < 2:
        sys.exit("usage: osctl.py <ping|ticks|heap|alloc N|el|echo S|halt> ...")
    build()
    p = subprocess.Popen(QEMU + ["/tmp/ahpl-os.bin"],
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        cmd = sys.argv[1]
        if cmd == "ping":
            rpc(p, 0x00); print("ok")
        elif cmd == "ticks":
            v = struct.unpack("<Q", rpc(p, 0x01, rlen=8))[0]
            print(json.dumps({"ticks": v}))
        elif cmd == "heap":
            v = struct.unpack("<Q", rpc(p, 0x02, rlen=8))[0]
            print(json.dumps({"heap_used": v}))
        elif cmd == "alloc":
            n = int(sys.argv[2], 0)
            v = struct.unpack("<Q", rpc(p, 0x03, struct.pack("<Q", n), 8))[0]
            print(json.dumps({"ptr": v}))
        elif cmd == "el":
            v = struct.unpack("<Q", rpc(p, 0x06, rlen=8))[0]
            print(json.dumps({"cur_el": v}))
        elif cmd == "echo":
            data = sys.argv[2].encode()
            p.stdin.write(bytes([0x04, len(data)]) + data); p.stdin.flush()
            st = read_exact(p, 1)[0]
            if st != 0: sys.exit(f"status={st:#x}")
            out = read_exact(p, len(data))
            print(json.dumps({"echo": out.decode(errors="replace")}))
        elif cmd == "halt":
            rpc(p, 0x05); print("ok")
        else:
            sys.exit(f"unknown command {cmd}")
    finally:
        p.kill()

if __name__ == "__main__":
    main()
