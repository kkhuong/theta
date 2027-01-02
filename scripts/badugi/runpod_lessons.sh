# Makes lessons (`draw_two_lessons`) on an NVIDIA card from the trained tables of SIZES (such as "3 6"), HOURS in all, and
# uploads each size when it is done to lessons/NAME. Makes none unless the card answers as the processor does. With NET, a file
# of the dataset, the spots are those the net is asked about while draw 1 is solved with it.
set -u; export DEBIAN_FRONTEND=noninteractive THETA_CUBECL_RUNTIME=cuda
PROGRAM=bin/draw_two_lessons_cuda
CORES=${RUNPOD_CPU_COUNT:-$(nproc)}  # nproc counts those of the whole machine
until pip3 install -q --root-user-action=ignore huggingface_hub nvidia-cuda-nvrtc-cu12; do sleep 10; done
export LD_LIBRARY_PATH=$(dirname "$(find / -name 'libnvrtc.so*' -not -path '/proc/*' 2>/dev/null | head -1)")
mkdir -p /w/lessons && cd /w
until python3 -c "
import os
from huggingface_hub import snapshot_download
sizes=os.environ['SIZES'].split()
snapshot_download('kkhuong/theta-badugi',repo_type='dataset',allow_patterns=['$PROGRAM']+[x for x in ['${NET:-}'] if x]+[f'training/{s}max-deep/strategy.bin' for s in sizes],local_dir='/w')"; do echo "download failed, again"; sleep 20; done
upload() { until python3 -c "
import os
from huggingface_hub import HfApi
n=os.environ['NAME']
HfApi().upload_folder(folder_path='/w/lessons',path_in_repo=f'lessons/{n}',repo_id='kkhuong/theta-badugi',repo_type='dataset',commit_message=f'lessons {n}')"; do echo "upload failed, again"; sleep 30; done; }
echo "$PROGRAM_SHA  $PROGRAM" | sha256sum -c || { echo "another program than was meant"; exit 3; }
chmod +x $PROGRAM; nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader; nproc
for s in ${SIZES%% *}; do  # one table is enough to tell whether the card works
  echo "check $s-max"; ./$PROGRAM training/${s}max-deep/strategy.bin $s none 0 "$CORES" 77 check || { echo "WRONG ANSWERS, no lessons made"; exit 4; }
done
set -- $SIZES; each=$(python3 -c "print($HOURS / $#)"); failed=0
for s in $SIZES; do
  echo "lessons of $s-max for $each hours"
  ./$PROGRAM training/${s}max-deep/strategy.bin $s lessons/${s}max-$SEED.bin $each "$CORES" $SEED card ${NET:-} || { echo "THE SOLVER FAILED"; failed=1; }
  upload
done
[ $failed = 0 ] && echo JOB DONE
