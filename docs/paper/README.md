# theta paper

`theta.tex` (with `references.bib` and the plot data in `data/`) is a research paper describing theta for the computer
poker research community. Every number in it is listed with its source file in `NUMBERS.md`.

Build (self-contained; the figures are TikZ/pgfplots read from `data/`):

    cd docs/paper && tectonic theta.tex          # writes theta.pdf (tectonic fetches LaTeX packages on first use)

or with a TeX Live installation:

    cd docs/paper && latexmk -pdf theta.tex

`data/`: `turn_srp_*.dat`, `icm_turn_*.dat` are extracted from `results/experiments_2026-12-14/iters_{turn_srp,icm_turn}.tsv`
(columns `iter`, `gap_pct`, repeat 0); `stochastic_turn_srp_800.tsv` is a copy of
`results/stochastic_rounding_2026-12-14/turn_srp_800.tsv`.
