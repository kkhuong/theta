# Trains the net of `draw_two_net.py` on a graphics card with the lessons of lessons/NAME, and uploads it to nets/NAME. With
# COUNTS it first says what more lessons would bring, MINUTES for each count.
set -u; export DEBIAN_FRONTEND=noninteractive PYTHONUNBUFFERED=1
until pip3 install -q --root-user-action=ignore numpy torch huggingface_hub; do sleep 10; done
mkdir -p /w/out && cd /w
until python3 -c "
import os
from huggingface_hub import snapshot_download
snapshot_download('kkhuong/theta-badugi',repo_type='dataset',allow_patterns=['bin/draw_two_*.py',f'lessons/{os.environ[\"NAME\"]}/*'],local_dir='/w')"; do echo "download failed, again"; sleep 20; done
echo "$PROGRAM_SHA  bin/draw_two_net.py" | sha256sum -c || { echo "another program than was meant"; exit 3; }
python3 -c "import torch; print(torch.__version__, torch.cuda.get_device_name())"
L=$(ls lessons/$NAME/*.bin); failed=0
[ -z "${COUNTS:-}" ] || python3 bin/draw_two_net.py curve $L --counts $COUNTS --minutes $MINUTES 2>&1 | tee out/curve.log || failed=1
python3 bin/draw_two_net.py train out/net.bin $L --minutes $(python3 -c "print(3 * $MINUTES)") 2>&1 | tee out/train.log || failed=1
[ -s out/net.bin ] || failed=1
until python3 -c "
import os
from huggingface_hub import HfApi
n=os.environ['NAME']
HfApi().upload_folder(folder_path='/w/out',path_in_repo=f'nets/{n}',repo_id='kkhuong/theta-badugi',repo_type='dataset',commit_message=f'net {n}')"; do echo "upload failed, again"; sleep 30; done
[ $failed = 0 ] && echo JOB DONE || echo "THE TRAINING FAILED"
