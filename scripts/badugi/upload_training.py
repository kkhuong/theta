"""Keeps a badugi training in a private Hugging Face dataset.

    python3 scripts/badugi/upload_training.py FOLDER NAME [--every MINUTES] [--state-every MINUTES]

Uploads strategy.bin, state.bin and a README of FOLDER to training/NAME. With --every it goes on until FOLDER/done
exists. state.bin can be large and every version is kept, so it may go up less often. The token is read from HF_TOKEN and never printed. A dataset that is not private is refused.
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

Private. Trainings of theta-draw (`crates/theta-draw`), one folder each under `training/`:
`strategy.bin` is the strategy so far, `state.bin` everything the training learned, to go on from
(`cargo run --release -p theta-draw --example train_badugi`). The README beside them has the settings and the commit.
"""


def main():
    p = argparse.ArgumentParser()
    p.add_argument("folder", type=pathlib.Path)
    p.add_argument("name")
    p.add_argument("--every", type=float)
    p.add_argument("--state-every", type=float, default=0)
    a = p.parse_args()
    api = HfApi(token=os.environ["HF_TOKEN"])
    if not api.repo_exists(DATASET, repo_type="dataset"):
        api.create_repo(DATASET, repo_type="dataset", private=True)
        api.upload_file(path_or_fileobj=CARD.encode(), path_in_repo="README.md", repo_id=DATASET, repo_type="dataset")
    if not api.repo_info(DATASET, repo_type="dataset").private:
        raise SystemExit(f"{DATASET} is not private: nothing is uploaded")
    sent = state_sent = 0
    while True:
        over = a.every is None or (a.folder / "done").exists()
        strategy = a.folder / "strategy.bin"
        if strategy.exists() and strategy.stat().st_mtime > sent:
            # The strategy is written last, so both files are of one moment unless the next save is under way.
            sent = strategy.stat().st_mtime
            files = ["strategy.bin", "README.md", "log.txt"]
            if over or sent - state_sent >= 60 * a.state_every:
                files.append("state.bin")
                state_sent = sent
            api.upload_folder(folder_path=a.folder, path_in_repo=f"training/{a.name}", repo_id=DATASET, repo_type="dataset",
                              allow_patterns=files,
                              commit_message=f"{a.name}: {(a.folder / 'log.txt').read_text().splitlines()[-1]}")
            print(time.strftime("%H:%M"), "uploaded", flush=True)
        if over:
            return
        time.sleep(60 * a.every)


if __name__ == "__main__":
    main()
