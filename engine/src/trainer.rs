//! Trainer mode: compares the move a player chose with the engine's best
//! move and produces a structured, language-neutral explanation.

use crate::board::*;
use crate::eval::piece_value;
use crate::game::{san, Game};
use crate::search::{Limits, Searcher, MATE, MATE_BOUND};

pub struct Analysis {
    pub mover: u8,
    pub played: Move,
    pub played_san: String,
    pub best: Move,
    pub best_san: String,
    /// Scores from the mover's point of view, centipawns (mate-clamped by callers).
    pub before: i32,
    pub after: i32,
    pub loss: i32,
    pub class: &'static str,
    pub hint: Hint,
    pub reply_san: String,
    pub depth: u8,
}

pub enum Hint {
    Best,
    Good,
    MateAllowed { moves: i32 },
    MissedMate { moves: i32 },
    Hangs { piece: char },
    MissedCapture { piece: char },
    BetterExists,
}

pub fn clamp_cp(s: i32) -> i32 {
    s.clamp(-1000, 1000)
}

pub fn mate_moves(score: i32) -> i32 {
    let plies = MATE - score.abs();
    (plies + 1) / 2
}

fn classify(loss: i32, is_best: bool) -> &'static str {
    if is_best || loss <= 10 {
        "best"
    } else if loss <= 40 {
        "good"
    } else if loss <= 100 {
        "inaccuracy"
    } else if loss <= 250 {
        "mistake"
    } else {
        "blunder"
    }
}

/// Analyse `played` (a legal move in the current position of `game`).
pub fn analyze(
    searcher: &mut Searcher,
    game: &Game,
    played: Move,
    depth: u8,
    time_ms: f64,
) -> Option<Analysis> {
    let pos = game.position();
    if !pos.legal_moves().as_slice().contains(&played) {
        return None;
    }
    let hashes = game.hashes();
    let limits = Limits {
        max_depth: depth,
        time_ms,
        max_nodes: u64::MAX,
    };
    let before = searcher.search(pos, &hashes, limits, 0);
    let best = before.best;
    let played_san = san(pos, played);
    let best_san = san(pos, best);
    let child = pos.is_legal_after(played)?;

    let (after, reply) = if played == best {
        (
            before.score,
            before.pv.get(1).copied().unwrap_or(Move::NONE),
        )
    } else {
        let mut h = hashes.clone();
        h.push(child.hash);
        let l2 = Limits {
            max_depth: depth.saturating_sub(1).max(1),
            ..limits
        };
        let r = searcher.search(&child, &h, l2, 0);
        (-r.score, r.best)
    };
    let reply_san = if reply.is_none() || child.legal_moves().n == 0 {
        String::new()
    } else {
        san(&child, reply)
    };

    let loss = (clamp_cp(before.score) - clamp_cp(after)).max(0);
    let class = classify(loss, played == best);

    let hint = if played == best || loss <= 10 {
        Hint::Best
    } else if after < -MATE_BOUND {
        Hint::MateAllowed {
            moves: mate_moves(after),
        }
    } else if before.score > MATE_BOUND && after <= MATE_BOUND {
        Hint::MissedMate {
            moves: mate_moves(before.score),
        }
    } else if loss < 60 {
        Hint::Good
    } else {
        let reply_victim = if !reply.is_none() && child.is_capture(reply) {
            let t = child.board[reply.to() as usize];
            if t == 0 {
                PAWN
            } else {
                piece_kind(t)
            }
        } else {
            0
        };
        let best_victim = if pos.is_capture(best) {
            let t = pos.board[best.to() as usize];
            if t == 0 {
                PAWN
            } else {
                piece_kind(t)
            }
        } else {
            0
        };
        if reply_victim != 0 && piece_value(reply_victim) >= 100 && loss >= 60 {
            Hint::Hangs {
                piece: piece_char(make_piece(WHITE, reply_victim)),
            }
        } else if best_victim != 0 && piece_value(best_victim) >= 100 {
            Hint::MissedCapture {
                piece: piece_char(make_piece(WHITE, best_victim)),
            }
        } else {
            Hint::BetterExists
        }
    };

    Some(Analysis {
        mover: pos.side,
        played,
        played_san,
        best,
        best_san,
        before: before.score,
        after,
        loss,
        class,
        hint,
        reply_san,
        depth: before.depth,
    })
}
