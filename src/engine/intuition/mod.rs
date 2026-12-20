//! The intuition network: a transformer over the pieces of the boards in play that scores
//! every board move and the position (trained on deep-search action values).

pub mod label;
pub mod tokens;
pub mod net;
