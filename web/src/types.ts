export type Color = 'w' | 'b';

export interface EvalPoint {
  cp: number; // centipawns, White's point of view
  mate: number; // signed moves to mate (+ White mates), 0 when none
}

export interface SearchInfo {
  move: string;
  san: string;
  cp: number;
  mate: number;
  depth: number;
  nodes: number;
  ms: number;
  pv: string[];
  error?: string;
}

export type MoveClass = 'best' | 'good' | 'inaccuracy' | 'mistake' | 'blunder';

export interface Hint {
  kind: 'best' | 'good' | 'mateAllowed' | 'missedMate' | 'hangs' | 'missedCapture' | 'better';
  moves?: number;
  piece?: string;
}

export interface Analysis {
  mover: Color;
  played: string;
  playedSan: string;
  best: string;
  bestSan: string;
  beforeCp: number;
  beforeMate: number;
  afterCp: number;
  afterMate: number;
  loss: number;
  class: MoveClass;
  hint: Hint;
  reply: string;
  depth: number;
  error?: string;
}

export interface Settings {
  lang: 'pl' | 'en';
  level: number;
  color: 'w' | 'b' | 'r';
  trainer: boolean;
  sound: boolean;
}
