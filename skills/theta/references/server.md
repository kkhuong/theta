# Long solves: the local server

`theta-website http` offers the same operations at http://127.0.0.1:8787, keeps solved spots open between calls, and runs long solves as jobs. It also serves Theta's app at that
address. See whether one runs already before you start it:

```sh
curl -s http://127.0.0.1:8787/api/server | jq -c '{version}'
# gives: version
```

Start it in the background, with a folder for its files, and stop it when you are done if you started it:

```text
THETA_NO_UPDATE_CHECK=1 theta-website http --root ~/theta
```

Is the port taken by something else? Add `--addr 127.0.0.1:8790`. It listens on this computer only. Without `THETA_NO_UPDATE_CHECK=1` it asks now and then whether there is a newer Theta; nothing else goes out.

## A job: start, watch, stop

```sh
api=http://127.0.0.1:8787/api
cat > turn.json <<'JSON'
{"board": "Qs7d2c5h", "pot": 600, "stack": 2700, "oop_range": "QJs, 77, 55, A5s, 86s, KTs", "ip_range": "AQ, KQ, TT, 99, AK, 98s",
 "bets": {"turn": {"bet": "33, 75"}, "river": {"bet": "75"}}, "handle": "turn", "save": "turn.theta",
 "small_blind": 50, "big_blind": 100, "ante": 100, "ante_type": "bb_blind_first"}
JSON
job=$(curl -s $api/jobs/postflop_solve -d @turn.json | jq .job)
curl -s $api/jobs/$job | jq -c '{state, status: .progress.status, error}'
# gives: state progress
until [ "$(curl -s $api/jobs/$job | jq -r .state)" != running ]; do sleep 1; done
curl -s $api/jobs/$job | jq -r '.text // .error'
curl -s $api/jobs/$job | jq -c '.result.run | {converged, cancelled}'
# gives: result.run.converged result.run.cancelled
curl -s -X POST $api/jobs/$job/cancel > /dev/null
curl -s $api/postflop_node -d '{"handle": "turn", "line": "check"}' | jq -r .text
```

- Every operation takes `/api/NAME` (answer at once) or `/api/jobs/NAME` (in the background). Answers are `{"result": .., "text": ..}` or `{"error": .., "fix": ..}`.
- Watch now and then and tell the player how far it is; don't poll in a tight loop.
- **Stop**: `POST /api/jobs/N/cancel`. It stops at the next check, which can take half a minute on a large flop. A stopped solve says `done` all the same, with what it had: look at
  `converged` before you use it. Some jobs show no progress while they run (three players): go by the estimate.
- File names are inside the server's folder. The command line, in contrast, goes by the folder you are in.

## Save and open

- `save` with a solve, or `postflop_save` for an open spot; the ending is `.theta`. The player can open the file in the app too.
- Open: `postflop_load` (a handle), `postflop_node` with `file` (only to read), `load` for before the flop, `postflop_load_multiway` for three players.
- The same question again is answered from a cache at once (`cached`).
- `postflop_close` frees an open spot's memory.

```sh
api=http://127.0.0.1:8787/api
curl -s $api/postflop_load -d '{"file": "turn.theta", "handle": "again"}' | jq -r .text
curl -s $api/postflop_close -d '{"handle": "again"}' | jq -r .text
```

## MCP

`theta-website mcp --root DIR` offers the same operations as tools. A tool call returns when it is done: no progress, no stop. Use it for quick questions, and the server above for
long ones. The list of tools with all their arguments is large, so where you have a shell, the command line is lighter.
