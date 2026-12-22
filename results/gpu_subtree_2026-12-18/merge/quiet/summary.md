| spot | payoff | storage | iterations | nodes / terminals | units (top, largest) | CPU ms | levels ms | subtree ms | subtree vs CPU | subtree vs levels | n |
|---|---|---|---|---|---|---|---|---|---|---|---|
| river_polar | plain | f32 | 4000 | 9 / 5 | 2 (1, 3) | 0.0012 | 0.0563 | 0.1326 | 0.01x | 0.42x | 3 |
| river | plain | f32 | 1000 | 33 / 21 | 7 (2, 4) | 0.0616 | 0.1159 | 0.0795 | 0.77x | 1.46x | 3 |
| river_big | plain | f32 | 300 | 141 / 93 | 15 (2, 12) | 0.2680 | 0.1703 | 0.1681 | 1.59x | 1.01x | 3 |
| river_wide | plain | f32 | 300 | 33 / 21 | 7 (2, 4) | 0.2018 | 0.2665 | 0.1344 | 1.50x | 1.98x | 3 |
| turn | plain | f32 | 30 | 7089 / 4570 | 250 (11, 49) | 2.3657 | 3.9145 | 3.2681 | 0.72x | 1.20x | 3 |
| river | icm | f32 | 400 | 33 / 21 | 7 (2, 4) | 0.0656 | 0.1234 | 0.0779 | 0.84x | 1.58x | 3 |
| turn | icm | f32 | 30 | 7089 / 4570 | 250 (11, 49) | 2.4921 | 3.9236 | 3.2419 | 0.77x | 1.21x | 3 |
| river | plain | li | 1000 | 33 / 21 | 7 (2, 4) | 0.0654 | 0.1161 | 0.0719 | 0.91x | 1.61x | 3 |
| turn | plain | li | 30 | 7089 / 4570 | 250 (11, 49) | 2.5328 | 3.8009 | 3.0435 | 0.83x | 1.25x | 3 |

Agreement (mean gain in % of the pot and OOP EV after the same iterations; CPU, then the GPU path):
- river_polar plain f32 levels: gain 0.0081 vs 0.0081, EV 64.2857 vs 64.2857
- river_polar plain f32 subtree: gain NaN vs 0.0081, EV NaN vs 64.2857
- river plain f32 levels: gain 0.0016 vs 0.0016, EV 378.6588 vs 378.6588
- river plain f32 subtree: gain NaN vs 0.0016, EV NaN vs 378.6589
- river_big plain f32 levels: gain 0.0417 vs 0.0417, EV 377.8926 vs 377.8926
- river_big plain f32 subtree: gain NaN vs 0.0417, EV NaN vs 377.8926
- river_wide plain f32 levels: gain 0.0315 vs 0.0315, EV 467.8655 vs 467.8655
- river_wide plain f32 subtree: gain NaN vs 0.0315, EV NaN vs 467.8655
- turn plain f32 levels: gain 2.3200 vs 2.3184, EV 312.2869 vs 312.2884
- turn plain f32 subtree: gain NaN vs 2.3197, EV NaN vs 312.2883
- river icm f32 levels: gain 0.0000 vs 0.0000, EV 34.7866 vs 34.7866
- river icm f32 subtree: gain NaN vs 0.0000, EV NaN vs 34.7866
- turn icm f32 levels: gain 0.0077 vs 0.0077, EV 34.4779 vs 34.4779
- turn icm f32 subtree: gain NaN vs 0.0077, EV NaN vs 34.4780
- river plain li levels: gain 0.0065 vs 0.0053, EV 378.6600 vs 378.6608
- river plain li subtree: gain NaN vs 0.0063, EV NaN vs 378.6603
- turn plain li levels: gain 4.6329 vs 4.5118, EV 314.2553 vs 314.3625
- turn plain li subtree: gain NaN vs 4.6311, EV NaN vs 314.2680
