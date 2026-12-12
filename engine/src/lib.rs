//! Hetman: a chess engine written in Rust, built to run in the browser via
//! WebAssembly. See `README.md` for an overview.

pub mod board;
pub mod eval;
pub mod game;
pub mod search;
pub mod trainer;
pub mod uci;
pub mod wasm;
pub mod zobrist;

pub use board::{perft, perft_divide, Move, Position, START_FEN};
pub use game::{parse_san, san, Game, Status};
pub use search::{level, Limits, Searcher};
