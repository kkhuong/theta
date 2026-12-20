# theta paper

`theta.tex` (with `references.bib` and the plot data in `data/`) is a research paper describing theta for the computer
poker research community. Every number in it is listed with its source file in `NUMBERS.md`.

Build (self-contained; the figures are TikZ/pgfplots read from `data/`):

    scripts/build-pdfs.sh      # both PDFs into pdf/ (pdf/theta_paper.pdf, pdf/theta_architecture.pdf), linked from README.md

It uses tectonic (`brew install tectonic`; it fetches LaTeX packages on first use). A build next to the `.tex`
(`tectonic theta.tex`, or `latexmk -pdf theta.tex` with TeX Live) is only a local copy and is ignored by git.

`data/`: `turn_srp_*.dat`, `icm_turn_*.dat` are extracted from `results/experiments_2026-12-14/iters_{turn_srp,icm_turn}.tsv`
(columns `iter`, `gap_pct`, repeat 0); `stochastic_turn_srp_800.tsv` is a copy of
`results/stochastic_rounding_2026-12-14/turn_srp_800.tsv`.
