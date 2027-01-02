pub mod ab;
pub mod book;
pub mod chess;
pub mod chess_tab;
pub mod evalnet;
pub mod hce;
pub mod mix;
pub mod nnue;
pub mod local;
pub mod sac;
mod skill;
pub mod time;
pub mod uci;

/// Linear scale of recorded scores (SPRT records' "eval_scale"): `s * 100 / REPORT_SCALE` for
/// internal score `s`. Records and tools keep it fixed; the engine's output is `display_cp`.
pub const REPORT_SCALE: i32 = 4800;
/// The displayed score's scale (internal units per 100) at one timeline, and its growth per
/// further timeline: the same internal score is worth less the more timelines there are.
/// Fitted 2026-12-16 on 63k SPRT games (2.6M scored actions): the 75% point lies at
/// 97 * (1 + 0.14 * (timelines - 1)) on the linear scale (96 at 1 timeline, 114 at 2,
/// 128 at 4-5, 167 at 6-8, 222 at 9+), so a displayed +100 is about 75% at any count.
pub const DISPLAY_SCALE: f64 = 4650.0;
pub const DISPLAY_TL_SLOPE: f64 = 0.14;

/// Internal units per displayed 100 with `timelines` timelines (all of them, `get_lines_range`).
pub fn display_scale(timelines: usize) -> f64 {
    DISPLAY_SCALE * (1.0 + DISPLAY_TL_SLOPE * (timelines.max(1) - 1) as f64)
}

/// Internal score to the displayed centipawns (`score cp X`): +100 about a 75% expected score,
/// +200 about 90%, +400 about 99%, at any number of timelines.
pub fn display_cp(internal: i32, timelines: usize) -> i32 {
    (internal as f64 * 100.0 / display_scale(timelines)).round() as i32
}

/// Displayed centipawns (at `timelines`) to the recorded linear scale.
pub fn display_to_record(cp: i32, timelines: usize) -> i32 {
    (cp as f64 * display_scale(timelines) / REPORT_SCALE as f64).round() as i32
}

/// Internal score to the recorded linear scale.
pub fn report_cp(internal: i32) -> i32 {
    (internal as f64 * 100.0 / REPORT_SCALE as f64).round() as i32
}

/// Recorded-scale centipawns back to internal units.
pub fn internal_cp(reported: i32) -> i32 {
    (reported as f64 * REPORT_SCALE as f64 / 100.0).round() as i32
}

/// Win/draw/loss per mille for an internal (non-mate) score at `timelines`: the displayed
/// score's logistic, 1 / (1 + 3^(-cp/100)) (75% at +100, 90% at +200; no draw model).
pub fn wdl(internal: i32, timelines: usize) -> (u32, u32, u32) {
    let cp = internal as f64 * 100.0 / display_scale(timelines);
    let p = 1.0 / (1.0 + 3f64.powf(-cp / 100.0));
    let w = (p * 1000.0).round() as u32;
    (w, 0, 1000 - w)
}

#[derive(Clone, Debug, PartialEq)]
pub enum OptionValue {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl OptionValue {
    pub fn parse(v: &str) -> OptionValue {
        if v == "true" {
            return OptionValue::Bool(true);
        }
        if v == "false" {
            return OptionValue::Bool(false);
        }
        if let Ok(i) = v.parse::<i64>() {
            return OptionValue::Int(i);
        }
        if let Ok(f) = v.parse::<f64>() {
            return OptionValue::Float(f);
        }
        OptionValue::Str(v.to_string())
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            OptionValue::Int(i) => Some(*i as f64),
            OptionValue::Float(f) => Some(*f),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Limits {
    /// Search depth in turns.
    pub depth: Option<u32>,
    pub movetime: Option<u64>,
    pub nodes: Option<u64>,
    /// Remaining clock (ms) and increment for the side to move.
    pub time_left: Option<u64>,
    pub increment: Option<u64>,
    /// The opponent's remaining clock (ms).
    pub other_time: Option<u64>,
    /// Simple delay (ms) before the clock runs each turn: a fixed part, and a part per active
    /// timeline of the position (the 5D tournament format: 3 s per active timeline). Unused
    /// delay is lost.
    pub delay: Option<u64>,
    pub delay_per_timeline: Option<u64>,
    /// Analysis: if the last search was of this same position, continue its iterative
    /// deepening (at the depth it completed + 1, with its root order and best action) instead
    /// of starting again from depth 1.
    pub resume: bool,
}
