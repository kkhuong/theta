# Trains the net of `draw_two_net.py` on a graphics card with the lessons of lessons/X for each X of LESSONS, and uploads it
# to nets/NAME, from the net BEGIN of the dataset on if there is one. With COUNTS it first says what more lessons would bring, MINUTES for each count. Then draw 1 is solved with
# the net and graded on LINES lines of each table of SIZES (`grade_draw_one`).
set -u -o pipefail; export DEBIAN_FRONTEND=noninteractive PYTHONUNBUFFERED=1
GRADER=bin/grade_draw_one_cuda
until pip3 install -q --root-user-action=ignore numpy torch huggingface_hub nvidia-cuda-nvrtc-cu12; do sleep 10; done
mkdir -p /w/out && cd /w
until python3 -c "
import os
from huggingface_hub import snapshot_download
what=['bin/draw_two_*.py','$GRADER']+[x for x in ['${BEGIN:-}'] if x]+[f'lessons/{x}/*' for x in '$LESSONS'.split()]+[f'training/{s}max-deep/strategy.bin' for s in '$SIZES'.split()]
snapshot_download('kkhuong/theta-badugi',repo_type='dataset',allow_patterns=what,local_dir='/w')"; do echo "download failed, again"; sleep 20; done
upload() { until python3 -c "
from huggingface_hub import HfApi
HfApi().upload_folder(folder_path='/w/out',path_in_repo='nets/$NAME',repo_id='kkhuong/theta-badugi',repo_type='dataset',commit_message='net $NAME')"; do echo "upload failed, again"; sleep 30; done; }
echo "$PROGRAM_SHA  bin/draw_two_net.py
$GRADER_SHA  $GRADER" | sha256sum -c || { echo "another program than was meant"; exit 3; }
python3 -c "import torch; print(torch.__version__, torch.cuda.get_device_name())"
L=$(for x in $LESSONS; do ls lessons/$x/*.bin; done); failed=0
[ -z "${COUNTS:-}" ] || python3 bin/draw_two_net.py curve $L --counts $COUNTS --minutes $MINUTES 2>&1 | tee out/curve.log || failed=1
python3 bin/draw_two_net.py train out/net.bin $L --minutes $(python3 -c "print(3 * $MINUTES)") ${BEGIN:+--begin $BEGIN} 2>&1 | tee out/train.log || failed=1
[ -s out/net.bin ] || failed=1
upload
if [ $failed = 0 ]; then
  chmod +x $GRADER
  export THETA_CUBECL_RUNTIME=cuda LD_LIBRARY_PATH=$(dirname "$(find / -name 'libnvrtc.so*' -not -path '/proc/*' 2>/dev/null | head -1)")
  for s in $SIZES; do
    $GRADER training/${s}max-deep/strategy.bin $s out/net.bin $LINES 2>&1 | tee out/grade-${s}max.log || failed=1
    upload
  done
fi
[ $failed = 0 ] && echo JOB DONE || echo "THE NET FAILED"
