#!/usr/bin/env bash
# The job lists: jobs.sh rivers|turns|extras
stacks="12 25 50 97"
rivers="Ks7d2c5hJc QsTs8h3c3d As7s3s9dKs JsJh5d8s2c 6s5h4dKc6h 9s6s5h9d2s Td8d4d2c7h 7s7h2s4sAd"
turns="Ks7d2c5h QsTs8h3c As7s3s9d JsJh5d8s 6s5h4dKc 9s6s5h9d Td8d4d2c 7s7h2s4s"
case $1 in
  rivers) for b in $rivers; do for s in $stacks; do for m in avg g4 16bit low compact; do echo "2way $b $s $m none 600 2"; done; done; done ;;
  turns) for m in avg low g4 16bit compact; do for b in $turns; do for s in $stacks; do echo "2way $b $s $m none 600 2"; done; done; done ;;
  extras) for x in marginal exact lock icm; do for m in avg low; do for b in $turns Kh9h5d2d; do for s in $stacks; do echo "2way $b $s $m $x 600 2"; done; done; done; done ;;
esac
