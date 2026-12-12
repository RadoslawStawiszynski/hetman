use hetman_engine::board::*;
use hetman_engine::eval::evaluate;
use hetman_engine::{Game, Position, Status, START_FEN};

fn play_all(g: &mut Game, moves: &str) {
    for m in moves.split_whitespace() {
        assert!(g.play_uci(m), "illegal move {m}");
    }
}

#[test]
fn fen_roundtrip() {
    for fen in [
        START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3",
    ] {
        assert_eq!(Position::from_fen(fen).unwrap().to_fen(), fen);
    }
}

#[test]
fn rejects_bad_fen() {
    assert!(Position::from_fen("").is_err());
    assert!(Position::from_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err()); // no kings
    assert!(Position::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBN w KQkq - 0 1").is_err());
    // side not to move is in check
    assert!(Position::from_fen("4k3/4R3/8/8/8/8/8/4K3 w - - 0 1").is_err());
}

#[test]
fn incremental_hash_matches_recomputed() {
    let mut g = Game::new();
    play_all(
        &mut g,
        "e2e4 d7d5 e4d5 c7c5 d5c6 g8f6 c6b7 c8d7 b7a8q d7c6 a8b8 e7e6 g1f3 f8e7 f1e2 e8g8 e1g1",
    );
    let p = g.position();
    assert_eq!(p.hash, p.compute_hash());
    assert_eq!(g.sans().last().unwrap(), "O-O");
    assert_eq!(g.sans()[g.sans().len() - 2], "O-O");
}

#[test]
fn en_passant_castling_promotion_are_legal() {
    let mut g = Game::new();
    play_all(&mut g, "e2e4 a7a6 e4e5 d7d5");
    assert!(g
        .position()
        .legal_moves()
        .as_slice()
        .iter()
        .any(|m| m.to_uci() == "e5d6"));
    play_all(&mut g, "e5d6");
    assert_eq!(g.position().board[parse_sq("d5").unwrap() as usize], 0);

    let p = Position::from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
    let ucis: Vec<String> = p
        .legal_moves()
        .as_slice()
        .iter()
        .map(|m| m.to_uci())
        .collect();
    assert!(ucis.contains(&"e1g1".to_string()) && ucis.contains(&"e1c1".to_string()));

    let p = Position::from_fen("8/P6k/8/8/8/8/8/K7 w - - 0 1").unwrap();
    for promo in ["a7a8q", "a7a8r", "a7a8b", "a7a8n"] {
        assert!(p.parse_uci(promo).is_some(), "{promo}");
    }
}

#[test]
fn castling_not_through_or_out_of_check() {
    // Rook on f8 attacks f1: kingside castling is illegal, queenside is fine.
    let p = Position::from_fen("5rk1/8/8/8/8/8/8/R3K2R w KQ - 0 1").unwrap();
    assert!(p.parse_uci("e1g1").is_none());
    assert!(p.parse_uci("e1c1").is_some());
    // In check: no castling at all.
    let p = Position::from_fen("4r1k1/8/8/8/8/8/8/R3K2R w KQ - 0 1").unwrap();
    assert!(p.parse_uci("e1g1").is_none() && p.parse_uci("e1c1").is_none());
}

#[test]
fn fools_mate_and_stalemate() {
    let mut g = Game::new();
    play_all(&mut g, "f2f3 e7e5 g2g4 d8h4");
    assert_eq!(g.status(), Status::Checkmate);
    assert_eq!(g.result(), "0-1");
    assert_eq!(g.sans().last().unwrap(), "Qh4#");

    let g = Game::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
    assert_eq!(g.status(), Status::Stalemate);
    assert_eq!(g.result(), "1/2-1/2");
}

#[test]
fn threefold_repetition() {
    let mut g = Game::new();
    play_all(&mut g, "g1f3 g8f6 f3g1 f6g8");
    assert_eq!(g.status(), Status::Ongoing);
    play_all(&mut g, "g1f3 g8f6 f3g1 f6g8");
    assert_eq!(g.status(), Status::DrawRepetition);
}

#[test]
fn fifty_move_rule() {
    let g = Game::from_fen("4k3/8/8/8/8/8/R7/4K3 w - - 100 80").unwrap();
    assert_eq!(g.status(), Status::DrawFifty);
    let g = Game::from_fen("4k3/8/8/8/8/8/R7/4K3 w - - 99 80").unwrap();
    assert_eq!(g.status(), Status::Ongoing);
}

#[test]
fn insufficient_material() {
    for fen in [
        "4k3/8/8/8/8/8/8/4K3 w - - 0 1",
        "4k3/8/8/8/8/8/8/3NK3 w - - 0 1",
        "4k3/8/8/8/8/8/8/3BK3 w - - 0 1",
        "2b1k3/8/8/8/8/8/8/3BK3 w - - 0 1", // bishops on same colour (c8 and d1 are both light)
    ] {
        assert_eq!(
            Game::from_fen(fen).unwrap().status(),
            Status::DrawMaterial,
            "{fen}"
        );
    }
    for fen in [
        "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
        "4k3/8/8/8/8/8/8/3RK3 w - - 0 1",
        "3bk3/8/8/8/8/8/8/3BK3 w - - 0 1", // opposite-coloured bishops
        "4k3/8/8/8/8/8/8/2NNK3 w - - 0 1",
    ] {
        assert_eq!(
            Game::from_fen(fen).unwrap().status(),
            Status::Ongoing,
            "{fen}"
        );
    }
}

#[test]
fn undo_restores_position() {
    let mut g = Game::new();
    play_all(&mut g, "e2e4 e7e5 g1f3");
    let fen = g.position().to_fen();
    play_all(&mut g, "b8c6");
    assert!(g.undo().is_some());
    assert_eq!(g.position().to_fen(), fen);
    assert_eq!(g.sans().len(), 3);
}

#[test]
fn san_disambiguation_and_pgn() {
    let mut g = Game::from_fen("4k3/8/8/8/8/8/4K3/R6R w - - 0 1").unwrap();
    play_all(&mut g, "a1d1");
    assert_eq!(g.sans()[0], "Rad1");
    let mut g = Game::new();
    play_all(&mut g, "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6");
    let pgn = g.pgn("Ja", "Hetman", "2026.01.01", None);
    assert!(pgn.contains("[Result \"*\"]"));
    assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 *"));
}

const MIRROR_FENS: [&str; 6] = [
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3",
    "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
];

#[test]
fn mirror_is_an_involution() {
    for fen in MIRROR_FENS {
        let p = Position::from_fen(fen).unwrap();
        assert_eq!(
            p.mirrored().mirrored().to_fen(),
            p.to_fen(),
            "involution failed for: {fen}"
        );
    }
}

#[test]
fn mirror_preserves_perft() {
    for fen in MIRROR_FENS {
        let p = Position::from_fen(fen).unwrap();
        let pm = p.mirrored();
        assert_eq!(perft(&p, 3), perft(&pm, 3), "perft mismatch for: {fen}");
    }
}

#[test]
fn eval_is_color_symmetric() {
    for fen in MIRROR_FENS {
        let p = Position::from_fen(fen).unwrap();
        let pm = p.mirrored();
        // evaluate() is from the side-to-move perspective; the mirrored
        // position has the opposite side to move, so the score must be equal.
        assert_eq!(evaluate(&p), evaluate(&pm), "eval asymmetry for: {fen}");
    }
}
