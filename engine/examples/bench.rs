//! `cargo run --release --example bench` : search speed and level-vs-level matches.

use hetman_engine::board::*;
use hetman_engine::search::{level, Limits, Searcher};
use hetman_engine::{Game, Status};

fn nps() {
    let fens = [
        START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    ];
    let (mut nodes, mut ms) = (0u64, 0.0);
    for fen in fens {
        let g = Game::from_fen(fen).unwrap();
        let mut s = Searcher::new(20);
        let r = s.search(
            g.position(),
            &g.hashes(),
            Limits {
                max_depth: 9,
                time_ms: 1e9,
                max_nodes: u64::MAX,
            },
            0,
        );
        println!(
            "depth {} nodes {:>9} {:>6.0} ms  best {}",
            r.depth,
            r.nodes,
            r.time_ms,
            r.best.to_uci()
        );
        nodes += r.nodes;
        ms += r.time_ms;
    }
    println!("=> {:.0} knodes/s", nodes as f64 / ms);
}

fn play(white: u8, black: u8, cap_ms: f64) -> f32 {
    let mut g = Game::new();
    let mut sw = Searcher::new(18);
    let mut sb = Searcher::new(18);
    // Small opening variety: first two plies are random-ish via level noise only.
    while g.status() == Status::Ongoing && g.moves().len() < 300 {
        let w = g.position().side == WHITE;
        let cfg = level(if w { white } else { black });
        let mut lim = cfg.limits;
        lim.time_ms = lim.time_ms.min(cap_ms);
        let s = if w { &mut sw } else { &mut sb };
        let r = s.search(g.position(), &g.hashes(), lim, cfg.noise);
        g.play(r.best);
    }
    match g.result() {
        "1-0" => 1.0,
        "0-1" => 0.0,
        _ => 0.5,
    }
}

fn main() {
    nps();
    let cap = 150.0;
    for (a, b) in [(1, 2), (2, 3), (3, 4), (4, 5)] {
        let games = 6;
        let mut score = 0.0;
        for i in 0..games {
            if i % 2 == 0 {
                score += 1.0 - play(b, a, cap);
            } else {
                score += play(a, b, cap);
            }
        }
        println!("level {a} vs level {b} ({cap} ms/move cap): level {a} scored {score}/{games}");
    }
}
