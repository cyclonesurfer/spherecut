#!/usr/bin/env python3
"""An agent's render of a Spherecut project, through `spherecut mcp`.

`spherecut call` refuses `render` and `job` (a render ends with its
server), so this starts `spherecut mcp` on stdin and stdout, makes the
MCP handshake (`initialize`, then `notifications/initialized`), calls
`render` with the project, the output and, when given, a range in the
clip's file time, then `job` with `wait` until the job is done, failed
or cancelled. It writes the render's answer, the last job result and the
wall time as JSON to --json, and exits 0 only when the job is done.

    python3 -I agent_render.py --spherecut BIN --read-root DIR \
        --write-root DIR --project P.spherecut --output OUT.mp4 \
        --json OUT.json [--from T] [--to T] [--cancel-after S]
"""

import argparse
import json
import subprocess
import sys
import time

# The newest revision crates/agent/src/rpc.rs serves (SUPPORTED[0]).
PROTOCOL = "2025-11-25"


class Server:
    """`spherecut mcp`, one JSON-RPC message a line each way."""

    def __init__(self, cmd):
        self.proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        self.next_id = 0

    def send(self, msg):
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    def request(self, method, params):
        self.next_id += 1
        want = self.next_id
        self.send({"jsonrpc": "2.0", "id": want, "method": method, "params": params})
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise RuntimeError(f"spherecut mcp ended before answering {method}")
            msg = json.loads(line)
            # Notifications (progress, logging) carry no id: skipped.
            if msg.get("id") == want:
                return msg

    def call(self, tool, arguments):
        """A tool's result as (is_error, its JSON)."""
        msg = self.request("tools/call", {"name": tool, "arguments": arguments})
        if "error" in msg:
            raise RuntimeError(f"tools/call {tool}: {msg['error']}")
        result = msg["result"]
        body = json.loads(result["content"][0]["text"])
        return bool(result.get("isError")), body

    def close(self):
        self.proc.stdin.close()
        try:
            return self.proc.wait(timeout=60)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            return self.proc.wait()


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--spherecut", required=True)
    ap.add_argument("--read-root", action="append", required=True)
    ap.add_argument("--write-root", required=True)
    ap.add_argument("--project", required=True)
    ap.add_argument("--output", required=True)
    ap.add_argument("--json", required=True, help="where the last job result goes")
    ap.add_argument("--from", dest="start", help="the range's start, in file time")
    ap.add_argument("--to", dest="end", help="the range's end, in file time")
    ap.add_argument(
        "--cancel-after",
        type=float,
        help="cancel the job once it has run this many seconds",
    )
    args = ap.parse_args()

    cmd = [args.spherecut, "mcp"]
    for root in args.read_root:
        cmd += ["--read-root", root]
    cmd += ["--allow-write", "--write-root", args.write_root]
    server = Server(cmd)
    began = time.monotonic()
    record = {"command": cmd}
    state = None
    try:
        init = server.request(
            "initialize",
            {
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "agent_render.py", "version": "1"},
            },
        )
        if "error" in init:
            raise RuntimeError(f"initialize: {init['error']}")
        record["protocol"] = init["result"]["protocolVersion"]
        server.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

        render = {"project": args.project, "output": args.output}
        if args.start is not None or args.end is not None:
            render["range"] = {
                k: v for k, v in (("from", args.start), ("to", args.end)) if v is not None
            }
        record["render_args"] = render
        failed, answer = server.call("render", render)
        record["render"] = answer
        if failed:
            raise RuntimeError(f"render was refused: {answer}")
        job = answer["job"]
        cancelled = False
        while True:
            ask = {"job": job, "wait": 40}
            if (
                args.cancel_after is not None
                and not cancelled
                and time.monotonic() - began > args.cancel_after
            ):
                ask = {"job": job, "cancel": True}
                cancelled = True
            failed, j = server.call("job", ask)
            record["job"] = j
            if failed:
                raise RuntimeError(f"job failed to answer: {j}")
            state = j.get("state")
            if state in ("done", "failed", "cancelled"):
                break
        record["cancelled_after_s"] = args.cancel_after if cancelled else None
    except RuntimeError as e:
        record["error"] = str(e)
    finally:
        record["wall_s"] = round(time.monotonic() - began, 3)
        record["server_exit"] = server.close()
        with open(args.json, "w") as f:
            json.dump(record, f, indent=1)
            f.write("\n")
    print(json.dumps({"state": state, "wall_s": record["wall_s"], "json": args.json}))
    return 0 if state == "done" else 1


if __name__ == "__main__":
    sys.exit(main())
