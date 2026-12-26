# `postflop_solve_multiway` without a `device` is `auto` (2026-12-25, decided by the owner)

Branch `theta-multiway-default-auto`, on theta-tune-every-device. Until now a 3-way solve ran on the CPU unless the call said otherwise, although every other
solve asks `auto`: what `theta tune` timed faster on this machine.

## Who relied on the CPU (written before the change)

| caller | what it relied on | now |
|---|---|---|
| the app's 3-way page | sent nothing for "CPU", its default | "Auto" is its default, as on the 2-way page; "CPU" is sent by name; a choice kept from before stays what it was; "CPU" was kept as nothing, which the page now reads as "Auto" (`multiwaymodel.js`, `settle`) |
| MCP, the CLI, scripts of users | nothing named: the CPU | `auto`. An answer may come from the other device, within the accuracy asked; `run` says which. Fixed iterations and the same bits every time: `device: "cpu"` |
| `postflop_load_multiway` going on from a file | the same default, and no way to say another | `auto`, and a `device` argument as `postflop_load` has; the page's "Solve further" goes on with the device chosen for its solve. A file that is only read (no new iterations) is read on the CPU, as before |
| `THETA_DEVICE` | 3-way solves did not look at it | they do, when the call names no device: who set it to `cpu` keeps the CPU for everything |
| the solve cache | one answer for every value of `THETA_DEVICE` | the variable is in the key where it decides, as for the other solves. a call that names no device now has `auto` in its key: what the cache kept of such calls from before is solved again |
| `theta tune`: the race of thread counts on a 3-way turn | compares answers to the bit on the CPU | names `cpu` |
| `theta tune`: the race of the devices | names each device | unchanged |
| `scripts/device-times.mjs` | names each device | unchanged |
| tests that compare fixed iterations to the bit: goldens, `fgs_depth`, `fine_amounts_more`, `repeat_files`, `repeat_runs`, `saved_files`, the server's `multiway_form` | the CPU | name `cpu` |
| tests that ask for a refusal, a note or a range | no device's answer | unchanged |
| Play, My Hands, reports, exploit tools | make no 3-way solve | unchanged |

On most machines nothing moves: without a measurement `auto` is the CPU, but on NVIDIA (CUDA) from 3,000 decisions, and from 600 after the first 3-way solve of a
run (`docs/DEVICES.md`). An answer now says where it was solved (`run`) also where the call named no device.
