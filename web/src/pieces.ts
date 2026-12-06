// Original SVG chess set drawn for Hetman (MIT, same licence as the project).
// Each symbol is a 100x100 drawing; colours come from CSS custom properties
// (--pf fill, --ps stroke, --pd detail) so one drawing serves both colours.

const BASE = '<rect x="24" y="77" width="52" height="11" rx="4"/>';

const SHAPES: Record<string, string> = {
  P: `<circle cx="50" cy="31" r="13"/>
      <path d="M50 43C39 49 37 62 33 77H67C63 62 61 49 50 43Z"/>${BASE}`,
  R: `<path d="M31 77L35 46H65L69 77Z"/>
      <path d="M30 46V22H41V30H45.5V22H54.5V30H59V22H70V46Z"/>
      <path class="d" d="M36 56H64"/>${BASE}`,
  N: `<path d="M30 77C30 60 36 50 45 41C39 42 33 45 29 50C26 46 29 38 36 31L39 20L46 27C49 24 53 22 57 22C71 27 74 46 71 60C70 66 70 72 70 77Z"/>
      <circle class="dd" cx="49" cy="35" r="2.6"/>
      <path class="d" d="M36 38C40 36 43 38 44 41"/>${BASE}`,
  B: `<circle cx="50" cy="14" r="5.5"/>
      <path d="M50 21C65 31 68 45 58 57L62 67H38L42 57C32 45 35 31 50 21Z"/>
      <path class="d" d="M50 32V46M44 39H56"/>
      <path d="M35 67H65L68 77H32Z"/>${BASE}`,
  Q: `<path d="M27 77L19 36L33 52L35 24L43 50L50 18L57 50L65 24L67 52L81 36L73 77Z"/>
      <circle cx="19" cy="33" r="4.5"/><circle cx="35" cy="21" r="4.5"/><circle cx="50" cy="15" r="4.5"/>
      <circle cx="65" cy="21" r="4.5"/><circle cx="81" cy="33" r="4.5"/>
      <path class="d" d="M34 66H66"/>${BASE}`,
  K: `<rect x="46" y="6" width="8" height="26" rx="2"/>
      <rect x="38" y="14" width="24" height="8" rx="2"/>
      <path d="M50 32C72 35 78 57 70 77H30C22 57 28 35 50 32Z"/>
      <path class="d" d="M36 62C44 66 56 66 64 62"/>${BASE}`,
};

export function spriteMarkup(): string {
  let out = '<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" aria-hidden="true" focusable="false" style="position:absolute">';
  for (const color of ['w', 'b']) {
    for (const [k, body] of Object.entries(SHAPES)) {
      // Inline styles (not classes): stylesheet rules do not reach into <use> shadow trees,
      // but CSS custom properties inherit through them.
      const styled = body
        .replaceAll('class="dd"', 'style="fill:var(--pd);stroke:none"')
        .replaceAll('class="d"', 'style="fill:none;stroke:var(--pd);stroke-width:2.6;stroke-linecap:round"');
      out += `<symbol id="${color}${k}" viewBox="0 0 100 100"><g style="fill:var(--pf);stroke:var(--ps);stroke-width:3;stroke-linejoin:round">${styled}</g></symbol>`;
    }
  }
  return out + '</svg>';
}

export function pieceSvg(ch: string): string {
  const color = ch === ch.toUpperCase() ? 'w' : 'b';
  return `<svg class="piece ${color}" viewBox="0 0 100 100" aria-hidden="true"><use href="#${color}${ch.toUpperCase()}"/></svg>`;
}
