//! Integration test: PGN, UCI, perft and symmetry together.

use hetman_engine::board::perft;
use hetman_engine::game::{parse_san, san, Game};
use hetman_engine::uci::UciEngine;

#[test]
fn all_features_together() {
    // (1) Load a PGN with tags, a comment, a NAG, >= 12 half-moves,
    //     including castling and a capture.
    let pgn = r#"[Event "Test Game"]
[Site "Hetman"]
[Date "2024.01.01"]
[Round "1"]
[White "White Player"]
[Black "Black Player"]
[Result "1-0"]

1. e4 e5 {Opening move} $1 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d4 exd4 6. cxd4 Bb4+ 7. Nc3 O-O 8. O-O d6
"#;
    let game = Game::from_pgn(pgn).expect("PGN should parse");
    let moves = game.moves();
    assert!(
        moves.len() >= 12,
        "expected >= 12 half-moves, got {}",
        moves.len()
    );

    // (2) SAN round-trip: parse_san(pos, san(pos, mv)) == mv for every move.
    let mut pos = game.start_position().clone();
    for &mv in moves {
        let san_str = san(&pos, mv);
        let parsed = parse_san(&pos, &san_str)
            .unwrap_or_else(|| panic!("SAN round-trip failed for '{san_str}'"));
        assert_eq!(parsed, mv, "SAN round-trip mismatch for '{san_str}'");
        pos.make(mv);
    }

    // (3) UCI: position fen vs position startpos moves → same legal bestmove.
    let final_pos = game.position();
    let final_fen = final_pos.to_fen();
    let uci_moves: Vec<String> = moves.iter().map(|m| m.to_uci()).collect();
    let uci_moves_str = uci_moves.join(" ");

    let mut uci_fen = UciEngine::new();
    let _ = uci_fen.handle(&format!("position fen {final_fen}"));
    let resp_fen = uci_fen.handle("go depth 4");
    let best_fen = resp_fen
        .iter()
        .find(|l| l.starts_with("bestmove "))
        .expect("expected bestmove from fen position");

    let mut uci_start = UciEngine::new();
    let _ = uci_start.handle(&format!("position startpos moves {uci_moves_str}"));
    let resp_start = uci_start.handle("go depth 4");
    let best_start = resp_start
        .iter()
        .find(|l| l.starts_with("bestmove "))
        .expect("expected bestmove from startpos");

    assert_eq!(best_fen, best_start, "UCI bestmove should be identical");

    // Verify the bestmove is legal in the final position.
    let best_str = best_fen.strip_prefix("bestmove ").unwrap();
    let best_mv = final_pos
        .parse_uci(best_str)
        .expect("bestmove must be legal");
    assert!(!best_mv.is_none());

    // (4) perft symmetry and divide.
    let p3 = perft(final_pos, 3);
    let mirrored = final_pos.mirrored();
    let p3_mirror = perft(&mirrored, 3);
    assert_eq!(
        p3, p3_mirror,
        "perft(3) must equal perft(3) of the mirrored position"
    );

    // Sum of perft(depth-1) over all legal first moves == perft(depth).
    let legal = final_pos.legal_moves();
    let mut sum = 0u64;
    for &mv in legal.as_slice() {
        let mut next = final_pos.clone();
        next.make(mv);
        sum += perft(&next, 2);
    }
    assert_eq!(sum, p3, "sum of perft(2) over children must equal perft(3)");

    // (5) Bad FEN does not panic; engine still works afterwards.
    let mut uci_bad = UciEngine::new();
    let _ = uci_bad.handle("position fen zly-fen");
    let _ = uci_bad.handle("position startpos");
    let resp_bad = uci_bad.handle("go depth 1");
    assert!(
        resp_bad.iter().any(|l| l.starts_with("bestmove ")),
        "engine must produce a bestmove after recovering from a bad FEN"
    );
}
