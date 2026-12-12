//! UCI protocol: command handling without I/O, suitable for testing and GUI integration.

use crate::board::{START_FEN, WHITE};
use crate::game::Game;
use crate::search::{Limits, Searcher, MATE, MATE_BOUND};

/// A UCI chess engine that processes text commands and returns response lines.
///
/// Create with [`UciEngine::new`], then feed lines via [`UciEngine::handle`].
/// Check [`UciEngine::should_quit`] to know when to stop the I/O loop.
pub struct UciEngine {
    game: Game,
    searcher: Searcher,
    quit: bool,
}

impl Default for UciEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl UciEngine {
    /// Create a new engine with a 2^18-entry transposition table.
    pub fn new() -> UciEngine {
        UciEngine {
            game: Game::new(),
            searcher: Searcher::new(18),
            quit: false,
        }
    }

    /// Returns `true` after a `quit` command has been received.
    pub fn should_quit(&self) -> bool {
        self.quit
    }

    /// Process one UCI command line and return the response lines.
    ///
    /// Unknown commands are silently ignored (empty vec returned).
    pub fn handle(&mut self, line: &str) -> Vec<String> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let cmd = line.split_whitespace().next().unwrap_or("");
        match cmd {
            "uci" => self.cmd_uci(),
            "isready" => vec!["readyok".to_string()],
            "ucinewgame" => {
                self.cmd_newgame();
                Vec::new()
            }
            "position" => self.cmd_position(line),
            "go" => self.cmd_go(line),
            "quit" => {
                self.quit = true;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn cmd_uci(&self) -> Vec<String> {
        vec![
            "id name Hetman".to_string(),
            "id author Radosław Stawiszyński".to_string(),
            "uciok".to_string(),
        ]
    }

    fn cmd_newgame(&mut self) {
        self.game = Game::new();
        self.searcher.clear();
    }

    fn cmd_position(&mut self, line: &str) -> Vec<String> {
        let rest = line.trim().strip_prefix("position").unwrap_or("").trim();
        if let Some(after) = rest.strip_prefix("startpos") {
            let after = after.trim();
            let moves = if let Some(m) = after.strip_prefix("moves") {
                m.trim().to_string()
            } else {
                String::new()
            };
            return self.set_position(START_FEN, &moves);
        } else if let Some(after) = rest.strip_prefix("fen") {
            let after = after.trim();
            let (fen, moves) = if let Some(idx) = after.find(" moves ") {
                (
                    after[..idx].trim().to_string(),
                    after[idx + 7..].trim().to_string(),
                )
            } else {
                (after.to_string(), String::new())
            };
            return self.set_position(&fen, &moves);
        }
        Vec::new()
    }

    /// Sets up `fen` and plays `moves` up to the first illegal one, like common
    /// engines do; problems are reported as `info string` lines.
    fn set_position(&mut self, fen: &str, moves: &str) -> Vec<String> {
        let mut game = match Game::from_fen(fen) {
            Ok(g) => g,
            Err(e) => return vec![format!("info string invalid position: {e}")],
        };
        for mv in moves.split_whitespace() {
            if !game.play_uci(mv) {
                self.game = game;
                return vec![format!(
                    "info string illegal move {mv}, ignoring it and the rest"
                )];
            }
        }
        self.game = game;
        Vec::new()
    }

    fn cmd_go(&mut self, line: &str) -> Vec<String> {
        let rest = line.trim().strip_prefix("go").unwrap_or("").trim();
        let mut max_depth: u8 = 64;
        let mut time_ms: f64 = 3000.0;
        let mut wtime: Option<u64> = None;
        let mut btime: Option<u64> = None;
        let mut winc: u64 = 0;
        let mut binc: u64 = 0;

        let mut tokens = rest.split_whitespace();
        while let Some(tok) = tokens.next() {
            match tok {
                "depth" => {
                    if let Some(v) = tokens.next().and_then(|s| s.parse::<u8>().ok()) {
                        max_depth = v;
                    }
                }
                "movetime" => {
                    if let Some(v) = tokens.next().and_then(|s| s.parse::<f64>().ok()) {
                        time_ms = v;
                    }
                }
                "wtime" => {
                    wtime = tokens.next().and_then(|s| s.parse::<u64>().ok());
                }
                "btime" => {
                    btime = tokens.next().and_then(|s| s.parse::<u64>().ok());
                }
                "winc" => {
                    winc = tokens
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(0);
                }
                "binc" => {
                    binc = tokens
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(0);
                }
                _ => {}
            }
        }

        // Simple time management: 1/30 of remaining clock + increment.
        if wtime.is_some() || btime.is_some() {
            let (remaining, inc) = if self.game.position().side == WHITE {
                (wtime.unwrap_or(30_000), winc)
            } else {
                (btime.unwrap_or(30_000), binc)
            };
            time_ms = (remaining / 30 + inc) as f64;
        }

        let pos = self.game.position();
        if pos.legal_moves().n == 0 {
            // Checkmate or stalemate: UCI expects a null move.
            return vec!["bestmove 0000".to_string()];
        }
        let history = self.game.hashes();
        let limits = Limits {
            max_depth,
            time_ms,
            max_nodes: u64::MAX,
        };
        // The position is left untouched: per UCI the GUI sends `position`
        // again before the next `go`.
        let result = self.searcher.search(pos, &history, limits, 0);

        let score_str = format_score(result.score);
        let pv_str = result
            .pv
            .iter()
            .map(|m| m.to_uci())
            .collect::<Vec<_>>()
            .join(" ");

        vec![
            format!(
                "info depth {} score {} nodes {} pv {}",
                result.depth, score_str, result.nodes, pv_str
            ),
            format!("bestmove {}", result.best.to_uci()),
        ]
    }
}

/// Format a centipawn or mate score for the UCI `info` line.
fn format_score(score: i32) -> String {
    if score > MATE_BOUND {
        // UCI counts mate in moves, not plies: mate in 1 = 1 ply.
        let plies = (MATE - score) as usize;
        format!("mate {}", plies.div_ceil(2))
    } else if score < -MATE_BOUND {
        let plies = (score + MATE) as usize;
        format!("mate -{}", plies.div_ceil(2))
    } else {
        format!("cp {score}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mate_scores_count_moves() {
        assert_eq!(format_score(MATE - 1), "mate 1");
        assert_eq!(format_score(MATE - 3), "mate 2");
        assert_eq!(format_score(-(MATE - 2)), "mate -1");
        assert_eq!(format_score(35), "cp 35");
    }
}
