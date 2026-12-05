//! Static evaluation: material, piece-square tables (tapered king), and a few
//! pawn-structure and piece-activity terms. Scores are in centipawns.

use crate::board::*;

const VALUE: [i32; 7] = [0, 100, 320, 330, 500, 900, 0];

// Tables are written from White's point of view, rank 8 at the top
// (a8 = index 0), after Tomasz Michniewski's "Simplified Evaluation Function".
#[rustfmt::skip]
const PST_PAWN: [i32; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
    50, 50, 50, 50, 50, 50, 50, 50,
    10, 10, 20, 30, 30, 20, 10, 10,
     5,  5, 10, 25, 25, 10,  5,  5,
     0,  0,  0, 20, 20,  0,  0,  0,
     5, -5,-10,  0,  0,-10, -5,  5,
     5, 10, 10,-20,-20, 10, 10,  5,
     0,  0,  0,  0,  0,  0,  0,  0,
];
#[rustfmt::skip]
const PST_KNIGHT: [i32; 64] = [
   -50,-40,-30,-30,-30,-30,-40,-50,
   -40,-20,  0,  0,  0,  0,-20,-40,
   -30,  0, 10, 15, 15, 10,  0,-30,
   -30,  5, 15, 20, 20, 15,  5,-30,
   -30,  0, 15, 20, 20, 15,  0,-30,
   -30,  5, 10, 15, 15, 10,  5,-30,
   -40,-20,  0,  5,  5,  0,-20,-40,
   -50,-40,-30,-30,-30,-30,-40,-50,
];
#[rustfmt::skip]
const PST_BISHOP: [i32; 64] = [
   -20,-10,-10,-10,-10,-10,-10,-20,
   -10,  0,  0,  0,  0,  0,  0,-10,
   -10,  0,  5, 10, 10,  5,  0,-10,
   -10,  5,  5, 10, 10,  5,  5,-10,
   -10,  0, 10, 10, 10, 10,  0,-10,
   -10, 10, 10, 10, 10, 10, 10,-10,
   -10,  5,  0,  0,  0,  0,  5,-10,
   -20,-10,-10,-10,-10,-10,-10,-20,
];
#[rustfmt::skip]
const PST_ROOK: [i32; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
     5, 10, 10, 10, 10, 10, 10,  5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
     0,  0,  0,  5,  5,  0,  0,  0,
];
#[rustfmt::skip]
const PST_QUEEN: [i32; 64] = [
   -20,-10,-10, -5, -5,-10,-10,-20,
   -10,  0,  0,  0,  0,  0,  0,-10,
   -10,  0,  5,  5,  5,  5,  0,-10,
    -5,  0,  5,  5,  5,  5,  0, -5,
     0,  0,  5,  5,  5,  5,  0, -5,
   -10,  5,  5,  5,  5,  5,  0,-10,
   -10,  0,  5,  0,  0,  0,  0,-10,
   -20,-10,-10, -5, -5,-10,-10,-20,
];
#[rustfmt::skip]
const PST_KING_MG: [i32; 64] = [
   -30,-40,-40,-50,-50,-40,-40,-30,
   -30,-40,-40,-50,-50,-40,-40,-30,
   -30,-40,-40,-50,-50,-40,-40,-30,
   -30,-40,-40,-50,-50,-40,-40,-30,
   -20,-30,-30,-40,-40,-30,-30,-20,
   -10,-20,-20,-20,-20,-20,-20,-10,
    20, 20,  0,  0,  0,  0, 20, 20,
    20, 30, 10,  0,  0, 10, 30, 20,
];
#[rustfmt::skip]
const PST_KING_EG: [i32; 64] = [
   -50,-40,-30,-20,-20,-30,-40,-50,
   -30,-20,-10,  0,  0,-10,-20,-30,
   -30,-10, 20, 30, 30, 20,-10,-30,
   -30,-10, 30, 40, 40, 30,-10,-30,
   -30,-10, 30, 40, 40, 30,-10,-30,
   -30,-10, 20, 30, 30, 20,-10,-30,
   -30,-30,  0,  0,  0,  0,-30,-30,
   -50,-30,-30,-30,-30,-30,-30,-50,
];

const PASSED_BONUS: [i32; 8] = [0, 5, 10, 20, 35, 60, 100, 0];

/// Material value of a piece kind in centipawns (kings count as 0).
pub fn piece_value(kind: u8) -> i32 {
    VALUE[kind as usize]
}

fn pst(kind: u8, idx: usize, phase: i32) -> i32 {
    match kind {
        PAWN => PST_PAWN[idx],
        KNIGHT => PST_KNIGHT[idx],
        BISHOP => PST_BISHOP[idx],
        ROOK => PST_ROOK[idx],
        QUEEN => PST_QUEEN[idx],
        _ => (PST_KING_MG[idx] * phase + PST_KING_EG[idx] * (24 - phase)) / 24,
    }
}

/// Evaluation from the point of view of the side to move.
pub fn evaluate(pos: &Position) -> i32 {
    if pos.insufficient_material() {
        return 0;
    }
    // Game phase: 24 = all pieces on, 0 = bare kings and pawns.
    let mut phase = 0;
    for &p in pos.board.iter() {
        if p != 0 {
            phase += match piece_kind(p) {
                KNIGHT | BISHOP => 1,
                ROOK => 2,
                QUEEN => 4,
                _ => 0,
            };
        }
    }
    let phase = phase.min(24);

    let mut score = [0i32; 2];
    let mut pawns = [[0u8; 8]; 2]; // bitmask of ranks per file
    let mut bishops = [0; 2];
    let mut rooks: [Vec<usize>; 2] = [Vec::new(), Vec::new()];

    for s in 0..64usize {
        let p = pos.board[s];
        if p == 0 {
            continue;
        }
        let c = piece_color(p) as usize;
        let kind = piece_kind(p);
        let idx = if c == 0 { s ^ 56 } else { s };
        score[c] += VALUE[kind as usize] + pst(kind, idx, phase);
        match kind {
            PAWN => pawns[c][s & 7] |= 1 << (s >> 3),
            BISHOP => bishops[c] += 1,
            ROOK => rooks[c].push(s),
            _ => {}
        }
    }

    for c in 0..2usize {
        if bishops[c] >= 2 {
            score[c] += 30;
        }
        for f in 0..8usize {
            let mine = pawns[c][f];
            if mine == 0 {
                continue;
            }
            let extra = mine.count_ones() as i32 - 1;
            score[c] -= 12 * extra;
            let left = if f > 0 { pawns[c][f - 1] } else { 0 };
            let right = if f < 7 { pawns[c][f + 1] } else { 0 };
            if left == 0 && right == 0 {
                score[c] -= 10;
            }
            for r in 0..8usize {
                if mine & (1 << r) == 0 {
                    continue;
                }
                let enemy = c ^ 1;
                let lo = f.saturating_sub(1);
                let hi = (f + 1).min(7);
                let mut passed = true;
                for em in &pawns[enemy][lo..=hi] {
                    let em = *em;
                    let blocked = if c == 0 {
                        em & !((1u16 << (r + 1)) - 1) as u8
                    } else {
                        em & ((1u16 << r) - 1) as u8
                    };
                    if blocked != 0 {
                        passed = false;
                        break;
                    }
                }
                if passed {
                    let rel = if c == 0 { r } else { 7 - r };
                    score[c] += PASSED_BONUS[rel];
                }
            }
        }
        for &s in &rooks[c] {
            let f = s & 7;
            if pawns[c][f] == 0 {
                score[c] += if pawns[c ^ 1][f] == 0 { 15 } else { 8 };
            }
        }
    }

    let white = score[0] - score[1];
    let stm = if pos.side == WHITE { white } else { -white };
    stm + 8
}
