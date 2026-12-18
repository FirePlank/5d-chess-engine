#!/usr/bin/env bash
# ft30's data (t_nn20..23 + human) with batches mixed over 4 open 256k-record blocks and an EMA of the weights
cd "$(dirname "$0")/../.."
python scripts/nnue/train.py --device cuda --init games/nnue/q_human.nnue.pt --epochs 6 --lr 3e-4 --lam 0.7 --racc 0 --save-each \
  --block 262144 --mix 4 --ema 0.999 \
  --out games/nnue/q_ft31.nnue games/nnue/t_nn20@1 games/nnue/t_nn21@1 games/nnue/t_nn22@1 games/nnue/t_nn23@1 games/humanft/h_train@10 > games/nnue/q_ft31.log 2>&1 || exit 1
echo finished > games/nnue/ft31.done
