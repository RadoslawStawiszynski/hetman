// End-to-end smoke test of the *built* site in headless Chrome (playwright-core,
// no browser download: uses a system Chrome/Chromium, override with CHROME=...).
// Usage: npm --prefix web run build && node scripts/e2e.mjs [--shots]
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '../web/node_modules/playwright-core/index.mjs';

const root = fileURLToPath(new URL('../web/dist/', import.meta.url));
const shotsDir = fileURLToPath(new URL('../docs/screenshots/', import.meta.url));
const wantShots = process.argv.includes('--shots');
const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.svg': 'image/svg+xml' };

const server = http.createServer(async (req, res) => {
  try {
    let p = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname));
    if (p.endsWith('/')) p += 'index.html';
    const body = await readFile(join(root, p));
    res.writeHead(200, { 'content-type': MIME[extname(p)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404).end('not found');
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const url = `http://127.0.0.1:${server.address().port}/`;

const chrome = process.env.CHROME ?? ['/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser'].find(existsSync);
const browser = await chromium.launch({ executablePath: chrome, args: ['--no-sandbox'] });
let failed = false;
const check = (cond, msg) => {
  console.log(`${cond ? 'ok  ' : 'FAIL'} ${msg}`);
  if (!cond) failed = true;
};

try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  const errors = [];
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.addInitScript(() => localStorage.setItem('hetman.settings', JSON.stringify({ lang: 'pl', level: 3, color: 'w', trainer: true, sound: false })));
  await page.goto(url);
  await page.waitForFunction(() => document.querySelectorAll('.sq').length === 64);
  check(true, 'page loaded, 64 squares rendered');

  const sans = () => page.$$eval('#moves .mv span:first-child', (e) => e.map((x) => x.textContent));
  const play = async (text) => {
    await page.fill('#move-text', text);
    await page.press('#move-text', 'Enter');
  };
  const waitPlies = (n) => page.waitForFunction((k) => document.querySelectorAll('#moves .mv').length >= k, n, { timeout: 25000 });

  // click-to-move + engine reply
  await page.click('[data-sq="12"]');
  check((await page.$$('.sq.target')).length === 2, 'e2 pawn shows 2 legal targets');
  await page.click('[data-sq="28"]');
  await waitPlies(2);
  const first = await sans();
  check(first[0] === 'e4' && first.length === 2, `engine replied to e4 with ${first[1]}`);

  // the UI thread stays responsive while the engine thinks at max level
  await page.fill('#level', '5');
  await page.$eval('#level', (el) => el.dispatchEvent(new Event('input', { bubbles: true })));
  await page.evaluate(() => {
    window.__gap = 0;
    let last = performance.now();
    const tick = (now) => {
      window.__gap = Math.max(window.__gap, now - last);
      last = now;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  await play('Nf3');
  await waitPlies(4);
  const gap = await page.evaluate(() => window.__gap);
  check(gap < 250, `max frame gap while engine searched at level 5: ${gap.toFixed(0)} ms (worker keeps UI responsive)`);

  // illegal text move is rejected
  await play('Qxf7');
  check((await page.textContent('#status')).includes('Qxf7'), 'illegal typed move rejected with a message');

  // trainer flags a blunder
  await page.fill('#level', '3');
  await page.$eval('#level', (el) => el.dispatchEvent(new Event('input', { bubbles: true })));
  const before = (await sans()).length;
  await play('Qe2');
  await waitPlies(before + 2);
  await page.waitForFunction(() => /głębokość/.test(document.getElementById('trainer-body').textContent), null, { timeout: 15000 });
  const trainer = (await page.textContent('#trainer-body')).replace(/\s+/g, ' ');
  check(/Ocena/.test(trainer), `trainer shows evaluation + hint: "${trainer.slice(0, 110)}..."`);

  // undo returns to the player's turn
  const n0 = (await sans()).length;
  await page.click('#btn-undo');
  await page.waitForTimeout(200);
  check((await sans()).length === n0 - 2, 'undo removes the player move and the engine reply');

  // language toggle
  await page.click('#btn-lang');
  check((await page.textContent('#h-new')) === 'New game', 'English toggle works');
  await page.click('#btn-lang');

  // keyboard: arrow keys move the roving focus on the board
  await page.focus('[data-sq="12"]');
  await page.keyboard.press('ArrowUp');
  check(await page.$eval('[data-sq="20"]', (e) => document.activeElement === e), 'arrow keys move board focus');

  check(errors.length === 0, `no console errors${errors.length ? ': ' + errors.join(' | ') : ''}`);

  if (wantShots) {
    await page.click('#btn-new');
    await page.waitForTimeout(300);
    // Deterministic at level 3: 1.e4 Nf6, then 2.Qh5?? hangs the queen to the knight.
    for (const m of ['e4', 'Qh5']) {
      const k = (await sans()).length;
      await play(m);
      await waitPlies(k + 2).catch(() => {});
    }
    await page.waitForFunction(() => /głębokość/.test(document.getElementById('trainer-body').textContent), null, { timeout: 15000 });
    await page.click('#t-show').catch(() => {});
    await page.waitForTimeout(500);
    await page.screenshot({ path: shotsDir + 'desktop-trainer.png' });
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(300);
    await page.screenshot({ path: shotsDir + 'mobile.png' });
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.click('#btn-lang');
    await page.waitForTimeout(300);
    await page.screenshot({ path: shotsDir + 'desktop-english.png' });
    console.log('screenshots written to docs/screenshots/');
  }
} finally {
  await browser.close();
  server.close();
}
process.exit(failed ? 1 : 0);
