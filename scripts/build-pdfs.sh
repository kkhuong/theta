#!/bin/bash
# Builds theta's two PDFs into pdf/ (linked from README.md): the architecture document (Part I: layers and crates;
# Part II: how the solver works) and the research paper. Needs tectonic (brew install tectonic).
#
#   scripts/build-pdfs.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
command -v tectonic >/dev/null || { echo "build-pdfs: tectonic not found (brew install tectonic)" >&2; exit 1; }
mkdir -p "$ROOT/pdf"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
(cd "$ROOT/docs/architecture" && tectonic -X compile theta_architecture.tex --outdir "$tmp" >/dev/null)
(cd "$ROOT/docs/paper" && tectonic -X compile theta.tex --outdir "$tmp" >/dev/null)
cp "$tmp/theta_architecture.pdf" "$ROOT/pdf/theta_architecture.pdf"
cp "$tmp/theta.pdf" "$ROOT/pdf/theta_paper.pdf"
ls -la "$ROOT/pdf"
