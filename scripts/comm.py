#!/usr/bin/env python3
"""comm — human front-end and machine JSONL pipe for AHPL OS.

  python3 scripts/comm.py "内存用了多少"
  python3 scripts/comm.py --repl
  python3 scripts/comm.py --jsonl        # stdin/stdout, one JSON object per line
"""
from __future__ import annotations
import argparse, json, os, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "lib"))

from ahpl_comm import AgentService, HumanGateway, KernelClient, build_kernel

def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("text", nargs="*", help="human utterance")
    ap.add_argument("--repl", action="store_true", help="interactive human REPL")
    ap.add_argument("--jsonl", action="store_true", help="machine-to-machine JSONL pipe")
    ap.add_argument("--json", action="store_true", help="print intent + response JSON")
    args = ap.parse_args()

    build_kernel(ROOT, "/tmp/ahpl-os.bin")
    with KernelClient("/tmp/ahpl-os.bin") as kernel:
        service = AgentService(kernel)
        if args.jsonl:
            service.serve_jsonl(sys.stdin, sys.stdout)
            return
        gw = HumanGateway(service)
        if args.repl:
            for line in sys.stdin:
                line = line.strip()
                if not line:
                    continue
                text, intent, resp = gw.handle(line)
                print(text)
                if intent and intent.get("op") == "halt":
                    break
            return
        text, intent, resp = gw.handle(" ".join(args.text))
        if args.json:
            print(json.dumps({"intent": intent, "response": resp, "human": text},
                             ensure_ascii=False))
        else:
            print(text)

if __name__ == "__main__":
    main()
