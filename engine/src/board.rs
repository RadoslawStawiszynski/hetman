//! Board representation, legal move generation, make-move and FEN.
//!
//! The board is a plain 64-element mailbox (a1 = 0, h8 = 63). Moves are
//! generated pseudo-legally and filtered by making them on a copy of the
//! position ("copy-make") and testing whether the mover's king is attacked.

use crate::zobrist::ZOB;

pub const WHITE: u8 = 0;
pub const BLACK: u8 = 1;

pub const PAWN: u8 = 1;
pub const KNIGHT: u8 = 2;
pub const BISHOP: u8 = 3;
pub const ROOK: u8 = 4;
pub const QUEEN: u8 = 5;
pub const KING: u8 = 6;

pub const CASTLE_WK: u8 = 1;
pub const CASTLE_WQ: u8 = 2;
pub const CASTLE_BK: u8 = 4;
pub const CASTLE_BQ: u8 = 8;

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Piece codes: 0 = empty, 1..=6 white P N B R Q K, 7..=12 black.
#[inline]
pub fn piece_color(p: u8) -> u8 {
    (p - 1) / 6
}
#[inline]
pub fn piece_kind(p: u8) -> u8 {
    (p - 1) % 6 + 1
}
#[inline]
pub fn make_piece(color: u8, kind: u8) -> u8 {
    color * 6 + kind
}

/// A move packed into 16 bits: from (6) | to (6) | promotion kind (3).
#[derive(Copy, Clone, PartialEq, Eq, Default, Debug)]
pub struct Move(pub u16);

impl Move {
    pub const NONE: Move = Move(0);
    #[inline]
    pub fn new(from: u8, to: u8, promo: u8) -> Move {
        Move(from as u16 | (to as u16) << 6 | (promo as u16) << 12)
    }
    #[inline]
    pub fn from(self) -> u8 {
        (self.0 & 63) as u8
    }
    #[inline]
    pub fn to(self) -> u8 {
        ((self.0 >> 6) & 63) as u8
    }
    #[inline]
    pub fn promo(self) -> u8 {
        (self.0 >> 12) as u8
    }
    #[inline]
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
    pub fn to_uci(self) -> String {
        let mut s = String::with_capacity(5);
        s.push_str(&sq_name(self.from()));
        s.push_str(&sq_name(self.to()));
        match self.promo() {
            KNIGHT => s.push('n'),
            BISHOP => s.push('b'),
            ROOK => s.push('r'),
            QUEEN => s.push('q'),
            _ => {}
        }
        s
    }
}

pub fn sq_name(sq: u8) -> String {
    let mut s = String::with_capacity(2);
    s.push((b'a' + (sq & 7)) as char);
    s.push((b'1' + (sq >> 3)) as char);
    s
}

pub fn parse_sq(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    if b.len() != 2 || !(b'a'..=b'h').contains(&b[0]) || !(b'1'..=b'8').contains(&b[1]) {
        return None;
    }
    Some((b[1] - b'1') * 8 + (b[0] - b'a'))
}

/// Fixed-capacity move list (no heap allocation in the hot path).
pub struct MoveList {
    pub m: [Move; 256],
    pub n: usize,
}

impl Default for MoveList {
    fn default() -> Self {
        MoveList {
            m: [Move::NONE; 256],
            n: 0,
        }
    }
}

impl MoveList {
    #[inline]
    pub fn push(&mut self, mv: Move) {
        self.m[self.n] = mv;
        self.n += 1;
    }
    pub fn as_slice(&self) -> &[Move] {
        &self.m[..self.n]
    }
}

const fn leaper(deltas: &[(i8, i8)]) -> [u64; 64] {
    let mut t = [0u64; 64];
    let mut s = 0;
    while s < 64 {
        let f = (s % 8) as i8;
        let r = (s / 8) as i8;
        let mut i = 0;
        while i < deltas.len() {
            let nf = f + deltas[i].0;
            let nr = r + deltas[i].1;
            if nf >= 0 && nf < 8 && nr >= 0 && nr < 8 {
                t[s] |= 1u64 << (nr * 8 + nf);
            }
            i += 1;
        }
        s += 1;
    }
    t
}

static KNIGHT_ATT: [u64; 64] = leaper(&[
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
]);
static KING_ATT: [u64; 64] = leaper(&[
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
]);

const ORTHO: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const DIAG: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

/// Castling-rights mask applied when a move touches a given square.
fn castle_mask(sq: u8) -> u8 {
    match sq {
        0 => !CASTLE_WQ,
        7 => !CASTLE_WK,
        4 => !(CASTLE_WK | CASTLE_WQ),
        56 => !CASTLE_BQ,
        63 => !CASTLE_BK,
        60 => !(CASTLE_BK | CASTLE_BQ),
        _ => 0xFF,
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Position {
    pub board: [u8; 64],
    pub side: u8,
    pub castling: u8,
    /// En-passant target square, or -1. Only set when a capture is possible.
    pub ep: i8,
    pub halfmove: u16,
    pub fullmove: u16,
    pub hash: u64,
    pub king: [u8; 2],
}

impl Default for Position {
    fn default() -> Self {
        Position::start()
    }
}

impl Position {
    pub fn start() -> Position {
        Position::from_fen(START_FEN).expect("start fen is valid")
    }

    pub fn from_fen(fen: &str) -> Result<Position, String> {
        let mut it = fen.split_whitespace();
        let placement = it.next().ok_or("empty FEN")?;
        let side = it.next().unwrap_or("w");
        let castling = it.next().unwrap_or("-");
        let ep = it.next().unwrap_or("-");
        let halfmove = it.next().unwrap_or("0");
        let fullmove = it.next().unwrap_or("1");

        let mut board = [0u8; 64];
        let rows: Vec<&str> = placement.split('/').collect();
        if rows.len() != 8 {
            return Err("FEN: expected 8 ranks".into());
        }
        for (i, row) in rows.iter().enumerate() {
            let rank = 7 - i;
            let mut file = 0usize;
            for ch in row.chars() {
                if let Some(d) = ch.to_digit(10) {
                    file += d as usize;
                } else {
                    let color = if ch.is_ascii_uppercase() {
                        WHITE
                    } else {
                        BLACK
                    };
                    let kind = match ch.to_ascii_lowercase() {
                        'p' => PAWN,
                        'n' => KNIGHT,
                        'b' => BISHOP,
                        'r' => ROOK,
                        'q' => QUEEN,
                        'k' => KING,
                        _ => return Err(format!("FEN: bad piece '{ch}'")),
                    };
                    if file > 7 {
                        return Err("FEN: rank too long".into());
                    }
                    board[rank * 8 + file] = make_piece(color, kind);
                    file += 1;
                }
            }
            if file != 8 {
                return Err("FEN: rank does not have 8 files".into());
            }
        }

        let side = match side {
            "w" => WHITE,
            "b" => BLACK,
            _ => return Err("FEN: bad side to move".into()),
        };

        let mut c = 0u8;
        if castling != "-" {
            for ch in castling.chars() {
                c |= match ch {
                    'K' => CASTLE_WK,
                    'Q' => CASTLE_WQ,
                    'k' => CASTLE_BK,
                    'q' => CASTLE_BQ,
                    _ => return Err("FEN: bad castling field".into()),
                };
            }
        }
        // Drop castling rights that are impossible given the piece placement.
        if board[4] != make_piece(WHITE, KING) {
            c &= !(CASTLE_WK | CASTLE_WQ);
        }
        if board[60] != make_piece(BLACK, KING) {
            c &= !(CASTLE_BK | CASTLE_BQ);
        }
        if board[7] != make_piece(WHITE, ROOK) {
            c &= !CASTLE_WK;
        }
        if board[0] != make_piece(WHITE, ROOK) {
            c &= !CASTLE_WQ;
        }
        if board[63] != make_piece(BLACK, ROOK) {
            c &= !CASTLE_BK;
        }
        if board[56] != make_piece(BLACK, ROOK) {
            c &= !CASTLE_BQ;
        }

        let mut king = [64u8; 2];
        let mut kings = [0; 2];
        for (s, &p) in board.iter().enumerate() {
            if p != 0 && piece_kind(p) == KING {
                let col = piece_color(p) as usize;
                king[col] = s as u8;
                kings[col] += 1;
            }
        }
        if kings != [1, 1] {
            return Err("FEN: each side needs exactly one king".into());
        }
        if board[..8]
            .iter()
            .chain(board[56..].iter())
            .any(|&p| p != 0 && piece_kind(p) == PAWN)
        {
            return Err("FEN: pawn on the first or last rank".into());
        }

        let ep_sq = if ep == "-" {
            -1
        } else {
            parse_sq(ep).ok_or("FEN: bad en passant square")? as i8
        };

        let mut pos = Position {
            board,
            side,
            castling: c,
            ep: -1,
            halfmove: halfmove.parse().unwrap_or(0),
            fullmove: fullmove.parse().unwrap_or(1).max(1),
            hash: 0,
            king,
        };
        if ep_sq >= 0 {
            let rank = ep_sq >> 3;
            let expected = if side == WHITE { 5 } else { 2 };
            if rank == expected {
                pos.ep = ep_sq;
                if !pos.ep_capturable() {
                    pos.ep = -1;
                }
            }
        }
        if pos.is_attacked(pos.king[(side ^ 1) as usize], side) {
            return Err("FEN: the side not to move is in check".into());
        }
        pos.hash = pos.compute_hash();
        Ok(pos)
    }

    pub fn to_fen(&self) -> String {
        let mut s = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                let p = self.board[rank * 8 + file];
                if p == 0 {
                    empty += 1;
                } else {
                    if empty > 0 {
                        s.push_str(&empty.to_string());
                        empty = 0;
                    }
                    s.push(piece_char(p));
                }
            }
            if empty > 0 {
                s.push_str(&empty.to_string());
            }
            if rank > 0 {
                s.push('/');
            }
        }
        s.push(' ');
        s.push(if self.side == WHITE { 'w' } else { 'b' });
        s.push(' ');
        if self.castling == 0 {
            s.push('-');
        } else {
            for (flag, ch) in [
                (CASTLE_WK, 'K'),
                (CASTLE_WQ, 'Q'),
                (CASTLE_BK, 'k'),
                (CASTLE_BQ, 'q'),
            ] {
                if self.castling & flag != 0 {
                    s.push(ch);
                }
            }
        }
        s.push(' ');
        if self.ep >= 0 {
            s.push_str(&sq_name(self.ep as u8));
        } else {
            s.push('-');
        }
        s.push_str(&format!(" {} {}", self.halfmove, self.fullmove));
        s
    }

    /// Is there a pawn of the side to move that could capture en passant?
    fn ep_capturable(&self) -> bool {
        if self.ep < 0 {
            return false;
        }
        let ep = self.ep as usize;
        let file = ep & 7;
        let pawn = make_piece(self.side, PAWN);
        let from_rank = if self.side == WHITE { ep - 8 } else { ep + 8 };
        (file > 0 && self.board[from_rank - 1] == pawn)
            || (file < 7 && self.board[from_rank + 1] == pawn)
    }

    pub fn compute_hash(&self) -> u64 {
        let mut h = 0u64;
        for (s, &p) in self.board.iter().enumerate() {
            if p != 0 {
                h ^= ZOB.piece[p as usize][s];
            }
        }
        if self.side == BLACK {
            h ^= ZOB.side;
        }
        h ^= ZOB.castle[self.castling as usize];
        if self.ep >= 0 {
            h ^= ZOB.ep[(self.ep & 7) as usize];
        }
        h
    }

    pub fn is_attacked(&self, sq: u8, by: u8) -> bool {
        let f = (sq & 7) as i8;
        let r = (sq >> 3) as i8;
        let pr = if by == WHITE { r - 1 } else { r + 1 };
        if (0..8).contains(&pr) {
            let pawn = make_piece(by, PAWN);
            for df in [-1i8, 1] {
                let pf = f + df;
                if (0..8).contains(&pf) && self.board[(pr * 8 + pf) as usize] == pawn {
                    return true;
                }
            }
        }
        let knight = make_piece(by, KNIGHT);
        let mut bb = KNIGHT_ATT[sq as usize];
        while bb != 0 {
            let s = bb.trailing_zeros() as usize;
            bb &= bb - 1;
            if self.board[s] == knight {
                return true;
            }
        }
        let king = make_piece(by, KING);
        let mut bb = KING_ATT[sq as usize];
        while bb != 0 {
            let s = bb.trailing_zeros() as usize;
            bb &= bb - 1;
            if self.board[s] == king {
                return true;
            }
        }
        let rook = make_piece(by, ROOK);
        let bishop = make_piece(by, BISHOP);
        let queen = make_piece(by, QUEEN);
        for (dirs, slider) in [(&ORTHO, rook), (&DIAG, bishop)] {
            for &(df, dr) in dirs {
                let (mut cf, mut cr) = (f + df, r + dr);
                while (0..8).contains(&cf) && (0..8).contains(&cr) {
                    let p = self.board[(cr * 8 + cf) as usize];
                    if p != 0 {
                        if p == slider || p == queen {
                            return true;
                        }
                        break;
                    }
                    cf += df;
                    cr += dr;
                }
            }
        }
        false
    }

    #[inline]
    pub fn in_check(&self) -> bool {
        self.is_attacked(self.king[self.side as usize], self.side ^ 1)
    }

    /// Is this move a capture (including en passant)?
    #[inline]
    pub fn is_capture(&self, mv: Move) -> bool {
        self.board[mv.to() as usize] != 0
            || (piece_kind(self.board[mv.from() as usize]) == PAWN && mv.to() as i8 == self.ep)
    }

    /// Generate pseudo-legal moves. With `captures_only`, only captures and
    /// queen promotions are produced (for quiescence search).
    pub fn pseudo_moves(&self, list: &mut MoveList, captures_only: bool) {
        let us = self.side;
        let them = us ^ 1;
        for from in 0..64usize {
            let p = self.board[from];
            if p == 0 || piece_color(p) != us {
                continue;
            }
            let kind = piece_kind(p);
            let f = (from & 7) as i8;
            let r = (from >> 3) as i8;
            match kind {
                PAWN => self.gen_pawn(list, from, captures_only),
                KNIGHT | KING => {
                    let mut bb = if kind == KNIGHT {
                        KNIGHT_ATT[from]
                    } else {
                        KING_ATT[from]
                    };
                    while bb != 0 {
                        let to = bb.trailing_zeros() as usize;
                        bb &= bb - 1;
                        let t = self.board[to];
                        if t == 0 {
                            if !captures_only {
                                list.push(Move::new(from as u8, to as u8, 0));
                            }
                        } else if piece_color(t) == them {
                            list.push(Move::new(from as u8, to as u8, 0));
                        }
                    }
                }
                _ => {
                    let ortho = kind == ROOK || kind == QUEEN;
                    let diag = kind == BISHOP || kind == QUEEN;
                    for (enabled, dirs) in [(ortho, &ORTHO), (diag, &DIAG)] {
                        if !enabled {
                            continue;
                        }
                        for &(df, dr) in dirs {
                            let (mut cf, mut cr) = (f + df, r + dr);
                            while (0..8).contains(&cf) && (0..8).contains(&cr) {
                                let to = (cr * 8 + cf) as usize;
                                let t = self.board[to];
                                if t == 0 {
                                    if !captures_only {
                                        list.push(Move::new(from as u8, to as u8, 0));
                                    }
                                } else {
                                    if piece_color(t) == them {
                                        list.push(Move::new(from as u8, to as u8, 0));
                                    }
                                    break;
                                }
                                cf += df;
                                cr += dr;
                            }
                        }
                    }
                }
            }
        }
        if !captures_only {
            self.gen_castling(list);
        }
    }

    fn gen_pawn(&self, list: &mut MoveList, from: usize, captures_only: bool) {
        let us = self.side;
        let f = (from & 7) as i8;
        let r = from >> 3;
        let (dir, start_rank, promo_rank): (i8, usize, usize) =
            if us == WHITE { (8, 1, 6) } else { (-8, 6, 1) };
        let add = |list: &mut MoveList, to: usize| {
            if r == promo_rank {
                // Quiescence only needs queen promotions.
                list.push(Move::new(from as u8, to as u8, QUEEN));
                if !captures_only {
                    list.push(Move::new(from as u8, to as u8, ROOK));
                    list.push(Move::new(from as u8, to as u8, BISHOP));
                    list.push(Move::new(from as u8, to as u8, KNIGHT));
                }
            } else {
                list.push(Move::new(from as u8, to as u8, 0));
            }
        };
        let one = (from as i8 + dir) as usize;
        if self.board[one] == 0 {
            if !captures_only || r == promo_rank {
                add(list, one);
            }
            if !captures_only && r == start_rank {
                let two = (from as i8 + 2 * dir) as usize;
                if self.board[two] == 0 {
                    list.push(Move::new(from as u8, two as u8, 0));
                }
            }
        }
        for df in [-1i8, 1] {
            let nf = f + df;
            if !(0..8).contains(&nf) {
                continue;
            }
            let to = (from as i8 + dir + df) as usize;
            let t = self.board[to];
            if t != 0 && piece_color(t) != us {
                add(list, to);
            } else if t == 0 && to as i8 == self.ep {
                list.push(Move::new(from as u8, to as u8, 0));
            }
        }
    }

    fn gen_castling(&self, list: &mut MoveList) {
        let (ks, qs, base, them) = if self.side == WHITE {
            (CASTLE_WK, CASTLE_WQ, 0usize, BLACK)
        } else {
            (CASTLE_BK, CASTLE_BQ, 56usize, WHITE)
        };
        if self.castling & (ks | qs) == 0 {
            return;
        }
        let e = base + 4;
        if self.is_attacked(e as u8, them) {
            return;
        }
        if self.castling & ks != 0
            && self.board[base + 5] == 0
            && self.board[base + 6] == 0
            && !self.is_attacked((base + 5) as u8, them)
            && !self.is_attacked((base + 6) as u8, them)
        {
            list.push(Move::new(e as u8, (base + 6) as u8, 0));
        }
        if self.castling & qs != 0
            && self.board[base + 1] == 0
            && self.board[base + 2] == 0
            && self.board[base + 3] == 0
            && !self.is_attacked((base + 2) as u8, them)
            && !self.is_attacked((base + 3) as u8, them)
        {
            list.push(Move::new(e as u8, (base + 2) as u8, 0));
        }
    }

    /// Apply a (pseudo-legal) move in place, updating the hash incrementally.
    pub fn make(&mut self, mv: Move) {
        let from = mv.from() as usize;
        let to = mv.to() as usize;
        let piece = self.board[from];
        let kind = piece_kind(piece);
        let us = self.side;
        let captured = self.board[to];
        let mut h = self.hash;

        // Remove old ep / castling contributions.
        if self.ep >= 0 {
            h ^= ZOB.ep[(self.ep & 7) as usize];
        }
        h ^= ZOB.castle[self.castling as usize];

        h ^= ZOB.piece[piece as usize][from];
        self.board[from] = 0;
        if captured != 0 {
            h ^= ZOB.piece[captured as usize][to];
        }
        let placed = if mv.promo() != 0 {
            make_piece(us, mv.promo())
        } else {
            piece
        };
        self.board[to] = placed;
        h ^= ZOB.piece[placed as usize][to];

        if kind == PAWN && to as i8 == self.ep && captured == 0 {
            let cap_sq = if us == WHITE { to - 8 } else { to + 8 };
            let cp = self.board[cap_sq];
            h ^= ZOB.piece[cp as usize][cap_sq];
            self.board[cap_sq] = 0;
        }

        if kind == KING {
            self.king[us as usize] = to as u8;
            if to.abs_diff(from) == 2 {
                let (rf, rt) = if to > from {
                    (from + 3, from + 1)
                } else {
                    (from - 4, from - 1)
                };
                let rook = self.board[rf];
                self.board[rf] = 0;
                self.board[rt] = rook;
                h ^= ZOB.piece[rook as usize][rf];
                h ^= ZOB.piece[rook as usize][rt];
            }
        }

        self.castling &= castle_mask(from as u8) & castle_mask(to as u8);
        h ^= ZOB.castle[self.castling as usize];

        self.ep = -1;
        if kind == PAWN && to.abs_diff(from) == 16 {
            self.ep = ((from + to) / 2) as i8;
        }

        if kind == PAWN || captured != 0 {
            self.halfmove = 0;
        } else {
            self.halfmove += 1;
        }
        if us == BLACK {
            self.fullmove += 1;
        }
        self.side ^= 1;
        h ^= ZOB.side;
        // The ep square only counts when the new side to move can capture.
        if self.ep >= 0 && !self.ep_capturable() {
            self.ep = -1;
        }
        if self.ep >= 0 {
            h ^= ZOB.ep[(self.ep & 7) as usize];
        }
        self.hash = h;
    }

    /// Pass the move (for null-move pruning).
    pub fn make_null(&mut self) {
        if self.ep >= 0 {
            self.hash ^= ZOB.ep[(self.ep & 7) as usize];
            self.ep = -1;
        }
        self.side ^= 1;
        self.hash ^= ZOB.side;
        self.halfmove += 1;
    }

    pub fn legal_moves(&self) -> MoveList {
        let mut pseudo = MoveList::default();
        self.pseudo_moves(&mut pseudo, false);
        let mut out = MoveList::default();
        let us = self.side as usize;
        for &mv in pseudo.as_slice() {
            let mut next = self.clone();
            next.make(mv);
            if !next.is_attacked(next.king[us], next.side) {
                out.push(mv);
            }
        }
        out
    }

    /// Does making `mv` leave the mover's own king safe?
    pub fn is_legal_after(&self, mv: Move) -> Option<Position> {
        let mut next = self.clone();
        next.make(mv);
        if next.is_attacked(next.king[self.side as usize], next.side) {
            None
        } else {
            Some(next)
        }
    }

    /// Resolve a UCI string ("e2e4", "e7e8q") against the legal moves.
    pub fn parse_uci(&self, s: &str) -> Option<Move> {
        let s = s.trim();
        if s.len() < 4 || !s.is_char_boundary(4) {
            return None;
        }
        let from = parse_sq(&s[0..2])?;
        let to = parse_sq(&s[2..4])?;
        let promo = match s[4..].chars().next() {
            None => 0,
            Some('n') | Some('N') => KNIGHT,
            Some('b') | Some('B') => BISHOP,
            Some('r') | Some('R') => ROOK,
            Some('q') | Some('Q') => QUEEN,
            _ => return None,
        };
        self.legal_moves()
            .as_slice()
            .iter()
            .copied()
            .find(|m| m.from() == from && m.to() == to && m.promo() == promo)
    }

    /// FIDE dead-position shortcuts: K v K, K+minor v K, bishops all on one colour.
    pub fn insufficient_material(&self) -> bool {
        let mut knights = 0;
        let mut bishops = [0u8; 2]; // bishops on light / dark squares
        for (s, &p) in self.board.iter().enumerate() {
            if p == 0 {
                continue;
            }
            match piece_kind(p) {
                PAWN | ROOK | QUEEN => return false,
                KNIGHT => knights += 1,
                BISHOP => bishops[((s & 7) + (s >> 3)) & 1] += 1,
                _ => {}
            }
        }
        let b = bishops[0] + bishops[1];
        if knights + b <= 1 {
            return true;
        }
        knights == 0 && (bishops[0] == 0 || bishops[1] == 0)
    }

    pub fn has_non_pawn_material(&self, color: u8) -> bool {
        self.board
            .iter()
            .any(|&p| p != 0 && piece_color(p) == color && !matches!(piece_kind(p), PAWN | KING))
    }

    /// Returns the vertically mirrored position with colors swapped.
    /// The board is reflected across the horizontal midline (rank r → rank 7−r),
    /// piece colors are exchanged, side to move is flipped, castling rights are
    /// swapped (K↔k, Q↔q), and the en-passant target is mirrored.
    /// The Zobrist hash is recomputed from scratch.
    pub fn mirrored(&self) -> Position {
        let mut board = [0u8; 64];
        for (s, &p) in self.board.iter().enumerate() {
            if p != 0 {
                let ms = s ^ 56;
                let color = piece_color(p) ^ 1;
                let kind = piece_kind(p);
                board[ms] = make_piece(color, kind);
            }
        }

        let side = self.side ^ 1;

        let mut castling = 0u8;
        if self.castling & CASTLE_WK != 0 {
            castling |= CASTLE_BK;
        }
        if self.castling & CASTLE_WQ != 0 {
            castling |= CASTLE_BQ;
        }
        if self.castling & CASTLE_BK != 0 {
            castling |= CASTLE_WK;
        }
        if self.castling & CASTLE_BQ != 0 {
            castling |= CASTLE_WQ;
        }

        let ep = if self.ep >= 0 {
            ((self.ep as usize) ^ 56) as i8
        } else {
            -1
        };

        let mut king = [0u8; 2];
        for (s, &p) in board.iter().enumerate() {
            if p != 0 && piece_kind(p) == KING {
                king[piece_color(p) as usize] = s as u8;
            }
        }

        let mut pos = Position {
            board,
            side,
            castling,
            ep,
            halfmove: self.halfmove,
            fullmove: self.fullmove,
            hash: 0,
            king,
        };
        pos.hash = pos.compute_hash();
        pos
    }
}

pub fn piece_char(p: u8) -> char {
    let c = match piece_kind(p) {
        PAWN => 'p',
        KNIGHT => 'n',
        BISHOP => 'b',
        ROOK => 'r',
        QUEEN => 'q',
        _ => 'k',
    };
    if piece_color(p) == WHITE {
        c.to_ascii_uppercase()
    } else {
        c
    }
}

/// Count leaf nodes of the legal move tree to `depth` plies.
/// Perft split by first move: `(move, nodes below it)` for every legal move,
/// sorted by the move's UCI text. The counts sum to `perft(pos, depth)`; comparing
/// them with another engine pinpoints which move a generator bug hides under.
pub fn perft_divide(pos: &Position, depth: u32) -> Vec<(Move, u64)> {
    let mut out: Vec<(Move, u64)> = pos
        .legal_moves()
        .as_slice()
        .iter()
        .map(|&mv| {
            let mut next = pos.clone();
            next.make(mv);
            (mv, perft(&next, depth.saturating_sub(1)))
        })
        .collect();
    out.sort_by_key(|(mv, _)| mv.to_uci());
    out
}

pub fn perft(pos: &Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = pos.legal_moves();
    if depth == 1 {
        return moves.n as u64;
    }
    let mut total = 0;
    for &mv in moves.as_slice() {
        let mut next = pos.clone();
        next.make(mv);
        total += perft(&next, depth - 1);
    }
    total
}
