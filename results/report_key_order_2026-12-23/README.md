# postflop_report: the WHY parts keep their order (2026-12-23, branch theta-cloud-fixes-1223)

`postflop_report` summed the parts of the WHY split in a `HashMap`, so their key order changed from run to run and its golden
differed by key order alone. They are now kept in a list, in the order the lines give them (`crates/theta-study/src/postflop.rs`).

## Independent review (2026-12-23)

Reviewed at d9c38ccc8 by a session that did not write it. **No bugs found; no code changed.**

- **Golden:** the old and the new `postflop_report.json` parse to equal values; only the key order differs.
- **The test can fail:** it compares 20 runs of the aggregate and the order itself; nine keys in a `HashMap` come out in the listed
  order about once in 360,000 runs.
- The other maps in that function are only looked up by key, in the order of a separate list.
- Pure Rust in theta-study, no GPU code: the same on every platform and feature set. No Mac check owed.

**Merge conflict with the zero-reach fix.** `theta-zero-reach-cubecl-fix` (at 2359bb3fa) re-recorded the same golden with new
values. The resolution is ready: `postflop_report.after_zero_reach.json` here has that branch's values (equal when parsed) in this
branch's key order, and the golden test passes with it on a trial merge of the two. From theta/:

```
cp results/report_key_order_2026-12-23/postflop_report.after_zero_reach.json crates/theta-api/tests/golden/expected/postflop_report.json
```

If that branch's golden changes again first, take its file and re-record the order with
`GOLDEN_UPDATE=1 GOLDEN_FILTER=postflop_report cargo test --profile fast-test -p theta-api --test golden_api`, then check that the
parsed values did not change.

Tests (Linux, `fast-test`): theta-study `postflop` 8 of 8, `golden_api` for `postflop_report` pass, `check-arch.sh` 0 violations,
`check-docs.sh` complete.
