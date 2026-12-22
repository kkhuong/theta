#!/bin/bash
# Octopi 20bb (8-max, ante 0.125 bb each from the stack, ChipEV): 10M and 30M deals, 1 vs 8 runouts, 3 seeds; a 100M
# reference with 8 runouts. Each run waits until swap is under 3 GB (run.sh).
cd "$(dirname "$0")"
./run.sh octopi 1e7 8 1 2 3
./run.sh octopi 3e7 1 1 2 3
./run.sh octopi 3e7 8 1 2 3
./run.sh octopi 1e8 8 100
./run.sh octopi 1e8 1 100
