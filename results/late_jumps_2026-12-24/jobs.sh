#!/usr/bin/env bash
# The job lists: jobs.sh rivers|turns|extras|turns3|flops2|flops3
stacks="12 25 50 97"
rivers="Ks7d2c5hJc QsTs8h3c3d As7s3s9dKs JsJh5d8s2c 6s5h4dKc6h 9s6s5h9d2s Td8d4d2c7h 7s7h2s4sAd"
turns="Ks7d2c5h QsTs8h3c As7s3s9d JsJh5d8s 6s5h4dKc 9s6s5h9d Td8d4d2c 7s7h2s4s"
case $1 in
  rivers) for b in $rivers; do for s in $stacks; do for m in avg g4 16bit low compact; do echo "2way $b $s $m none 600 2"; done; done; done ;;
  turns) for m in avg low g4 16bit compact; do for b in $turns; do for s in $stacks; do echo "2way $b $s $m none 600 2"; done; done; done ;;
  extras) for x in marginal exact lock icm; do for m in avg low; do for b in $turns Kh9h5d2d; do for s in $stacks; do echo "2way $b $s $m $x 600 2"; done; done; done; done ;;
  turns3) for m in avg low 16bit; do for b in $turns; do for s in $stacks; do echo "3way $b $s $m none 600 2"; done; done; done ;;
  # Flops: every flop short and at one more depth (2-way), one depth each (3-way).
  flops2) for m in avg low; do for x in Ks7h2d:12 QsTs8h:12 As7s3s:12 JsJh5d:12 6s5h4d:12 9s6s5h:12 Td8d4d:12 7s7h2s:12 \
            Ks7h2d:50 QsTs8h:25 As7s3s:97 JsJh5d:25 6s5h4d:25 9s6s5h:50 Td8d4d:50 7s7h2s:97; do echo "2way ${x%:*} ${x#*:} $m none 300 5"; done; done ;;
  flops3) for m in avg low; do for x in Td8d4d:12 Ks7h2d:12 As7s3s:50 QsTs8h:25 7s7h2s:25 6s5h4d:25 JsJh5d:50 9s6s5h:12; do echo "3way ${x%:*} ${x#*:} $m none 250 5"; done; done ;;
esac
