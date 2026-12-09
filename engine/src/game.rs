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

    /// Parse a PGN string (tags + SAN moves) into a Game.
    ///
    /// Supports standard PGN tags, move comments `{...}`, NAGs (`$n`),
    /// and SAN moves with move numbers.
    pub fn from_pgn(pgn: &str) -> Result<Game, String> {
        let mut fen: Option<String> = None;
        let mut move_text = String::new();
        let mut in_tags = true;

        for line in pgn.lines() {
            let line = line.trim();
            if line.is_empty() {
                if in_tags {
                    in_tags = false;
                }
                continue;
            }
            if in_tags {
                if let Some(rest) = line.strip_prefix('[') {
                    let rest = rest.trim_end().trim_end_matches(']');
                    let mut parts = rest.splitn(2, ' ');
                    let key = parts.next().unwrap_or("");
                    let val = parts.next().unwrap_or("").trim_matches('"');
                    if key == "FEN" {
                        fen = Some(val.to_string());
                    }
                }
            } else {
                move_text.push_str(line);
                move_text.push(' ');
            }
        }

        // Strip comments {...}
        let mut no_comments = String::new();
        let mut in_comment = false;
        for ch in move_text.chars() {
            if in_comment {
                if ch == '}' {
                    in_comment = false;
                }
            } else {
                match ch {
                    '{' => in_comment = true,
                    _ => no_comments.push(ch),
                }
            }
        }

        // Strip NAGs ($ followed by digits)
        let mut clean = String::new();
        let mut chars = no_comments.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '$' {
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_digit() {
                        chars.next();
                    } else {
                        break;
                    }
                }
            } else {
                clean.push(ch);
            }
        }

        let mut game = match fen {
            Some(f) => Game::from_fen(&f)?,
            None => Game::new(),
        };

        for token in clean.split_whitespace() {
            if token.ends_with('.') {
                continue;
            }
            let mv = parse_san(game.position(), token)
                .ok_or_else(|| format!("illegal move in PGN: {token}"))?;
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

/// Parse a SAN string (e.g. "Nf3", "exd4", "O-O", "e8=Q+") into a [`Move`].
///
/// Returns `None` if the string does not correspond to a unique legal move.
pub fn parse_san(pos: &Position, s: &str) -> Option<Move> {
    let s = s.trim();

    // Castling
    if s == "O-O" || s == "0-0" {
        let king_sq = pos.king[pos.side as usize];
        return pos
            .legal_moves()
            .as_slice()
            .iter()
            .copied()
            .find(|m| m.from() == king_sq && m.to() > m.from() && m.to().abs_diff(m.from()) == 2);
    }
    if s == "O-O-O" || s == "0-0-0" {
        let king_sq = pos.king[pos.side as usize];
        return pos
            .legal_moves()
            .as_slice()
            .iter()
            .copied()
            .find(|m| m.from() == king_sq && m.to() < m.from() && m.to().abs_diff(m.from()) == 2);
    }

    // Strip check/mate suffix
    let s = s.trim_end_matches(['+', '#']);

    // Parse promotion
    let (body, promo) = if let Some(idx) = s.find('=') {
        let p = match s.as_bytes().get(idx + 1) {
            Some(b'N') | Some(b'n') => KNIGHT,
            Some(b'B') | Some(b'b') => BISHOP,
            Some(b'R') | Some(b'r') => ROOK,
            Some(b'Q') | Some(b'q') => QUEEN,
            _ => return None,
        };
        (&s[..idx], p)
    } else {
        (s, 0u8)
    };

    // Determine piece kind from first character
    let (kind, rest) = match body.as_bytes().first() {
        Some(b'N') | Some(b'n') => (KNIGHT, &body[1..]),
        Some(b'B') | Some(b'b') => (BISHOP, &body[1..]),
        Some(b'R') | Some(b'r') => (ROOK, &body[1..]),
        Some(b'Q') | Some(b'q') => (QUEEN, &body[1..]),
        Some(b'K') | Some(b'k') => (KING, &body[1..]),
        _ => (PAWN, body),
    };

    // Target square is always the last two characters
    if rest.len() < 2 {
        return None;
    }
    let to = parse_sq(&rest[rest.len() - 2..])?;

    // Middle part may contain disambiguation (file letter or rank digit) and/or 'x'
    let middle = &rest[..rest.len() - 2];
    let disambig_file: Option<u8> = middle
        .bytes()
        .find(|b| b.is_ascii_lowercase())
        .map(|b| b - b'a');
    let disambig_rank: Option<u8> = middle
        .bytes()
        .find(|b| b.is_ascii_digit())
        .map(|b| b - b'1');

    pos.legal_moves().as_slice().iter().copied().find(|m| {
        let piece = pos.board[m.from() as usize];
        piece_kind(piece) == kind
            && m.to() == to
            && m.promo() == promo
            && disambig_file.is_none_or(|f| (m.from() & 7) == f)
            && disambig_rank.is_none_or(|r| (m.from() >> 3) == r)
    })
}
