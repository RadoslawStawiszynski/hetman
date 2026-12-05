//! Alpha-beta (negamax / PVS) search with iterative deepening, a Zobrist
//! transposition table, MVV-LVA / killer / history move ordering, null-move
//! pruning, late-move reductions and quiescence search.

use crate::board::*;
use crate::eval::{evaluate, piece_value};

pub const MATE: i32 = 30000;
pub const MATE_BOUND: i32 = MATE - 200;
const INF: i32 = 32000;
pub const MAX_PLY: usize = 96;

#[cfg(target_arch = "wasm32")]
mod clock {
    use wasm_bindgen::prelude::wasm_bindgen;
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = Date, js_name = now)]
        fn date_now() -> f64;
    }
    pub fn now_ms() -> f64 {
        date_now()
    }
}
#[cfg(not(target_arch = "wasm32"))]
mod clock {
    pub fn now_ms() -> f64 {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
}
pub use clock::now_ms;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_depth: u8,
    pub time_ms: f64,
    pub max_nodes: u64,
}

/// Difficulty presets. Weak levels combine a shallow depth with evaluation
/// noise so that they make human-like mistakes instead of random moves.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub limits: Limits,
    pub noise: i32,
}

pub fn level(n: u8) -> Level {
    let (max_depth, time_ms, noise) = match n {
        0 | 1 => (1, 200.0, 220),
        2 => (2, 300.0, 90),
        3 => (4, 800.0, 25),
        4 => (8, 1500.0, 0),
        _ => (64, 3500.0, 0),
    };
    Level {
        limits: Limits {
            max_depth,
            time_ms,
            max_nodes: u64::MAX,
        },
        noise,
    }
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub best: Move,
    /// Score in centipawns from the side to move's point of view.
    pub score: i32,
    pub depth: u8,
    pub nodes: u64,
    pub time_ms: f64,
    pub pv: Vec<Move>,
}

const TT_EXACT: u8 = 0;
const TT_LOWER: u8 = 1;
const TT_UPPER: u8 = 2;

#[derive(Clone, Copy)]
struct TtEntry {
    key: u64,
    mv: Move,
    score: i16,
    depth: i8,
    flag: u8,
}

const EMPTY_ENTRY: TtEntry = TtEntry {
    key: 0,
    mv: Move::NONE,
    score: 0,
    depth: -1,
    flag: 0,
};

pub struct Searcher {
    tt: Vec<TtEntry>,
    mask: usize,
    killers: [[Move; 2]; MAX_PLY + 2],
    history: Vec<i32>,
    path: Vec<u64>,
    nodes: u64,
    stopped: bool,
    start: f64,
    time_ms: f64,
    max_nodes: u64,
    iter_depth: i32,
    noise: i32,
    root_best: Move,
}

impl Default for Searcher {
    fn default() -> Self {
        Searcher::new(18)
    }
}

fn mate_to_tt(score: i32, ply: usize) -> i32 {
    if score > MATE_BOUND {
        score + ply as i32
    } else if score < -MATE_BOUND {
        score - ply as i32
    } else {
        score
    }
}
fn mate_from_tt(score: i32, ply: usize) -> i32 {
    if score > MATE_BOUND {
        score - ply as i32
    } else if score < -MATE_BOUND {
        score + ply as i32
    } else {
        score
    }
}

impl Searcher {
    /// `tt_bits`: the transposition table holds 2^bits entries (16 bytes each).
    pub fn new(tt_bits: u32) -> Searcher {
        let size = 1usize << tt_bits;
        Searcher {
            tt: vec![EMPTY_ENTRY; size],
            mask: size - 1,
            killers: [[Move::NONE; 2]; MAX_PLY + 2],
            history: vec![0; 2 * 64 * 64],
            path: Vec::new(),
            nodes: 0,
            stopped: false,
            start: 0.0,
            time_ms: f64::MAX,
            max_nodes: u64::MAX,
            iter_depth: 0,
            noise: 0,
            root_best: Move::NONE,
        }
    }

    pub fn clear(&mut self) {
        self.tt.iter_mut().for_each(|e| *e = EMPTY_ENTRY);
        self.history.iter_mut().for_each(|h| *h = 0);
        self.killers = [[Move::NONE; 2]; MAX_PLY + 2];
    }

    /// Search `pos`. `history` holds the hashes of all earlier game positions
    /// *including* the current one (for repetition detection).
    pub fn search(
        &mut self,
        pos: &Position,
        history: &[u64],
        limits: Limits,
        noise: i32,
    ) -> SearchResult {
        self.nodes = 0;
        self.stopped = false;
        self.start = now_ms();
        self.time_ms = limits.time_ms;
        self.max_nodes = limits.max_nodes;
        self.noise = noise;
        self.path.clear();
        self.path.extend_from_slice(history);
        if self.path.last() != Some(&pos.hash) {
            self.path.push(pos.hash);
        }
        self.killers = [[Move::NONE; 2]; MAX_PLY + 2];
        for h in self.history.iter_mut() {
            *h /= 4;
        }

        let legal = pos.legal_moves();
        let mut result = SearchResult {
            best: legal.as_slice().first().copied().unwrap_or(Move::NONE),
            score: 0,
            depth: 0,
            nodes: 0,
            time_ms: 0.0,
            pv: Vec::new(),
        };
        if legal.n == 0 {
            result.score = if pos.in_check() { -MATE } else { 0 };
            return result;
        }
        if legal.n == 1 && limits.max_depth > 1 {
            // Forced move: still report a shallow score for the evaluation bar.
            let l = Limits {
                max_depth: 6,
                time_ms: limits.time_ms.min(300.0),
                ..limits
            };
            return self.iterate(pos, l, result);
        }
        self.iterate(pos, limits, result)
    }

    fn iterate(
        &mut self,
        pos: &Position,
        limits: Limits,
        mut result: SearchResult,
    ) -> SearchResult {
        for depth in 1..=limits.max_depth as i32 {
            self.iter_depth = depth;
            self.root_best = Move::NONE;
            let score = self.negamax(pos, depth, 0, -INF, INF, false);
            if self.stopped && depth > 1 {
                break;
            }
            if !self.root_best.is_none() {
                result.best = self.root_best;
                result.score = score;
                result.depth = depth as u8;
                result.pv = self.extract_pv(pos, result.best, depth as usize);
            }
            let elapsed = now_ms() - self.start;
            if score.abs() > MATE_BOUND && depth >= 4 {
                break; // mate found: no need to search deeper
            }
            if elapsed > self.time_ms * 0.55 || self.stopped {
                break;
            }
        }
        result.nodes = self.nodes;
        result.time_ms = now_ms() - self.start;
        result
    }

    fn extract_pv(&self, pos: &Position, first: Move, max: usize) -> Vec<Move> {
        let mut pv = vec![first];
        let mut p = pos.clone();
        p.make(first);
        let mut seen = vec![p.hash];
        while pv.len() < max.max(1) + 4 {
            let e = self.tt[(p.hash as usize) & self.mask];
            if e.key != p.hash || e.mv.is_none() {
                break;
            }
            let Some(next) = p.is_legal_after(e.mv) else {
                break;
            };
            if !p.legal_moves().as_slice().contains(&e.mv) || seen.contains(&next.hash) {
                break;
            }
            pv.push(e.mv);
            seen.push(next.hash);
            p = next;
        }
        pv
    }

    #[inline]
    fn check_stop(&mut self) {
        if self.nodes & 1023 == 0
            && self.iter_depth > 1
            && (self.nodes >= self.max_nodes || now_ms() - self.start >= self.time_ms)
        {
            self.stopped = true;
        }
    }

    fn eval(&self, pos: &Position) -> i32 {
        let e = evaluate(pos);
        if self.noise > 0 && e.abs() < 5000 {
            let h = pos.hash.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
            e + (h % (2 * self.noise as u64 + 1)) as i32 - self.noise
        } else {
            e
        }
    }

    fn is_repetition(&self, pos: &Position) -> bool {
        let n = self.path.len();
        if n < 3 {
            return false;
        }
        let limit = (pos.halfmove as usize).min(n - 1);
        let mut i = 2;
        while i <= limit {
            if self.path[n - 1 - i] == pos.hash {
                return true;
            }
            i += 2;
        }
        false
    }

    fn order_score(&self, pos: &Position, mv: Move, tt_move: Move, ply: usize) -> i32 {
        if mv == tt_move {
            return 2_000_000;
        }
        let victim = if pos.is_capture(mv) {
            let t = pos.board[mv.to() as usize];
            if t == 0 {
                PAWN
            } else {
                piece_kind(t)
            }
        } else {
            0
        };
        let attacker = piece_kind(pos.board[mv.from() as usize]);
        if victim != 0 {
            return 1_000_000 + piece_value(victim) * 10 - piece_value(attacker) / 10
                + i32::from(mv.promo() == QUEEN) * 8000;
        }
        if mv.promo() == QUEEN {
            return 950_000;
        }
        if ply < MAX_PLY {
            if self.killers[ply][0] == mv {
                return 900_000;
            }
            if self.killers[ply][1] == mv {
                return 800_000;
            }
        }
        self.history[(pos.side as usize * 64 + mv.from() as usize) * 64 + mv.to() as usize]
    }

    fn negamax(
        &mut self,
        pos: &Position,
        mut depth: i32,
        ply: usize,
        mut alpha: i32,
        beta: i32,
        can_null: bool,
    ) -> i32 {
        self.nodes += 1;
        self.check_stop();
        if self.stopped {
            return 0;
        }
        let root = ply == 0;
        if !root {
            if pos.halfmove >= 100 || self.is_repetition(pos) {
                return 0;
            }
            // Mate-distance pruning.
            alpha = alpha.max(-MATE + ply as i32);
            let b = beta.min(MATE - ply as i32 - 1);
            if alpha >= b {
                return alpha;
            }
        }
        if ply >= MAX_PLY - 1 {
            return self.eval(pos);
        }
        let in_check = pos.in_check();
        if in_check {
            depth += 1;
        }
        if depth <= 0 {
            return self.qsearch(pos, ply, alpha, beta);
        }

        let key = pos.hash;
        let entry = self.tt[(key as usize) & self.mask];
        let mut tt_move = Move::NONE;
        if entry.key == key {
            tt_move = entry.mv;
            if !root && entry.depth as i32 >= depth {
                let s = mate_from_tt(entry.score as i32, ply);
                match entry.flag {
                    TT_EXACT => return s,
                    TT_LOWER if s >= beta => return s,
                    TT_UPPER if s <= alpha => return s,
                    _ => {}
                }
            }
        }

        let pv_node = beta - alpha > 1;
        let static_eval = if in_check { -INF } else { self.eval(pos) };

        // Reverse futility pruning.
        if !pv_node && !in_check && depth <= 3 && beta.abs() < MATE_BOUND {
            let margin = 110 * depth;
            if static_eval - margin >= beta {
                return static_eval - margin;
            }
        }

        // Null-move pruning.
        if can_null
            && !pv_node
            && !in_check
            && depth >= 3
            && static_eval >= beta
            && pos.has_non_pawn_material(pos.side)
        {
            let mut next = pos.clone();
            next.make_null();
            self.path.push(next.hash);
            let r = 2 + depth / 4;
            let s = -self.negamax(&next, depth - 1 - r, ply + 1, -beta, -beta + 1, false);
            self.path.pop();
            if self.stopped {
                return 0;
            }
            if s >= beta {
                return if s > MATE_BOUND { beta } else { s };
            }
        }

        let moves = pos.legal_moves();
        if moves.n == 0 {
            return if in_check { -MATE + ply as i32 } else { 0 };
        }
        let mut scores = [0i32; 256];
        for i in 0..moves.n {
            scores[i] = self.order_score(pos, moves.m[i], tt_move, ply);
        }
        let mut order = moves.m;

        let orig_alpha = alpha;
        let mut best = -INF;
        let mut best_move = Move::NONE;
        for i in 0..moves.n {
            // Selection sort: bring the best-scored remaining move forward.
            let mut bi = i;
            for j in (i + 1)..moves.n {
                if scores[j] > scores[bi] {
                    bi = j;
                }
            }
            scores.swap(i, bi);
            order.swap(i, bi);
            let mv = order[i];

            let quiet = !pos.is_capture(mv) && mv.promo() == 0;
            let mut next = pos.clone();
            next.make(mv);
            self.path.push(next.hash);

            let mut score;
            if i == 0 {
                score = -self.negamax(&next, depth - 1, ply + 1, -beta, -alpha, true);
            } else {
                let mut reduction = 0;
                if depth >= 3 && i >= 3 && quiet && !in_check {
                    reduction = 1 + i32::from(i >= 7 && depth >= 5);
                }
                score = -self.negamax(
                    &next,
                    depth - 1 - reduction,
                    ply + 1,
                    -alpha - 1,
                    -alpha,
                    true,
                );
                if score > alpha && (reduction > 0 || score < beta) {
                    score = -self.negamax(&next, depth - 1, ply + 1, -beta, -alpha, true);
                }
            }
            self.path.pop();
            if self.stopped {
                return 0;
            }

            if score > best {
                best = score;
                best_move = mv;
                if score > alpha {
                    alpha = score;
                    if root {
                        self.root_best = mv;
                    }
                    if alpha >= beta {
                        if quiet {
                            if self.killers[ply][0] != mv {
                                self.killers[ply][1] = self.killers[ply][0];
                                self.killers[ply][0] = mv;
                            }
                            let idx = (pos.side as usize * 64 + mv.from() as usize) * 64
                                + mv.to() as usize;
                            self.history[idx] = (self.history[idx] + depth * depth).min(400_000);
                        }
                        break;
                    }
                }
            }
        }
        if root && self.root_best.is_none() {
            self.root_best = best_move;
        }

        let flag = if best >= beta {
            TT_LOWER
        } else if best > orig_alpha {
            TT_EXACT
        } else {
            TT_UPPER
        };
        let slot = &mut self.tt[(key as usize) & self.mask];
        if slot.key != key || slot.depth as i32 <= depth || flag == TT_EXACT {
            *slot = TtEntry {
                key,
                mv: best_move,
                score: mate_to_tt(best, ply) as i16,
                depth: depth as i8,
                flag,
            };
        }
        best
    }

    fn qsearch(&mut self, pos: &Position, ply: usize, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        self.check_stop();
        if self.stopped {
            return 0;
        }
        let stand = self.eval(pos);
        if ply >= MAX_PLY - 1 || stand >= beta {
            return stand;
        }
        if stand > alpha {
            alpha = stand;
        }
        let mut list = MoveList::default();
        pos.pseudo_moves(&mut list, true);
        let mut scores = [0i32; 256];
        for i in 0..list.n {
            scores[i] = self.order_score(pos, list.m[i], Move::NONE, MAX_PLY);
        }
        let mut best = stand;
        for i in 0..list.n {
            let mut bi = i;
            for j in (i + 1)..list.n {
                if scores[j] > scores[bi] {
                    bi = j;
                }
            }
            scores.swap(i, bi);
            list.m.swap(i, bi);
            let mv = list.m[i];
            // Delta pruning: skip captures that cannot raise alpha.
            if pos.is_capture(mv) && mv.promo() == 0 {
                let t = pos.board[mv.to() as usize];
                let gain = if t == 0 {
                    100
                } else {
                    piece_value(piece_kind(t))
                };
                if stand + gain + 200 < alpha {
                    continue;
                }
            }
            let Some(next) = pos.is_legal_after(mv) else {
                continue;
            };
            let score = -self.qsearch(&next, ply + 1, -beta, -alpha);
            if self.stopped {
                return 0;
            }
            if score > best {
                best = score;
                if score > alpha {
                    alpha = score;
                    if alpha >= beta {
                        break;
                    }
                }
            }
        }
        best
    }
}
