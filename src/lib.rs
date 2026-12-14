//! kairos: a 5D Chess With Multiverse Time Travel engine.
#![allow(dropping_copy_types)]
pub mod core;
pub mod misc;
pub mod engine;
pub mod web;
/// The site's rule variants (Atomic, Duck, Hex), apart from the standard engine.
#[cfg(feature = "variants")]
pub mod variant;
