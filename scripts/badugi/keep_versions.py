"""Keeps every version of the badugi trainings in the Hugging Face dataset, where a training itself shows only its newest.

    python3 scripts/badugi/keep_versions.py [--every MINUTES] [--states TABLE ...]

Copies training/TABLE/strategy.bin to history/TABLE/PASSES-AVERAGE/ with its game.json, once for each number of passes; nothing
is sent, the Hub copies it. AVERAGE says how much pass t counts in the strategy: t1, t4, or one and then the other. state.bin, to go on from, is ten times as
large: it is kept for a table in --states, or for every one with --states all. HF_TOKEN is read and never printed.
"""
import argparse
import json
import os
import re
import time
import urllib.error
import urllib.request

from huggingface_hub import CommitOperationAdd, CommitOperationCopy, HfApi

DATASET = "kkhuong/theta-badugi"
BUCKETS = 0x7D778900C1AAF66C
PLAIN = f"https://huggingface.co/datasets/{DATASET}/resolve/"
# From this many passes on a table was averaged otherwise than by t. Tables not named here: by t alone.
CHANGED = {
    "3max-6bb": [(2365160, "t4")], "3max-10bb": [(53060, "t4"), (1484900, "t1")], "4max-10bb": [(0, "t4"), (854580, "t1")],
    **dict.fromkeys(("4max-15bb", "4max-20bb", "4max-6bb", "5max-6bb"), [(0, "t4")]),
    "3max-15bb": [(0, "t4"), (775520, "t1")], "3max-20bb": [(0, "t4"), (712620, "t1")],
}


def average(table, passes, now=None):
    """Each way of averaging so far, as in t1-then-t4. `now`: what the trainer said itself, as it does since 2027-01-02."""
    ways = ["t1"]
    for since, way in CHANGED.get(table, []):
        if passes > since:
            ways = ways * (since > 0) + [way]
    if now and now != ways[-1]:
        ways.append(now)
    return "-then-".join(ways)


def read(path, revision, **headers):
    """Of a file, or what `Range` asks of it. Asked too often, the Hub wants a moment's rest."""
    ask = urllib.request.Request(PLAIN + revision + "/" + path, headers={"Authorization": "Bearer " + os.environ["HF_TOKEN"], **headers})
    for rest in (10, 30, 90, 0):
        try:
            with urllib.request.urlopen(ask, timeout=60) as r:
                return r.read()
        except urllib.error.HTTPError as e:
            if e.code != 429 or not rest:
                raise
            time.sleep(rest)


def passes_in(path, revision):
    """Passes of a strategy or a training's state, each of which may be older than the game.json beside it. They follow the print of the hand buckets,
    the batch and the draws sampled (theta-draw, table/file.rs)."""
    head = read(path, revision, Range="bytes=0-300000")
    at = head.find(BUCKETS.to_bytes(8, "little"))
    return int.from_bytes(head[at + 24:at + 32], "little") if at > 0 else None


def keep(api, states, known):
    """`known`: what was read before, by the file's content."""
    def once(path, what):
        if (path, files[path]) not in known:
            known[path, files[path]] = what()
        return known[path, files[path]]

    revision = api.dataset_info(DATASET).sha
    files = {f.path: f.blob_id for f in api.list_repo_tree(DATASET, repo_type="dataset", recursive=True, revision=revision) if hasattr(f, "size")}
    work, abouts = [], {}
    for strategy in sorted(f for f in files if re.fullmatch(r"training/[^/]+/strategy\.bin", f)):
        folder = strategy.rsplit("/", 1)[0]
        table = folder.split("/")[1]
        if f"{folder}/game.json" not in files:
            continue
        game = once(f"{folder}/game.json", lambda: json.loads(read(f"{folder}/game.json", revision)))
        if "passes" not in game:
            continue
        names = ["strategy.bin"] + ["state.bin"] * (table in states or "all" in states)
        kept = [(n, once(f"{folder}/{n}", lambda: passes_in(f"{folder}/{n}", revision))) for n in names if f"{folder}/{n}" in files]
        for name, passes in kept:
            if passes is None:
                print("no passes found in", folder, name, flush=True)
                continue
            way = average(table, passes, game.get("average_now"))
            to = f"history/{table}/{passes}-{way}"
            if f"{to}/{name}" in files:
                continue
            about = {**game, "passes": passes, "average": way}
            work.append(CommitOperationCopy(f"{folder}/{name}", f"{to}/{name}", src_revision=revision))
            abouts[f"{to}/game.json"] = json.dumps(about).encode()
            print(time.strftime("%H:%M"), "kept", to, name, flush=True)
    if work:
        work += [CommitOperationAdd(path, about) for path, about in abouts.items()]
        api.create_commit(DATASET, work, repo_type="dataset", commit_message="versions kept", parent_commit=None)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--every", type=float)
    p.add_argument("--states", nargs="*", default=[])
    a = p.parse_args()
    known = {}
    while True:
        try:
            keep(HfApi(), a.states, known)
        except Exception as e:  # the Hub is sometimes away: the next turn tries again
            if a.every is None:
                raise
            print("not kept, again:", type(e).__name__, str(e)[:200], flush=True)
        if a.every is None:
            return
        time.sleep(60 * a.every)


if __name__ == "__main__":
    main()
