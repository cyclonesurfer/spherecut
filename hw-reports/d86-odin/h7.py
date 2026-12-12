#!/usr/bin/env python3
"""D86's H7: clip 8's CLI and agents renders, flat at yaw 90 and 360, by their pictures.

Makes the two projects of clip 8 through agents' `project` and `edit`
tools (`spherecut call`), renders each with `spherecut render` and
through `spherecut mcp` (agent_render.py, beside this file), and
compares them with agents' `compare` at D86's 24 frames, frame
floor((2i + 1) n / 48) for i from 0 to 23 of the render's n frames,
asking again for the frames a partial answer leaves out:

- the CLI's file against the agents' (`against_file`): at least 40 dB
  of luma PSNR at every frame (equal pictures read inf and pass);
- each file against its project (`against_project`): above 40 dB at
  every frame.

SSIM is recorded, not held. FFmpeg's `psnr` filter over every frame of
the two files is recorded beside them (not held), as at 03916c5.

    python3 -I h7.py --spherecut BIN --clip CLIP8.insv --out DIR [--to SECONDS]

--to cuts both renders to the clip's first SECONDS (a dry run). Writes
DIR/summary.json and prints a line a step. Exits 0 when every step ran
and every comparison passes, 1 when a comparison fails, 2 when a step
failed (the summary says which).
"""

import argparse
import hashlib
import json
import os
import re
import resource
import shutil
import subprocess
import sys
import time

FLOOR_DB = 40.0
TIMES = 24


class StepFailed(Exception):
    pass


def note(msg):
    print(time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), msg, flush=True)


def timed(name, cmd, out_dir, stdout_path=None):
    """Runs cmd under /usr/bin/time -v; returns (exit, wall seconds)."""
    time_path = os.path.join(out_dir, name + ".time")
    gnu_time = os.path.exists("/usr/bin/time")
    full = (["/usr/bin/time", "-v", "-o", time_path] if gnu_time else []) + cmd
    note(f"START {name}")
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    began = time.monotonic()
    if stdout_path:
        with open(stdout_path, "w") as f:
            rc = subprocess.run(full, stdout=f).returncode
    else:
        rc = subprocess.run(full).returncode
    wall = round(time.monotonic() - began, 2)
    if not gnu_time:
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        with open(time_path, "w") as f:
            f.write(f"Command: {cmd}\nElapsed (wall clock) seconds: {wall}\n"
                    f"User time (seconds): {after.ru_utime - before.ru_utime:.2f}\n"
                    f"System time (seconds): {after.ru_stime - before.ru_stime:.2f}\n"
                    f"Maximum resident set size of any child so far (kbytes): {after.ru_maxrss}\n"
                    f"Exit status: {rc}\n")
    note(f"END {name} exit={rc} wall={wall}s")
    return rc, wall


class Spherecut:
    def __init__(self, binary, read_root, write_root):
        self.binary = binary
        self.roots = ["--read-root", read_root, "--allow-write", "--write-root", write_root]

    def call(self, tool, args):
        """A `spherecut call` envelope, its exit and wall time."""
        cmd = [self.binary, "call", tool, json.dumps(args)] + self.roots
        began = time.monotonic()
        p = subprocess.run(cmd, capture_output=True, text=True)
        wall = round(time.monotonic() - began, 2)
        try:
            env = json.loads(p.stdout)
        except ValueError:
            env = {"ok": False, "unparsed_stdout": p.stdout[-4000:]}
        return env, p.returncode, wall, p.stderr[-2000:]

    def must(self, tool, args, record, label):
        env, rc, wall, err = self.call(tool, args)
        record.append({"step": label, "tool": tool, "args": args, "exit": rc,
                       "wall_s": wall, "answer": env, "stderr": err})
        if rc != 0 or not env.get("ok"):
            raise StepFailed(f"{label}: {tool} answered exit {rc}: {json.dumps(env)[:600]}")
        return env["result"]


def make_projects(sc, clip, out_dir):
    """clip8-flat.spherecut (yaw 90, 16:9 at 2160) and clip8-360.spherecut (3840)."""
    record = []
    paths = {}
    for kind in ("flat", "360"):
        p = os.path.join(out_dir, f"clip8-{kind}.spherecut")
        made = sc.must("project", {"file": p, "create": {"media": clip}}, record, f"{kind} create")
        seq = made["sequence"]
        if kind == "flat":
            view = sc.must("project", {"file": p, "part": "view"}, record, "flat view")
            key = view["orientation"][0]["id"]
            edits = [
                {"op": "set_key", "key": key,
                 "value": {"orientation": {"view": {"ypr_deg": [90, 0, 0]}}}},
                {"op": "set_output", "sequence": seq,
                 "output": {"kind": "flat", "aspect": "16:9", "short_side": 2160}},
            ]
        else:
            edits = [
                {"op": "set_output", "sequence": seq,
                 "output": {"kind": "equirect", "width": 3840,
                            "orientation": {"ypr_deg": [0, 0, 0]}}},
            ]
        sc.must("edit", {"file": p, "edits": edits}, record, f"{kind} edit")
        sc.must("project", {"file": p}, record, f"{kind} summary")
        paths[kind] = p
    with open(os.path.join(out_dir, "projects.json"), "w") as f:
        json.dump(record, f, indent=1)
    return paths


def md5(path):
    h = hashlib.md5()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def cli_frames(json_path):
    """The frame count from `render --json`'s start event."""
    with open(json_path) as f:
        for line in f:
            try:
                env = json.loads(line)
            except ValueError:
                continue
            res = env.get("result") or {}
            if res.get("event") == "start":
                return res.get("frames")
    return None


def compare(sc, file, against, n, strict, out_path):
    """D86's comparison at 24 frames, asked again for what a partial answer leaves out."""
    wanted = [(2 * i + 1) * n // 48 for i in range(TIMES)]
    got = {}
    calls = []
    left = list(wanted)
    while left:
        req = {"file": file, "times": [f"{fr}f" for fr in left]}
        req.update(against)
        env, rc, wall, err = sc.call("compare", req)
        call = {"asked": len(left), "exit": rc, "wall_s": wall}
        if rc != 0 or not env.get("ok"):
            call.update(answer=env, stderr=err)
            calls.append(call)
            break
        res = env["result"]
        new = 0
        for t in res.get("times", []):
            fr = (t.get("time") or {}).get("frame")
            if fr in left and fr not in got:
                got[fr] = t
                new += 1
        call.update(measured=new, partial=bool(res.get("partial")),
                    warnings=res.get("warnings"), size=res.get("size"))
        calls.append(call)
        left = [fr for fr in left if fr not in got]
        if new == 0:
            break

    def ok(psnr):
        if psnr == "inf":
            return True
        return psnr > FLOOR_DB if strict else psnr >= FLOOR_DB

    rows = []
    for fr in wanted:
        t = got.get(fr)
        rows.append({"frame": fr, "psnr": t["psnr"] if t else None,
                     "ssim": t["ssim"] if t else None,
                     "against_frame": ((t or {}).get("against") or {}).get("frame"),
                     "pass": bool(t) and ok(t["psnr"])})
    numeric = [r for r in rows if isinstance(r["psnr"], (int, float))]
    worst = min(numeric, key=lambda r: r["psnr"]) if numeric else None
    measured_ssim = [r for r in rows if r["ssim"] is not None]
    worst_ssim = min(measured_ssim, key=lambda r: r["ssim"]) if measured_ssim else None
    result = {
        "file": file,
        "against": against,
        "rule": f"luma PSNR {'>' if strict else '>='} {FLOOR_DB} dB at each of {TIMES} frames"
                + ("" if strict else " (inf passes)"),
        "frames_n": n,
        "missing": left,
        "pass": not left and all(r["pass"] for r in rows),
        "worst_psnr": worst,
        "identical_frames": sum(1 for r in rows if r["psnr"] == "inf"),
        "worst_ssim": worst_ssim,
        "times": rows,
        "calls": calls,
    }
    with open(out_path, "w") as f:
        json.dump(result, f, indent=1)
    return result


def ffmpeg_psnr(a, b, log):
    """FFmpeg's psnr filter over every frame: (frames, frames differing, worst luma dB, at frame)."""
    if not shutil.which("ffmpeg"):
        return None
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", a, "-i", b,
                    "-lavfi", f"[0:v][1:v]psnr=stats_file={log}", "-f", "null", "-"])
    frames = differ = 0
    worst, at = None, None
    try:
        with open(log) as f:
            for line in f:
                m = re.search(r"n:(\d+) .*mse_y:([\d.]+).*psnr_y:(\S+)", line)
                if not m:
                    continue
                frames += 1
                if float(m.group(2)) > 0:
                    differ += 1
                if m.group(3) != "inf":
                    v = float(m.group(3))
                    if worst is None or v < worst:
                        worst, at = v, int(m.group(1))
    except OSError:
        return None
    return {"frames": frames, "differ": differ, "worst_psnr_y": worst, "at_n": at}


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--spherecut", required=True)
    ap.add_argument("--clip", required=True, help="clip 8, VID_*_00_008.insv")
    ap.add_argument("--out", required=True)
    ap.add_argument("--to", help="a dry run: render only the first SECONDS")
    a = ap.parse_args()
    binary = os.path.realpath(a.spherecut)
    clip = os.path.realpath(a.clip)
    out = os.path.realpath(a.out)
    os.makedirs(out, exist_ok=True)
    here = os.path.dirname(os.path.realpath(__file__))
    read_root = os.path.dirname(clip)
    sc = Spherecut(binary, read_root, out)
    summary = {"spherecut": binary, "clip": clip, "out": out, "to": a.to,
               "rule": "D86: CLI against agents >= 40 dB luma at each of 24 frames "
                       "(inf passes); each file against its project > 40 dB; SSIM recorded"}
    status = 0
    try:
        projects = make_projects(sc, clip, out)
        summary["projects"] = projects
        files = {}
        for kind in ("flat", "360"):
            name = "flat-yaw90" if kind == "flat" else "360"
            cli = os.path.join(out, f"cli-{name}.mp4")
            ag = os.path.join(out, f"agents-{name}.mp4")
            cmd = [binary, "render", projects[kind], "-o", cli, "--json"]
            if a.to:
                cmd += ["--range", f"..{a.to}"]
            rc, wall = timed(f"cli-{name}", cmd, out, os.path.join(out, f"cli-{name}.json"))
            summary[f"cli-{name}"] = {"exit": rc, "wall_s": wall}
            if rc != 0:
                raise StepFailed(f"cli-{name} render exit {rc}")
            cmd = [sys.executable, "-I", os.path.join(here, "agent_render.py"),
                   "--spherecut", binary, "--read-root", read_root, "--write-root", out,
                   "--project", projects[kind], "--output", ag,
                   "--json", os.path.join(out, f"agents-{name}.json")]
            if a.to:
                cmd += ["--to", a.to]
            rc, wall = timed(f"agents-{name}", cmd, out)
            summary[f"agents-{name}"] = {"exit": rc, "wall_s": wall}
            if rc != 0:
                raise StepFailed(f"agents-{name} render exit {rc}")
            files[kind] = (name, cli, ag)
        sums = {}
        for kind, (name, cli, ag) in files.items():
            sums[os.path.basename(cli)] = md5(cli)
            sums[os.path.basename(ag)] = md5(ag)
        summary["md5"] = sums
        with open(os.path.join(out, "md5.txt"), "w") as f:
            for k, v in sums.items():
                f.write(f"{v}  {k}\n")
        verdicts = {}
        for kind, (name, cli, ag) in files.items():
            n = cli_frames(os.path.join(out, f"cli-{name}.json"))
            with open(os.path.join(out, f"agents-{name}.json")) as f:
                n_ag = (json.load(f).get("render") or {}).get("frames")
            summary[f"frames-{name}"] = {"cli": n, "agents": n_ag}
            if not n or n != n_ag:
                raise StepFailed(f"{name}: frame counts cli {n}, agents {n_ag}")
            for label, file, against, strict in (
                (f"cli-vs-agents-{name}", cli, {"against_file": ag}, False),
                (f"cli-vs-project-{name}", cli, {"against_project": projects[kind]}, True),
                (f"agents-vs-project-{name}", ag, {"against_project": projects[kind]}, True),
            ):
                note(f"START compare {label}")
                r = compare(sc, file, against, n, strict, os.path.join(out, f"compare-{label}.json"))
                w = r["worst_psnr"]
                note(f"END compare {label} pass={r['pass']} missing={len(r['missing'])} "
                     f"identical={r['identical_frames']} worst_psnr="
                     f"{(w or {}).get('psnr', 'inf')}@{(w or {}).get('frame')} worst_ssim="
                     f"{(r['worst_ssim'] or {}).get('ssim')} calls={len(r['calls'])}")
                verdicts[label] = {k: r[k] for k in ("pass", "missing", "identical_frames",
                                                     "worst_psnr", "worst_ssim")}
                verdicts[label]["calls"] = len(r["calls"])
                verdicts[label]["call_walls_s"] = [c["wall_s"] for c in r["calls"]]
            ff = ffmpeg_psnr(cli, ag, os.path.join(out, f"cli-vs-agents-{name}-psnr.log"))
            summary[f"ffmpeg-psnr-{name}"] = ff
            note(f"ffmpeg psnr {name}: {ff}")
        summary["verdicts"] = verdicts
        if not all(v["pass"] for v in verdicts.values()):
            status = 1
    except StepFailed as e:
        summary["failed_step"] = str(e)
        note(f"FAILED {e}")
        status = 2
    summary["exit"] = status
    with open(os.path.join(out, "summary.json"), "w") as f:
        json.dump(summary, f, indent=1)
    note(f"summary {os.path.join(out, 'summary.json')} exit={status}")
    return status


if __name__ == "__main__":
    sys.exit(main())
