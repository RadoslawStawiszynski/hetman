use hetman_engine::board::*;
use hetman_engine::search::{level, Limits, Searcher, MATE_BOUND};
use hetman_engine::trainer::{analyze, Hint};
use hetman_engine::{Game, Position};

fn best(fen: &str, depth: u8) -> (String, i32) {
    let g = Game::from_fen(fen).unwrap();
    let mut s = Searcher::new(18);
    let r = s.search(
        g.position(),
        &g.hashes(),
        Limits {
            max_depth: depth,
            time_ms: 20_000.0,
            max_nodes: u64::MAX,
        },
        0,
    );
    (r.best.to_uci(), r.score)
}

#[test]
fn finds_mate_in_one() {
    // Back-rank mate: Ra8#.
    let (m, s) = best("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1", 4);
    assert_eq!(m, "a1a8");
    assert!(s > MATE_BOUND);
}

#[test]
fn finds_mate_in_two() {
    // Lasker-style: 1.Qb6+ Kxb6?? is not legal; known mate in 2 puzzle.
    let (m, s) = best(
        "r1bq2r1/b4pk1/p1pp1p2/1p2pP2/1P2P1PB/3P4/1PPQ2P1/R3K2R w KQ - 0 1",
        6,
    );
    assert!(s > MATE_BOUND, "score {s}, move {m}");
}

#[test]
fn does_not_hang_the_queen_and_takes_free_material() {
    // Free queen on d5 can be taken by the pawn on e4.
    let (m, _) = best(
        "rnb1kbnr/pppp1ppp/8/3q4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1",
        5,
    );
    assert_eq!(m, "e4d5");
}

#[test]
fn avoids_stalemate_when_winning() {
    // White is up a queen; must not play Qg6?? stalemating... just require a non-drawn score.
    let (_, s) = best("7k/8/5KQ1/8/8/8/8/8 w - - 0 1", 6);
    assert!(s > 500);
}

#[test]
fn level_ordering_by_depth() {
    assert!(level(1).limits.max_depth < level(3).limits.max_depth);
    assert!(level(3).limits.max_depth < level(5).limits.max_depth);
    assert!(level(1).noise > level(3).noise);
}

#[test]
fn search_returns_legal_move_from_start() {
    let g = Game::new();
    let mut s = Searcher::new(16);
    let r = s.search(g.position(), &g.hashes(), level(2).limits, level(2).noise);
    assert!(g.position().legal_moves().as_slice().contains(&r.best));
}

#[test]
fn trainer_flags_a_hanging_rook() {
    // White rook on a1 moves to a4 where the pawn on b5 ... use clear case:
    // 1. Rd1-d4?? loses the rook to the bishop on f6... construct: black bishop g7 attacks d4.
    let g = Game::from_fen("4k3/6b1/8/8/8/8/PPP5/3RK3 w - - 0 1").unwrap();
    let played = g.position().parse_uci("d1d4").unwrap();
    let mut s = Searcher::new(18);
    let a = analyze(&mut s, &g, played, 5, 5000.0).unwrap();
    assert_eq!(a.class, "blunder");
    assert!(matches!(a.hint, Hint::Hangs { piece: 'R' }), "{}", a.loss);
}

#[test]
fn trainer_accepts_the_best_move() {
    let g = Game::from_fen("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1").unwrap();
    let played = g.position().parse_uci("a1a8").unwrap();
    let mut s = Searcher::new(16);
    let a = analyze(&mut s, &g, played, 4, 3000.0).unwrap();
    assert_eq!(a.class, "best");
}

#[test]
fn stronger_level_beats_weaker_level() {
    fn play(white_level: u8, black_level: u8) -> f32 {
        let mut g = Game::new();
        let mut sw = Searcher::new(16);
        let mut sb = Searcher::new(16);
        for _ in 0..160 {
            if g.status() != hetman_engine::Status::Ongoing {
                break;
            }
            let white = g.position().side == WHITE;
            let cfg = level(if white { white_level } else { black_level });
            let s = if white { &mut sw } else { &mut sb };
            let mut lim = cfg.limits;
            lim.time_ms = 150.0;
            lim.max_depth = lim.max_depth.min(5);
            let r = s.search(g.position(), &g.hashes(), lim, cfg.noise);
            assert!(g.play(r.best));
        }
        match g.result() {
            "1-0" => 1.0,
            "0-1" => 0.0,
            _ => 0.5,
        }
    }
    let _ = Position::start();
    // Level 3 as white vs level 1 as black, and reversed: expect clearly > 50%.
    let score = play(3, 1) + (1.0 - play(1, 3));
    assert!(
        score >= 1.5,
        "level 3 scored only {score}/2 against level 1"
    );
}
