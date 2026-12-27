# theta-ledger: the shared spot ledger

Old generator (`leafnet_data`): its lines are refused by the trainers; use `theta datagen`, whose blocks and slots need no ledger.

Which spot numbers of which leaf-net dataset are claimed, done, failed or skipped, so several machines split the
data work without duplicates or gaps (the owner, 2026-12-21). Usage: docs/USAGE.md section 20. Std + serde only.

## Design

- **Storage: one append-only JSON-lines log, replayed into a state** (`ledger.rs`), not SQLite. A pod and the Mac need
  no C library or schema; the file is text (`less`, `grep`, concatenate two); a crash can only tear the last line (readers
  stop at the last newline, the next writer cuts the torn tail off under the lock); every step is one lock, replay of
  what others appended, decision, one `write`. A lease is one short line per block and a finished spot one line, so a
  million spots are about 80 MB; `compact` rewrites the log in place as a snapshot (finished spots as ranges; a generation
  number in the header makes other open handles replay).
- **Multi-process on one machine:** an exclusive `flock` (`File::lock`) around each step; claims are `fsync`ed, finished
  spots are not (a lost `done` only means reconcile finds the line in the output file).
- **Numbers:** a claim takes the lowest free numbers of the dataset: reclaimed gaps first, then fresh ones. Free = not
  done, failed, skipped, excluded, or under an unexpired lease. Everything is kept as ranges.
- **Leases expire by the clock** (`until`, unix seconds, from the claimant's clock; machines that share a ledger file
  share a clock; pods do not touch the file). Workers renew with a heartbeat thread, so a dead process stops renewing.
- **Label versions:** a dataset may carry an opaque version string (leases record it); reconcile reads each line's version
  from a field (`--ver-key`, default `label_version`), keeps same-number-different-version lines apart from plain
  duplicates and does not mark stale-version lines done (USAGE section 20).
- **Pods: no service, no ports.** `assign` records a long lease for a block before launch; the pod gets
  `LEDGER_RANGE=a..b` and writes JSONL as always; `reconcile` on retrieval marks what came back done, finds duplicates
  and gaps; unfinished numbers return when the lease expires or on `release`.

## Hooking a generator (what leafnet_data.rs has)

    let mut feed = theta_ledger::Feed::from_env("hu", offset as u64, Path::new(&out_path), "n")?.map(|f| f.with_limit(count as u64));
    let mut slice = (start..offset + count * workers).step_by(workers);    // the old numbering, unchanged
    loop {
        let next = match feed.as_mut() { Some(f) => f.next_spot().map(|n| n as usize), None => slice.next() };
        let Some(n) = next else { break };
        ...
        // after each result:  f.failed(n, why) | f.skipped(n, why) | f.done(n)

`Feed` is dropped at the end of `main`, which releases the unfinished numbers of a clean stop.

## Patch note for `leafnet3_data.rs` (branch theta-leafnet3; apply once it is on main)

1. `crates/theta-api/Cargo.toml` already has `theta-ledger` under `[dev-dependencies]` (from this branch).
2. After `let start = offset + worker + done * workers;` replace the `for n in (start..offset + count * workers).step_by(workers) {` line with

```rust
    let mut feed = theta_ledger::Feed::from_env("three", offset as u64, std::path::Path::new(&out_path), "n").unwrap_or_else(|e| panic!("{e}"));
    feed = feed.map(|f| f.with_limit(count as u64));
    let mut slice = (start..offset + count * workers).step_by(workers);
    loop {
        let next = match feed.as_mut() { Some(f) => f.next_spot().map(|n| n as usize), None => slice.next() };
        let Some(n) = next else { break };
```

3. At the two `"skipped"` writes (over `LEAF3_MAX_MB`, and the solver error) add before `continue`:
   `if let Some(f) = feed.as_mut() { f.skipped(n as u64, "over LEAF3_MAX_MB"); }` (second: `f.skipped(n as u64, &e)`).
4. After the final `file.flush().ok();` add `if let Some(f) = feed.as_mut() { f.done(n as u64); }`.
5. `estimate_only` mode: leave the feed off (do not set `LEDGER`).

Reconcile reads its `"skipped":` lines as skipped spots; a real solve of the same number (another worker, a larger memory
cap) beats a skipped line.

## Tests

`cargo test --profile fast-test -p theta-ledger`: claim / expiry / reclaim / done / failed / skipped / release,
compaction, a torn line, reconcile with duplicates and gaps, the worker feed (heartbeat keeps a lease while the worker
"works"), six processes claiming 600 numbers (none twice, none missing), and a worker killed mid-block whose lease
expires and whose unfinished numbers are reclaimed. The workers are the test binary run again on one test: no solver.
