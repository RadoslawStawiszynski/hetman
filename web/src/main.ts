import './style.css';
import init, { WasmGame } from './wasm/hetman.js';
import { spriteMarkup, pieceSvg } from './pieces';
import { EngineClient } from './engineClient';
import { applyStatic, lang, setLang, t, type Lang } from './i18n';
import { play as sfx } from './sound';
import type { Analysis, Color, EvalPoint, SearchInfo, Settings } from './types';

// ---------------------------------------------------------------- helpers
const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;
const FILES = 'abcdefgh';
const sqName = (i: number): string => FILES[i & 7] + String((i >> 3) + 1);
const sqIndex = (s: string): number => FILES.indexOf(s[0]) + (Number(s[1]) - 1) * 8;
const isWhitePiece = (ch: string): boolean => ch !== '.' && ch === ch.toUpperCase();
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

const DEFAULTS: Settings = { lang: 'pl', level: 3, color: 'w', trainer: true, sound: true };
function loadSettings(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem('hetman.settings') ?? '{}') };
  } catch {
    return { ...DEFAULTS };
  }
}
const settings = loadSettings();
const saveSettings = (): void => {
  try {
    localStorage.setItem('hetman.settings', JSON.stringify(settings));
  } catch {
    /* storage unavailable */
  }
};

// ---------------------------------------------------------------- state
let game: WasmGame;
let boards: string[] = [];
let lastMoves: string[] = [];
let checks: number[] = [];
let analyses: (Analysis | undefined)[] = [];
let evals: (EvalPoint | undefined)[] = [];
let legal: string[] = [];
let view = 0;
let playerColor: Color = 'w';
let flipped = false;
let thinking = false;
let over = false;
let epoch = 0;
let selected: number | null = null;
let justSelected = false;
let targets = new Map<number, string[]>();
let focusSq = 12;
let arrow: string | null = null;
let animTo: { sq: number; from: number } | null = null;
let statusOverride: { text: string; warn?: boolean } | null = null;
let lastSearch: SearchInfo | null = null;
let startSide: Color = 'w';
const pendingAnalysis = new Set<number>();
let pinnedTrainerPly: number | null = null;
let startNumber = 1;

const engine = new EngineClient(); // plays the opponent's moves
const coach = new EngineClient(); // analysis and hints (runs in parallel)

const boardEl = $('board');
const plies = (): number => boards.length - 1;

// ---------------------------------------------------------------- game lifecycle
function snapshot(uci: string): void {
  boards.push(game.board());
  lastMoves.push(uci);
  checks.push(game.checkSquare());
}

function refreshLegal(): void {
  legal = game.legalMoves().split(' ').filter(Boolean);
}

function newGame(fen?: string): void {
  epoch++;
  engine.cancel();
  coach.cancel();
  thinking = false;
  over = false;
  selected = null;
  targets = new Map();
  arrow = null;
  animTo = null;
  statusOverride = null;
  lastSearch = null;
  hideOverlays();
  pendingAnalysis.clear();
  pinnedTrainerPly = null;

  game = fen ? WasmGame.fromFen(fen) : new WasmGame();
  const fields = game.startFen().split(' ');
  startSide = fields[1] === 'b' ? 'b' : 'w';
  startNumber = Number(fields[5]) || 1;

  playerColor = settings.color === 'r' ? (Math.random() < 0.5 ? 'w' : 'b') : settings.color;
  flipped = playerColor === 'b';
  boards = [game.board()];
  lastMoves = [''];
  checks = [game.checkSquare()];
  analyses = [undefined];
  evals = [undefined];
  view = 0;
  refreshLegal();
  focusSq = playerColor === 'w' ? 12 : 52;
  renderAll();
  say('');
  if (game.turn() !== playerColor) void engineMove();
}

function commit(uci: string, byEngine: boolean): void {
  const from = sqIndex(uci.slice(0, 2));
  const to = sqIndex(uci.slice(2, 4));
  const movesBefore = game.uciMoves();
  const piecesBefore = boards[plies()].replaceAll('.', '').length;
  const follow = view === plies();
  if (!game.play(uci)) return;
  snapshot(uci);
  analyses.push(undefined);
  evals.push(undefined);
  const captured = boards[plies()].replaceAll('.', '').length < piecesBefore;
  if (follow) view = plies();
  selected = null;
  targets = new Map();
  arrow = null;
  statusOverride = null;
  pinnedTrainerPly = null;
  animTo = follow ? { sq: to, from } : null;
  refreshLegal();

  const sanList = game.sanMoves().split(' ');
  const san = sanList[sanList.length - 1] ?? uci;
  say(t(byEngine ? 'say.engine' : 'say.you', { m: san }));

  const status = game.status();
  over = status !== 'ongoing';
  if (settings.sound) sfx(over ? 'end' : checks[plies()] >= 0 ? 'check' : captured ? 'capture' : 'move');

  if (!byEngine && settings.trainer) requestAnalysis(plies(), game.startFen(), movesBefore, uci);
  renderAll();
  if (!over && game.turn() !== playerColor) void engineMove();
}

async function engineMove(): Promise<void> {
  const my = epoch;
  thinking = true;
  renderChrome();
  const t0 = performance.now();
  try {
    const r = await engine.request<SearchInfo>({
      type: 'best',
      fen: game.startFen(),
      moves: game.uciMoves(),
      level: settings.level,
    });
    await sleep(Math.max(0, 450 - (performance.now() - t0)));
    if (my !== epoch) return;
    thinking = false;
    if (r.error || !r.move) {
      statusOverride = { text: t('status.engineError', { err: r.error ?? '?' }), warn: true };
      renderChrome();
      return;
    }
    lastSearch = r;
    const point: EvalPoint = { cp: r.cp, mate: r.mate };
    evals[plies()] ??= point;
    commit(r.move, true);
    evals[plies()] = point;
    renderEval();
    renderStats();
  } catch (e) {
    if (my !== epoch) return;
    thinking = false;
    statusOverride = { text: t('status.engineError', { err: String(e) }), warn: true };
    renderChrome();
  }
}

function requestAnalysis(ply: number, startFen: string, movesBefore: string, played: string): void {
  const my = epoch;
  pendingAnalysis.add(ply);
  void coach
    .request<Analysis>({ type: 'analyze', fen: startFen, moves: movesBefore, played, depth: 8, ms: 1500 })
    .then((a) => {
      if (my !== epoch) return;
      pendingAnalysis.delete(ply);
      if (a.error) {
        renderTrainer();
        return;
      }
      if (game.uciMoves().split(' ')[ply - 1] !== played) return; // move was undone
      analyses[ply] = a;
      evals[ply] = { cp: a.afterCp, mate: a.afterMate };
      renderTrainer();
      renderMoves();
      renderEval();
    })
    .catch(() => undefined);
}

/** Ply whose analysis the coach panel shows: the player's last move up to `view`. */
function trainerPly(): number {
  if (pinnedTrainerPly !== null && pinnedTrainerPly <= plies()) return pinnedTrainerPly;
  const mine = (p: number): boolean => (p % 2 === 1 ? startSide : startSide === 'w' ? 'b' : 'w') === playerColor;
  if (view > 0 && mine(view)) return view;
  if (view > 1 && mine(view - 1)) return view - 1;
  return 0;
}

function undo(): void {
  if (plies() === 0) return;
  epoch++;
  engine.cancel();
  thinking = false;
  over = false;
  hideOverlays();
  do {
    pendingAnalysis.delete(plies());
    game.undo();
    boards.pop();
    lastMoves.pop();
    checks.pop();
    analyses.pop();
    evals.pop();
  } while (game.turn() !== playerColor && plies() > 0);
  view = plies();
  selected = null;
  targets = new Map();
  arrow = null;
  animTo = null;
  statusOverride = null;
  pinnedTrainerPly = null;
  refreshLegal();
  renderAll();
  if (game.turn() !== playerColor) void engineMove();
}

const canPlay = (): boolean => view === plies() && !over && !thinking && game.turn() === playerColor;

// ---------------------------------------------------------------- board rendering
function pieceLabel(ch: string): string {
  if (ch === '.') return t('a11y.empty');
  return `${t(isWhitePiece(ch) ? 'a11y.white' : 'a11y.black')} ${t('a11y.' + ch.toUpperCase())}`;
}

function renderBoard(): void {
  const hadFocus = boardEl.contains(document.activeElement);
  const b = boards[view];
  const last = lastMoves[view];
  const lastFrom = last ? sqIndex(last.slice(0, 2)) : -1;
  const lastTo = last ? sqIndex(last.slice(2, 4)) : -1;
  const chk = checks[view];
  const frag = document.createDocumentFragment();
  for (let row = 0; row < 8; row++) {
    for (let col = 0; col < 8; col++) {
      const file = flipped ? 7 - col : col;
      const rank = flipped ? row : 7 - row;
      const sq = rank * 8 + file;
      const el = document.createElement('button');
      el.type = 'button';
      el.className = 'sq ' + ((file + rank) % 2 === 0 ? 'dark' : 'light');
      el.dataset.sq = String(sq);
      if (sq === lastFrom || sq === lastTo) el.classList.add('last');
      if (sq === chk) el.classList.add('check');
      el.tabIndex = sq === focusSq ? 0 : -1;
      const ch = b[sq];
      let html = ch === '.' ? '' : pieceSvg(ch);
      if (col === 0) html += `<span class="cr" aria-hidden="true">${rank + 1}</span>`;
      if (row === 7) html += `<span class="cf" aria-hidden="true">${FILES[file]}</span>`;
      el.innerHTML = html;
      let label = `${sqName(sq)}: ${pieceLabel(ch)}`;
      if (ch !== '.' && isWhitePiece(ch) === (playerColor === 'w') && canPlay()) label += `, ${t('a11y.canMove')}`;
      el.setAttribute('aria-label', label);
      if (animTo && animTo.sq === sq && view === plies()) {
        const vc = (s: number): number => (flipped ? 7 - (s & 7) : s & 7);
        const vr = (s: number): number => (flipped ? s >> 3 : 7 - (s >> 3));
        el.classList.add('slide');
        el.style.setProperty('--dx', String(vc(animTo.from) - vc(sq)));
        el.style.setProperty('--dy', String(vr(animTo.from) - vr(sq)));
      }
      frag.appendChild(el);
    }
  }
  boardEl.replaceChildren(frag);
  animTo = null;
  paintHighlights();
  renderArrow();
  if (hadFocus) boardEl.querySelector<HTMLElement>(`[data-sq="${focusSq}"]`)?.focus();
}

function paintHighlights(): void {
  boardEl.querySelectorAll<HTMLElement>('.sq').forEach((el) => {
    const sq = Number(el.dataset.sq);
    el.classList.toggle('sel', sq === selected && view === plies());
    const tg = view === plies() ? targets.get(sq) : undefined;
    el.classList.toggle('target', !!tg);
    const mover = boards[view][selected ?? 0] ?? '.';
    const epCapture = mover.toUpperCase() === 'P' && (sq & 7) !== ((selected ?? 0) & 7);
    el.classList.toggle('cap', !!tg && (boards[view][sq] !== '.' || epCapture));
  });
}

function renderArrow(): void {
  const svg = $('arrows') as unknown as SVGSVGElement;
  if (!arrow) {
    svg.innerHTML = '';
    return;
  }
  const c = (s: number): [number, number] => [(flipped ? 7 - (s & 7) : s & 7) + 0.5, (flipped ? s >> 3 : 7 - (s >> 3)) + 0.5];
  const [x1, y1] = c(sqIndex(arrow.slice(0, 2)));
  const [x2, y2] = c(sqIndex(arrow.slice(2, 4)));
  const len = Math.hypot(x2 - x1, y2 - y1);
  const ux = (x2 - x1) / len;
  const uy = (y2 - y1) / len;
  const head = 0.38;
  const bx = x2 - ux * head;
  const by = y2 - uy * head;
  svg.innerHTML =
    `<line x1="${x1}" y1="${y1}" x2="${bx}" y2="${by}"/>` +
    `<polygon points="${x2},${y2} ${bx - uy * 0.24},${by + ux * 0.24} ${bx + uy * 0.24},${by - ux * 0.24}"/>`;
}

// ---------------------------------------------------------------- interaction
function select(sq: number): void {
  selected = sq;
  targets = new Map();
  const from = sqName(sq);
  for (const m of legal) {
    if (m.startsWith(from)) {
      const to = sqIndex(m.slice(2, 4));
      targets.set(to, [...(targets.get(to) ?? []), m]);
    }
  }
  focusSq = sq;
  paintHighlights();
}

function deselect(): void {
  selected = null;
  targets = new Map();
  paintHighlights();
}

function onSquare(sq: number): void {
  focusSq = sq;
  if (!canPlay()) return;
  if (selected !== null && targets.has(sq)) {
    attemptMove(selected, sq);
    return;
  }
  const ch = boards[view][sq];
  if (ch !== '.' && isWhitePiece(ch) === (playerColor === 'w')) {
    if (sq === selected && !justSelected) deselect();
    else select(sq);
  } else {
    deselect();
  }
  justSelected = false;
}

function attemptMove(from: number, to: number): void {
  const options = targets.get(to) ?? legal.filter((m) => m.startsWith(sqName(from) + sqName(to)));
  if (options.length === 0) return;
  if (options.length > 1) {
    showPromotion(options);
    return;
  }
  commit(options[0], false);
}

function showPromotion(options: string[]): void {
  const el = $('promo');
  const white = playerColor === 'w';
  el.innerHTML =
    `<h3>${t('promo.title')}</h3><div class="promo-row">` +
    ['Q', 'R', 'B', 'N']
      .map((p) => {
        const uci = options.find((o) => o.endsWith(p.toLowerCase()));
        return uci
          ? `<button type="button" class="promo-btn" data-uci="${uci}" aria-label="${t('promo.' + p)}">${pieceSvg(white ? p : p.toLowerCase())}</button>`
          : '';
      })
      .join('') +
    '</div>';
  el.hidden = false;
  el.querySelector<HTMLElement>('button')?.focus();
}

function hideOverlays(): void {
  $('promo').hidden = true;
  $('endcard').hidden = true;
}

$('promo').addEventListener('click', (e) => {
  const btn = (e.target as HTMLElement).closest<HTMLElement>('[data-uci]');
  if (btn) {
    $('promo').hidden = true;
    commit(btn.dataset.uci!, false);
  }
});
$('promo').addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    $('promo').hidden = true;
    deselect();
    boardEl.querySelector<HTMLElement>(`[data-sq="${focusSq}"]`)?.focus();
  }
});

boardEl.addEventListener('click', (e) => {
  const el = (e.target as HTMLElement).closest<HTMLElement>('.sq');
  if (!el || suppressClick) return;
  onSquare(Number(el.dataset.sq));
});

// Drag and drop (pointer events: mouse, touch and pen)
let drag: { from: number; ghost: HTMLElement; x: number; y: number; moved: boolean } | null = null;
let suppressClick = false;

boardEl.addEventListener('pointerdown', (e) => {
  if (e.button !== 0 || !canPlay()) return;
  const el = (e.target as HTMLElement).closest<HTMLElement>('.sq');
  if (!el) return;
  const sq = Number(el.dataset.sq);
  const ch = boards[view][sq];
  if (ch === '.' || isWhitePiece(ch) !== (playerColor === 'w')) return;
  if (selected !== sq) {
    select(sq);
    justSelected = true;
  }
  const ghost = document.createElement('div');
  ghost.className = 'ghost';
  ghost.innerHTML = pieceSvg(ch);
  ghost.style.display = 'none';
  document.body.appendChild(ghost);
  drag = { from: sq, ghost, x: e.clientX, y: e.clientY, moved: false };
});

window.addEventListener('pointermove', (e) => {
  if (!drag) return;
  if (!drag.moved && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 5) return;
  if (!drag.moved) {
    drag.moved = true;
    drag.ghost.style.display = '';
    boardEl.querySelector(`[data-sq="${drag.from}"]`)?.classList.add('dragging');
  }
  drag.ghost.style.left = `${e.clientX}px`;
  drag.ghost.style.top = `${e.clientY}px`;
  const hover = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('.sq');
  boardEl.querySelectorAll('.drop').forEach((n) => n.classList.remove('drop'));
  if (hover && targets.has(Number(hover.dataset.sq))) hover.classList.add('drop');
});

function endDrag(e: PointerEvent, cancel: boolean): void {
  if (!drag) return;
  const d = drag;
  drag = null;
  d.ghost.remove();
  boardEl.querySelectorAll('.drop, .dragging').forEach((n) => n.classList.remove('drop', 'dragging'));
  if (!d.moved) return;
  suppressClick = true;
  setTimeout(() => (suppressClick = false), 0);
  justSelected = false;
  if (cancel) return;
  const target = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('.sq');
  const to = target ? Number(target.dataset.sq) : -1;
  if (to >= 0 && targets.has(to)) attemptMove(d.from, to);
  else if (to !== d.from) deselect();
}
window.addEventListener('pointerup', (e) => endDrag(e, false));
window.addEventListener('pointercancel', (e) => endDrag(e, true));

// Keyboard: arrows move focus on the board, Enter / Space select and move.
boardEl.addEventListener('keydown', (e) => {
  const el = (e.target as HTMLElement).closest<HTMLElement>('.sq');
  if (!el) return;
  const sq = Number(el.dataset.sq);
  let df = 0;
  let dr = 0;
  if (e.key === 'ArrowRight') df = flipped ? -1 : 1;
  else if (e.key === 'ArrowLeft') df = flipped ? 1 : -1;
  else if (e.key === 'ArrowUp') dr = flipped ? -1 : 1;
  else if (e.key === 'ArrowDown') dr = flipped ? 1 : -1;
  else if (e.key === 'Escape') {
    deselect();
    return;
  } else return;
  e.preventDefault();
  const nf = (sq & 7) + df;
  const nr = (sq >> 3) + dr;
  if (nf < 0 || nf > 7 || nr < 0 || nr > 7) return;
  focusSq = nr * 8 + nf;
  boardEl.querySelectorAll<HTMLElement>('.sq').forEach((n) => (n.tabIndex = Number(n.dataset.sq) === focusSq ? 0 : -1));
  boardEl.querySelector<HTMLElement>(`[data-sq="${focusSq}"]`)?.focus();
});

// ---------------------------------------------------------------- navigation
function goTo(ply: number): void {
  const p = Math.max(0, Math.min(plies(), ply));
  if (p === view) return;
  view = p;
  selected = null;
  targets = new Map();
  animTo = null;
  arrow = null;
  pinnedTrainerPly = null;
  renderAll();
}

document.addEventListener('keydown', (e) => {
  const tag = (e.target as HTMLElement).tagName;
  const typing = tag === 'INPUT' || tag === 'TEXTAREA';
  const onBoard = boardEl.contains(e.target as Node);
  if (e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
    e.preventDefault();
    goTo(view + (e.key === 'ArrowLeft' ? -1 : 1));
    return;
  }
  if (typing || onBoard || e.ctrlKey || e.metaKey) return;
  if (e.key === 'ArrowLeft') goTo(view - 1);
  else if (e.key === 'ArrowRight') goTo(view + 1);
  else if (e.key === 'Home') goTo(0);
  else if (e.key === 'End') goTo(plies());
});

// ---------------------------------------------------------------- panels
const fmtEval = (cp: number, mate: number): string => {
  if (mate) return mate > 0 ? `M${mate}` : `-M${-mate}`;
  return `${cp >= 0 ? '+' : '−'}${(Math.abs(cp) / 100).toFixed(1)}`;
};

function say(msg: string): void {
  $('live').textContent = msg;
}

function renderBars(): void {
  const mk = (color: Color): string => {
    const isPlayer = color === playerColor;
    const name = isPlayer ? t('bar.you') : t('bar.engine');
    const tag = isPlayer ? '' : `<span class="tag">${t('bar.level')} ${settings.level} · ${t('level.' + settings.level)}</span>`;
    const think =
      !isPlayer && thinking ? '<span class="think" aria-hidden="true"><i></i><i></i><i></i></span>' : '';
    return `<span class="dot ${color}"></span><span class="name">${name}</span>${tag}${think}`;
  };
  $('bar-top').innerHTML = mk(flipped ? 'w' : 'b');
  $('bar-bottom').innerHTML = mk(flipped ? 'b' : 'w');
}

function evalFor(ply: number): EvalPoint {
  if (over && ply === plies() && game.status() === 'checkmate') {
    return { cp: 0, mate: game.turn() === 'w' ? -1 : 1 };
  }
  for (let i = Math.min(ply, evals.length - 1); i >= 0; i--) {
    const e = evals[i];
    if (e) return e;
  }
  return { cp: 0, mate: 0 };
}

function renderEval(): void {
  const bar = $('evalbar');
  bar.hidden = !settings.trainer;
  bar.classList.toggle('flipped', flipped);
  const e = evalFor(view);
  let pct = 100 / (1 + Math.exp(-e.cp / 300));
  if (e.mate) pct = e.mate > 0 ? 100 : 0;
  $('evalfill').style.height = `${pct.toFixed(1)}%`;
  const text = fmtEval(e.cp, e.mate);
  $('evalval').textContent = text;
  bar.setAttribute('aria-label', `${t('eval.label')}: ${text}`);
}

function renderTrainer(): void {
  const card = $('card-trainer');
  const body = $('trainer-body');
  card.classList.toggle('off', !settings.trainer);
  if (!settings.trainer) {
    body.innerHTML = `<p class="t-empty">${t('trainer.off')}</p>`;
    return;
  }
  const tp = trainerPly();
  const a = analyses[tp];
  if (!a) {
    body.innerHTML =
      tp > 0 && pendingAnalysis.has(tp)
        ? `<p class="t-empty"><span class="spin"></span>${t('trainer.analyzing')}</p>`
        : `<p class="t-empty">${t('trainer.idle')}</p>`;
    return;
  }
  const pieceName = (ch?: string, form: 'acc' | 'gen' = 'acc'): string => (ch ? t(`piece.${ch}.${form}`) : '');
  const best = `<strong class="t-move">${a.bestSan}</strong>`;
  const h = a.hint;
  let msg: string;
  switch (h.kind) {
    case 'best':
      msg = t('hint.best');
      break;
    case 'good':
      msg = t('hint.good', { best });
      break;
    case 'hangs':
      msg = a.reply
        ? t('hint.hangs', { piece: pieceName(h.piece), reply: `<strong class="t-move">${a.reply}</strong>`, best })
        : t('hint.hangsNoReply', { piece: pieceName(h.piece), best });
      break;
    case 'mateAllowed':
      msg = t('hint.mateAllowed', { n: h.moves ?? 1, best });
      break;
    case 'missedMate':
      msg = t('hint.missedMate', { n: h.moves ?? 1, best });
      break;
    case 'missedCapture':
      msg = t('hint.missedCapture', { piece: pieceName(h.piece, 'gen'), best });
      break;
    default:
      msg = t('hint.better', { best });
  }
  const before = fmtEval(a.beforeCp, a.beforeMate);
  const after = fmtEval(a.afterCp, a.afterMate);
  const sign = a.mover === 'w' ? 1 : -1;
  const hasMate = a.beforeMate !== 0 || a.afterMate !== 0;
  const delta = (a.afterCp - a.beforeCp) * sign;
  const deltaHtml = hasMate
    ? ''
    : `<span class="delta ${delta < -5 ? 'neg' : delta > 5 ? 'pos' : ''}">(${delta >= 0 ? '+' : '−'}${(Math.abs(delta) / 100).toFixed(1)})</span>`;
  const showBest = a.best !== a.played;
  body.innerHTML = `
    <div class="t-head"><span class="t-class ${a.class}">${t('class.' + a.class)}</span><span class="t-move">${a.playedSan}</span></div>
    <div class="t-eval"><span class="lbl">${t('trainer.evalChange')}</span><span class="num">${before} → ${after}</span>${deltaHtml}</div>
    <p class="t-msg">${msg}</p>
    <div class="actions">
      ${showBest ? `<button class="btn" type="button" id="t-show" data-uci="${a.best}" data-ply="${tp}">${t('trainer.showBest')}</button>` : ''}
      ${showBest && a.class !== 'good' && a.class !== 'best' ? `<button class="btn" type="button" id="t-retry">${t('trainer.tryAgain')}</button>` : ''}
    </div>
    <p class="t-meta">${t('trainer.depth')} ${a.depth}</p>`;
}

$('trainer-body').addEventListener('click', (e) => {
  const el = e.target as HTMLElement;
  if (el.id === 't-show') {
    const ply = Number(el.dataset.ply);
    goTo(ply - 1); // the position the move was played from
    pinnedTrainerPly = ply;
    arrow = el.dataset.uci ?? null;
    renderAll();
  } else if (el.id === 't-retry') {
    undo();
  }
});

function renderMoves(): void {
  const list = $('moves');
  const sans = game.sanMoves().split(' ').filter(Boolean);
  if (sans.length === 0) {
    list.innerHTML = `<li><span class="empty">${t('moves.empty')}</span></li>`;
    return;
  }
  const mvBtn = (i: number): string => {
    const a = analyses[i + 1];
    const q = a && (a.class === 'inaccuracy' || a.class === 'mistake' || a.class === 'blunder') ? a : null;
    const mark = q ? (q.class === 'inaccuracy' ? '?!' : q.class === 'mistake' ? '?' : '??') : '';
    return `<button type="button" class="mv${view === i + 1 ? ' active' : ''}" data-ply="${i + 1}"${view === i + 1 ? ' aria-current="true"' : ''}><span>${sans[i]}</span>${q ? `<span class="q ${q.class}" title="${t('class.' + q.class)}">${mark}</span>` : ''}</button>`;
  };
  let html = '';
  let i = 0;
  let number = startNumber;
  if (startSide === 'b') {
    html += `<li><span class="no">${number}.</span><span class="no">…</span>${mvBtn(0)}</li>`;
    i = 1;
    number++;
  }
  for (; i < sans.length; i += 2) {
    html += `<li><span class="no">${number}.</span>${mvBtn(i)}${i + 1 < sans.length ? mvBtn(i + 1) : '<span></span>'}</li>`;
    number++;
  }
  list.innerHTML = html;
  const active = list.querySelector<HTMLElement>('.active');
  if (active) {
    const top = active.offsetTop - list.offsetTop;
    if (top < list.scrollTop) list.scrollTop = top - 4;
    else if (top + active.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = top + active.offsetHeight - list.clientHeight + 4;
  } else {
    list.scrollTop = list.scrollHeight;
  }
}

$('moves').addEventListener('click', (e) => {
  const b = (e.target as HTMLElement).closest<HTMLElement>('[data-ply]');
  if (b) goTo(Number(b.dataset.ply));
});

function endMessage(): { title: string; sub: string } | null {
  if (!over) return null;
  const s = game.status();
  if (s === 'checkmate') {
    const win = game.turn() !== playerColor;
    return { title: t(win ? 'end.checkmate.win' : 'end.checkmate.loss'), sub: game.sanMoves().split(' ').pop() ?? '' };
  }
  const key = { stalemate: 'end.stalemate', fifty: 'end.fifty', repetition: 'end.repetition', material: 'end.material' }[s] ?? 'end.stalemate';
  return { title: t(key), sub: '½ – ½' };
}

function renderStatus(): void {
  const el = $('status');
  let text: string;
  let warn = false;
  const end = endMessage();
  if (statusOverride) {
    text = statusOverride.text;
    warn = !!statusOverride.warn;
  } else if (end && view === plies()) text = end.title;
  else if (view !== plies()) text = t('status.viewing');
  else if (thinking) text = t('status.thinking');
  else text = (checks[view] >= 0 ? t('status.check') + ' ' : '') + t('status.yourTurn');
  el.textContent = text;
  el.classList.toggle('warn', warn);
}

function renderEndCard(): void {
  const card = $('endcard');
  const end = endMessage();
  if (!end || view !== plies()) {
    card.hidden = true;
    return;
  }
  card.innerHTML = `<h3>${end.title}</h3><p>${end.sub}</p><div class="actions"><button id="end-again" class="btn primary" type="button">${t('end.again')}</button><button id="end-pgn" class="btn" type="button">${t('io.copyPgn')}</button></div>`;
  card.hidden = false;
  card.querySelector<HTMLElement>('#end-again')?.focus();
}
$('endcard').addEventListener('click', (e) => {
  const id = (e.target as HTMLElement).id;
  if (id === 'end-again') newGame();
  else if (id === 'end-pgn') void copyText(pgn(), t('io.copied'));
});

function renderStats(): void {
  const s = lastSearch;
  $('stats').textContent = s
    ? `${t('foot.stats')}: ${t('info.search', { d: s.depth, n: s.nodes.toLocaleString(lang() === 'pl' ? 'pl-PL' : 'en-US'), ms: s.ms })}`
    : '';
}

function renderNav(): void {
  ($('nav-first') as HTMLButtonElement).disabled = view === 0;
  ($('nav-prev') as HTMLButtonElement).disabled = view === 0;
  ($('nav-next') as HTMLButtonElement).disabled = view === plies();
  ($('nav-last') as HTMLButtonElement).disabled = view === plies();
  ($('btn-undo') as HTMLButtonElement).disabled = plies() === 0;
  ($('btn-hint') as HTMLButtonElement).disabled = !canPlay();
  const fen = $('fen') as HTMLInputElement;
  if (document.activeElement !== fen) fen.value = game.fen();
}

function renderChrome(): void {
  renderBars();
  renderStatus();
  renderNav();
}

function renderAll(): void {
  renderBoard();
  renderChrome();
  renderEval();
  renderTrainer();
  renderMoves();
  renderEndCard();
  renderStats();
}

// ---------------------------------------------------------------- toolbar / forms
function pgn(): string {
  const d = new Date();
  const date = `${d.getFullYear()}.${String(d.getMonth() + 1).padStart(2, '0')}.${String(d.getDate()).padStart(2, '0')}`;
  const you = t('bar.you');
  const eng = `Hetman (${t('bar.level')} ${settings.level})`;
  return playerColor === 'w' ? game.pgn(you, eng, date) : game.pgn(eng, you, date);
}

async function copyText(text: string, okMsg: string): Promise<void> {
  const msg = $('io-msg');
  msg.classList.remove('err');
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text;
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    ta.remove();
  }
  msg.textContent = okMsg;
  say(okMsg);
}

$('btn-new').addEventListener('click', () => newGame());
$('btn-undo').addEventListener('click', undo);
$('btn-flip').addEventListener('click', () => {
  flipped = !flipped;
  renderAll();
});
$('btn-hint').addEventListener('click', () => {
  if (!canPlay()) return;
  const my = epoch;
  statusOverride = { text: t('status.hintWorking') };
  renderStatus();
  void coach
    .request<SearchInfo>({ type: 'best', fen: game.startFen(), moves: game.uciMoves(), level: 4 })
    .then((r) => {
      if (my !== epoch || !r.move) return;
      arrow = r.move;
      statusOverride = { text: t('status.hint', { m: r.san }) };
      say(statusOverride.text);
      renderArrow();
      renderStatus();
    })
    .catch(() => undefined);
});
for (const id of ['nav-first', 'nav-prev', 'nav-next', 'nav-last']) {
  $(id).addEventListener('click', () => {
    goTo(id === 'nav-first' ? 0 : id === 'nav-prev' ? view - 1 : id === 'nav-next' ? view + 1 : plies());
  });
}
$('btn-copy-pgn').addEventListener('click', () => void copyText(pgn(), t('io.copied')));
$('btn-copy-fen').addEventListener('click', () => void copyText(game.fen(), t('io.copied')));
$('btn-dl-pgn').addEventListener('click', () => {
  const url = URL.createObjectURL(new Blob([pgn()], { type: 'application/x-chess-pgn' }));
  const a = document.createElement('a');
  a.href = url;
  a.download = 'hetman.pgn';
  a.click();
  URL.revokeObjectURL(url);
});
$('btn-load-fen').addEventListener('click', () => {
  const msg = $('io-msg');
  const fen = ($('fen') as HTMLInputElement).value.trim();
  try {
    WasmGame.fromFen(fen).free();
  } catch (e) {
    msg.classList.add('err');
    msg.textContent = t('io.fenError', { err: String((e as Error).message ?? e).replace(/^(Error: )?FEN:\s*/, '') });
    return;
  }
  msg.classList.remove('err');
  msg.textContent = '';
  newGame(fen);
});

$('move-form').addEventListener('submit', (e) => {
  e.preventDefault();
  const input = $('move-text') as HTMLInputElement;
  const text = input.value.trim();
  if (!text) return;
  if (!canPlay()) {
    statusOverride = { text: t('status.viewing'), warn: true };
    renderStatus();
    return;
  }
  let uci = game.parseMove(text);
  if (!uci && /^[a-h][1-8][a-h][1-8]$/i.test(text)) uci = game.parseMove(text + 'q');
  if (!uci) {
    statusOverride = { text: t('move.illegal', { m: text }), warn: true };
    renderStatus();
    return;
  }
  input.value = '';
  commit(uci, false);
});

// settings controls
const levelInput = $('level') as HTMLInputElement;
const trainerInput = $('trainer') as HTMLInputElement;
function syncLevelLabel(): void {
  $('level-num').textContent = `${t('bar.level')} ${settings.level}`;
  $('level-name').textContent = t('level.' + settings.level);
}
levelInput.addEventListener('input', () => {
  settings.level = Number(levelInput.value);
  saveSettings();
  syncLevelLabel();
  renderBars();
});
trainerInput.addEventListener('change', () => {
  settings.trainer = trainerInput.checked;
  saveSettings();
  renderEval();
  renderTrainer();
});
document.querySelectorAll<HTMLInputElement>('#seg-color input').forEach((r) => {
  r.addEventListener('change', () => {
    if (r.checked) {
      settings.color = r.value as Settings['color'];
      saveSettings();
    }
  });
});

function renderLangAndSound(): void {
  const lb = $('btn-lang');
  lb.textContent = t('lang.switch');
  lb.setAttribute('aria-label', t('lang.label'));
  const sb = $('btn-sound');
  sb.textContent = t(settings.sound ? 'sound.on' : 'sound.off');
  sb.setAttribute('aria-pressed', String(settings.sound));
}
$('btn-lang').addEventListener('click', () => {
  settings.lang = settings.lang === 'pl' ? 'en' : 'pl';
  saveSettings();
  setLang(settings.lang as Lang);
  applyStatic();
  renderLangAndSound();
  syncLevelLabel();
  renderAll();
});
$('btn-sound').addEventListener('click', () => {
  settings.sound = !settings.sound;
  saveSettings();
  renderLangAndSound();
  if (settings.sound) sfx('move');
});

// ---------------------------------------------------------------- boot
async function boot(): Promise<void> {
  $('sprite').innerHTML = spriteMarkup();
  setLang(settings.lang as Lang);
  applyStatic();
  renderLangAndSound();
  levelInput.value = String(settings.level);
  trainerInput.checked = settings.trainer;
  document.querySelector<HTMLInputElement>(`#seg-color input[value="${settings.color}"]`)!.checked = true;
  syncLevelLabel();
  $('status').textContent = t('status.loading');
  await init();
  newGame();
  (window as unknown as { hetman: unknown }).hetman = {
    get game() {
      return game;
    },
    commit,
    newGame,
  };
}
void boot();
