use hetman_engine::uci::UciEngine;

#[test]
fn uci_handshake() {
    let mut eng = UciEngine::new();
    let resp = eng.handle("uci");
    assert!(resp.iter().any(|l| l == "id name Hetman"));
    assert!(resp.iter().any(|l| l.starts_with("id author")));
    assert!(resp.iter().any(|l| l == "uciok"));

    let resp = eng.handle("isready");
    assert_eq!(resp, vec!["readyok".to_string()]);
}

#[test]
fn uci_position_startpos_moves() {
    let mut eng = UciEngine::new();
    eng.handle("position startpos moves e2e4 e7e5");
    let resp = eng.handle("go depth 2");
    let bestmove = resp
        .iter()
        .find(|l| l.starts_with("bestmove "))
        .expect("bestmove line present");
    let mv = bestmove.strip_prefix("bestmove ").unwrap();
    // Must be a valid 4-char UCI square-to-square move.
    assert!(mv.len() >= 4);
    assert!((b'a'..=b'h').contains(&mv.as_bytes()[0]));
    assert!((b'1'..=b'8').contains(&mv.as_bytes()[1]));
    assert!((b'a'..=b'h').contains(&mv.as_bytes()[2]));
    assert!((b'1'..=b'8').contains(&mv.as_bytes()[3]));
}

#[test]
fn uci_finds_mate_in_one() {
    let mut eng = UciEngine::new();
    // White to move: Ra8# (rook a1→a8 delivers mate on the 8th rank).
    let fen = "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1";
    eng.handle(&format!("position fen {fen}"));
    let resp = eng.handle("go depth 3");
    let bestmove = resp
        .iter()
        .find(|l| l.starts_with("bestmove "))
        .expect("bestmove line present");
    assert_eq!(bestmove, "bestmove a1a8");
}

#[test]
fn uci_go_does_not_change_the_position() {
    let mut eng = UciEngine::new();
    eng.handle("position startpos");
    let first = eng.handle("go depth 3");
    let second = eng.handle("go depth 3");
    let best = |r: &[String]| r.iter().find(|l| l.starts_with("bestmove")).cloned();
    assert_eq!(best(&first), best(&second), "same position, same answer");
}

#[test]
fn uci_mate_in_one_reports_mate_1_and_null_move_when_mated() {
    let mut eng = UciEngine::new();
    eng.handle("position fen 6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1");
    let resp = eng.handle("go depth 3");
    assert!(resp.iter().any(|l| l.contains("score mate 1")), "{resp:?}");
    eng.handle("position fen 6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1 moves a1a8");
    assert_eq!(eng.handle("go depth 3"), vec!["bestmove 0000".to_string()]);
}

#[test]
fn uci_reports_invalid_position() {
    let mut eng = UciEngine::new();
    eng.handle("position fen 6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1");
    let resp = eng.handle("position startpos moves e2e4 e2e5");
    assert!(
        resp.iter().any(|l| l.contains("illegal move e2e5")),
        "{resp:?}"
    );
    // The legal prefix (e2e4) was applied, not the previous mate position.
    let go = eng.handle("go depth 2");
    assert!(!go.iter().any(|l| l == "bestmove a1a8"), "{go:?}");
    let resp = eng.handle("position fen not-a-fen");
    assert!(
        resp.iter()
            .any(|l| l.starts_with("info string invalid position")),
        "{resp:?}"
    );
}
