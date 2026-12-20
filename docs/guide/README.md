# Theta Solver: how it works and how it is built

`theta_solver.tex` is the guide to Theta Solver for engineers, contributors and players who want to know how it
works. It replaces the research paper (`docs/paper/theta.tex`) and the architecture document
(`docs/architecture/theta_architecture.tex`), both retired on 2026-12-20 and merged into this one (their history is in git).

Build (self-contained; figures are TikZ/pgfplots read from `data/` and `teach_rm.tsv`):

    scripts/build-pdfs.sh      # into pdf/theta_solver.pdf, linked from README.md

It uses tectonic (`brew install tectonic`). A build next to the `.tex` is a local copy and is ignored by git.

- `references.bib`: the bibliography.
- `NUMBERS.md`: the source file of every number carried over from the paper; the guide's appendix lists the rest.
- `teach_numbers.sn`: recomputes the worked example's numbers in Part I (`snake docs/guide/teach_numbers.sn`).
- `data/`: plot data, extracted from `results/` (see NUMBERS.md).
