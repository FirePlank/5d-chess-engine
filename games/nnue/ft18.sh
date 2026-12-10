#!/usr/bin/env bash
# Fine-tune the shipped net (q_human) on the SPRT games it has not seen: t_nn18 (181k games,
# 12-08..12-10), the ft11e6 recipe, plus the human-play set @10 so the human fine-tune holds.
cd "$(dirname "$0")/../.."
X=target/release/ktools.exe
[ -f games/nnue/t_nn18.rec ] || NNUE_QUIET=1 NNUE_THREATS=1 $X nnuedata games/nnue/t_nn18 $(cat games/nnue/t_nn18.files) > games/nnue/t_nn18.exp.log 2>&1 || exit 1
python scripts/nnue/train.py --device cuda --init games/nnue/q_human.nnue.pt --epochs 6 --lr 3e-4 --lam 0.7 --racc 0 --save-each \
  --out games/nnue/q_ft18.nnue games/nnue/t_nn18@1 games/humanft/h_train@10 > games/nnue/q_ft18.log 2>&1 || exit 1
echo finished > games/nnue/ft18.done
