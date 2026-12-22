| spot | payoff | storage | iterations | nodes / terminals | units (top, largest) | CPU ms | levels ms | subtree ms | subtree vs CPU | subtree vs levels | n |
|---|---|---|---|---|---|---|---|---|---|---|---|
| flop | plain | f32 | 6 | 191844 / 106136 | 21464 (1036, 5) | 42.8612 | 90.5511 | 136.9816 | 0.31x | 0.66x | 3 |
| flop | plain | li | 6 | 191844 / 106136 | 21464 (1036, 5) | 46.4456 | 88.9355 | 140.6319 | 0.33x | 0.63x | 3 |
| flop | icm | f32 | 6 | 191844 / 106136 | 21464 (1036, 5) | 39.5813 | 88.5117 | 132.8526 | 0.30x | 0.67x | 3 |

Agreement (mean gain in % of the pot and OOP EV after the same iterations; CPU, then the GPU path):
- flop plain f32 levels: gain 48.2009 vs 48.2008, EV 83.7556 vs 83.7621
- flop plain f32 subtree: gain NaN vs 48.1998, EV NaN vs 83.7605
- flop plain li levels: gain 47.9056 vs 47.9067, EV 184.0790 vs 184.0754
- flop plain li subtree: gain NaN vs 47.8608, EV NaN vs 184.0468
- flop icm f32 levels: gain 0.0897 vs 0.0893, EV 35.2948 vs 35.2947
- flop icm f32 subtree: gain NaN vs 0.0893, EV NaN vs 35.2947
