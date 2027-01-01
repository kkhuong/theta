"""Trains one badugi table size on a Runpod processor pod, going on from the private Hugging Face dataset.

    python3 scripts/badugi/runpod_train.py start PLAYERS HOURS [--cpu cpu5c] [--cores 16]   costs money: ask first
    python3 scripts/badugi/runpod_train.py log POD
    python3 scripts/badugi/runpod_train.py stop POD                                         loses what is not uploaded

The pod ends by itself when the work is done, and 90 minutes after HOURS whatever happens. 2027-01-01: cpu5c with 16
cores cost $0.56 an hour and did 59 passes a second of 6-max. Needs RUNPOD_API_KEY, which is never printed, and the
Runpod secret HF_TOKEN_BADUGI, a token that can write to the dataset.
"""
import argparse
import base64
import datetime
import json
import os
import pathlib
import socket
import time
import urllib.error
import urllib.request

V2 = "https://api.runpod.io/v2"
DISK_GB = 90
SPARE_MINUTES = 90


def request(method, path, body=None, **headers):
    data = None if body is None else json.dumps(body).encode()
    head = {"Authorization": "Bearer " + os.environ["RUNPOD_API_KEY"], "Content-Type": "application/json", "User-Agent": "curl/8.5", **headers}
    return urllib.request.Request(V2 + path, method=method, data=data, headers=head)


def call(method, path, body=None):
    try:
        with urllib.request.urlopen(request(method, path, body), timeout=60) as r:
            text = r.read().decode()
            return json.loads(text) if text else {}
    except urllib.error.HTTPError as e:
        raise SystemExit(f"Runpod answered {e.code}: {e.read().decode()[:400]}")


def start(a):
    job = base64.b64encode((pathlib.Path(__file__).parent / "runpod_job.sh").read_bytes()).decode()
    minutes = int(a.hours * 60) + SPARE_MINUTES
    stop = (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(minutes=minutes)).strftime("%Y-%m-%dT%H:%M:%SZ")
    env = {"HF_TOKEN": "{{ RUNPOD_SECRET_HF_TOKEN_BADUGI }}", "PLAYERS": str(a.players), "HOURS": str(a.hours), "THREADS": str(a.cores),
           "BUILD": "v3", "STATE_EVERY": "180", "README": f"From here on trained on a Runpod {a.cpu} pod of {a.cores} cores."}
    pod = call("POST", "/pods", {
        "name": f"badugi-{a.players}max", "image": "python:3.13-slim", "cloud": "SECURE", "disk": DISK_GB, "entrypoint": ["/bin/bash", "-c"],
        "cmd": [f'timeout --kill-after=60 {minutes * 60} bash -c "echo {job} | base64 -d > /root/job.sh; bash /root/job.sh"'],
        "ports": [], "env": env, "restarts": {"policy": "NEVER", "terminateOnExit": True}, "stopAt": stop,
        "cpu": {"id": a.cpu, "vcpuCount": a.cores}})
    print(pod["id"], "stops by", stop)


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
    s = sub.add_parser("start")
    s.add_argument("players", type=int)
    s.add_argument("hours", type=float)
    s.add_argument("--cpu", default="cpu5c")
    s.add_argument("--cores", type=int, default=16)
    s.set_defaults(run=start)
    for name, run in (("log", log), ("stop", lambda a: call("DELETE", f"/pods/{a.pod}"))):
        s = sub.add_parser(name)
        s.add_argument("pod")
        s.set_defaults(run=run)
    a = p.parse_args()
    a.run(a)


if __name__ == "__main__":
    main()
