// Headless check: load the built WASM in Node, play a move, ask the engine to reply,
// run the trainer, and verify perft inside the WASM build.
import { readFileSync } from 'node:fs';
import { initSync, WasmGame, HetmanEngine } from '../web/src/wasm/hetman.js';

initSync({ module: readFileSync(new URL('../web/src/wasm/hetman_bg.wasm', import.meta.url)) });

const assert = (c, m) => { if (!c) { console.error('FAIL', m); process.exit(1); } };

const g = new WasmGame();
assert(WasmGame.perft(g.fen(), 4) === 197281, 'perft(4)');
assert(g.play('e2e4'), 'e2e4 legal');
assert(!g.play('e2e4'), 'e2e4 twice illegal');
const eng = new HetmanEngine();
const t0 = performance.now();
const r = JSON.parse(eng.bestMove(g.startFen(), g.uciMoves(), 3));
console.log('engine reply:', r, `${(performance.now() - t0).toFixed(0)} ms`);
assert(r.move && g.play(r.move), 'engine move is legal');
const a = JSON.parse(eng.analyze(g.startFen(), 'e2e4 e7e5', 'f1c4', 5, 1000));
console.log('trainer:', a);
assert(a.class && a.hint, 'trainer result');
const bad = JSON.parse(eng.analyze(
  g.startFen(), 'e2e4 e7e5 d1h5 b8c6', 'h5f7', 4, 800));
console.log('trainer (Qxf7#):', bad.class, bad.hint);
console.log('PGN:\n' + g.pgn('Tester', 'Hetman', '2026.01.01'));
console.log('OK');
