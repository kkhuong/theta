# Answers the spots of lessons/NAME (spots.bin) of the private dataset on a graphics card, for HOURS or until all are
# done, and uploads solved.bin every half hour and at the end.
set -u; export DEBIAN_FRONTEND=noninteractive
PROGRAM=bin/draw_two_gpu.py
until pip3 install -q --root-user-action=ignore numpy torch huggingface_hub; do sleep 10; done
mkdir -p /w && cd /w
until python3 -c "
import os
from huggingface_hub import snapshot_download
snapshot_download('kkhuong/theta-badugi',repo_type='dataset',allow_patterns=['bin/draw_two_gpu.py','lessons/draw2-check/*',f'lessons/{os.environ[\"NAME\"]}/*'],local_dir='/w')"; do echo "download failed, again"; sleep 20; done
upload() { python3 -c "
import os
from huggingface_hub import HfApi
n=os.environ['NAME']
HfApi().upload_folder(folder_path=f'/w/lessons/{n}',path_in_repo=f'lessons/{n}',allow_patterns=['solved.*'],repo_id='kkhuong/theta-badugi',repo_type='dataset',commit_message=f'lessons {n}')"; }
L=lessons/$NAME
echo "$PROGRAM_SHA  $PROGRAM" | sha256sum -c || { echo "another program than was meant"; exit 3; }
python3 -c "import torch; print(torch.__version__, torch.cuda.get_device_name())"
python3 $PROGRAM check lessons/draw2-check/t.bin || { echo "WRONG ANSWERS, nothing solved"; exit 4; }
python3 $PROGRAM solve $L/spots.bin $L/solved.bin --hours $HOURS > $L/solved.log 2>&1 &
solving=$!; begun=$(date +%s)
while kill -0 $solving 2>/dev/null; do
  sleep 20; tail -n 1 $L/solved.log
  if [ $(( $(date +%s) - begun )) -ge 1800 ]; then upload && begun=$(date +%s); fi
done
wait $solving; ended=$?; tail -n 3 $L/solved.log
until upload; do echo "upload failed, again"; sleep 30; done
[ $ended = 0 ] && echo JOB DONE || echo "THE SOLVER FAILED ($ended)"
