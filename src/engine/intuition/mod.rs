//! The intuition network: a transformer over the pieces of the boards in play that scores
//! every board move (trained on deep-search action values). The search asks it once per move,
//! at the root, which actions not to reduce.

pub mod net;
pub mod tokens;

use crate::core::action::{FullMove, MoveSeq};
use crate::core::state::State;
use std::sync::OnceLock;

/// The embedded network (native builds only: too large for the browser build).
pub fn network() -> Option<&'static net::Net> {
    static NET: OnceLock<Option<net::Net>> = OnceLock::new();
    NET.get_or_init(|| {
        #[cfg(not(target_arch = "wasm32"))]
        {
            net::Net::from_bytes(include_bytes!("../../../data/intuition.bin"))
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    })
    .as_ref()
}

/// Per root action of `s`, the network's policy logit of its least likely move (None without
/// a network or on boards other than 8x8).
pub fn action_scores(s: &State, acts: &[&MoveSeq]) -> Option<Vec<f32>> {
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
    Some(acts.iter().map(|a| a.iter().map(|m| logit[moves.iter().position(|x| x == m).unwrap()]).fold(f32::INFINITY, f32::min)).collect())
}
