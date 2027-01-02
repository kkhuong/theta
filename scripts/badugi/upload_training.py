"""Keeps a badugi training in a public Hugging Face dataset.

    python3 scripts/badugi/upload_training.py FOLDER NAME [--every MINUTES] [--state-every MINUTES]

Uploads strategy.bin, state.bin and a README of FOLDER to training/NAME. With --every it goes on until FOLDER/done
exists, and an upload that fails is tried again. The Hub keeps every version, so to use little room, once a
training is up its older versions are deleted for good. state.bin can be large and may go up less often. The token is read
from HF_TOKEN and never printed.
"""
import argparse
import os
import pathlib
import subprocess
import time

from huggingface_hub import HfApi

DATASET = "kkhuong/theta-badugi"
CARD = """---
license: other
tags: [poker, badugi]
---
# Theta badugi training

Trainings of theta-draw (`crates/theta-draw`), one folder each under `training/`:
`strategy.bin` is the strategy so far, `state.bin` everything the training learned, to go on from
(`cargo run --release -p theta-draw --example train_badugi`). `game.json` says which game it is, for programs; the
README beside it has the settings and the commit. Passes and time are in `log.txt`, one line a save.

N-max is the players dealt in, N-way those left in a pot after the betting before the first draw.

| Folder | Table | Stacks | Pots |
|---|---|---|---|
| `2max-20bb` | 2-max (heads-up), 8 bets a round | 20 big blinds | 2-way |
| `2max-20bb-4bets` | the first 2-max run, 4 bets a round, in the older file format | 20 big blinds | 2-way |
| `2max-60bb`, `2max-12bb`, `2max-8bb`, `2max-5bb` | 2-max (heads-up), 8 bets a round | as named; 60 stands for every stack of 48 or more | 2-way |
| `3max-deep` | 3-max | 24 big blinds or more | 3-way, and 2-way after a fold, by seat |
| `3max-10bb` and the like | 3-max to 6-max | as named, all equal | as the deep table of that size |
| `4max-deep` | 4-max | 24 big blinds or more | 4-way down to 2-way; 2-way by seat |
| `5max-deep` | 5-max | 24 big blinds or more | 5-way down to 2-way; 2-way by seat |
| `6max-deep` | 6-max | 24 big blinds or more | 6-way down to 2-way; 2-way by seat |

Values are chips: no ICM. Limit 10/20, blinds 5/10, no ante, 4 bets a round unless it says otherwise.
"""


def tidy(api, name):
    """Deletes the older versions of this training's files. What the dataset shows today stays."""
    now = {f.path: f.lfs.sha256 for f in api.list_repo_tree(DATASET, repo_type="dataset", recursive=True) if getattr(f, "lfs", None)}
    old = [f for f in api.list_lfs_files(DATASET, repo_type="dataset")
           if f.filename.startswith(f"training/{name}/") and f.filename in now and not {f.oid, f.file_oid} & set(now.values())]
    if old:
        api.permanently_delete_lfs_files(DATASET, old, repo_type="dataset")


def patiently(what, tries=5):
    """The Hub is sometimes away. The last failure is raised, as nobody must believe that a training is safe when it is not."""
    for left in reversed(range(tries)):
        try:
            return what()
        except Exception as e:
            print(time.strftime("%H:%M"), "failed:", str(e).strip().splitlines()[-1][:200], flush=True)
            if not left:
                raise
            time.sleep(120)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("folder", type=pathlib.Path)
    p.add_argument("name")
    p.add_argument("--every", type=float)
    p.add_argument("--state-every", type=float, default=0)
    a = p.parse_args()
    api = HfApi(token=os.environ["HF_TOKEN"])
    if not api.repo_exists(DATASET, repo_type="dataset"):
        api.create_repo(DATASET, repo_type="dataset")
    api.upload_file(path_or_fileobj=CARD.encode(), path_in_repo="README.md", repo_id=DATASET, repo_type="dataset", commit_message="front page")
    sent = state_sent = 0
    while True:
        over = a.every is None or (a.folder / "done").exists()
        strategy, state = a.folder / "strategy.bin", a.folder / "state.bin"
        news = strategy.exists() and strategy.stat().st_mtime > sent
        # At the end the state goes up whatever went before: the last strategy may have gone without it.
        last_state = over and state.exists() and state.stat().st_mtime > state_sent
        if news or last_state:
            # The strategy is written last, so both files are of one moment unless the next save is under way.
            sent = strategy.stat().st_mtime if strategy.exists() else sent
            files = ["strategy.bin", "README.md", "game.json", "log.txt"]
            if last_state or over or sent - state_sent >= 60 * a.state_every:
                files.append("state.bin")
                state_sent = max(sent, state.stat().st_mtime if state.exists() else 0)
            patiently(lambda: api.upload_folder(
                folder_path=a.folder, path_in_repo=f"training/{a.name}", repo_id=DATASET, repo_type="dataset", allow_patterns=files,
                commit_message=f"{a.name}: {(a.folder / 'log.txt').read_text().splitlines()[-1]}"))
            patiently(lambda: tidy(api, a.name))
            print(time.strftime("%H:%M"), "uploaded", flush=True)
        if over:
            return
        # A save or the end of a training is seen at once: nothing waits on a machine that may go, and a rented one costs money.
        wait_until = time.time() + 60 * a.every
        while not (a.folder / "done").exists():
            new = strategy.exists() and strategy.stat().st_mtime > sent
            if new and (sent == 0 or time.time() > wait_until - 300):
                break
            time.sleep(10)


if __name__ == "__main__":
    main()
