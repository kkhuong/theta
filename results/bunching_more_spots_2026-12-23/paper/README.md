# Paper: a cheap correction for the bunching effect

`cheap_bunching.pdf` (source `cheap_bunching.tex`) explains and measures the `marginal` bunching method. Working draft,
2026-12-24. Postflop, chip EV, no ante after the flop; folding ranges from 8-max trees with a 1bb BB ante.

Rebuild: `node tables.mjs` (writes the `gen_*.tex` files from the raw results), then `pdflatex cheap_bunching.tex` twice.
The board list in `results/gpu_cloud_bunching_boards` is still to be added.
