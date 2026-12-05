//! JavaScript-facing API (wasm-bindgen). Data crosses the boundary as plain
//! strings / JSON so the TypeScript side stays dependency-free.

use crate::board::*;
use crate::game::{san, Game};
use crate::search::{level, Searcher, MATE_BOUND};
use crate::trainer::{analyze, clamp_cp, mate_moves, Analysis, Hint};
use wasm_bindgen::prelude::*;

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o
}

fn err_json(msg: &str) -> String {
    format!("{{\"error\":\"{}\"}}", esc(msg))
}

/// (centipawns, mate-in-moves) from White's point of view; mate is 0 when none.
fn white_score(score_stm: i32, side: u8) -> (i32, i32) {
    let s = if side == WHITE { score_stm } else { -score_stm };
    if s.abs() > MATE_BOUND {
        (0, mate_moves(s) * s.signum())
    } else {
        (clamp_cp(s), 0)
    }
}

fn normalize_san(s: &str) -> String {
    s.trim()
        .replace(['+', '#', '!', '?', '='], "")
        .replace('0', "O")
        .replace('x', "")
}

#[wasm_bindgen]
pub struct WasmGame {
    game: Game,
}

#[wasm_bindgen]
impl WasmGame {
    #[wasm_bindgen(constructor)]
    pub fn new() -> WasmGame {
        WasmGame { game: Game::new() }
    }

    #[wasm_bindgen(js_name = fromFen)]
    pub fn from_fen(fen: &str) -> Result<WasmGame, JsError> {
        Game::from_fen(fen)
            .map(|game| WasmGame { game })
            .map_err(|e| JsError::new(&e))
    }

    pub fn fen(&self) -> String {
        self.game.position().to_fen()
    }

    #[wasm_bindgen(js_name = startFen)]
    pub fn start_fen(&self) -> String {
        self.game.start_position().to_fen()
    }

    /// 64 characters, a1 first, rank by rank; '.' is an empty square.
    pub fn board(&self) -> String {
        self.game
            .position()
            .board
            .iter()
            .map(|&p| if p == 0 { '.' } else { piece_char(p) })
            .collect()
    }

    /// "w" or "b".
    pub fn turn(&self) -> String {
        if self.game.position().side == WHITE {
            "w"
        } else {
            "b"
        }
        .to_string()
    }

    #[wasm_bindgen(js_name = legalMoves)]
    pub fn legal_moves(&self) -> String {
        let l = self.game.position().legal_moves();
        l.as_slice()
            .iter()
            .map(|m| m.to_uci())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn play(&mut self, uci: &str) -> bool {
        self.game.play_uci(uci)
    }

    pub fn undo(&mut self) -> bool {
        self.game.undo().is_some()
    }

    /// Resolve user text (SAN such as "Nf3", "exd5", "O-O", or UCI) to UCI, or "".
    #[wasm_bindgen(js_name = parseMove)]
    pub fn parse_move(&self, text: &str) -> String {
        let pos = self.game.position();
        if let Some(m) = pos.parse_uci(&text.to_lowercase()) {
            return m.to_uci();
        }
        let want = normalize_san(text);
        let want_lc = want.to_lowercase();
        for &m in pos.legal_moves().as_slice() {
            let got = normalize_san(&san(pos, m));
            // Accept lower-case piece letters / files only when unambiguous.
            if got == want || (got.to_lowercase() == want_lc && !want_lc.starts_with('b')) {
                return m.to_uci();
            }
        }
        String::new()
    }

    pub fn ply(&self) -> usize {
        self.game.moves().len()
    }

    #[wasm_bindgen(js_name = uciMoves)]
    pub fn uci_moves(&self) -> String {
        self.game
            .moves()
            .iter()
            .map(|m| m.to_uci())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[wasm_bindgen(js_name = sanMoves)]
    pub fn san_moves(&self) -> String {
        self.game.sans().join(" ")
    }

    /// Square of the side-to-move's king if it is in check, else -1.
    #[wasm_bindgen(js_name = checkSquare)]
    pub fn check_square(&self) -> i32 {
        let p = self.game.position();
        if p.in_check() {
            p.king[p.side as usize] as i32
        } else {
            -1
        }
    }

    /// ongoing | checkmate | stalemate | fifty | repetition | material
    pub fn status(&self) -> String {
        self.game.status().as_str().to_string()
    }

    pub fn pgn(&self, white: &str, black: &str, date: &str) -> String {
        self.game.pgn(white, black, date, None)
    }

    pub fn perft(fen: &str, depth: u32) -> f64 {
        match Position::from_fen(fen) {
            Ok(p) => perft(&p, depth) as f64,
            Err(_) => -1.0,
        }
    }
}

impl Default for WasmGame {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
pub struct HetmanEngine {
    searcher: Searcher,
}

fn pv_to_san(pos: &Position, pv: &[Move]) -> Vec<String> {
    let mut p = pos.clone();
    let mut out = Vec::new();
    for &m in pv {
        if !p.legal_moves().as_slice().contains(&m) {
            break;
        }
        out.push(san(&p, m));
        p.make(m);
    }
    out
}

#[wasm_bindgen]
impl HetmanEngine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> HetmanEngine {
        HetmanEngine {
            searcher: Searcher::new(19),
        }
    }

    #[wasm_bindgen(js_name = newGame)]
    pub fn new_game(&mut self) {
        self.searcher.clear();
    }

    /// Best move for the position reached from `start_fen` by `moves` (UCI,
    /// space-separated). Returns JSON.
    #[wasm_bindgen(js_name = bestMove)]
    pub fn best_move(&mut self, start_fen: &str, moves: &str, lvl: u8) -> String {
        let game = match Game::from_start_and_moves(start_fen, moves) {
            Ok(g) => g,
            Err(e) => return err_json(&e),
        };
        let pos = game.position();
        let cfg = level(lvl);
        let r = self
            .searcher
            .search(pos, &game.hashes(), cfg.limits, cfg.noise);
        if r.best.is_none() {
            return err_json("no legal moves");
        }
        let (cp, mate) = white_score(r.score, pos.side);
        let pv: Vec<String> = pv_to_san(pos, &r.pv)
            .iter()
            .map(|s| format!("\"{}\"", esc(s)))
            .collect();
        format!(
            "{{\"move\":\"{}\",\"san\":\"{}\",\"cp\":{},\"mate\":{},\"depth\":{},\"nodes\":{},\"ms\":{:.0},\"pv\":[{}]}}",
            r.best.to_uci(),
            esc(&san(pos, r.best)),
            cp,
            mate,
            r.depth,
            r.nodes,
            r.time_ms,
            pv.join(",")
        )
    }

    /// Trainer: evaluate the move `played` (UCI) in the position reached by `moves`.
    pub fn analyze(
        &mut self,
        start_fen: &str,
        moves: &str,
        played: &str,
        depth: u8,
        time_ms: f64,
    ) -> String {
        let game = match Game::from_start_and_moves(start_fen, moves) {
            Ok(g) => g,
            Err(e) => return err_json(&e),
        };
        let Some(mv) = game.position().parse_uci(played) else {
            return err_json("illegal move");
        };
        match analyze(&mut self.searcher, &game, mv, depth, time_ms) {
            Some(a) => analysis_json(&a),
            None => err_json("analysis failed"),
        }
    }
}

impl Default for HetmanEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn analysis_json(a: &Analysis) -> String {
    let (bcp, bmate) = white_score(a.before, a.mover);
    let (acp, amate) = white_score(a.after, a.mover);
    let hint = match &a.hint {
        Hint::Best => "{\"kind\":\"best\"}".to_string(),
        Hint::Good => "{\"kind\":\"good\"}".to_string(),
        Hint::MateAllowed { moves } => format!("{{\"kind\":\"mateAllowed\",\"moves\":{moves}}}"),
        Hint::MissedMate { moves } => format!("{{\"kind\":\"missedMate\",\"moves\":{moves}}}"),
        Hint::Hangs { piece } => format!("{{\"kind\":\"hangs\",\"piece\":\"{piece}\"}}"),
        Hint::MissedCapture { piece } => {
            format!("{{\"kind\":\"missedCapture\",\"piece\":\"{piece}\"}}")
        }
        Hint::BetterExists => "{\"kind\":\"better\"}".to_string(),
    };
    format!(
        "{{\"mover\":\"{}\",\"played\":\"{}\",\"playedSan\":\"{}\",\"best\":\"{}\",\"bestSan\":\"{}\",\"beforeCp\":{},\"beforeMate\":{},\"afterCp\":{},\"afterMate\":{},\"loss\":{},\"class\":\"{}\",\"hint\":{},\"reply\":\"{}\",\"depth\":{}}}",
        if a.mover == WHITE { "w" } else { "b" },
        a.played.to_uci(),
        esc(&a.played_san),
        a.best.to_uci(),
        esc(&a.best_san),
        bcp,
        bmate,
        acp,
        amate,
        a.loss,
        a.class,
        hint,
        esc(&a.reply_san),
        a.depth
    )
}
