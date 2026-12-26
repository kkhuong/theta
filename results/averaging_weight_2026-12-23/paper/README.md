# Paper: a heavier average for postflop solving

`heavier_average.pdf` (source `heavier_average.tex`) explains and measures averaging weights $t^3$ and $t^4$ against $t^2$. 2026-12-24.
Two players in the pot, chip EV, no ante.

Rebuild: `node tables.mjs` (writes the `gen_*.tex` files from the raw results), then `pdflatex heavier_average.tex` twice.
