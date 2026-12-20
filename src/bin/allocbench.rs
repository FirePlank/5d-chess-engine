//! Cold, one-thread search per position. Input TSV is id, reference LAN, G line.
use kairos::core::action::Action;
use kairos::core::perft::parse_g_line;
use kairos::engine::ab::AlphaBeta;
use kairos::engine::ab::allocation::Mode;
use kairos::engine::{Limits, OptionValue};
use kairos::web::tree::action_lan;
use std::fmt::Write as _;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(
        args.len() >= 6,
        "allocbench <data.tsv> <out.tsv> <workers> <train|nodes|ms> <limit> [off|early|extend|runner|paired|protect|balance|tail|scout|verify|deepen|selective|fast|travel|dual|plan|focus] [threshold]"
    );
    let data = std::fs::read_to_string(&args[1]).unwrap();
    let lines: Vec<_> = data.lines().collect();
    let output = std::sync::Mutex::new(std::io::BufWriter::new(
        std::fs::File::create(&args[2]).unwrap(),
    ));
    let workers: usize = args[3].parse().unwrap();
    assert!(workers > 0);
    let mode = match args.get(6).map(String::as_str).unwrap_or("off") {
        "off" => Mode::Off,
        "early" => Mode::Early,
        "extend" => Mode::Extend,
        "paired" => Mode::Paired,
        "protect" => Mode::Protect,
        "balance" => Mode::Balance,
        "tail" => Mode::Tail,
        "scout" => Mode::Scout,
        "verify" => Mode::Verify,
        "selective" => Mode::Selective,
        "fast" => Mode::Fast,
        "travel" => Mode::Travel,
        "dual" => Mode::Dual,
        "plan" => Mode::Plan,
        "focus" => Mode::Focus,
        "deepen" => Mode::Deepen,
        "runner" => Mode::Runner,
        _ => panic!("invalid mode"),
    };
    let threshold = args.get(7).map(|p| p.parse::<f32>().unwrap());
    let limit = args[5].parse().unwrap();
    let train = args[4] == "train";
    let limits = match args[4].as_str() {
        "train" => Limits {
            nodes: Some(limit),
            depth: Some(4),
            ..Default::default()
        },
        "nodes" => Limits {
            nodes: Some(limit),
            ..Default::default()
        },
        "ms" => Limits {
            movetime: Some(limit),
            ..Default::default()
        },
        _ => panic!("expected train, nodes or ms"),
    };
    let next = AtomicUsize::new(0);
    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            std::thread::Builder::new()
                .stack_size(32 << 20)
                .spawn_scoped(scope, || {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(line) = lines.get(i) else { break };
                        let out = search(line, &limits, train, mode, threshold);
                        let mut w = output.lock().unwrap();
                        w.write_all(out.as_bytes()).unwrap();
                        if i % 100 == 0 {
                            w.flush().unwrap();
                        }
                        if i % 500 == 0 {
                            eprintln!("{i}/{} {:.1}s", lines.len(), start.elapsed().as_secs_f64());
                        }
                    }
                })
                .unwrap();
        }
    });
    eprintln!(
        "{} positions in {:.2}s",
        lines.len(),
        start.elapsed().as_secs_f64()
    );
}

fn search(line: &str, limits: &Limits, train: bool, mode: Mode, threshold: Option<f32>) -> String {
    let mut fields = line.splitn(3, '\t');
    let id = fields.next().unwrap();
    let answer = fields.next().unwrap();
    let state = parse_g_line(fields.next().unwrap()).unwrap_or_else(|err| panic!("{id}: {err}"));
    let mut e = AlphaBeta::new();
    if train {
        e.set_option("Hash", &OptionValue::Int(4));
    }
    e.set_option("MateVerify", &OptionValue::Str("counted".into()));
    e.allocation.collect = train;
    e.allocation.mode = mode;
    e.allocation.threshold = threshold;
    let t = Instant::now();
    let mut pv = Vec::new();
    let best = e.find_best_move(&state, limits, &false.into(), &mut |l| {
        if !train && l.starts_with("depth ") && !l.contains("bound") {
            let (head, moves) = l.split_once(" pv ").unwrap();
            let words: Vec<_> = head.split_whitespace().collect();
            let n = words.iter().position(|&s| s == "nodes").unwrap();
            pv.push((
                words[1].to_owned(),
                words[n + 1].to_owned(),
                moves.split(" submit").next().unwrap().to_owned(),
            ));
        }
    });
    let us = t.elapsed().as_micros();
    let mut out = String::new();
    let lan = |a: &kairos::core::action::MoveSeq| action_lan(&state, &Action::from_seq(a, &state));
    if train {
        for (a, x) in &e.allocation.rows {
            write!(out, "{id}\t{}\t{}", lan(a), answer).unwrap();
            for f in x {
                write!(out, "\t{f}").unwrap();
            }
            out.push('\n');
        }
    } else {
        let last = pv.last().cloned().unwrap_or_default();
        let streak = pv.iter().rev().take_while(|r| r.2 == answer).count();
        let since = if streak > 0 {
            pv[pv.len() - streak].1.as_str()
        } else {
            "-"
        };
        let played = best.map(|a| action_lan(&state, &a)).unwrap_or_default();
        let hint = e.allocation.hint.as_ref().map(lan).unwrap_or_default();
        writeln!(
            out,
            "{id}\t{answer}\t{played}\t{}\t{}\t{streak}\t{since}\t{}\t{}\t{us}\t{hint}\t{}",
            last.2,
            last.0,
            e.last_search_nodes(),
            e.last_score(),
            e.allocation.probability
        )
        .unwrap();
    }
    out
}
