# One table, PLAYERS dealt in with STACK big blinds each (empty: deep): goes on from the state in the dataset, trains HOURS,
# uploads as it goes and at the end.
set -u; export DEBIAN_FRONTEND=noninteractive
until pip3 install -q --root-user-action=ignore huggingface_hub; do sleep 10; done
mkdir -p /w && cd /w
export TABLE=${PLAYERS}max-${STACK:+${STACK}bb}; [ -n "${STACK:-}" ] || TABLE=${PLAYERS}max-deep
until python3 -c "
import os
from huggingface_hub import snapshot_download
n=os.environ['TABLE']
snapshot_download('kkhuong/theta-badugi',repo_type='dataset',allow_patterns=['bin/*',f'training/{n}/*'],local_dir='/w')"; do echo "download failed, again"; sleep 20; done
(cd bin && sha256sum -c SHA256SUMS) || exit 3
chmod +x bin/train_table_v*; T=training/$TABLE; mkdir -p $T; rm -f $T/done
echo "$README" >> $T/README.md; ls -la $T; free -g | sed -n 2p
( while :; do python3 bin/upload_training.py $T $TABLE --every 30 --state-every 60 && break; echo "upload failed, again"; sleep 60; done; echo UPLOADED ) &
up=$!
bin/train_table_$BUILD $T $HOURS $PLAYERS $THREADS ${STACK:-} 2>&1 | tee -a $T/log.txt
touch $T/done; echo "TRAINED, last upload"
wait $up; echo JOB DONE
