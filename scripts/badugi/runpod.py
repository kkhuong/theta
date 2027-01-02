"""Badugi work on a rented Runpod machine, which reads from and writes to the Hugging Face dataset.

    python3 scripts/badugi/runpod.py train PLAYERS HOURS [--stack 10] [--cpu cpu5c] [--cores 16]   costs money: ask first
    python3 scripts/badugi/runpod.py solve NAME HOURS [--gpu ID]                      the same: answers lessons/NAME
    python3 scripts/badugi/runpod.py lessons NAME HOURS PROGRAM [--sizes 3 4 5 6] [--seed 1] [--net nets/X/net.bin]   the same: makes lessons/NAME
    python3 scripts/badugi/runpod.py net NAME MINUTES GRADER [--lessons X Y] [--counts 12000 25000] [--begin nets/X/net.bin]    the same: a net, by default from lessons/NAME
    python3 scripts/badugi/runpod.py log POD
    python3 scripts/badugi/runpod.py stop POD                                         loses what is not uploaded

A machine ends by itself when the work is done, and some time after HOURS whatever happens. 2027-01-01: cpu5c with 16
cores cost $0.56 an hour and did 59 passes a second of 6-max. Needs RUNPOD_API_KEY, which is never printed, and the
Runpod secret HF_TOKEN_BADUGI, a token that can write to the dataset.
"""
import argparse
import base64
import datetime
import hashlib
import json
import os
import pathlib
import socket
import time
import urllib.error
import urllib.request

V2 = "https://api.runpod.io/v2"
GRAPHQL = "https://api.runpod.io/graphql"
DISK_GB = 90
# Machines that did 4 passes a second where others do 100 to 200 (2027-01-02, twice; why is not known).
SLOW = ("9575F",)


def request(method, path, body=None, **headers):
    data = None if body is None else json.dumps(body).encode()
    head = {"Authorization": "Bearer " + os.environ["RUNPOD_API_KEY"], "Content-Type": "application/json", "User-Agent": "curl/8.5", **headers}
    return urllib.request.Request(path if path.startswith("https:") else V2 + path, method=method, data=data, headers=head)


def call(method, path, body=None):
    try:
        with urllib.request.urlopen(request(method, path, body), timeout=60) as r:
            text = r.read().decode()
            return json.loads(text) if text else {}
    except urllib.error.HTTPError as e:
        raise SystemExit(f"Runpod answered {e.code}: {e.read().decode()[:400]}")


def processor(pod):
    """What the machine of `pod` is, once it is known."""
    query = {"query": f'{{pod(input:{{podId:"{pod}"}}){{machine{{cpuType{{id}}}}}}}}'}
    for _ in range(20):
        try:
            pod_is = call("POST", GRAPHQL, query)["data"]["pod"] or {}
        except (SystemExit, OSError, KeyError, TypeError):  # the machine runs all the same
            pod_is = {}
        kind = ((pod_is.get("machine") or {}).get("cpuType") or {}).get("id")
        if kind:
            return kind
        time.sleep(3)
    return "unknown"


def launch(name, script, hours, spare_minutes, hardware, env, tries=4):
    """Starts `script` of this folder on a machine that stops `spare_minutes` after `hours` at the latest."""
    job = base64.b64encode((pathlib.Path(__file__).parent / script).read_bytes()).decode()
    minutes = int(hours * 60) + spare_minutes
    stop = (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(minutes=minutes)).strftime("%Y-%m-%dT%H:%M:%SZ")
    pod = call("POST", "/pods", {
        "name": name, "image": "python:3.13-slim", "cloud": "SECURE", "disk": DISK_GB, "entrypoint": ["/bin/bash", "-c"],
        "cmd": [f'timeout --kill-after=60 {minutes * 60} bash -c "echo {job} | base64 -d > /root/job.sh; bash /root/job.sh"'],
        "ports": [], "env": {"HF_TOKEN": "{{ RUNPOD_SECRET_HF_TOKEN_BADUGI }}", "HOURS": str(hours), **env},
        "restarts": {"policy": "NEVER", "terminateOnExit": True}, "stopAt": stop, **hardware})
    print(pod["id"], "stops by", stop, flush=True)  # first of all: what it takes to stop it
    kind = processor(pod["id"]) if "cpu" in hardware else ""
    if any(x in kind for x in SLOW):
        call("DELETE", f"/pods/{pod['id']}")
        print("given back, slow:", kind, flush=True)
        if tries < 2:
            raise SystemExit(f"only slow machines are to be had ({kind})")
        time.sleep(20)
        return launch(name, script, hours, spare_minutes, hardware, env, tries - 1)
    print(kind)


def train(a):
    launch(f"badugi-{a.players}max-{a.stack or 'deep'}", "runpod_train.sh", a.hours, 90, {"cpu": {"id": a.cpu, "vcpuCount": a.cores}},
           {"PLAYERS": str(a.players), "STACK": str(a.stack or ""), "THREADS": str(a.cores), "BUILD": "v3",
            "README": f"From here on trained on a Runpod {a.cpu} pod of {a.cores} cores."})


def solve(a):
    launch(f"badugi-{a.name}", "runpod_solve.sh", a.hours, 30, {"gpu": {"id": a.gpu, "count": 1}},
           {"NAME": a.name, "PROGRAM_SHA": hashlib.sha256((pathlib.Path(__file__).parent / "draw_two_gpu.py").read_bytes()).hexdigest()})


def lessons(a):
    """PROGRAM is the example `draw_two_lessons` built with gpu-cubecl-cuda, as uploaded to bin/draw_two_lessons_cuda."""
    launch(f"badugi-{a.name}", "runpod_lessons.sh", a.hours, 45, {"gpu": {"id": a.gpu, "count": 1}},
           {"NAME": a.name, "SIZES": " ".join(map(str, a.sizes)), "SEED": str(a.seed), "NET": a.net,
            "PROGRAM_SHA": hashlib.sha256(pathlib.Path(a.program).read_bytes()).hexdigest()})


def net(a):
    """Put draw_two_gpu.py and draw_two_net.py in bin/ first, and GRADER (`grade_draw_one`) as bin/grade_draw_one_cuda."""
    hours = (20 + a.minutes * (3 + len(a.counts)) + 2.5 * a.lines * len(a.sizes)) / 60
    launch(f"badugi-net-{a.name}", "runpod_net.sh", hours, 20, {"gpu": {"id": a.gpu, "count": 1}},
           {"NAME": a.name, "LESSONS": " ".join(a.lessons or [a.name]), "BEGIN": a.begin, "MINUTES": str(a.minutes),
            "COUNTS": " ".join(map(str, a.counts)), "LINES": str(a.lines),
            "SIZES": " ".join(map(str, a.sizes)), "GRADER_SHA": hashlib.sha256(pathlib.Path(a.grader).read_bytes()).hexdigest(),
            "PROGRAM_SHA": hashlib.sha256((pathlib.Path(__file__).parent / "draw_two_net.py").read_bytes()).hexdigest()})


def log(a):
    end = time.time() + 8
    try:
        with urllib.request.urlopen(request("GET", f"/pods/{a.pod}/logs", Accept="text/event-stream"), timeout=8) as r:
            for line in r:
                if line.startswith(b"data: "):
                    d = json.loads(line[6:])
                    if d["source"] == "container":
                        print(d["ts"][11:19], d["line"])
                if time.time() > end:
                    return
    except (socket.timeout, TimeoutError):
        pass


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(required=True)
    s = sub.add_parser("train")
    s.add_argument("players", type=int)
    s.add_argument("hours", type=float)
    s.add_argument("--stack", type=int, help="big blinds each; without it deep")
    s.add_argument("--cpu", default="cpu5c")
    s.add_argument("--cores", type=int, default=16)
    s.set_defaults(run=train)
    s = sub.add_parser("solve")
    s.add_argument("name")
    s.add_argument("hours", type=float)
    s.add_argument("--gpu", default="NVIDIA GeForce RTX 4090")
    s.set_defaults(run=solve)
    s = sub.add_parser("lessons")
    s.add_argument("name")
    s.add_argument("hours", type=float)
    s.add_argument("program")
    s.add_argument("--sizes", type=int, nargs="+", default=[3, 4, 5, 6])
    s.add_argument("--seed", type=int, default=1)
    s.add_argument("--net", default="", help="of the dataset: the spots are those it is asked about")
    s.add_argument("--gpu", default="NVIDIA GeForce RTX 4090")
    s.set_defaults(run=lessons)
    s = sub.add_parser("net")
    s.add_argument("name")
    s.add_argument("minutes", type=float)
    s.add_argument("grader")
    s.add_argument("--sizes", type=int, nargs="+", default=[3, 6])
    s.add_argument("--lines", type=int, default=12)
    s.add_argument("--lessons", nargs="+", help="folders of lessons/, by default NAME")
    s.add_argument("--counts", type=int, nargs="*", default=[])
    s.add_argument("--begin", default="", help="a net of the dataset to go on from")
    s.add_argument("--gpu", default="NVIDIA GeForce RTX 4090")
    s.set_defaults(run=net)
    for name, run in (("log", log), ("stop", lambda a: call("DELETE", f"/pods/{a.pod}"))):
        s = sub.add_parser(name)
        s.add_argument("pod")
        s.set_defaults(run=run)
    a = p.parse_args()
    a.run(a)


if __name__ == "__main__":
    main()
