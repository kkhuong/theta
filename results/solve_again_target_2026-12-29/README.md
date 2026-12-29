# A solve again goes to the spot's own accuracy (2026-12-29)

A nodelock by a call without `accuracy` solved a spot again to 0.5 %, however exact it was. Now it goes to what the spot was last solved to
(`theta-study/src/spots/aim.rs`, docs/USAGE.md "Solved again").

One nodelock (after OOP's check IP checks back 70 % of the time, `fit: scale`) on a spot solved to 0.05 % for each player. Pot 5.5, 37.5 behind, big blind ante of 1 bb,
chip EV, no bunching, f32, CPU, 4 threads of a cloud machine (x86_64), release build, one run each. "Before" is the same call with `accuracy: 0.5` and the street's limit,
which is what a call without one did.

| Spot | Sizes | Solve to 0.05 % | Nodelock before | Nodelock now |
| --- | --- | --- | --- | --- |
| Ks7h2d5c | 33 and 75 %, raise 60 %, cap 3 | 533 it, 3.9 s | 77 it, 0.7 s: 0.239 % on average | 533 it, 3.8 s: 0.037 % |
| Ks7h2d | flop 33 %, then 75 %, raise 60 %, cap 3 | 433 it, 171 s | 62 it, 32 s: 0.399 % | 333 it, 137 s: 0.036 % |

A solve again takes about as long as the solve did: 4 to 5 times as long as before. A call that wants it quick names an `accuracy`.
