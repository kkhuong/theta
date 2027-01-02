"""Publishes finished badugi tables for the app to fetch: published/NAME.zst and published/tables.json in the dataset.

    python3 scripts/badugi/publish_tables.py TABLE=PASSES-AVERAGE ... [--net nets/X]

Each TABLE (3max-10bb, 6max-deep, 2max-20bb) is taken from history/TABLE/PASSES-AVERAGE/strategy.bin (keep_versions.py), under the
name the app knows it by. What tables.json says of others stays. Every file is named with its sha256, packed and not, and the
app takes nothing else. Needs the packages huggingface_hub and zstandard. HF_TOKEN is read and never printed.
"""
import argparse
import hashlib
import json
import pathlib
import tempfile

import zstandard
from huggingface_hub import CommitOperationAdd, HfApi, hf_hub_download
from huggingface_hub.errors import EntryNotFoundError

DATASET = "kkhuong/theta-badugi"
LIST = "published/tables.json"
# What badugi_study shows when nobody names a stack (theta-draw, library.rs: Table::usual) has no stack in its name.
USUAL = {2: "20bb"}


def name_of(table):
    players, stack = table.split("max-")
    usual = USUAL.get(int(players), "deep")
    return f"{players}max.bin" if stack == usual else f"{players}max-{stack}.bin"


def pack(source, to):
    whole, packed = hashlib.sha256(), hashlib.sha256()
    size = 0
    with open(source, "rb") as a, open(to, "wb") as b:
        z = zstandard.ZstdCompressor(level=12, threads=-1).compressobj()
        while block := a.read(1 << 22):
            whole.update(block)
            out = z.compress(block)
            packed.update(out)
            size += b.write(out)
        out = z.flush()
        packed.update(out)
        size += b.write(out)
    return {"bytes": pathlib.Path(source).stat().st_size, "sha256": whole.hexdigest(), "download_bytes": size, "download_sha256": packed.hexdigest()}


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("tables", nargs="*")
    p.add_argument("--net")
    a = p.parse_args()
    api = HfApi()
    try:
        known = json.loads(pathlib.Path(hf_hub_download(DATASET, LIST, repo_type="dataset")).read_text())
    except EntryNotFoundError:  # nothing else: a list that could not be read must not be taken for none
        known = {"version": 1, "files": []}
    files = {f["file"]: f for f in known["files"]}
    with tempfile.TemporaryDirectory() as folder:
        for one in a.tables + ([f"net={a.net}"] if a.net else []):
            table, version = one.split("=")
            if table == "net":
                name, path, about = "draw2.net", f"{version}/net.bin", {"from": version}
            else:
                name, path = name_of(table), f"history/{table}/{version}/strategy.bin"
                stack = table.split("max-")[1]
                about = {"players": int(table.split("max-")[0]), "stack_bb": None if stack == "deep" else int(stack[:-2]), "passes": int(version.split("-")[0]), "from": version}
            source = hf_hub_download(DATASET, path, repo_type="dataset", local_dir=folder)
            # Named by its content, so that a list and its files always fit, whenever either was fetched.
            to = pathlib.Path(folder) / (name + ".zst")
            about = {"file": name, **about, **pack(source, to)}
            about["download"] = f"{name}.{about['download_sha256'][:12]}.zst"
            pathlib.Path(source).unlink()
            files[name] = about
            listed = {"version": 1, "files": sorted(files.values(), key=lambda f: (f.get("players", 99), f.get("stack_bb") or 999))}
            api.create_commit(DATASET, [CommitOperationAdd(f"published/{about['download']}", str(to)), CommitOperationAdd(LIST, json.dumps(listed, indent=1).encode())],
                              repo_type="dataset", commit_message=f"published {name}")
            to.unlink()
            print(name, about["from"], f"{about['download_bytes'] / 1e6:.0f} MB of {about['bytes'] / 1e6:.0f}", flush=True)


if __name__ == "__main__":
    main()
