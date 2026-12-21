#!/bin/bash
# Builds Theta's guide into pdf/theta_solver.pdf (linked from README.md): "Theta Solver: how it works and how it is
# built" (docs/guide/theta_solver.tex). Needs tectonic (brew install tectonic).
#
#   scripts/build-pdfs.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
command -v tectonic >/dev/null || { echo "build-pdfs: tectonic not found (brew install tectonic)" >&2; exit 1; }
mkdir -p "$ROOT/pdf"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
(cd "$ROOT/docs/guide" && tectonic -X compile theta_solver.tex --outdir "$tmp" >/dev/null)
cp "$tmp/theta_solver.pdf" "$ROOT/pdf/theta_solver.pdf"
ls -la "$ROOT/pdf"
