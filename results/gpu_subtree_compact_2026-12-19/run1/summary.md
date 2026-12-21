| spot | payoff | storage | iterations | nodes / terminals | units (top, largest) | CPU ms | levels ms | subtree ms | subtree vs CPU | subtree vs levels | n |
|---|---|---|---|---|---|---|---|---|---|---|---|
| river | plain | compact | 1000 | 33 / 21 | 7 (2, 4) | 0.1058 | 0.1602 | 0.0741 | 1.43x | 2.16x | 3 |
| river_big | plain | compact | 300 | 141 / 93 | 15 (2, 12) | 0.4312 | 0.2862 | 0.1726 | 2.50x | 1.66x | 3 |
| turn | plain | compact | 30 | 7089 / 4570 | 250 (11, 49) | 4.5770 | 4.1420 | 3.3442 | 1.37x | 1.24x | 3 |
| flop | plain | compact | 6 | 191844 / 106136 | 21464 (1036, 5) | 68.5007 | 91.7072 | 146.0846 | 0.47x | 0.63x | 3 |
| river | plain | li | 1000 | 33 / 21 | 7 (2, 4) | 0.0771 | 0.1333 | 0.0679 | 1.14x | 1.96x | 3 |
| turn | plain | li | 30 | 7089 / 4570 | 250 (11, 49) | 3.1254 | 3.8467 | 2.9910 | 1.04x | 1.29x | 3 |

Agreement (mean gain in % of the pot and OOP EV after the same iterations; CPU, then the GPU path):
- river plain compact levels: gain 0.0158 vs 0.0115, EV 378.6599 vs 378.6624
- river plain compact subtree: gain NaN vs 0.0154, EV NaN vs 378.6605
- river_big plain compact levels: gain 0.0933 vs 0.0911, EV 377.8544 vs 377.8186
- river_big plain compact subtree: gain NaN vs 0.0732, EV NaN vs 377.8186
- turn plain compact levels: gain 10.0405 vs 5.0786, EV 307.2762 vs 313.5078
- turn plain compact subtree: gain NaN vs 7.8520, EV NaN vs 310.3964
- flop plain compact levels: gain 47.9083 vs 47.9468, EV 184.0552 vs 184.0341
- flop plain compact subtree: gain NaN vs 47.8699, EV NaN vs 184.0357
- river plain li levels: gain 0.0065 vs 0.0053, EV 378.6600 vs 378.6608
- river plain li subtree: gain NaN vs 0.0063, EV NaN vs 378.6603
- turn plain li levels: gain 4.6329 vs 4.5118, EV 314.2553 vs 314.3625
- turn plain li subtree: gain NaN vs 4.6311, EV NaN vs 314.2680
