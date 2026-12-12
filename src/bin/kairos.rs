//! kairos: a 5D chess engine speaking 5DUCI on stdin/stdout.

#[global_allocator]
static GA: kairos::misc::small_alloc::SmallAlloc = kairos::misc::small_alloc::SmallAlloc;

fn main() {
    if std::env::args().len() > 1 {
        eprintln!("Usage: kairos   (then talk 5DUCI on stdin)");
        std::process::exit(2);
    }
    kairos::engine::uci::run(kairos::engine::ab::AlphaBeta::new());
}
