| spot | payoff | storage | iterations | nodes / terminals | units (top, largest) | CPU ms | levels ms | subtree ms | subtree vs CPU | subtree vs levels | n |
|---|---|---|---|---|---|---|---|---|---|---|---|
| river_polar | plain | f32 | 4000 | 9 / 5 | 2 (1, 3) | 0.0012 | 0.0562 | 0.1376 | 0.01x | 0.41x | 3 |
| river | plain | f32 | 1000 | 33 / 21 | 7 (2, 4) | 0.0617 | 0.1359 | 0.0711 | 0.87x | 1.91x | 3 |
| river_big | plain | f32 | 300 | 141 / 93 | 15 (2, 12) | 0.2658 | 0.2430 | 0.1570 | 1.69x | 1.55x | 3 |
| river_wide | plain | f32 | 300 | 33 / 21 | 7 (2, 4) | 0.2027 | 0.3190 | 0.1128 | 1.80x | 2.83x | 3 |
| turn | plain | f32 | 30 | 7089 / 4570 | 250 (11, 49) | 2.3943 | 3.9561 | 2.9848 | 0.80x | 1.33x | 3 |
| river | icm | f32 | 400 | 33 / 21 | 7 (2, 4) | 0.0654 | 0.1238 | 0.0741 | 0.88x | 1.67x | 3 |
| turn | icm | f32 | 30 | 7089 / 4570 | 250 (11, 49) | 2.3127 | 4.0489 | 2.9530 | 0.78x | 1.37x | 3 |
| river | plain | li | 1000 | 33 / 21 | 7 (2, 4) | 0.0651 | 0.1245 | 0.0715 | 0.91x | 1.74x | 3 |
| turn | plain | li | 30 | 7089 / 4570 | 250 (11, 49) | 2.5365 | 3.8860 | 2.6845 | 0.94x | 1.45x | 3 |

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
