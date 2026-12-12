//! Game state: move history, undo, draw detection, SAN and PGN.

use crate::board::*;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Status {
    Ongoing,
    Checkmate,
    Stalemate,
    DrawFifty,
    DrawRepetition,
    DrawMaterial,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Ongoing => "ongoing",
            Status::Checkmate => "checkmate",
            Status::Stalemate => "stalemate",
            Status::DrawFifty => "fifty",
            Status::DrawRepetition => "repetition",
            Status::DrawMaterial => "material",
        }
    }
}

#[derive(Clone)]
pub struct Game {
    start: Position,
    /// Positions before each played move (so `undo` is a pop).
    before: Vec<Position>,
    pos: Position,
    moves: Vec<Move>,
    sans: Vec<String>,
}

impl Default for Game {
    fn default() -> Self {
        Game::new()
    }
}

impl Game {
    pub fn new() -> Game {
        Game::from_position(Position::start())
    }

    pub fn from_position(pos: Position) -> Game {
        Game {
            start: pos.clone(),
            before: Vec::new(),
            pos,
            moves: Vec::new(),
            sans: Vec::new(),
        }
    }

    pub fn from_fen(fen: &str) -> Result<Game, String> {
        Ok(Game::from_position(Position::from_fen(fen)?))
    }

    /// Start from `fen` and replay space-separated UCI moves.
    pub fn from_start_and_moves(fen: &str, moves: &str) -> Result<Game, String> {
        let mut g = Game::from_fen(fen)?;
        for m in moves.split_whitespace() {
            if !g.play_uci(m) {
                return Err(format!("illegal move in history: {m}"));
            }
        }
        Ok(g)
    }

    /// Parse a PGN game (tag pairs + movetext) into a [`Game`].
    ///
    /// Handles tag pairs with or without a blank line after them, a `[FEN]` tag,
    /// comments (`{...}` and `;` to end of line), NAGs (`$n`), variations `(...)`
    /// (skipped, nesting allowed), move numbers written as `1.`, `1...` or glued
    /// to the move (`1.e4`), and the result token (`1-0`, `0-1`, `1/2-1/2`, `*`).
    /// Any movetext token that is not a legal SAN move is an error, so a game is
    /// never silently truncated.
    pub fn from_pgn(pgn: &str) -> Result<Game, String> {
        let mut fen: Option<String> = None;
        let mut movetext = String::new();
        for line in pgn.lines() {
            let l = line.trim();
            if let Some(tag) = l.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
                let (key, val) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
                if key == "FEN" {
                    fen = Some(val.trim().trim_matches('"').to_string());
                }
            } else {
                movetext.push_str(line);
                movetext.push('\n');
            }
        }

        // Drop comments, NAGs and variations in one pass.
        let mut clean = String::new();
        let (mut depth, mut chars) = (0usize, movetext.chars().peekable());
        while let Some(ch) = chars.next() {
            match ch {
                '{' => {
                    for c in chars.by_ref() {
                        if c == '}' {
                            break;
                        }
                    }
                    clean.push(' ');
                }
                ';' => {
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                    clean.push(' ');
                }
                '(' => depth += 1,
                ')' => {
                    depth = depth.checked_sub(1).ok_or("unbalanced ')' in PGN")?;
                    clean.push(' ');
                }
                '$' => {
                    while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                        chars.next();
                    }
                }
                _ if depth == 0 => clean.push(ch),
                _ => {}
            }
        }
        if depth != 0 {
            return Err("unbalanced '(' in PGN".into());
        }

        let mut game = match fen {
            Some(f) => Game::from_fen(&f)?,
            None => Game::new(),
        };
        for raw in clean.split_whitespace() {
            if matches!(raw, "1-0" | "0-1" | "1/2-1/2" | "*") {
                break;
            }
            // Move numbers: "12." / "12..." alone, or glued to the move ("12.Nf3").
            let token = raw.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            if token.is_empty() {
                continue;
            }
            let mv = parse_san(game.position(), token)
                .ok_or_else(|| format!("illegal or unknown move in PGN: {raw}"))?;
            game.play(mv);
        }
        Ok(game)
    }

    pub fn position(&self) -> &Position {
        &self.pos
    }
    pub fn start_position(&self) -> &Position {
        &self.start
    }
    pub fn moves(&self) -> &[Move] {
        &self.moves
    }
    pub fn sans(&self) -> &[String] {
        &self.sans
    }

    /// Hashes of every position so far, ending with the current one.
    pub fn hashes(&self) -> Vec<u64> {
        let mut v: Vec<u64> = self.before.iter().map(|p| p.hash).collect();
        v.push(self.pos.hash);
        v
    }

    pub fn play(&mut self, mv: Move) -> bool {
        if !self.pos.legal_moves().as_slice().contains(&mv) {
            return false;
        }
        let san = san(&self.pos, mv);
        let next = self.pos.is_legal_after(mv).expect("legal");
        self.before.push(std::mem::replace(&mut self.pos, next));
        self.moves.push(mv);
        self.sans.push(san);
        true
    }

    pub fn play_uci(&mut self, s: &str) -> bool {
        match self.pos.parse_uci(s) {
            Some(m) => self.play(m),
            None => false,
        }
    }

    pub fn undo(&mut self) -> Option<Move> {
        let prev = self.before.pop()?;
        self.pos = prev;
        self.sans.pop();
        self.moves.pop()
    }

    pub fn repetition_count(&self) -> usize {
        let h = self.pos.hash;
        1 + self.before.iter().filter(|p| p.hash == h).count()
    }

    pub fn status(&self) -> Status {
        let moves = self.pos.legal_moves();
        if moves.n == 0 {
            return if self.pos.in_check() {
                Status::Checkmate
            } else {
                Status::Stalemate
            };
        }
        if self.pos.insufficient_material() {
            return Status::DrawMaterial;
        }
        if self.repetition_count() >= 3 {
            return Status::DrawRepetition;
        }
        if self.pos.halfmove >= 100 {
            return Status::DrawFifty;
        }
        Status::Ongoing
    }

    /// PGN result token for the current state ("*" if the game is not over).
    pub fn result(&self) -> &'static str {
        match self.status() {
            Status::Ongoing => "*",
            Status::Checkmate => {
                if self.pos.side == WHITE {
                    "0-1"
                } else {
                    "1-0"
                }
            }
            _ => "1/2-1/2",
        }
    }

    pub fn pgn(&self, white: &str, black: &str, date: &str, result: Option<&str>) -> String {
        let result = result.unwrap_or_else(|| self.result());
        let mut s = String::new();
        let tag = |s: &mut String, k: &str, v: &str| {
            s.push_str(&format!("[{k} \"{}\"]\n", v.replace('"', "'")));
        };
        tag(&mut s, "Event", "Hetman");
        tag(&mut s, "Site", "Hetman (browser)");
        tag(&mut s, "Date", date);
        tag(&mut s, "Round", "-");
        tag(&mut s, "White", white);
        tag(&mut s, "Black", black);
        tag(&mut s, "Result", result);
        if self.start.to_fen() != START_FEN {
            tag(&mut s, "SetUp", "1");
            tag(&mut s, "FEN", &self.start.to_fen());
        }
        s.push('\n');
        let mut text = String::new();
        let first_black = self.start.side == BLACK;
        for (i, san) in self.sans.iter().enumerate() {
            let ply = i + usize::from(first_black);
            let number = self.start.fullmove as usize + ply / 2;
            if ply % 2 == 0 {
                text.push_str(&format!("{number}. "));
            } else if i == 0 {
                text.push_str(&format!("{number}... "));
            }
            text.push_str(san);
            text.push(' ');
        }
        text.push_str(result);
        // Wrap at 80 columns.
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() && line.len() + 1 + word.len() > 80 {
                s.push_str(&line);
                s.push('\n');
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        s.push_str(&line);
        s.push('\n');
        s
    }
}

/// Standard algebraic notation for a legal move in `pos`.
pub fn san(pos: &Position, mv: Move) -> String {
    let from = mv.from();
    let to = mv.to();
    let piece = pos.board[from as usize];
    let kind = piece_kind(piece);
    let mut s = String::new();
    if kind == KING && from.abs_diff(to) == 2 {
        s.push_str(if to > from { "O-O" } else { "O-O-O" });
    } else {
        let capture = pos.is_capture(mv);
        if kind == PAWN {
            if capture {
                s.push((b'a' + (from & 7)) as char);
            }
        } else {
            s.push(piece_char(make_piece(WHITE, kind)));
            let others: Vec<Move> = pos
                .legal_moves()
                .as_slice()
                .iter()
                .copied()
                .filter(|m| {
                    m.to() == to && m.from() != from && pos.board[m.from() as usize] == piece
                })
                .collect();
            if !others.is_empty() {
                let same_file = others.iter().any(|m| m.from() & 7 == from & 7);
                let same_rank = others.iter().any(|m| m.from() >> 3 == from >> 3);
                if !same_file {
                    s.push((b'a' + (from & 7)) as char);
                } else if !same_rank {
                    s.push((b'1' + (from >> 3)) as char);
                } else {
                    s.push_str(&sq_name(from));
                }
            }
        }
        if capture {
            s.push('x');
        }
        s.push_str(&sq_name(to));
        if mv.promo() != 0 {
            s.push('=');
            s.push(piece_char(make_piece(WHITE, mv.promo())));
        }
    }
    let mut next = pos.clone();
    next.make(mv);
    if next.in_check() {
        if next.legal_moves().n == 0 {
            s.push('#');
        } else {
            s.push('+');
        }
    }
    s
}

/// Parse a SAN move (`Nf3`, `exd5`, `Nbd7`, `R1e2`, `O-O`, `e8=Q+`) in `pos`.
///
/// Piece letters are upper case only, as in the standard, so `bxc3` is a pawn
/// capture, not a bishop move. Check (`+`), mate (`#`) and annotation (`!`, `?`)
/// suffixes are ignored. Returns `None` unless exactly one legal move matches.
pub fn parse_san(pos: &Position, s: &str) -> Option<Move> {
    let s = s.trim().trim_end_matches(['+', '#', '!', '?']);
    let legal = pos.legal_moves();
    let legal = legal.as_slice();
    let king_sq = pos.king[pos.side as usize];

    let castle = match s {
        "O-O" | "0-0" => Some(true),
        "O-O-O" | "0-0-0" => Some(false),
        _ => None,
    };
    if let Some(short) = castle {
        let mut it = legal.iter().copied().filter(|m| {
            pos.board[m.from() as usize] != 0
                && m.from() == king_sq
                && m.to().abs_diff(m.from()) == 2
                && (m.to() > m.from()) == short
        });
        return it.next().filter(|_| it.next().is_none());
    }

    let (body, promo) = match s.split_once('=') {
        Some((body, p)) => {
            let promo = match p {
                "N" => KNIGHT,
                "B" => BISHOP,
                "R" => ROOK,
                "Q" => QUEEN,
                _ => return None,
            };
            (body, promo)
        }
        None => (s, 0u8),
    };
    let (kind, rest) = match body.as_bytes().first()? {
        b'N' => (KNIGHT, &body[1..]),
        b'B' => (BISHOP, &body[1..]),
        b'R' => (ROOK, &body[1..]),
        b'Q' => (QUEEN, &body[1..]),
        b'K' => (KING, &body[1..]),
        _ => (PAWN, body),
    };
    if rest.len() < 2 || !rest.is_ascii() {
        return None;
    }
    let to = parse_sq(&rest[rest.len() - 2..])?;
    // What is left: optional disambiguation (file, rank or both) and optional 'x'.
    let middle = rest[..rest.len() - 2]
        .strip_suffix('x')
        .unwrap_or(&rest[..rest.len() - 2]);
    let (mut file, mut rank) = (None, None);
    for b in middle.bytes() {
        match b {
            b'a'..=b'h' if file.is_none() => file = Some(b - b'a'),
            b'1'..=b'8' if rank.is_none() => rank = Some(b - b'1'),
            _ => return None,
        }
    }
    if kind == PAWN && promo == 0 && (to >> 3 == 0 || to >> 3 == 7) {
        return None; // a pawn reaching the last rank must name its promotion
    }

    let mut it = legal.iter().copied().filter(|m| {
        piece_kind(pos.board[m.from() as usize]) == kind
            && m.to() == to
            && m.promo() == promo
            && file.is_none_or(|f| m.from() & 7 == f)
            && rank.is_none_or(|r| m.from() >> 3 == r)
    });
    it.next().filter(|_| it.next().is_none())
}
