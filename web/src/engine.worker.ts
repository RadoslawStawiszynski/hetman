/// <reference lib="webworker" />
// Runs the Rust/WASM engine off the main thread so the UI never freezes.
import init, { HetmanEngine } from './wasm/hetman.js';

let engine: HetmanEngine | null = null;
const ready = init().then(() => {
  engine = new HetmanEngine();
});

type Req =
  | { id: number; type: 'best'; fen: string; moves: string; level: number }
  | { id: number; type: 'analyze'; fen: string; moves: string; played: string; depth: number; ms: number }
  | { id: number; type: 'reset' };

self.onmessage = async (e: MessageEvent<Req>) => {
  await ready;
  const m = e.data;
  try {
    let out = '{}';
    if (m.type === 'best') out = engine!.bestMove(m.fen, m.moves, m.level);
    else if (m.type === 'analyze') out = engine!.analyze(m.fen, m.moves, m.played, m.depth, m.ms);
    else engine!.newGame();
    (self as DedicatedWorkerGlobalScope).postMessage({ id: m.id, result: JSON.parse(out) });
  } catch (err) {
    (self as DedicatedWorkerGlobalScope).postMessage({ id: m.id, error: String(err) });
  }
};
