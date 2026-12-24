# The label generator on the GPU: the change to make on branch theta-leafnet3

`realize3::solve_flop_evs3` keeps its own loop (it pauses between iterations). With a `device: &str` argument
(`LEAF3_DEVICE`, default `cpu`, read in `leafnet3_data.rs` and passed on):

```rust
    let mut gpu = match device {
        "gpu" => Some(crate::gpu_multiway_route::start(&game)?.1), // an error, never a silent CPU label run
        _ => None,
    };
    let norm: Vec<Vec<f64>> = (0..3).map(|p| game.norm(p)).collect();
    let mut done = game.iterations;
    while done < max_iterations {
        between();
        match &mut gpu { Some(s) => s.iterate(1)?, None => game.iterate() }
        done += 1;
        if done % every == 0 || done == max_iterations {
            let (ev, gain) = match &mut gpu { Some(s) => s.exploitability(&game, &norm)?, None => game.exploitability() };
            // NaN is an error here (a plain max would read it as 0).
            let worst = crate::gpu_multiway_plan::largest_gain(&ev, &gain)?;
            // exploitability, checks.push((done, ..)) and the target test as now, but never stop on worst == 0.0
        }
    }
    if let Some(mut s) = gpu.take() { s.write_back(&mut game)?; } // frees the GPU's buffers; the hand EVs stay the CPU's f64
```

After the write-back, measure the largest gain once more with the CPU (`game.exploitability()`) and store that number
with the label: it must agree with the last GPU check. A label must never rest on the GPU's word alone, because a GPU
command that fails can leave zeros or old values behind.

One GPU worker at a time: a label tree takes about 3 GB of GPU memory. The hand EVs after the solve and the
check-down game stay on the CPU.
