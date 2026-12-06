// Tiny synthesised sound effects (no audio files).
let ctx: AudioContext | null = null;

function tone(freq: number, dur: number, type: OscillatorType, vol: number, delay = 0): void {
  ctx ??= new AudioContext();
  const t = ctx.currentTime + delay;
  const o = ctx.createOscillator();
  const g = ctx.createGain();
  o.type = type;
  o.frequency.setValueAtTime(freq, t);
  o.frequency.exponentialRampToValueAtTime(Math.max(40, freq * 0.6), t + dur);
  g.gain.setValueAtTime(vol, t);
  g.gain.exponentialRampToValueAtTime(0.0001, t + dur);
  o.connect(g).connect(ctx.destination);
  o.start(t);
  o.stop(t + dur + 0.02);
}

export type Sfx = 'move' | 'capture' | 'check' | 'end';

export function play(kind: Sfx): void {
  try {
    if (kind === 'move') tone(260, 0.07, 'triangle', 0.18);
    else if (kind === 'capture') {
      tone(180, 0.1, 'square', 0.1);
      tone(110, 0.12, 'triangle', 0.18);
    } else if (kind === 'check') {
      tone(620, 0.09, 'sine', 0.15);
      tone(780, 0.12, 'sine', 0.15, 0.1);
    } else {
      [523, 392, 330, 262].forEach((f, i) => tone(f, 0.28, 'sine', 0.14, i * 0.14));
    }
  } catch {
    /* audio unavailable */
  }
}
