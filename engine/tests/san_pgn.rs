//! SAN and PGN parsing: real-world notation, not only what `san()` itself writes.

use hetman_engine::{parse_san, san, Game, Position};

fn pos(fen: &str) -> Position {
    Game::from_fen(fen).unwrap().position().clone()
}

fn uci(fen: &str, s: &str) -> Option<String> {
    parse_san(&pos(fen), s).map(|m| m.to_uci())
}

#[test]
fn san_captures_castling_and_promotion() {
    let italian = "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3";
    assert_eq!(
        uci(italian, "Nxe5").as_deref(),
        Some("f3e5"),
        "piece capture"
    );
    assert_eq!(
        uci(italian, "Bc4!?").as_deref(),
        Some("f1c4"),
        "annotation suffix"
    );
    assert_eq!(uci(italian, "bxc3"), None, "no pawn on b-file can capture");

    let pawn_b = "4k3/8/8/8/8/2p5/1P6/4K3 w - - 0 1";
    assert_eq!(
        uci(pawn_b, "bxc3").as_deref(),
        Some("b2c3"),
        "lower-case b is a pawn"
    );

    let castle = "5k2/8/8/8/8/8/8/4K2R w K - 0 1";
    assert_eq!(
        uci(castle, "O-O+").as_deref(),
        Some("e1g1"),
        "castling with check"
    );

    let promo = "8/4P3/8/8/8/8/8/k3K3 w - - 0 1";
    assert_eq!(uci(promo, "e8=Q+").as_deref(), Some("e7e8q"));
    assert_eq!(uci(promo, "e8=N").as_deref(), Some("e7e8n"));
    assert_eq!(uci(promo, "e8"), None, "promotion piece is required");
}

#[test]
fn san_disambiguation() {
    // Knights on b8 and f6 can both reach d7.
    let fen = "1n2k3/8/5n2/8/8/8/8/4K3 b - - 0 1";
    assert_eq!(uci(fen, "Nd7"), None, "ambiguous without a file");
    assert_eq!(uci(fen, "Nbd7").as_deref(), Some("b8d7"));
    assert_eq!(uci(fen, "Nfd7").as_deref(), Some("f6d7"));
    // Rooks on a1 and a5 can both reach a3.
    let rooks = "4k3/8/8/R7/8/8/8/R3K3 w - - 0 1";
    assert_eq!(uci(rooks, "R1a3").as_deref(), Some("a1a3"));
    assert_eq!(uci(rooks, "R5a3").as_deref(), Some("a5a3"));
}

#[test]
fn san_round_trip_on_every_legal_move() {
    for fen in [
        hetman_engine::START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", // kiwipete
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
        "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    ] {
        let p = pos(fen);
        for &mv in p.legal_moves().as_slice() {
            let s = san(&p, mv);
            assert_eq!(parse_san(&p, &s), Some(mv), "{fen}: {s}");
        }
    }
}

#[test]
fn pgn_real_world_forms() {
    let expect = "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3";
    for pgn in [
        "1. e4 e5 2. Nf3 Nc6 1-0",
        "[Event \"x\"]\n[Result \"*\"]\n1.e4 e5 2.Nf3 Nc6 *",
        "1. e4 {king pawn} e5 $1 2. Nf3 (2. Bc4 Nf6 (2... Bc5)) 2... Nc6 ; comment\n",
    ] {
        let g = Game::from_pgn(pgn).unwrap_or_else(|e| panic!("{pgn:?}: {e}"));
        assert_eq!(g.position().to_fen(), expect, "{pgn:?}");
    }
    assert!(
        Game::from_pgn("1. e4 e5 2. Ke3").is_err(),
        "illegal move must be an error"
    );
    assert!(Game::from_pgn("1. e4 (e5").is_err(), "unbalanced variation");
    let fen_tag = "[FEN \"4k3/8/8/8/8/2p5/1P6/4K3 w - - 0 1\"]\n\n1. bxc3";
    assert!(Game::from_pgn(fen_tag).is_ok());
}

#[test]
fn perft_divide_sums_to_perft() {
    use hetman_engine::{perft, perft_divide};
    let kiwipete = pos("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1");
    let div = perft_divide(&kiwipete, 3);
    assert_eq!(div.len(), 48, "kiwipete has 48 legal moves");
    assert_eq!(div.iter().map(|(_, n)| n).sum::<u64>(), perft(&kiwipete, 3));
    assert_eq!(perft(&kiwipete, 3), 97_862, "published node count");
    let start = pos(hetman_engine::START_FEN);
    let e2e4 = perft_divide(&start, 3)
        .into_iter()
        .find(|(m, _)| m.to_uci() == "e2e4")
        .unwrap();
    assert_eq!(
        e2e4.1, 600,
        "start position, e2e4, depth 3 (published divide)"
    );
}
