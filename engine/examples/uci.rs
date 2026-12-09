//! `cargo run --release --example uci` : interactive UCI engine reading from stdin.

use std::io::{self, BufRead, Write};

fn main() {
    let mut engine = hetman_engine::uci::UciEngine::new();
    let stdin = io::stdin();
    let stdout = io::stdout();
    loop {
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        for out in engine.handle(&line) {
            let mut lock = stdout.lock();
            let _ = writeln!(lock, "{out}");
            let _ = lock.flush();
        }
        if engine.should_quit() {
            break;
        }
    }
}
