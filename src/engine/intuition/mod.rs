//! The intuition network: a transformer over the pieces of the boards in play that scores
//! every board move and the position (trained on deep-search action values, see
//! docs/design/intuition_net.md). The search asks it once per move, at the root.

pub mod label;
pub mod net;
pub mod tokens;

use crate::core::action::{FullMove, MoveSeq};
use crate::core::state::State;
use std::sync::OnceLock;

static NET: OnceLock<Option<net::Net>> = OnceLock::new();

/// The network: the file named by KAIROS_INTUITION if set, else none.
pub fn network() -> Option<&'static net::Net> {
    NET.get_or_init(|| std::env::var("KAIROS_INTUITION").ok().and_then(|p| std::fs::read(p).ok()).and_then(|b| net::Net::from_bytes(&b))).as_ref()
}

/// The network's view of a root: per action the policy logit of its least likely move, and the
/// expected score of the position for the side to move.
pub struct RootGuess {
    pub scores: Vec<f32>,
    pub value: f32,
}

/// Score the root actions `acts` of `s` (None without a network or on boards other than 8x8).
pub fn guess(s: &State, acts: &[&MoveSeq]) -> Option<RootGuess> {
    let net = network()?;
    if s.get_board_size() != (8, 8) {
        return None;
    }
    let mut moves: Vec<FullMove> = Vec::new();
    for a in acts {
        for m in a.iter() {
            if !moves.contains(m) {
                moves.push(*m);
            }
        }
    }
    let enc = tokens::encode(s, &moves);
    let out = net.eval(&enc);
    let mut logit = vec![f32::NEG_INFINITY; moves.len()];
    let mut k = 0;
    for (i, l) in logit.iter_mut().enumerate() {
        if !enc.dropped.contains(&i) {
            *l = out.moves[k][0];
            k += 1;
        }
    }
    let scores = acts.iter().map(|a| a.iter().map(|m| logit[moves.iter().position(|x| x == m).unwrap()]).fold(f32::INFINITY, f32::min)).collect();
    Some(RootGuess { scores, value: 1.0 / (1.0 + (-out.value).exp()) })
}
